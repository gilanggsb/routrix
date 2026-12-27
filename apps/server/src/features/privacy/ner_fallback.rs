//! A NER failure (model load, timeout, engine error) never removes the regex protection.
//!
//! The request is rescanned without the model: the regex detectors and the address cues still
//! run, and block / redact work on that result. The result is partial, so it is never cached
//! (`regex_only` scans skip the cache) and the report says `nerPartial`.
//!
//! - Best effort: every NER rule resolves to `log_only` or off for this request
//!   (`ner_best_effort`). The request continues.
//! - Strict: a NER rule redacts or blocks. The report gets a `detector_failed` guard error, so
//!   `onGuardFailure` decides: `fail_closed` rejects, `fail_open` sends the regex-protected body
//!   (never the original). A regex `block` finding still blocks.

use super::detector::ScanOpts;
use super::guard::{GuardError, GuardReason};
use super::known::KnownCredentials;
use super::ner::labels::ner_best_effort;
use super::policy::PrivacyPolicy;
use super::report::PrivacyReport;
use super::scan::try_scan_all;
use super::types::Finding;
use crate::translate::NormalizedChatRequest;

/// Scan options of the fallback: no model, no deadline.
pub(super) fn opts() -> ScanOpts {
    ScanOpts {
        deadline: None,
        regex_only: true,
        cache_only: false,
    }
}

/// Findings of the regex detectors only. A panic or a failure here is a guard error.
pub(super) fn scan(
    req: &NormalizedChatRequest,
    rules: &super::RuleSet,
    known: &KnownCredentials,
) -> Result<Vec<Finding>, GuardError> {
    let scanned = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        try_scan_all(req, rules, known, opts())
    }));
    match scanned {
        Ok(Ok(findings)) => Ok(findings),
        Ok(Err(_)) => Err(GuardError::new("scan", GuardReason::DetectorFailed)),
        Err(_) => Err(GuardError::new("scan", GuardReason::ScanPanic)),
    }
}

/// Under a strict policy a fallback result still fails the request, unless a regex finding
/// already blocks it (the block response is more precise).
pub(super) fn fail_if_strict(report: &mut PrivacyReport, policy: &PrivacyPolicy) {
    if report.ner_partial
        && !report.blocked
        && report.guard_error.is_none()
        && !ner_best_effort(policy)
    {
        report.guard_error = Some(GuardError::new("scan", GuardReason::DetectorFailed));
    }
}
