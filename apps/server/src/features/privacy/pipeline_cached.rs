//! The pipeline from the scan cache alone.
//!
//! Agents resend the whole conversation, so most requests hold only texts the cache already
//! knows. Such a request needs no model: it takes no gate permit, loads nothing, and leaves
//! the idle timer of the model alone.

use std::sync::Arc;

use super::detector::ScanOpts;
use super::guard::{GuardError, GuardReason};
use super::known::KnownCredentials;
use super::pipeline::{INLINE_SCAN_MAX_BYTES, empty_request, run_pipeline_with};
use super::policy::PrivacyPolicy;
use super::report::{RedactionOutcome, failed_outcome};
use super::rules::RuleSet;
use super::walk;
use crate::translate::NormalizedChatRequest;

/// Runs the request from the cache when every text is cached. `None` means the normal path
/// must run, and `req` is unchanged. That includes a miss in the guard rescan of the redacted
/// text: the model may be needed there.
pub(super) async fn try_cached(
    policy: &PrivacyPolicy,
    rules: &Arc<RuleSet>,
    known: &KnownCredentials,
    req: &mut NormalizedChatRequest,
    started: std::time::Instant,
    text_bytes: usize,
) -> Option<RedactionOutcome> {
    if !rules.runs_inference() || !all_cached(req, rules) {
        return None;
    }
    if text_bytes <= INLINE_SCAN_MAX_BYTES {
        return run_cached(policy, rules, known, req, started);
    }
    // A big body is hashed, redacted and checked on a blocking thread.
    let mut owned = std::mem::replace(req, empty_request());
    let (policy_owned, rules, known) = (policy.clone(), rules.clone(), known.clone());
    let joined = tokio::task::spawn_blocking(move || {
        let outcome = run_cached(&policy_owned, &rules, &known, &mut owned, started);
        (owned, outcome)
    })
    .await;
    match joined {
        Ok((back, outcome)) => {
            *req = back;
            outcome
        }
        Err(_) => Some(failed_outcome(
            policy.mode,
            GuardError::new("scan", GuardReason::ScanPanic),
            started,
        )),
    }
}

fn all_cached(req: &NormalizedChatRequest, rules: &RuleSet) -> bool {
    let mut all = true;
    walk::walk_request(req, &mut |_, text| all = all && rules.is_cached(text));
    all
}

fn run_cached(
    policy: &PrivacyPolicy,
    rules: &RuleSet,
    known: &KnownCredentials,
    req: &mut NormalizedChatRequest,
    started: std::time::Instant,
) -> Option<RedactionOutcome> {
    let opts = ScanOpts {
        cache_only: true,
        ..ScanOpts::default()
    };
    let outcome = run_pipeline_with(policy, rules, known, req, started, opts);
    // A miss (an eviction, or the rescan of the redacted text) is the only way a model-free
    // run reports this error.
    let missed = outcome
        .report
        .guard_error
        .as_ref()
        .is_some_and(|e| e.reason == GuardReason::DetectorFailed);
    (!missed).then_some(outcome)
}
