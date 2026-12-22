use std::ops::Range;

use regex::{Regex, RegexBuilder};

use super::types::Category;

mod checks;

pub(super) use checks::luhn_valid;
use checks::{
    card_prefix_ok, digit_boundary, is_sample_domain, nik_keyword_near, overlaps_sorted, valid_nik,
    version_context,
};

const REGEX_SIZE_LIMIT: usize = 1 << 20;

/// A detection inside one string, before it is tied to a request field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextHit {
    pub category: Category,
    pub rule_id: std::sync::Arc<str>,
    pub range: Range<usize>,
}

/// Compiled personal-data detectors. Build once and share.
pub struct Detectors {
    email: Regex,
    phone: Regex,
    digits16: Regex,
    card: Regex,
    ipv4: Regex,
}

impl Default for Detectors {
    fn default() -> Self {
        Self::new()
    }
}

fn build(pattern: &str) -> Regex {
    RegexBuilder::new(pattern)
        .size_limit(REGEX_SIZE_LIMIT)
        .dfa_size_limit(REGEX_SIZE_LIMIT * 4)
        .build()
        .expect("static privacy pattern must compile")
}

impl Detectors {
    pub fn new() -> Self {
        Self {
            email: build(r"[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)*\.[A-Za-z]{2,}"),
            phone: build(r"(?:\+62|62|0)[ .-]?8(?:[ .-]?[0-9]){8,11}"),
            digits16: build(r"[0-9]{16}"),
            card: build(r"[0-9](?:[ -]?[0-9]){12,18}"),
            ipv4: build(r"[0-9]{1,3}(?:\.[0-9]{1,3}){3}"),
        }
    }

    /// Returns hits sorted by start position. Linear time in the text length.
    pub fn scan_text(&self, text: &str) -> Vec<TextHit> {
        let mut hits = Vec::new();
        self.scan_email(text, &mut hits);
        self.scan_phone(text, &mut hits);
        self.scan_digit_ids(text, &mut hits);
        self.scan_ip(text, &mut hits);
        // A phone number written with separators can also look like a UnionPay card.
        let phones: Vec<Range<usize>> = hits
            .iter()
            .filter(|hit| hit.category == Category::Phone)
            .map(|hit| hit.range.clone())
            .collect();
        hits.retain(|hit| hit.category != Category::Card || !overlaps_sorted(&phones, &hit.range));
        hits.sort_by_key(|hit| (hit.range.start, hit.range.end));
        hits
    }

    fn scan_email(&self, text: &str, hits: &mut Vec<TextHit>) {
        for m in self.email.find_iter(text) {
            let matched = m.as_str();
            let domain = matched
                .rsplit('@')
                .next()
                .unwrap_or("")
                .to_ascii_lowercase();
            if is_sample_domain(&domain) {
                continue;
            }
            hits.push(TextHit {
                category: Category::Email,
                rule_id: "pii-email".into(),
                range: m.range(),
            });
        }
    }

    fn scan_phone(&self, text: &str, hits: &mut Vec<TextHit>) {
        for m in self.phone.find_iter(text) {
            if !digit_boundary(text, m.start(), m.end()) {
                continue;
            }
            let digits: String = m.as_str().chars().filter(char::is_ascii_digit).collect();
            let national = match digits.strip_prefix("62") {
                Some(rest) => format!("0{rest}"),
                None => digits,
            };
            if !(10..=13).contains(&national.len()) {
                continue;
            }
            hits.push(TextHit {
                category: Category::Phone,
                rule_id: "pii-phone".into(),
                range: m.range(),
            });
        }
    }

    fn scan_digit_ids(&self, text: &str, hits: &mut Vec<TextHit>) {
        let mut nik_ranges: Vec<Range<usize>> = Vec::new();
        for m in self.digits16.find_iter(text) {
            if !digit_boundary(text, m.start(), m.end()) || !valid_nik(m.as_str()) {
                continue;
            }
            // A contiguous 16-digit value can also pass the card check. Without a
            // NIK/KTP word nearby, a Luhn-valid value with a card prefix is a card.
            let card_like = luhn_valid(m.as_str()) && card_prefix_ok(m.as_str());
            if card_like && !nik_keyword_near(text, m.start()) {
                continue;
            }
            nik_ranges.push(m.range());
            hits.push(TextHit {
                category: Category::Nik,
                rule_id: "pii-nik".into(),
                range: m.range(),
            });
        }
        for m in self.card.find_iter(text) {
            if !digit_boundary(text, m.start(), m.end()) {
                continue;
            }
            if overlaps_sorted(&nik_ranges, &m.range()) {
                continue;
            }
            let digits: String = m.as_str().chars().filter(char::is_ascii_digit).collect();
            if !(13..=19).contains(&digits.len())
                || !luhn_valid(&digits)
                || !card_prefix_ok(&digits)
            {
                continue;
            }
            hits.push(TextHit {
                category: Category::Card,
                rule_id: "pii-card".into(),
                range: m.range(),
            });
        }
    }

    fn scan_ip(&self, text: &str, hits: &mut Vec<TextHit>) {
        let bytes = text.as_bytes();
        for m in self.ipv4.find_iter(text) {
            let (start, end) = (m.start(), m.end());
            // Not part of a longer dotted number such as 1.2.3.4.5.
            if start > 0 {
                let prev = bytes[start - 1];
                if prev.is_ascii_digit()
                    || (prev == b'.' && start > 1 && bytes[start - 2].is_ascii_digit())
                {
                    continue;
                }
            }
            if end < bytes.len() {
                let next = bytes[end];
                if next.is_ascii_digit()
                    || (next == b'.' && end + 1 < bytes.len() && bytes[end + 1].is_ascii_digit())
                {
                    continue;
                }
            }
            let octets: Vec<&str> = m.as_str().split('.').collect();
            let mut values = [0u16; 4];
            let mut valid = true;
            for (slot, octet) in values.iter_mut().zip(&octets) {
                match octet.parse::<u16>() {
                    Ok(v) if v <= 255 && !(octet.len() > 1 && octet.starts_with('0')) => *slot = v,
                    _ => valid = false,
                }
            }
            if !valid || values[0] == 127 || values == [0, 0, 0, 0] {
                continue;
            }
            if version_context(text, start) {
                continue;
            }
            hits.push(TextHit {
                category: Category::Ip,
                rule_id: "pii-ip".into(),
                range: m.range(),
            });
        }
    }
}
