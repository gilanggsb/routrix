pub mod download;
pub mod dubias;

use std::fmt;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryModel {
    pub id: String,
    pub display_name: String,
    pub family: String,
    pub family_name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProbeChallenge {
    pub id: String,
    pub expected_count: u64,
    pub prompt: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProbeOutput {
    pub text: String,
    pub expected_count: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProbeDecision {
    Scored,
    Partial,
    Unscorable,
    NotModel,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProbeCandidate {
    pub model: String,
    pub display_name: String,
    pub family: String,
    pub family_name: String,
    pub score: f64,
    pub probability: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProbeAnalysis {
    pub decision: ProbeDecision,
    pub prediction: String,
    pub prediction_name: String,
    pub family_prediction: String,
    pub family_prediction_name: String,
    pub probability: Option<f64>,
    pub results: Vec<ProbeCandidate>,
    pub used_outputs: usize,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReferenceError {
    DownloadFailed(String),
    InvalidBundle(String),
    ChecksumMismatch { expected: String, actual: String },
    MissingPart(String),
    DecompressFailed(String),
    LocalDirMissing(String),
    LoadFailed(String),
    StorageFailed(String),
    AnalyzeFailed(String),
}

impl fmt::Display for ReferenceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DownloadFailed(msg) => write!(f, "failed to download reference data: {msg}"),
            Self::InvalidBundle(msg) => write!(f, "invalid reference bundle: {msg}"),
            Self::ChecksumMismatch { expected, actual } => {
                write!(
                    f,
                    "reference detector checksum mismatch: expected {expected}, got {actual}"
                )
            }
            Self::MissingPart(part) => write!(f, "missing reference detector part: {part}"),
            Self::DecompressFailed(msg) => write!(f, "failed to decompress reference data: {msg}"),
            Self::LocalDirMissing(msg) => {
                write!(
                    f,
                    "local reference directory is missing required files: {msg}"
                )
            }
            Self::LoadFailed(msg) => write!(f, "failed to load reference detector: {msg}"),
            Self::StorageFailed(msg) => write!(f, "failed to store reference files: {msg}"),
            Self::AnalyzeFailed(msg) => write!(f, "failed to analyze probe outputs: {msg}"),
        }
    }
}

impl std::error::Error for ReferenceError {}

pub trait ProbeReference: Send + Sync {
    fn version(&self) -> &str;
    fn library(&self) -> &[LibraryModel];
    fn challenges(&self, n: usize) -> Result<Vec<ProbeChallenge>, ReferenceError>;
    fn analyze(
        &self,
        outputs: &[ProbeOutput],
        strict: bool,
    ) -> Result<ProbeAnalysis, ReferenceError>;
}
