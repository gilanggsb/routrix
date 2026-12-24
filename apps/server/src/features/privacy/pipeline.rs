use super::guard::{self, GuardError, GuardReason};
use super::known::{self, KnownCredentials};
use super::policy::{self, PrivacyPolicy};
use super::redact::{self, RedactionMap};
use super::report::{RedactionOutcome, Shadow, build_report, failed_outcome};
use super::rules::RuleSet;
use super::scan::try_scan_all;
use super::types::Finding;
use super::walk;
use crate::translate::NormalizedChatRequest;

/// Bodies with more text than this are scanned on a blocking thread.
const INLINE_SCAN_MAX_BYTES: usize = 256 * 1024;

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
    // A model scan is slow: never run it on an async worker.
    if text_bytes <= INLINE_SCAN_MAX_BYTES && !rules.runs_inference() {
        return Some(run_pipeline(policy, &rules, &known, req, started));
    }
    // Move the request into the blocking task instead of cloning it, so image data
    // (up to the body limit) is not copied. `req` stays an empty shell until the
    // task returns; a join error leaves it empty, and its guard error makes the
    // caller reject the request or restore its own copy.
    let mut owned = std::mem::replace(req, empty_request());
    let owned_policy = policy.clone();
    let joined = tokio::task::spawn_blocking(move || {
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

fn empty_request() -> NormalizedChatRequest {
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

/// Scan, then block / redact / shadow-check. Never panics.
pub(super) fn run_pipeline(
    policy: &PrivacyPolicy,
    rules: &RuleSet,
    known: &KnownCredentials,
    req: &mut NormalizedChatRequest,
    started: std::time::Instant,
) -> RedactionOutcome {
    let findings = match guarded("scan", || try_scan_all(req, rules, known)) {
        Ok(Ok(findings)) => findings,
        Ok(Err(_)) => {
            let error = GuardError::new("scan", GuardReason::DetectorFailed);
            return failed_outcome(policy.mode, error, started);
        }
        Err(error) => return failed_outcome(policy.mode, error, started),
    };
    let mut report = build_report(policy, &findings, started);
    report.heuristic_prefixes = super::heuristic_prefix::collect(req, &findings);
    let mut map = RedactionMap::default();
    if report.blocked {
        return RedactionOutcome { report, map };
    }
    match redact_and_check(req, &findings, policy, rules, known) {
        Ok(redacted_map) => {
            report.redacted = redacted_map.redacted_count();
            map = redacted_map;
        }
        Err(error) => {
            report.guard_error = Some(error);
            return RedactionOutcome { report, map };
        }
    }
    if report.redacted == 0 && has_log_only(policy, &findings) {
        report.shadow = Some(shadow_check(req, &findings, rules, known));
    }
    RedactionOutcome { report, map }
}

fn has_log_only(policy: &PrivacyPolicy, findings: &[Finding]) -> bool {
    findings
        .iter()
        .any(|f| policy.action_for_finding(f) == Some(policy::Action::LogOnly))
}

/// Redacts every finding on a copy of `req`, whatever the category action: the point is
/// to find redaction bugs before an admin turns redaction on. `req` is never changed.
fn shadow_check(
    req: &NormalizedChatRequest,
    findings: &[Finding],
    rules: &RuleSet,
    known: &KnownCredentials,
) -> Shadow {
    let shadow_policy = PrivacyPolicy {
        mode: policy::Mode::Redact,
        categories: std::collections::HashMap::new(),
        custom_rules: Vec::new(),
        controls: Default::default(),
        on_guard_failure: Default::default(),
        ner: Default::default(),
    };
    let mut copy = req.clone();
    match redact_and_check(&mut copy, findings, &shadow_policy, rules, known) {
        Ok(_) => Shadow {
            ok: true,
            error: None,
        },
        Err(error) => Shadow {
            ok: false,
            error: Some(error),
        },
    }
}

/// Redacts `req` for the categories `policy` redacts, then runs every guard.
/// Does nothing (and returns an empty map) when no finding is in a redacted category.
fn redact_and_check(
    req: &mut NormalizedChatRequest,
    findings: &[Finding],
    policy: &policy::PrivacyPolicy,
    rules: &RuleSet,
    known: &known::KnownCredentials,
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
    guarded("guard", || {
        guard::check(&original, req, &map, policy, rules, known)
    })??;
    Ok(map)
}
