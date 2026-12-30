//! Safe, non-random leading part of a heuristic finding, for the findings rollup.

use super::heuristic::RULE_ID;
use super::types::Finding;
use super::walk;
use crate::translate::NormalizedChatRequest;

const MAX_WORD_LEN: usize = 8;
const MAX_PREFIX_LEN: usize = 16;
const MAX_PREFIXES_PER_REQUEST: usize = 20;

/// The leading `word_` / `word-` groups of a key-shaped value, such as `tok_` or
/// `pk_live_`. Words are letters only and short, so the random part never gets in.
/// `None` when the value has no such lead.
pub(super) fn safe_prefix(value: &str) -> Option<String> {
    let bytes = value.as_bytes();
    let mut end = 0usize;
    let mut word_start = 0usize;
    for (i, &b) in bytes.iter().enumerate() {
        if b.is_ascii_alphabetic() {
            continue;
        }
        let word_len = i - word_start;
        if (b == b'_' || b == b'-') && (1..=MAX_WORD_LEN).contains(&word_len) {
            if i + 1 > MAX_PREFIX_LEN {
                break;
            }
            end = i + 1;
            word_start = i + 1;
        } else {
            break;
        }
    }
    (end > 0).then(|| value[..end].to_ascii_lowercase())
}

/// One prefix per heuristic finding, read from the request before it is rewritten.
pub(super) fn collect(req: &NormalizedChatRequest, findings: &[Finding]) -> Vec<String> {
    let heuristic: Vec<&Finding> = findings.iter().filter(|f| &*f.rule_id == RULE_ID).collect();
    let mut out = Vec::new();
    if heuristic.is_empty() {
        return out;
    }
    walk::walk_request(req, &mut |field, text| {
        for finding in heuristic.iter().filter(|f| &f.field == field) {
            if out.len() >= MAX_PREFIXES_PER_REQUEST {
                return;
            }
            if let Some(prefix) = text.get(finding.range.clone()).and_then(safe_prefix) {
                out.push(prefix);
            }
        }
    });
    out
}
