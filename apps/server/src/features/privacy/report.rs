use super::guard::{GuardError, GuardReason};
use super::policy;
use super::redact::RedactionMap;
use super::restore::RestoreStats;
use super::types::{Category, Finding};

/// Result of the shadow check that runs in `log_only` mode: redaction, guards, and restore
/// run on a copy while the original request is sent.
#[derive(Debug, Clone)]
pub struct Shadow {
    pub ok: bool,
    pub error: Option<GuardError>,
}

/// Result of scanning one request. It holds counts and category names, never values.
#[derive(Debug, Clone)]
pub struct PrivacyReport {
    pub mode: policy::Mode,
    /// `"<category>:<rule>"` to number of findings.
    pub findings: std::collections::BTreeMap<String, u32>,
    /// Action taken per finding key (same keys as `findings`).
    pub actions: std::collections::BTreeMap<String, &'static str>,
    /// Safe leading parts of heuristic findings, never values.
    pub heuristic_prefixes: Vec<String>,
    pub blocked: bool,
    /// Categories that caused the block, sorted and unique.
    pub blocked_types: Vec<&'static str>,
    pub scan_ms: u64,
    /// Spans replaced by placeholders in the request that is sent.
    pub redacted: u32,
    /// A guard failed: the request must be rejected, not sent.
    pub guard_error: Option<GuardError>,
    /// Only in `log_only` mode, when there was something to redact.
    pub shadow: Option<Shadow>,
    /// The model could not scan: the result holds the regex detectors only. Never cached.
    pub ner_partial: bool,
}

impl PrivacyReport {
    /// A NER failure under a strict policy (a NER rule redacts or blocks). The request body is
    /// already protected by the regex detectors, so `fail_open` may send it, never the original.
    pub fn is_strict_ner_failure(&self) -> bool {
        self.ner_partial
            && self
                .guard_error
                .as_ref()
                .is_some_and(|e| e.stage == "scan" && e.reason == GuardReason::DetectorFailed)
    }

    pub fn has_findings(&self) -> bool {
        !self.findings.is_empty()
    }

    /// The value of the `X-Routrix-Privacy` response header with no restore counts yet
    /// (streaming).
    pub fn header_value(&self) -> String {
        self.header_value_with(RestoreStats::default())
    }

    /// The `X-Routrix-Privacy` header value with the restore counts of a finished response.
    pub fn header_value_with(&self, restore: RestoreStats) -> String {
        let mut value = format!(
            "redacted={};restored={};unresolved={}",
            self.redacted, restore.restored, restore.unresolved
        );
        if restore.restore_invalid > 0 {
            value.push_str(&format!(";restore_invalid={}", restore.restore_invalid));
        }
        value
    }

    /// The `privacy` object stored in the request detail.
    pub fn to_detail_json(&self) -> serde_json::Value {
        let mut detail = serde_json::json!({
            "mode": self.mode.as_str(),
            "findings": self.findings,
            "blocked": self.blocked,
            "scanMs": self.scan_ms,
        });
        if let Some(object) = detail.as_object_mut() {
            if self.redacted > 0 {
                object.insert("redacted".to_owned(), self.redacted.into());
            }
            if !self.actions.is_empty() {
                object.insert("actions".to_owned(), serde_json::json!(self.actions));
            }
            if !self.heuristic_prefixes.is_empty() {
                object.insert(
                    "heuristicPrefixes".to_owned(),
                    serde_json::json!(self.heuristic_prefixes),
                );
            }
            if self.ner_partial {
                object.insert("nerPartial".to_owned(), true.into());
            }
            if let Some(error) = &self.guard_error {
                object.insert("guardError".to_owned(), error.to_json());
            }
            if let Some(shadow) = &self.shadow {
                let mut value = serde_json::json!({ "ok": shadow.ok });
                if let (Some(error), Some(map)) = (&shadow.error, value.as_object_mut()) {
                    map.insert("reason".to_owned(), error.reason.as_str().into());
                    map.insert("stage".to_owned(), error.stage.into());
                    map.insert("field".to_owned(), error.field.clone().into());
                    map.insert(
                        "category".to_owned(),
                        error.category.map(Category::as_str).into(),
                    );
                }
                object.insert("shadow".to_owned(), value);
            }
        }
        detail
    }
}

/// What the firewall decided for one request.
pub struct RedactionOutcome {
    pub report: PrivacyReport,
    /// Original values by placeholder. Empty unless the request was really redacted.
    pub map: RedactionMap,
}

impl RedactionOutcome {
    pub fn guard_error(&self) -> Option<&GuardError> {
        self.report.guard_error.as_ref()
    }
}

pub(super) fn failed_outcome(
    mode: policy::Mode,
    error: GuardError,
    started: std::time::Instant,
) -> RedactionOutcome {
    RedactionOutcome {
        report: PrivacyReport {
            mode,
            findings: std::collections::BTreeMap::new(),
            actions: std::collections::BTreeMap::new(),
            heuristic_prefixes: Vec::new(),
            blocked: false,
            blocked_types: Vec::new(),
            scan_ms: elapsed_ms(started),
            redacted: 0,
            guard_error: Some(error),
            shadow: None,
            ner_partial: false,
        },
        map: RedactionMap::default(),
    }
}

fn elapsed_ms(started: std::time::Instant) -> u64 {
    u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)
}

pub(super) fn build_report(
    policy: &policy::PrivacyPolicy,
    findings: &[Finding],
    started: std::time::Instant,
) -> PrivacyReport {
    let mut counts = std::collections::BTreeMap::new();
    let mut actions = std::collections::BTreeMap::new();
    let mut blocked_types: Vec<&'static str> = Vec::new();
    for finding in findings {
        let key = format!("{}:{}", finding.category.as_str(), finding.rule_id);
        let action = policy.action_for_finding(finding);
        actions.insert(
            key.clone(),
            action.map_or(policy::Action::LogOnly.as_str(), policy::Action::as_str),
        );
        *counts.entry(key).or_insert(0u32) += 1;
        // Only `Block` rejects.
        if action == Some(policy::Action::Block)
            && !blocked_types.contains(&finding.category.as_str())
        {
            blocked_types.push(finding.category.as_str());
        }
    }
    blocked_types.sort_unstable();
    PrivacyReport {
        mode: policy.mode,
        findings: counts,
        actions,
        heuristic_prefixes: Vec::new(),
        blocked: !blocked_types.is_empty(),
        blocked_types,
        scan_ms: elapsed_ms(started),
        redacted: 0,
        guard_error: None,
        shadow: None,
        ner_partial: false,
    }
}
