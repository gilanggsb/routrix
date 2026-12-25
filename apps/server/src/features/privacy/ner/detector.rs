//! The NER detector: chunks the text, asks the engine, and turns spans into hits.
//!
//! `scan` finds nothing (the infallible path never runs a model). `try_scan` runs the engine
//! and fails with a `DetectorFailure` on a timeout or an engine error, which the pipeline turns
//! into a guard failure that follows `onGuardFailure`. The time budget (the request deadline,
//! or the own budget without one) starts after the model is loaded and is checked between
//! batches, so one scan overruns it by at most one batch.

use std::{
    ops::Range,
    sync::Arc,
    time::{Duration, Instant},
};

use ner_engine::{NerEngine, Span};

use super::{
    batch::{self, BATCH_WORD_BUDGET},
    chunk::{self, MAX_WORDS, OVERLAP_WORDS},
    config::NerThresholds,
    labels::{self, classify},
};
use crate::features::privacy::{
    detector::{Detector, DetectorFailure, INFERENCE_BUDGET},
    pii::TextHit,
    types::Category,
};

/// Time one text may take when no request deadline is given. Model load is not counted.
pub const DEFAULT_BUDGET: Duration = INFERENCE_BUDGET;
/// Text this short has no name or address worth a model run.
const MIN_TEXT_CHARS: usize = 4;

/// Where the loaded engine comes from. The production source loads the installed model once
/// and shares it; a test source returns a stub.
pub trait EngineSource: Send + Sync {
    fn engine(&self) -> Result<Arc<dyn NerEngine>, SourceError>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceError {
    /// No ready model (removed, or an update is pending).
    Unavailable,
    /// The model could not be loaded.
    LoadFailed,
}

pub struct NerDetector {
    source: Arc<dyn EngineSource>,
    thresholds: NerThresholds,
    budget: Duration,
    /// Folded into the scan-cache version: the installed model version.
    version: String,
}

fn fail(reason: &'static str) -> DetectorFailure {
    crate::shared::console_log::console_log().warn(
        "privacy",
        format!("name and address detection failed: {reason}"),
    );
    DetectorFailure {
        detector: "ner",
        reason,
    }
}

impl NerDetector {
    pub fn new(
        source: Arc<dyn EngineSource>,
        thresholds: NerThresholds,
        budget: Duration,
        version: String,
    ) -> Self {
        Self {
            source,
            thresholds,
            budget,
            version,
        }
    }

    fn engine(&self) -> Result<Arc<dyn NerEngine>, DetectorFailure> {
        self.source.engine().map_err(|e| match e {
            SourceError::Unavailable => fail("model_unavailable"),
            SourceError::LoadFailed => fail("model_load_failed"),
        })
    }

    fn run(&self, text: &str, deadline: Option<Instant>) -> Result<Vec<TextHit>, DetectorFailure> {
        let chunks = chunk::chunks(text, MAX_WORDS, OVERLAP_WORDS);
        if chunks.is_empty() {
            return Ok(Vec::new());
        }
        // The clock starts after the load: a cold load never eats the inference budget.
        let engine = self.engine()?;
        let deadline = deadline.unwrap_or_else(|| Instant::now() + self.budget);
        let labels = labels::label_set();
        let mut found: Vec<Candidate> = Vec::new();
        for group in batch::plan(text, &chunks, BATCH_WORD_BUDGET) {
            if Instant::now() >= deadline {
                return Err(fail("timeout"));
            }
            let ranges: Vec<&Range<usize>> = group.iter().map(|i| &chunks[*i]).collect();
            let pieces: Vec<&str> = ranges.iter().map(|r| &text[(*r).clone()]).collect();
            let spans = engine
                .infer(&pieces, &labels)
                .map_err(|_| fail("engine_error"))?;
            for (range, spans) in ranges.into_iter().zip(&spans) {
                self.collect(text, range, spans, &mut found);
            }
        }
        Ok(merge(found))
    }

    /// Spans of one chunk, as candidates in the coordinates of the whole text.
    fn collect(&self, text: &str, chunk: &Range<usize>, spans: &[Span], out: &mut Vec<Candidate>) {
        for span in spans {
            let (start, end) = (chunk.start + span.start, chunk.start + span.end);
            let valid = span.start < span.end
                && end <= chunk.end
                && text.is_char_boundary(start)
                && text.is_char_boundary(end);
            if let (true, Some((category, rule_id))) =
                (valid, classify(&span.label, span.score, &self.thresholds))
            {
                out.push(Candidate {
                    category,
                    rule_id,
                    range: start..end,
                });
            }
        }
    }
}

struct Candidate {
    category: Category,
    rule_id: Arc<str>,
    range: Range<usize>,
}

/// Joins overlapping spans of the same category (a window overlap finds a span twice) into
/// one hit with the union range.
fn merge(mut found: Vec<Candidate>) -> Vec<TextHit> {
    found.sort_by_key(|c| (c.category, c.range.start, c.range.end));
    let mut out: Vec<Candidate> = Vec::new();
    for next in found {
        match out.last_mut() {
            Some(last) if last.category == next.category && next.range.start < last.range.end => {
                last.range.end = last.range.end.max(next.range.end);
            }
            _ => out.push(next),
        }
    }
    out.into_iter()
        .map(|c| TextHit {
            category: c.category,
            rule_id: c.rule_id,
            range: c.range,
        })
        .collect()
}

impl Detector for NerDetector {
    fn name(&self) -> &'static str {
        "ner"
    }
    fn priority(&self) -> u8 {
        1
    }
    fn version_part(&self) -> Vec<u8> {
        format!("ner:{}", self.version).into_bytes()
    }
    fn scan(&self, _text: &str) -> Vec<TextHit> {
        Vec::new()
    }
    fn is_fallible(&self) -> bool {
        true
    }
    fn try_scan(&self, text: &str) -> Result<Vec<TextHit>, DetectorFailure> {
        self.try_scan_until(text, None)
    }
    fn try_scan_until(
        &self,
        text: &str,
        deadline: Option<Instant>,
    ) -> Result<Vec<TextHit>, DetectorFailure> {
        if text.trim().chars().count() < MIN_TEXT_CHARS {
            return Ok(Vec::new());
        }
        self.run(text, deadline)
    }
    fn warm(&self) -> Result<(), DetectorFailure> {
        self.engine().map(|_| ())
    }
}
