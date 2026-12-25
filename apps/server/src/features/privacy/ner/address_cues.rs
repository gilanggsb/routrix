//! Indonesian address cues as a regex detector. It works with or without the model.
//!
//! The model finds few Indonesian addresses (recall about 0.3 at its default threshold, T1
//! spike), but an address is full of cues: street (Jl., Jalan, Gg.), RT/RW, administrative
//! units (Kel., Kec., Kab., Kota), a 5-digit postal code. Cues that sit close together form one
//! span, and a span counts only when it holds a strong cue, so "Kota Mekarjaya" alone is not an
//! address and a lone 5-digit number is not a postal code.

use std::sync::{Arc, OnceLock};

use regex::Regex;

use super::labels::RULE_ADDRESS;
use crate::features::privacy::{detector::Detector, pii::TextHit, types::Category};

/// Cue spans closer than this (in bytes, on one line) join into one address.
const MAX_GAP_BYTES: usize = 24;
const MAX_GAP_WORDS: usize = 3;
pub(super) const RULE_CUE: &str = "ner-address-cue";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Street,
    Rtrw,
    PostalLabel,
    Admin,
    Postal,
}

struct Cue {
    start: usize,
    end: usize,
    kind: Kind,
}

fn compile(pattern: &str) -> Regex {
    regex::RegexBuilder::new(pattern)
        .size_limit(1 << 20)
        .build()
        .expect("static address cue must compile")
}

fn patterns() -> &'static [(Kind, Regex)] {
    static PATTERNS: OnceLock<Vec<(Kind, Regex)>> = OnceLock::new();
    PATTERNS.get_or_init(|| {
        vec![
            (
                Kind::Street,
                compile(
                    r"(?i)\b(?:jl|jln|jalan|gg|gang)\b\.?\s*(?-i:[\p{Lu}0-9])[\p{L}0-9.'-]*(?:\s+(?:no|nomor|blok)\b\.?\s*[0-9][0-9A-Za-z/-]*|\s+[0-9][0-9A-Za-z/-]*|\s+(?-i:\p{Lu})[\p{L}.'-]*){0,4}",
                ),
            ),
            (
                Kind::Rtrw,
                compile(r"(?i)\brt\.?\s*0*[0-9]{1,3}(?:\s*[/,]?\s*rw\.?\s*0*[0-9]{1,3})?\b"),
            ),
            (
                Kind::PostalLabel,
                compile(r"(?i)\bkode\s*pos\b\s*:?\s*[0-9]{5}\b"),
            ),
            (
                Kind::Admin,
                compile(
                    r"(?i)\b(?:kel|kelurahan|desa|kec|kecamatan|kab|kabupaten|kota|prov|provinsi)\b\.?\s+(?-i:\p{Lu})[\p{L}'-]*(?:\s+(?-i:\p{Lu})[\p{L}'-]*)?",
                ),
            ),
            (Kind::Postal, compile(r"\b[0-9]{5}\b")),
        ]
    })
}

fn cues(text: &str) -> Vec<Cue> {
    let mut found: Vec<Cue> = patterns()
        .iter()
        .flat_map(|(kind, re)| {
            re.find_iter(text).map(|m| Cue {
                start: m.start(),
                end: m.end(),
                kind: *kind,
            })
        })
        .collect();
    found.sort_by_key(|c| (c.start, std::cmp::Reverse(c.end)));
    found
}

fn close_enough(text: &str, from: usize, to: usize) -> bool {
    if to <= from {
        return true;
    }
    let gap = &text[from..to];
    gap.len() <= MAX_GAP_BYTES
        && !gap.contains('\n')
        && gap.split_whitespace().count() <= MAX_GAP_WORDS
}

fn qualifies(group: &[&Cue]) -> bool {
    let count = |k: Kind| group.iter().filter(|c| c.kind == k).count();
    count(Kind::Street) + count(Kind::Rtrw) + count(Kind::PostalLabel) > 0
        || count(Kind::Admin) >= 2
        || (count(Kind::Admin) >= 1 && count(Kind::Postal) >= 1)
}

fn flush(group: &mut Vec<&Cue>, hits: &mut Vec<TextHit>) {
    if qualifies(group) {
        let end = group.iter().map(|c| c.end).max().unwrap_or(0);
        hits.push(TextHit {
            category: Category::Address,
            rule_id: Arc::from(RULE_CUE),
            range: group[0].start..end,
        });
    }
    group.clear();
}

/// Address spans in `text`, in order.
pub fn scan(text: &str) -> Vec<TextHit> {
    let all = cues(text);
    let mut hits = Vec::new();
    let mut group: Vec<&Cue> = Vec::new();
    let mut end = 0usize;
    for cue in &all {
        if !group.is_empty() && !close_enough(text, end, cue.start) {
            flush(&mut group, &mut hits);
        }
        end = end.max(cue.end);
        group.push(cue);
    }
    flush(&mut group, &mut hits);
    hits
}

/// The cue detector. Present in a rule set whenever NER is switched on.
pub struct AddressCueDetector;

impl Detector for AddressCueDetector {
    fn name(&self) -> &'static str {
        "address_cues"
    }
    fn priority(&self) -> u8 {
        1
    }
    fn version_part(&self) -> Vec<u8> {
        // Bump when the cues change: cached hits of the old cues must not be reused.
        format!("{RULE_ADDRESS}-cues-v1").into_bytes()
    }
    fn scan(&self, text: &str) -> Vec<TextHit> {
        scan(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(text: &str) -> Vec<&str> {
        scan(text).into_iter().map(|h| &text[h.range]).collect()
    }

    #[test]
    fn full_indonesian_address_is_one_span() {
        let text = "Kirim ke Siti, Jl. Melati No. 5, RT 03/RW 07, Kel. Sukamaju, Kec. Cempaka Indah, Kota Mekarjaya, Jawa Barat 40999. Terima kasih.";
        assert_eq!(
            found(text),
            [
                "Jl. Melati No. 5, RT 03/RW 07, Kel. Sukamaju, Kec. Cempaka Indah, Kota Mekarjaya, Jawa Barat 40999"
            ]
        );
    }

    #[test]
    fn street_alone_and_gang_and_rt_rw_count() {
        assert_eq!(
            found("Rumah saya di Jalan Sudirman No 12 ya"),
            ["Jalan Sudirman No 12"]
        );
        assert_eq!(found("Tinggal di Gg. Mawar 3"), ["Gg. Mawar 3"]);
        assert_eq!(found("Warga RT 05 RW 02 hadir"), ["RT 05 RW 02"]);
        assert_eq!(found("kode pos 40115"), ["kode pos 40115"]);
    }

    #[test]
    fn weak_cues_alone_are_not_an_address() {
        assert!(found("Saya lahir di Kota Mekarjaya.").is_empty());
        assert!(found("Total 10000 rupiah dan 12345 item").is_empty());
        assert!(found("jalan raya macet hari ini").is_empty());
    }

    #[test]
    fn two_admin_units_or_admin_plus_postal_count() {
        assert_eq!(
            found("Kec. Cempaka Indah, Kota Mekarjaya"),
            ["Kec. Cempaka Indah, Kota Mekarjaya"]
        );
        assert_eq!(found("Kota Bandung 40115"), ["Kota Bandung 40115"]);
    }

    #[test]
    fn far_apart_cues_make_separate_spans() {
        let text =
            "Jl. Melati 5 adalah kantor lama kami sebelum pindah. Rumah baru di Jl. Kenanga 9";
        assert_eq!(found(text), ["Jl. Melati 5", "Jl. Kenanga 9"]);
    }

    #[test]
    fn multibyte_text_gives_valid_ranges() {
        let text = "東京 → Jl. Merdeka No. 1, RT 1/RW 2 😀";
        assert_eq!(found(text), ["Jl. Merdeka No. 1, RT 1/RW 2"]);
    }
}
