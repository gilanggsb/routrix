pub mod known;
pub mod pii;
pub mod policy;
pub mod redact;
pub mod types;
pub mod walk;

#[cfg(test)]
mod known_tests;
#[cfg(test)]
mod policy_tests;
#[cfg(test)]
mod redact_tests;
#[cfg(test)]
mod tests;

pub use pii::Detectors;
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

fn shared_detectors() -> &'static Detectors {
    static DETECTORS: std::sync::OnceLock<Detectors> = std::sync::OnceLock::new();
    DETECTORS.get_or_init(Detectors::new)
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
}

impl PrivacyReport {
    pub fn has_findings(&self) -> bool {
        !self.findings.is_empty()
    }

    /// The `privacy` object stored in the request detail.
    pub fn to_detail_json(&self) -> serde_json::Value {
        serde_json::json!({
            "mode": self.mode.as_str(),
            "findings": self.findings,
            "blocked": self.blocked,
            "scanMs": self.scan_ms,
        })
    }
}

/// Scans a request under the policy. `None` means the firewall is off.
/// Call `known.confirm_gateway_keys` first when the database is available.
pub async fn evaluate_request(
    policy: &policy::PrivacyPolicy,
    known: known::KnownCredentials,
    req: &NormalizedChatRequest,
) -> Result<Option<PrivacyReport>, ()> {
    if policy.mode == policy::Mode::Off {
        return Ok(None);
    }
    let started = std::time::Instant::now();
    let mut text_bytes = 0usize;
    walk::walk_request(req, &mut |_, text| text_bytes += text.len());
    let findings = if text_bytes > INLINE_SCAN_MAX_BYTES {
        let owned = req.clone();
        tokio::task::spawn_blocking(move || scan_all(&owned, &known))
            .await
            .map_err(|_| ())?
    } else {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| scan_all(req, &known)))
            .map_err(|_| ())?
    };
    let mut counts = std::collections::BTreeMap::new();
    let mut blocked_types: Vec<&'static str> = Vec::new();
    for finding in &findings {
        let key = format!("{}:{}", finding.category.as_str(), finding.rule_id);
        *counts.entry(key).or_insert(0u32) += 1;
        // Only `Block` rejects. `Redact` does not block and is not applied yet.
        if policy.action_for(finding.category) == Some(policy::Action::Block)
            && !blocked_types.contains(&finding.category.as_str())
        {
            blocked_types.push(finding.category.as_str());
        }
    }
    blocked_types.sort_unstable();
    Ok(Some(PrivacyReport {
        mode: policy.mode,
        findings: counts,
        blocked: !blocked_types.is_empty(),
        blocked_types,
        scan_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
    }))
}

fn scan_all(req: &NormalizedChatRequest, known: &known::KnownCredentials) -> Vec<Finding> {
    #[cfg(test)]
    {
        let mut forced = false;
        walk::walk_request(req, &mut |_, text| {
            forced |= text.contains("__force_privacy_scan_panic__");
        });
        assert!(!forced, "forced privacy scan panic");
    }
    let mut findings = scan_request(req, shared_detectors());
    findings.extend(known.scan_request(req));
    findings
}

/// Replaces every finding in `text` with `[REDACTED:<category>]`. Covers the personal-data
/// detectors and the credentials known to Routrix. Used on stored text, whatever the mode.
pub fn mask_text(text: &str, known: &known::KnownCredentials) -> String {
    let mut hits = shared_detectors().scan_text(text);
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
