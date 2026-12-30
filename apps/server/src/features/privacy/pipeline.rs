use super::detector::ScanOpts;
use super::guard::{self, GuardError, GuardReason};
use super::known::{self, KnownCredentials};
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
pub async fn evaluate_request(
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
    // A big scan is slow: never run it on an async worker.
    if text_bytes <= INLINE_SCAN_MAX_BYTES && !rules.runs_inference() {
        return Some(run_pipeline(policy, &rules, &known, req, started));
    }
    // Every text is cached: nothing to run.
    let cached = pipeline_cached::try_cached(policy, &rules, &known, req, started, text_bytes);
    if let Some(outcome) = cached.await {
        return Some(outcome);
    }
    // Move the request into the blocking task instead of cloning it, so image data
    // (up to the body limit) is not copied. `req` stays an empty shell until the
    // task returns; a join error leaves it empty, and its guard error makes the
    // caller reject the request or restore its own copy.
    let mut owned = std::mem::replace(req, empty_request());
    let owned_policy = policy.clone();
    let joined = tokio::task::spawn_blocking(move || {
        #[cfg(test)]
        force_blocking_panic(&owned);
        let outcome = run_pipeline(&owned_policy, &rules, &known, &mut owned, started);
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

/// Scan, then block / redact / shadow-check, with no request deadline. Never panics.
pub(super) fn run_pipeline(
    policy: &PrivacyPolicy,
    rules: &RuleSet,
    known: &KnownCredentials,
    req: &mut NormalizedChatRequest,
    started: std::time::Instant,
) -> RedactionOutcome {
    run_pipeline_with(policy, rules, known, req, started, ScanOpts::default())
}

/// The pipeline under `opts`. With `opts.cache_only` a cache miss ends it with a
/// `DetectorFailed` guard error and `req` unchanged.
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
        Ok(Err(_)) => {
            let failed = GuardError::new("scan", GuardReason::DetectorFailed);
            return failed_outcome(policy.mode, failed, started);
        }
        Err(error) => return failed_outcome(policy.mode, error, started),
    };
    finish(policy, rules, known, req, started, opts, findings)
}

/// Block, redact and shadow-check the findings.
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
        Err(error) => {
            report.guard_error = Some(error);
            return RedactionOutcome { report, map };
        }
    }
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
            // The rescan could not run: hand the request back unredacted so the caller
            // can run the pipeline again from the start.
            *req = original;
        }
        return Err(error);
    }
    Ok(map)
}
