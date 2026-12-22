pub mod custom_rules;
pub mod guard;
pub(crate) mod handlers;
pub mod heuristic;
pub mod known;
pub mod pii;
pub mod policy;
pub mod redact;
pub mod restore;
pub mod rules;
mod stream_adapters;
pub mod stream_restore;
pub mod types;
pub mod walk;

#[cfg(test)]
mod custom_rules_tests;
#[cfg(test)]
mod guard_tests;
#[cfg(test)]
mod heuristic_tests;
#[cfg(test)]
mod known_tests;
#[cfg(test)]
mod policy_tests;
#[cfg(test)]
mod redact_tests;
#[cfg(test)]
mod restore_tests;
#[cfg(test)]
mod rules_tests;
#[cfg(test)]
mod stream_restore_tests;
#[cfg(test)]
mod tests;

pub use guard::{GuardError, GuardReason};
pub use pii::Detectors;
pub use redact::RedactionMap;
pub use restore::{RestoreStats, restore_client_json};
pub use rules::RuleSet;
pub use stream_restore::StreamRestorer;
pub use types::{Category, FieldPath, Finding};

use crate::translate::NormalizedChatRequest;

/// Scans every text field of a normalized request and returns findings in request order.
pub fn scan_request(req: &NormalizedChatRequest, detectors: &Detectors) -> Vec<Finding> {
    let mut findings = Vec::new();
    walk::walk_request(req, &mut |field, text| {
        for hit in detectors.scan_text(text) {
            findings.push(Finding {
                category: hit.category,
                rule_id: hit.rule_id,
                field: field.clone(),
                range: hit.range,
            });
        }
    });
    findings
}

/// Bodies with more text than this are scanned on a blocking thread.
const INLINE_SCAN_MAX_BYTES: usize = 256 * 1024;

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
}

impl PrivacyReport {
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
    if text_bytes <= INLINE_SCAN_MAX_BYTES {
        return Some(run_pipeline(policy, &rules, &known, req, started));
    }
    let mut owned = req.clone();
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

/// Runs one stage and turns a panic into a guard error, so a bug in a detector or in the
/// redaction code rejects the request instead of crashing the task.
fn guarded<T>(stage: &'static str, work: impl FnOnce() -> T) -> Result<T, GuardError> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(work))
        .map_err(|_| GuardError::new(stage, GuardReason::ScanPanic))
}

fn failed_outcome(
    mode: policy::Mode,
    error: GuardError,
    started: std::time::Instant,
) -> RedactionOutcome {
    RedactionOutcome {
        report: PrivacyReport {
            mode,
            findings: std::collections::BTreeMap::new(),
            blocked: false,
            blocked_types: Vec::new(),
            scan_ms: elapsed_ms(started),
            redacted: 0,
            guard_error: Some(error),
            shadow: None,
        },
        map: RedactionMap::default(),
    }
}

fn elapsed_ms(started: std::time::Instant) -> u64 {
    u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)
}

/// Scan, then block / redact / shadow-check. Never panics.
fn run_pipeline(
    policy: &policy::PrivacyPolicy,
    rules: &RuleSet,
    known: &known::KnownCredentials,
    req: &mut NormalizedChatRequest,
    started: std::time::Instant,
) -> RedactionOutcome {
    let findings = match guarded("scan", || scan_all(req, rules, known)) {
        Ok(findings) => findings,
        Err(error) => return failed_outcome(policy.mode, error, started),
    };
    let mut report = build_report(policy, &findings, started);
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
    let has_log_only = findings
        .iter()
        .any(|f| policy.action_for_finding(f) == Some(policy::Action::LogOnly));
    if report.redacted == 0 && has_log_only {
        // Every finding is redacted on the copy, whatever the category action: the
        // point is to find redaction bugs before an admin turns redaction on.
        let shadow_policy = policy::PrivacyPolicy {
            mode: policy::Mode::Redact,
            categories: std::collections::HashMap::new(),
            custom_rules: Vec::new(),
        };
        let mut copy = req.clone();
        let result = redact_and_check(&mut copy, &findings, &shadow_policy, rules, known);
        report.shadow = Some(match result {
            Ok(_) => Shadow {
                ok: true,
                error: None,
            },
            Err(error) => Shadow {
                ok: false,
                error: Some(error),
            },
        });
    }
    RedactionOutcome { report, map }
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

fn build_report(
    policy: &policy::PrivacyPolicy,
    findings: &[Finding],
    started: std::time::Instant,
) -> PrivacyReport {
    let mut counts = std::collections::BTreeMap::new();
    let mut blocked_types: Vec<&'static str> = Vec::new();
    for finding in findings {
        let key = format!("{}:{}", finding.category.as_str(), finding.rule_id);
        *counts.entry(key).or_insert(0u32) += 1;
        // Only `Block` rejects.
        if policy.action_for_finding(finding) == Some(policy::Action::Block)
            && !blocked_types.contains(&finding.category.as_str())
        {
            blocked_types.push(finding.category.as_str());
        }
    }
    blocked_types.sort_unstable();
    PrivacyReport {
        mode: policy.mode,
        findings: counts,
        blocked: !blocked_types.is_empty(),
        blocked_types,
        scan_ms: elapsed_ms(started),
        redacted: 0,
        guard_error: None,
        shadow: None,
    }
}

fn scan_all(
    req: &NormalizedChatRequest,
    rules: &RuleSet,
    known: &known::KnownCredentials,
) -> Vec<Finding> {
    #[cfg(test)]
    {
        let mut forced = false;
        walk::walk_request(req, &mut |_, text| {
            forced |= text.contains("__force_privacy_scan_panic__");
        });
        assert!(!forced, "forced privacy scan panic");
    }
    scan_findings(req, rules, known)
}

/// Rule set and known credentials together, overlapping hits merged. The guard rescan uses
/// this too, so it sees the same findings the scan saw.
fn scan_findings(
    req: &NormalizedChatRequest,
    rules: &RuleSet,
    known: &known::KnownCredentials,
) -> Vec<Finding> {
    let mut findings = rules.scan_request(req);
    findings.extend(known.scan_request(req));
    rules.dedupe(findings)
}

/// Replaces every finding in `text` with `[REDACTED:<category>]`. Covers the personal-data
/// detectors and the credentials known to Routrix. Used on stored text, whatever the mode.
pub fn mask_text(text: &str, rules: &RuleSet, known: &known::KnownCredentials) -> String {
    let mut hits = rules.scan_text(text);
    hits.extend(known.scan_text(text));
    hits.sort_by_key(|hit| (hit.range.start, std::cmp::Reverse(hit.range.end)));
    let mut out = String::with_capacity(text.len());
    let mut cursor = 0usize;
    for hit in hits {
        if hit.range.end > text.len()
            || !text.is_char_boundary(hit.range.start)
            || !text.is_char_boundary(hit.range.end)
        {
            continue;
        }
        if hit.range.start < cursor {
            // Overlapping hit: swallow the part that sticks out so no fragment stays.
            cursor = cursor.max(hit.range.end);
            continue;
        }
        out.push_str(&text[cursor..hit.range.start]);
        out.push_str("[REDACTED:");
        out.push_str(hit.category.as_str());
        out.push(']');
        cursor = hit.range.end;
    }
    out.push_str(&text[cursor..]);
    out
}
