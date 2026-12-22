use std::ops::Range;

use regex::{Regex, RegexBuilder};

use super::types::Category;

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

/// `ranges` must be sorted and non-overlapping.
fn overlaps_sorted(ranges: &[Range<usize>], range: &Range<usize>) -> bool {
    let idx = ranges.partition_point(|r| r.end <= range.start);
    ranges.get(idx).is_some_and(|r| r.start < range.end)
}

fn is_sample_domain(domain: &str) -> bool {
    const SAMPLE: [&str; 3] = ["example.com", "example.org", "example.net"];
    if SAMPLE
        .iter()
        .any(|d| domain == *d || domain.ends_with(&format!(".{d}")))
    {
        return true;
    }
    matches!(
        domain.rsplit('.').next(),
        Some("example" | "test" | "invalid" | "localhost")
    )
}

/// True when the match is not glued to other digits on either side.
fn digit_boundary(text: &str, start: usize, end: usize) -> bool {
    let bytes = text.as_bytes();
    let before = start == 0 || !bytes[start - 1].is_ascii_digit();
    let after = end >= bytes.len() || !bytes[end].is_ascii_digit();
    before && after
}

pub(super) fn luhn_valid(digits: &str) -> bool {
    let mut sum = 0u32;
    let mut double = false;
    for ch in digits.chars().rev() {
        let Some(mut d) = ch.to_digit(10) else {
            return false;
        };
        if double {
            d *= 2;
            if d > 9 {
                d -= 9;
            }
        }
        sum += d;
        double = !double;
    }
    sum % 10 == 0
}

fn card_prefix_ok(digits: &str) -> bool {
    let prefix = |n: usize| digits.get(..n).and_then(|p| p.parse::<u32>().ok());
    let (Some(p1), Some(p2)) = (prefix(1), prefix(2)) else {
        return false;
    };
    let p3 = prefix(3).unwrap_or(0);
    let p4 = prefix(4).unwrap_or(0);
    p1 == 4
        || (51..=55).contains(&p2)
        || (2221..=2720).contains(&p4)
        || p2 == 34
        || p2 == 37
        || p4 == 6011
        || p2 == 65
        || (644..=649).contains(&p3)
        || (3528..=3589).contains(&p4)
        || p2 == 36
        || p2 == 38
        || p2 == 39
        || (300..=305).contains(&p3)
        || p2 == 62
}

fn valid_nik(digits: &str) -> bool {
    let num = |range: Range<usize>| digits.get(range).and_then(|s| s.parse::<u32>().ok());
    let (Some(province), Some(mut day), Some(month), Some(seq)) =
        (num(0..2), num(6..8), num(8..10), num(12..16))
    else {
        return false;
    };
    if !(11..=94).contains(&province) || seq == 0 || !(1..=12).contains(&month) {
        return false;
    }
    if day > 40 {
        day -= 40;
    }
    let max_day = match month {
        2 => 29,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    (1..=max_day).contains(&day)
}

fn nik_keyword_near(text: &str, start: usize) -> bool {
    let bytes = text.as_bytes();
    let window = &bytes[start.saturating_sub(24)..start];
    window
        .windows(3)
        .any(|w| w.eq_ignore_ascii_case(b"nik") || w.eq_ignore_ascii_case(b"ktp"))
}

fn version_context(text: &str, start: usize) -> bool {
    let bytes = text.as_bytes();
    if start > 0 && matches!(bytes[start - 1], b'v' | b'V') {
        return true;
    }
    let window = &bytes[start.saturating_sub(16)..start];
    window
        .windows(7)
        .any(|w| w.eq_ignore_ascii_case(b"version"))
}
