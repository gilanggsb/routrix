//! Copy of the server chunker (`apps/server/src/features/privacy/ner/chunk.rs`), without tests.

use std::ops::Range;

pub const MAX_WORDS: usize = 60;
pub const OVERLAP_WORDS: usize = 8;

const ABBREVIATIONS: &[&str] = &[
    "jl", "jln", "gg", "no", "kel", "kec", "kab", "kota", "prov", "rt", "rw", "dr", "drs", "ir",
    "hj", "h", "pt", "cv", "tbk", "st", "sdr", "sdri", "bpk", "mr", "mrs", "ms", "prof", "dsb",
    "dll", "dkk", "yth", "tel", "telp", "hp", "blok", "kav", "lt", "ds",
];

struct Word {
    range: Range<usize>,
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

/// Chunks as byte ranges of `text`, in order.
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
