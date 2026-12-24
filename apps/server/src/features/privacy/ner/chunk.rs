//! Splits text into chunks of at most `MAX_WORDS` words, at sentence ends where possible.
//!
//! The model silently cuts long input and loses score as the input grows (T1 spike), so each
//! chunk stays short. A chunk is a byte range of the original text, so spans found in a chunk
//! map back by adding `start`. A single sentence longer than the limit is cut into windows that
//! overlap by `OVERLAP_WORDS`, and the detector merges spans found twice.

use std::ops::Range;

pub const MAX_WORDS: usize = 60;
pub const OVERLAP_WORDS: usize = 8;

/// Words that end in a dot without ending the sentence (Indonesian and common English).
const ABBREVIATIONS: &[&str] = &[
    "jl", "jln", "gg", "no", "kel", "kec", "kab", "kota", "prov", "rt", "rw", "dr", "drs", "ir",
    "hj", "h", "pt", "cv", "tbk", "st", "sdr", "sdri", "bpk", "mr", "mrs", "ms", "prof", "dsb",
    "dll", "dkk", "yth", "tel", "telp", "hp", "blok", "kav", "lt", "ds",
];

struct Word {
    range: Range<usize>,
    /// The sentence ends after this word.
    ends_sentence: bool,
}

fn is_abbreviation(word: &str) -> bool {
    let bare = word.trim_end_matches(['.', '!', '?']).to_lowercase();
    ABBREVIATIONS.contains(&bare.as_str()) || bare.chars().count() == 1
}

fn words(text: &str) -> Vec<Word> {
    let mut out: Vec<Word> = Vec::new();
    let mut start: Option<usize> = None;
    let mut gap_has_newline = false;
    let close = |out: &mut Vec<Word>, range: Range<usize>| {
        let word = &text[range.clone()];
        let stops = word.ends_with(['.', '!', '?']) && !is_abbreviation(word);
        out.push(Word {
            range,
            ends_sentence: stops,
        });
    };
    for (i, c) in text.char_indices() {
        if c.is_whitespace() {
            if let Some(s) = start.take() {
                close(&mut out, s..i);
            }
            gap_has_newline |= c == '\n';
        } else if start.is_none() {
            if gap_has_newline && let Some(last) = out.last_mut() {
                last.ends_sentence = true;
            }
            gap_has_newline = false;
            start = Some(i);
        }
    }
    if let Some(s) = start {
        close(&mut out, s..text.len());
    }
    out
}

/// Sentences as word index ranges: a sentence ends at a stop word or at the end of the text.
fn sentences(all: &[Word]) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut first = 0usize;
    for (i, word) in all.iter().enumerate() {
        if word.ends_sentence || i + 1 == all.len() {
            out.push(first..i + 1);
            first = i + 1;
        }
    }
    out
}

/// Chunks as byte ranges of `text`, in order. Empty for text without words.
pub fn chunks(text: &str, max_words: usize, overlap: usize) -> Vec<Range<usize>> {
    let all = words(text);
    let mut out = Vec::new();
    let mut current: Option<Range<usize>> = None;
    for sentence in sentences(&all) {
        if sentence.len() > max_words {
            flush(&all, &mut out, current.take());
            windows(&all, &mut out, sentence, max_words, overlap);
            continue;
        }
        current = match current {
            Some(open) if sentence.end - open.start <= max_words => Some(open.start..sentence.end),
            Some(open) => {
                flush(&all, &mut out, Some(open));
                Some(sentence)
            }
            None => Some(sentence),
        };
    }
    flush(&all, &mut out, current);
    out
}

fn flush(all: &[Word], out: &mut Vec<Range<usize>>, words: Option<Range<usize>>) {
    if let Some(words) = words.filter(|w| w.start < w.end) {
        out.push(all[words.start].range.start..all[words.end - 1].range.end);
    }
}

/// Windows of `max_words` words that start `max_words - overlap` words apart.
fn windows(
    all: &[Word],
    out: &mut Vec<Range<usize>>,
    sentence: Range<usize>,
    max_words: usize,
    overlap: usize,
) {
    let step = max_words.saturating_sub(overlap).max(1);
    let mut start = sentence.start;
    loop {
        let stop = (start + max_words).min(sentence.end);
        flush(all, out, Some(start..stop));
        if stop == sentence.end {
            break;
        }
        start += step;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pieces(text: &str, max: usize, overlap: usize) -> Vec<&str> {
        chunks(text, max, overlap)
            .into_iter()
            .map(|r| &text[r])
            .collect()
    }

    #[test]
    fn short_text_is_one_chunk_with_exact_offsets() {
        let text = "  Halo, saya Budi.  Tinggal di Jl. Melati No. 5.  ";
        let found = chunks(text, 60, 8);
        assert_eq!(found.len(), 1);
        assert_eq!(&text[found[0].clone()], text.trim());
    }

    #[test]
    fn splits_at_sentence_ends_and_keeps_abbreviations_together() {
        let text =
            "Kirim ke Jl. Melati No. 5 sekarang. Terima kasih banyak. Sampai jumpa lagi nanti.";
        assert_eq!(
            pieces(text, 8, 2),
            [
                "Kirim ke Jl. Melati No. 5 sekarang.",
                "Terima kasih banyak. Sampai jumpa lagi nanti."
            ]
        );
    }

    #[test]
    fn newline_ends_a_sentence() {
        let text = "satu dua tiga\nempat lima enam";
        assert_eq!(pieces(text, 4, 1), ["satu dua tiga", "empat lima enam"]);
    }

    #[test]
    fn long_sentence_is_cut_into_overlapping_windows() {
        let text: String = (0..25).map(|i| format!("w{i} ")).collect();
        let list = pieces(text.trim(), 10, 3);
        assert_eq!(list.len(), 4);
        assert!(list[0].starts_with("w0 ") && list[0].ends_with("w9"));
        assert!(list[1].starts_with("w7 ") && list[1].ends_with("w16"));
        assert!(list[2].starts_with("w14 ") && list[2].ends_with("w23"));
        assert!(list[3].starts_with("w21 ") && list[3].ends_with("w24"));
    }

    #[test]
    fn multibyte_text_keeps_valid_byte_ranges() {
        let text = "Café Münster → 東京都 Budi Santoso tinggal di Jl. Mawar. Dia suka 🙂 kopi.";
        let found = chunks(text, 5, 1);
        assert!(found.len() > 1);
        for range in found {
            // Slicing panics unless both ends are char boundaries.
            let piece = &text[range.clone()];
            assert!(!piece.is_empty() && !piece.starts_with(' ') && !piece.ends_with(' '));
        }
    }

    #[test]
    fn empty_and_blank_text_have_no_chunks() {
        assert!(chunks("", 60, 8).is_empty());
        assert!(chunks(" \n\t ", 60, 8).is_empty());
    }

    #[test]
    fn every_word_is_covered() {
        let text: String = (0..200).map(|i| format!("kata{i}. ")).collect();
        let found = chunks(&text, 60, 8);
        let covered: String = found
            .iter()
            .map(|r| &text[r.clone()])
            .collect::<Vec<_>>()
            .join(" ");
        for i in 0..200 {
            assert!(covered.contains(&format!("kata{i}.")));
        }
    }
}
