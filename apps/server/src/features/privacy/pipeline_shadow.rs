//! The shadow check of `log_only` findings.

use super::detector::ScanOpts;
use super::known::KnownCredentials;
use super::pipeline::redact_and_check;
use super::policy::{self, PrivacyPolicy};
use super::report::Shadow;
use super::rules::RuleSet;
use super::types::Finding;
use crate::translate::NormalizedChatRequest;

pub(super) fn has_log_only(policy: &PrivacyPolicy, findings: &[Finding]) -> bool {
    findings
        .iter()
        .any(|f| policy.action_for_finding(f) == Some(policy::Action::LogOnly))
}

/// Redacts every finding on a copy of `req`, whatever the category action: the point is
/// to find redaction bugs before an admin turns redaction on. `req` is never changed.
pub(super) fn shadow_check(
    req: &NormalizedChatRequest,
    findings: &[Finding],
    rules: &RuleSet,
    known: &KnownCredentials,
    opts: ScanOpts,
) -> Shadow {
    let shadow_policy = PrivacyPolicy {
        mode: policy::Mode::Redact,
        categories: std::collections::HashMap::new(),
        custom_rules: Vec::new(),
        controls: Default::default(),
        on_guard_failure: Default::default(),
        ner: Default::default(),
    };
    // The rescan of the copy uses the regex detectors only: the model already ran on `req`,
    // and a second model pass would double the scan time of every `log_only` request.
    let opts = ScanOpts {
        regex_only: true,
        ..opts
    };
    let mut copy = req.clone();
    match redact_and_check(&mut copy, findings, &shadow_policy, rules, known, opts) {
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
