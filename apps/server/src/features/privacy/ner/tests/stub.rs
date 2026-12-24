//! A stub `NerEngine` and `EngineSource` for tests that must not load the real model.

use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use ner_engine::{EngineError, EnginePaths, LabelSet, NerEngine, Span};

use super::super::detector::{EngineSource, SourceError};

/// Finds fixed phrases: `(phrase, label, score)`. Records every batch it is asked about.
pub(super) struct StubEngine {
    pub phrases: Vec<(&'static str, &'static str, f32)>,
    pub fail: bool,
    pub delay: Duration,
    pub calls: Mutex<Vec<Vec<String>>>,
}

impl StubEngine {
    pub fn new(phrases: Vec<(&'static str, &'static str, f32)>) -> Arc<Self> {
        Arc::new(Self {
            phrases,
            fail: false,
            delay: Duration::ZERO,
            calls: Mutex::new(Vec::new()),
        })
    }

    pub fn failing() -> Arc<Self> {
        Arc::new(Self {
            phrases: Vec::new(),
            fail: true,
            delay: Duration::ZERO,
            calls: Mutex::new(Vec::new()),
        })
    }

    pub fn slow(delay: Duration, phrases: Vec<(&'static str, &'static str, f32)>) -> Arc<Self> {
        Arc::new(Self {
            phrases,
            fail: false,
            delay,
            calls: Mutex::new(Vec::new()),
        })
    }

    pub fn call_count(&self) -> usize {
        self.calls.lock().unwrap().len()
    }
}

impl NerEngine for StubEngine {
    fn load(_paths: &EnginePaths) -> Result<Self, EngineError> {
        Err(EngineError::Load("stub".into()))
    }

    fn infer(&self, texts: &[&str], _labels: &LabelSet) -> Result<Vec<Vec<Span>>, EngineError> {
        self.calls
            .lock()
            .unwrap()
            .push(texts.iter().map(|t| (*t).to_owned()).collect());
        std::thread::sleep(self.delay);
        if self.fail {
            return Err(EngineError::Infer("stub failure".into()));
        }
        Ok(texts
            .iter()
            .map(|text| {
                self.phrases
                    .iter()
                    .flat_map(|(phrase, label, score)| {
                        text.match_indices(phrase).map(|(start, found)| Span {
                            label: (*label).to_owned(),
                            score: *score,
                            start,
                            end: start + found.len(),
                        })
                    })
                    .collect()
            })
            .collect())
    }
}

pub(super) struct StubSource(pub Result<Arc<StubEngine>, SourceError>);

impl EngineSource for StubSource {
    fn engine(&self) -> Result<Arc<dyn NerEngine>, SourceError> {
        self.0.clone().map(|e| e as Arc<dyn NerEngine>)
    }
}
