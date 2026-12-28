use super::detector::ScanOpts;
use super::guard::{self, GuardError, GuardReason};
use super::inference_gate::InferenceGate;
use super::known::{self, KnownCredentials};
use super::ner_fallback;
use super::pipeline_cached;
use super::pipeline_shadow as shadow;
use super::policy::{self, PrivacyPolicy};
use super::redact::{self, RedactionMap};
use super::report::{RedactionOutcome, build_report, failed_outcome};
use super::rules::RuleSet;
use super::scan::try_scan_all;
use super::types::Finding;
use super::walk;
use crate::translate::NormalizedChatRequest;

/// Bodies with more text than this are scanned on a blocking thread.
pub(super) const INLINE_SCAN_MAX_BYTES: usize = 256 * 1024;

/// Scans a request under the policy and rewrites it in place when the policy redacts.
/// `None` means the firewall is off. Call `known.confirm_gateway_keys` first when the
/// database is available.
///
/// Rule: `Mode::Off` runs nothing. Otherwise each finding follows its category action
/// (a category missing from the policy follows the mode).
///
/// - A `Block` finding blocks the request, which is not rewritten (block wins over redact).
/// - `Redact` findings are redacted for real, then the guards run, whatever the mode.
///   When a guard fails the report has `guard_error` and the caller must reject the request.
/// - `LogOnly` findings stay untouched.
/// - The shadow check runs only when nothing was redacted for real and at least one finding
///   is `LogOnly`. It redacts every finding on a copy and never changes the request.
///
/// A scan that runs the model first takes a permit from the shared inference gate, so only a
/// few requests run the model at once. One 10 s deadline covers all its fields, the shadow
/// pass and the guard rescan, and it starts after the model is loaded.
pub async fn evaluate_request(
    policy: &policy::PrivacyPolicy,
    rules: std::sync::Arc<RuleSet>,
    known: known::KnownCredentials,
    req: &mut NormalizedChatRequest,
) -> Option<RedactionOutcome> {
    evaluate_with_gate(InferenceGate::global(), policy, rules, known, req).await
}

pub(super) async fn evaluate_with_gate(
    gate: &InferenceGate,
    policy: &policy::PrivacyPolicy,
    rules: std::sync::Arc<RuleSet>,
    known: known::KnownCredentials,
    req: &mut NormalizedChatRequest,
) -> Option<RedactionOutcome> {
    if policy.mode == policy::Mode::Off {
        return None;
    }
    let started = std::time::Instant::now();
    let mut text_bytes = 0usize;
    walk::walk_request(req, &mut |_, text| text_bytes += text.len());
    // A model scan is slow: never run it on an async worker.
    if text_bytes <= INLINE_SCAN_MAX_BYTES && !rules.runs_inference() {
        return Some(run_pipeline(policy, &rules, &known, req, started));
    }
    // Every text is cached: no permit, no model load, and the idle timer stays as it is.
    let cached = pipeline_cached::try_cached(policy, &rules, &known, req, started, text_bytes);
    if let Some(outcome) = cached.await {
        return Some(outcome);
    }
    // No permit in time: the request scans without the model, like a model failure.
    let mut skip_model = false;
    let permit = if rules.runs_inference() {
        match gate.acquire().await {
            Ok(permit) => Some(permit),
            Err(_) => {
                skip_model = true;
                None
            }
        }
    } else {
        None
    };
    // Move the request into the blocking task instead of cloning it, so image data
    // (up to the body limit) is not copied. `req` stays an empty shell until the
    // task returns; a join error leaves it empty, and its guard error makes the
    // caller reject the request or restore its own copy.
    let mut owned = std::mem::replace(req, empty_request());
    let owned_policy = policy.clone();
    let joined = tokio::task::spawn_blocking(move || {
        // The permit drops when the closure ends, also on a panic.
        let _permit = permit;
        #[cfg(test)]
        force_blocking_panic(&owned);
        let outcome = run_inferring(
            &owned_policy,
            &rules,
            &known,
            &mut owned,
            started,
            skip_model,
        );
        (owned, outcome)
    })
    .await;
    Some(match joined {
        Ok((rewritten, outcome)) => {
            *req = rewritten;
            outcome
        }
        Err(_) => failed_outcome(
            policy.mode,
            GuardError::new("scan", GuardReason::ScanPanic),
            started,
        ),
    })
}

/// Test hook: a request that contains the marker panics outside the guarded stages.
#[cfg(test)]
fn force_blocking_panic(req: &NormalizedChatRequest) {
    let mut forced = false;
    walk::walk_request(req, &mut |_, text| {
        forced |= text.contains("__force_privacy_blocking_panic__");
    });
    assert!(!forced, "forced blocking panic");
}

pub(super) fn empty_request() -> NormalizedChatRequest {
    NormalizedChatRequest {
        model: String::new(),
        system: None,
        messages: Vec::new(),
        tools: Vec::new(),
        stream: false,
        temperature: None,
        max_tokens: None,
    }
}

/// Runs one stage and turns a panic into a guard error, so a bug in a detector or in the
/// redaction code rejects the request instead of crashing the task.
fn guarded<T>(stage: &'static str, work: impl FnOnce() -> T) -> Result<T, GuardError> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(work))
        .map_err(|_| GuardError::new(stage, GuardReason::ScanPanic))
}

/// Loads the model first, then starts the request deadline and runs the pipeline. A load
/// failure (or `skip_model`) scans with the regex detectors only, see `ner_fallback`.
fn run_inferring(
    policy: &PrivacyPolicy,
    rules: &RuleSet,
    known: &KnownCredentials,
    req: &mut NormalizedChatRequest,
    started: std::time::Instant,
    skip_model: bool,
) -> RedactionOutcome {
    let loaded = if skip_model {
        None
    } else {
        match guarded("scan", || rules.begin_inference()) {
            Ok(Ok(deadline)) => Some(deadline),
            Ok(Err(_)) => None,
            Err(error) => return failed_outcome(policy.mode, error, started),
        }
    };
    match loaded {
        Some(deadline) => run_pipeline_until(policy, rules, known, req, started, deadline),
        None => run_fallback(policy, rules, known, req, started),
    }
}

/// The pipeline without the model, after the model failed to load or to scan.
fn run_fallback(
    policy: &PrivacyPolicy,
    rules: &RuleSet,
    known: &KnownCredentials,
    req: &mut NormalizedChatRequest,
    started: std::time::Instant,
) -> RedactionOutcome {
    match ner_fallback::scan(req, rules, known) {
        Ok(findings) => finish(
            policy,
            rules,
            known,
            req,
            started,
            ner_fallback::opts(),
            findings,
        ),
        Err(error) => failed_outcome(policy.mode, error, started),
    }
}

/// Scan, then block / redact / shadow-check, with no request deadline. Never panics.
pub(super) fn run_pipeline(
    policy: &PrivacyPolicy,
    rules: &RuleSet,
    known: &KnownCredentials,
    req: &mut NormalizedChatRequest,
    started: std::time::Instant,
) -> RedactionOutcome {
    run_pipeline_until(policy, rules, known, req, started, None)
}

/// `run_pipeline` where every model run stops at `deadline`.
fn run_pipeline_until(
    policy: &PrivacyPolicy,
    rules: &RuleSet,
    known: &KnownCredentials,
    req: &mut NormalizedChatRequest,
    started: std::time::Instant,
    deadline: Option<std::time::Instant>,
) -> RedactionOutcome {
    let opts = ScanOpts {
        deadline,
        ..ScanOpts::default()
    };
    run_pipeline_with(policy, rules, known, req, started, opts)
}

/// The pipeline under `opts`. With `opts.cache_only` a cache miss ends it with a
/// `DetectorFailed` guard error and `req` unchanged, never with the regex fallback.
pub(super) fn run_pipeline_with(
    policy: &PrivacyPolicy,
    rules: &RuleSet,
    known: &KnownCredentials,
    req: &mut NormalizedChatRequest,
    started: std::time::Instant,
    opts: ScanOpts,
) -> RedactionOutcome {
    let findings = match guarded("scan", || try_scan_all(req, rules, known, opts)) {
        Ok(Ok(findings)) => findings,
        Ok(Err(_)) if opts.cache_only => {
            let miss = GuardError::new("scan", GuardReason::DetectorFailed);
            return failed_outcome(policy.mode, miss, started);
        }
        Ok(Err(_)) => return run_fallback(policy, rules, known, req, started),
        Err(error) => return failed_outcome(policy.mode, error, started),
    };
    finish(policy, rules, known, req, started, opts, findings)
}

/// Block, redact and shadow-check the findings. `opts.regex_only` means the findings come from
/// the NER fallback: the report is `ner_partial`, and a strict policy still fails the request.
fn finish(
    policy: &PrivacyPolicy,
    rules: &RuleSet,
    known: &KnownCredentials,
    req: &mut NormalizedChatRequest,
    started: std::time::Instant,
    opts: ScanOpts,
    findings: Vec<Finding>,
) -> RedactionOutcome {
    let mut report = build_report(policy, &findings, started);
    report.ner_partial = opts.regex_only;
    report.heuristic_prefixes = super::heuristic_prefix::collect(req, &findings);
    let mut map = RedactionMap::default();
    if report.blocked {
        return RedactionOutcome { report, map };
    }
    match redact_and_check(req, &findings, policy, rules, known, opts) {
        Ok(redacted_map) => {
            report.redacted = redacted_map.redacted_count();
            map = redacted_map;
        }
        Err(error)
            if error.reason == GuardReason::DetectorFailed
                && !opts.regex_only
                && !opts.cache_only =>
        {
            return run_fallback(policy, rules, known, req, started);
        }
        Err(error) => {
            report.guard_error = Some(error);
            return RedactionOutcome { report, map };
        }
    }
    ner_fallback::fail_if_strict(&mut report, policy);
    if report.redacted == 0 && shadow::has_log_only(policy, &findings) {
        report.shadow = Some(shadow::shadow_check(req, &findings, rules, known, opts));
    }
    RedactionOutcome { report, map }
}

/// Redacts `req` for the categories `policy` redacts, then runs every guard.
/// Does nothing (and returns an empty map) when no finding is in a redacted category.
pub(super) fn redact_and_check(
    req: &mut NormalizedChatRequest,
    findings: &[Finding],
    policy: &policy::PrivacyPolicy,
    rules: &RuleSet,
    known: &known::KnownCredentials,
    opts: ScanOpts,
) -> Result<RedactionMap, GuardError> {
    let wanted = findings
        .iter()
        .any(|f| policy.action_for_finding(f) == Some(policy::Action::Redact));
    if !wanted {
        return Ok(RedactionMap::default());
    }
    let original = req.clone();
    let map = guarded("redact", || redact::redact_request(req, findings, policy))?;
    if map.is_empty() {
        return Ok(map);
    }
    let checked = guarded("guard", || {
        guard::check_until(&original, req, &map, policy, rules, known, opts)
    })?;
    if let Err(error) = checked {
        if error.reason == GuardReason::DetectorFailed {
            // The model failed in the rescan: hand the request back unredacted so the
            // caller can run the regex fallback from the start.
            *req = original;
        }
        return Err(error);
    }
    Ok(map)
}
