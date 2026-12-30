//! Key-shape heuristic: finds API-key-looking tokens no known rule covers.
//!
//! Shape: a vendor prefix, up to two short segments, a separator, then a long random value
//! (`sk-ont-...`, `wz-ut-...`, `ghp_...`, `xyz_live_...`). The shape alone matches many
//! identifiers, so the value must also look random. Hits never block (see
//! `PrivacyPolicy::action_for_finding`).

use std::sync::OnceLock;

use regex::Regex;

use super::pii::TextHit;
use super::types::Category;

pub const RULE_ID: &str = "heuristic-key-shape";

const MIN_VALUE_LEN: usize = 20;
const MIN_HEX_LEN: usize = 24;
const MIN_ENTROPY_BITS: f64 = 3.0;

fn shape() -> &'static Regex {
    static SHAPE: OnceLock<Regex> = OnceLock::new();
    SHAPE.get_or_init(|| {
        Regex::new(r"\b[A-Za-z]{2,8}(?:[-_][A-Za-z0-9]{1,10}){0,2}?[-_]([A-Za-z0-9]{8,}(?:[-_][A-Za-z0-9]{8,})*)\b")
            .expect("key-shape regex is valid")
    })
}

/// Hits in one string, in text order.
pub fn scan_text(text: &str) -> Vec<TextHit> {
    let mut hits = Vec::new();
    for caps in shape().captures_iter(text) {
        let (Some(whole), Some(value)) = (caps.get(0), caps.get(1)) else {
            continue;
        };
        if !value_looks_random(value.as_str()) || in_path_or_blob(text, whole.start(), whole.end())
        {
            continue;
        }
        hits.push(TextHit {
            category: Category::Secret,
            rule_id: RULE_ID.into(),
            range: whole.range(),
        });
    }
    hits
}

fn value_looks_random(value: &str) -> bool {
    if value.contains(['-', '_']) {
        let chunks_ok = value.split(['-', '_']).all(chunk_looks_random);
        let joined: String = value.chars().filter(char::is_ascii_alphanumeric).collect();
        return chunks_ok && joined_looks_random(&joined);
    }
    joined_looks_random(value)
}

/// One `-`/`_` separated piece of a key: needs a letter plus a digit or mixed case, so words,
/// dates and numbers inside kebab/snake-case names do not count.
fn chunk_looks_random(chunk: &str) -> bool {
    let has = |f: fn(&u8) -> bool| chunk.bytes().any(|b| f(&b));
    has(u8::is_ascii_alphabetic)
        && (has(u8::is_ascii_digit) || (has(u8::is_ascii_uppercase) && has(u8::is_ascii_lowercase)))
}

fn joined_looks_random(value: &str) -> bool {
    if value.len() < MIN_VALUE_LEN {
        return false;
    }
    let has_digit = value.bytes().any(|b| b.is_ascii_digit());
    let has_letter = value.bytes().any(|b| b.is_ascii_alphabetic());
    let all_hex = value.bytes().all(|b| b.is_ascii_hexdigit());
    // Letters only (a long word) or digits only (a number) is not a key.
    let mixed = has_digit && has_letter;
    if !(mixed || (all_hex && value.len() >= MIN_HEX_LEN)) {
        return false;
    }
    entropy_bits(value) >= MIN_ENTROPY_BITS
}

fn entropy_bits(value: &str) -> f64 {
    let mut counts = [0u32; 256];
    for byte in value.bytes() {
        counts[usize::from(byte)] += 1;
    }
    let len = value.len() as f64;
    counts
        .iter()
        .filter(|&&count| count > 0)
        .map(|&count| {
            let p = f64::from(count) / len;
            -p * p.log2()
        })
        .sum()
}

/// A match inside a path, URL segment, or base64 run is not a key.
fn in_path_or_blob(text: &str, start: usize, end: usize) -> bool {
    let before = text[..start].chars().next_back();
    let after = text[end..].chars().next();
    matches!(before, Some('/' | '+' | '\\')) || matches!(after, Some('/' | '+' | '\\'))
}
