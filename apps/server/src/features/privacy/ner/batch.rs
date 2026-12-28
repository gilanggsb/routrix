//! Token-budget batching: chunks sorted by length, grouped so one engine call pads little.
//!
//! The engine pads every chunk of a call to the longest one, so the cost of a batch is
//! `chunks * longest`. Chunks are sorted longest first and a batch is closed when adding
//! one more would pass `budget` words of padded size. A chunk longer than the budget runs
//! alone. Words stand in for tokens; the chunker already caps a chunk at `MAX_WORDS`.

use std::ops::Range;

/// Padded words per engine call: 2 full chunks (`MAX_WORDS` is 60). Measured on Linux against
/// 480: peak RSS about 130 MB lower for one scan and about 390 MB lower in a burst of 10, with
/// the same single-scan time. Short chunks fit more per call, so mixed text pads less.
pub const BATCH_WORD_BUDGET: usize = 120;

fn word_count(text: &str, range: &Range<usize>) -> usize {
    text[range.clone()].split_whitespace().count().max(1)
}

/// Groups of indexes into `chunks`. Every index appears once. Within a group the longest
/// chunk comes first.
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Text of chunks with the given word counts, and their ranges.
    fn build(sizes: &[usize]) -> (String, Vec<Range<usize>>) {
        let mut text = String::new();
        let mut ranges = Vec::new();
        for n in sizes {
            let start = text.len();
            text.push_str(&vec!["w"; *n].join(" "));
            ranges.push(start..text.len());
            text.push('\n');
        }
        (text, ranges)
    }

    fn padded(sizes: &[usize], batch: &[usize]) -> usize {
        batch.len() * batch.iter().map(|i| sizes[*i]).max().unwrap()
    }

    #[test]
    fn every_chunk_appears_once_and_is_mapped_back() {
        let sizes = [5, 60, 12, 60, 3, 40, 40, 1, 33];
        let (text, ranges) = build(&sizes);
        let batches = plan(&text, &ranges, 120);
        let mut seen: Vec<usize> = batches.iter().flatten().copied().collect();
        seen.sort_unstable();
        assert_eq!(seen, (0..sizes.len()).collect::<Vec<_>>());
        for batch in &batches {
            assert!(batch.windows(2).all(|w| sizes[w[0]] >= sizes[w[1]]));
        }
    }

    #[test]
    fn budget_is_respected() {
        let sizes = [60, 58, 30, 30, 29, 10, 9, 8, 2, 2, 1, 60, 45];
        let (text, ranges) = build(&sizes);
        for budget in [60, 120, 480] {
            for batch in plan(&text, &ranges, budget) {
                assert!(batch.len() == 1 || padded(&sizes, &batch) <= budget);
            }
        }
    }

    #[test]
    fn oversize_chunk_runs_alone() {
        let sizes = [10, 90, 10, 10];
        let (text, ranges) = build(&sizes);
        let batches = plan(&text, &ranges, 40);
        assert_eq!(batches[0], vec![1]);
        assert_eq!(batches.iter().flatten().count(), 4);
    }

    #[test]
    fn short_chunks_share_a_batch_and_long_ones_do_not() {
        let (text, ranges) = build(&[60, 60, 5, 5, 5, 5]);
        let batches = plan(&text, &ranges, 120);
        assert_eq!(batches, vec![vec![0, 1], vec![2, 3, 4, 5]]);
    }

    #[test]
    fn empty_input_has_no_batches() {
        assert!(plan("", &[], 480).is_empty());
    }
}
