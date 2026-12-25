//! Named-entity engine behind one trait.
//!
//! This is the only crate that names `gline-rs` or `ort`. The server talks to `NerEngine` and
//! never to the library, so a move to another ONNX Runtime binding or GLiNER crate changes
//! this crate and the download manifest only.
//!
//! Guards: files are checked before the load, the load and every inference run inside
//! `catch_unwind`, and no error text holds input text.

mod gliner;

use std::{fmt, path::PathBuf};

pub use gliner::{GlinerConfig, GlinerEngine};

/// Lowest score the engine reports. A caller applies its own, higher thresholds per label.
pub const SCORE_FLOOR: f32 = 0.1;

/// Files the engine needs. The caller has already checked their hashes.
#[derive(Debug, Clone)]
pub struct EnginePaths {
    /// The ONNX Runtime shared library. Loaded from exactly this path, never searched for.
    pub ort_lib: PathBuf,
    pub model: PathBuf,
    pub tokenizer: PathBuf,
}

/// The labels to look for, in the words the model was trained on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LabelSet(Vec<String>);

impl LabelSet {
    pub fn new<I, S>(labels: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        Self(labels.into_iter().map(Into::into).collect())
    }

    pub fn as_slice(&self) -> &[String] {
        &self.0
    }
}

/// One entity found in one text.
#[derive(Debug, Clone, PartialEq)]
pub struct Span {
    pub label: String,
    pub score: f32,
    /// Byte range in the text that was given to `infer`.
    pub start: usize,
    pub end: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EngineError {
    /// A required file is missing or is not a regular file.
    MissingFile(PathBuf),
    /// The runtime or the model could not be loaded (includes a panic inside the library).
    Load(String),
    /// A run failed (includes a panic inside the library).
    Infer(String),
}

impl fmt::Display for EngineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingFile(path) => write!(f, "file missing: {}", path.display()),
            Self::Load(reason) => write!(f, "load failed: {reason}"),
            Self::Infer(reason) => write!(f, "inference failed: {reason}"),
        }
    }
}

impl std::error::Error for EngineError {}

pub trait NerEngine: Send + Sync {
    /// Loads the runtime and the model. Slow (about a second). Never panics.
    fn load(paths: &EnginePaths) -> Result<Self, EngineError>
    where
        Self: Sized;

    /// Entities per text, with scores at or above `SCORE_FLOOR`. Never panics. Byte ranges
    /// refer to the given text.
    fn infer(&self, texts: &[&str], labels: &LabelSet) -> Result<Vec<Vec<Span>>, EngineError>;
}
