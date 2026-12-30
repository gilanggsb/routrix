use std::ops::Range;

/// `ranges` must be sorted and non-overlapping.
pub(super) fn overlaps_sorted(ranges: &[Range<usize>], range: &Range<usize>) -> bool {
    let idx = ranges.partition_point(|r| r.end <= range.start);
    ranges.get(idx).is_some_and(|r| r.start < range.end)
}

pub(super) fn is_sample_domain(domain: &str) -> bool {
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
pub(super) fn digit_boundary(text: &str, start: usize, end: usize) -> bool {
    let bytes = text.as_bytes();
    let before = start == 0 || !bytes[start - 1].is_ascii_digit();
    let after = end >= bytes.len() || !bytes[end].is_ascii_digit();
    before && after
}

pub(crate) fn luhn_valid(digits: &str) -> bool {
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
    sum.is_multiple_of(10)
}

pub(super) fn card_prefix_ok(digits: &str) -> bool {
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

pub(super) fn valid_nik(digits: &str) -> bool {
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

pub(super) fn nik_keyword_near(text: &str, start: usize) -> bool {
    let bytes = text.as_bytes();
    let window = &bytes[start.saturating_sub(24)..start];
    window
        .windows(3)
        .any(|w| w.eq_ignore_ascii_case(b"nik") || w.eq_ignore_ascii_case(b"ktp"))
}

pub(super) fn version_context(text: &str, start: usize) -> bool {
    let bytes = text.as_bytes();
    if start > 0 && matches!(bytes[start - 1], b'v' | b'V') {
        return true;
    }
    let window = &bytes[start.saturating_sub(16)..start];
    window
        .windows(7)
        .any(|w| w.eq_ignore_ascii_case(b"version"))
}
