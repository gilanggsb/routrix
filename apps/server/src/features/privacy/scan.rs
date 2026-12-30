use super::known;
use super::pii::Detectors;
use super::rules::RuleSet;
use super::types::Finding;
use super::walk;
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

/// Findings of every text field of a request, in request order.
fn rule_findings(req: &NormalizedChatRequest, rules: &RuleSet) -> Vec<Finding> {
    let mut findings = Vec::new();
    walk::walk_request(req, &mut |field, text| {
        findings.extend(rules.scan_text(text).into_iter().map(|hit| Finding {
            category: hit.category,
            rule_id: hit.rule_id,
            field: field.clone(),
            range: hit.range,
        }));
    });
    findings
}

pub(super) fn scan_all(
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
pub(super) fn scan_findings(
    req: &NormalizedChatRequest,
    rules: &RuleSet,
    known: &known::KnownCredentials,
) -> Vec<Finding> {
    let mut findings = rule_findings(req, rules);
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
