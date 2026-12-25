//! Copy of the server batcher (`apps/server/src/features/privacy/ner/batch.rs`), without tests.

use std::ops::Range;

fn word_count(text: &str, range: &Range<usize>) -> usize {
    text[range.clone()].split_whitespace().count().max(1)
}

/// Groups of indexes into `chunks`, longest first, each at most `budget` padded words
/// (a chunk over the budget runs alone).
pub fn plan(text: &str, chunks: &[Range<usize>], budget: usize) -> Vec<Vec<usize>> {
    let mut sized: Vec<(usize, usize)> = chunks
        .iter()
        .enumerate()
        .map(|(i, r)| (i, word_count(text, r)))
        .collect();
    sized.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let mut batches: Vec<Vec<usize>> = Vec::new();
    let mut longest = 0usize;
    for (index, words) in sized {
        let fits = match batches.last() {
            Some(batch) => (batch.len() + 1) * longest <= budget,
            None => false,
        };
        if fits {
            batches.last_mut().expect("checked above").push(index);
        } else {
            batches.push(vec![index]);
            longest = words;
        }
    }
    batches
}
