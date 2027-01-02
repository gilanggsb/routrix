use std::{fs, path::Path};

use serde::Deserialize;

use crate::shared::outbound::OutboundClient;

use super::{
    LibraryModel, ProbeAnalysis, ProbeCandidate, ProbeChallenge, ProbeDecision, ProbeOutput,
    ProbeReference, ReferenceError,
    download::{BANK_FILENAME, DownloadResult, ReferenceSource, ensure_reference_files},
};

#[derive(Deserialize)]
struct BankModel {
    id: String,
    display_name: String,
    family: String,
    family_name: String,
}

#[derive(Deserialize)]
struct BankFile {
    #[serde(default)]
    built_at: String,
    #[serde(default)]
    models: Vec<BankModel>,
}

pub struct DubiasReference {
    detector: lmfpd::Detector,
    version: String,
    built_at: String,
    library: Vec<LibraryModel>,
}

impl DubiasReference {
    /// Ensures reference files exist (downloading if needed for URL sources) and loads `Detector`
    /// from the local directory.
    pub async fn ensure(
        client: &OutboundClient,
        source: &ReferenceSource,
        dir: &Path,
    ) -> Result<(Self, DownloadResult), ReferenceError> {
        let download = ensure_reference_files(client, source, dir).await?;
        let load_dir = match source {
            ReferenceSource::LocalDir(local) => local.as_path(),
            ReferenceSource::Url(_) => dir,
        };
        let mut reference = Self::load_from_dir(load_dir)?;
        if !download.version.is_empty() {
            reference.version = download.version.clone();
        }
        Ok((reference, download))
    }

    pub fn load_from_dir(dir: &Path) -> Result<Self, ReferenceError> {
        let bank_path = dir.join(BANK_FILENAME);
        let bank_bytes = fs::read(&bank_path)
            .map_err(|e| ReferenceError::LoadFailed(format!("{}: {e}", bank_path.display())))?;
        let bank: BankFile = serde_json::from_slice(&bank_bytes)
            .map_err(|e| ReferenceError::InvalidBundle(format!("{}: {e}", bank_path.display())))?;

        let options = lmfpd::LoadOptions {
            sources: vec![dir.to_string_lossy().into_owned()],
            ..Default::default()
        };
        let detector = lmfpd::Detector::load(&options)
            .map_err(|e| ReferenceError::LoadFailed(e.to_string()))?;

        let version = detector.built_at().to_owned();
        Ok(Self {
            detector,
            version,
            built_at: bank.built_at,
            library: bank
                .models
                .into_iter()
                .map(|m| LibraryModel {
                    id: m.id,
                    display_name: m.display_name,
                    family: m.family,
                    family_name: m.family_name,
                })
                .collect(),
        })
    }

    pub fn built_at(&self) -> &str {
        &self.built_at
    }
}

impl ProbeReference for DubiasReference {
    fn version(&self) -> &str {
        &self.version
    }

    fn library(&self) -> &[LibraryModel] {
        &self.library
    }

    fn challenges(&self, n: usize) -> Result<Vec<ProbeChallenge>, ReferenceError> {
        let generated = lmfpd::generate_challenges(n)
            .map_err(|e| ReferenceError::AnalyzeFailed(e.to_string()))?;
        Ok(generated
            .into_iter()
            .map(|c| ProbeChallenge {
                id: c.id,
                expected_count: c.expected_count,
                prompt: c.prompt,
            })
            .collect())
    }

    fn analyze(
        &self,
        outputs: &[ProbeOutput],
        strict: bool,
    ) -> Result<ProbeAnalysis, ReferenceError> {
        let lmfpd_outputs: Vec<lmfpd::Output> = outputs
            .iter()
            .map(|o| lmfpd::Output {
                text: o.text.clone(),
                expected_count: o.expected_count,
            })
            .collect();
        let analysis = self
            .detector
            .analyze(&lmfpd_outputs, strict)
            .map_err(|e| ReferenceError::AnalyzeFailed(e.to_string()))?;
        let decision = match analysis.decision {
            lmfpd::Decision::Scored => ProbeDecision::Scored,
            lmfpd::Decision::Partial => ProbeDecision::Partial,
            lmfpd::Decision::Unscorable => ProbeDecision::Unscorable,
            lmfpd::Decision::NotModel => ProbeDecision::NotModel,
        };
        let error = analysis
            .results
            .is_empty()
            .then(|| analysis.evidence.reason.clone());
        Ok(ProbeAnalysis {
            decision,
            prediction: analysis.prediction,
            prediction_name: analysis.prediction_name,
            family_prediction: analysis.family_prediction,
            family_prediction_name: analysis.family_prediction_name,
            probability: analysis.probability,
            results: analysis
                .results
                .into_iter()
                .map(|r| ProbeCandidate {
                    model: r.model,
                    display_name: r.display_name,
                    family: r.family,
                    family_name: r.family_name,
                    score: r.score,
                    probability: r.probability,
                })
                .collect(),
            used_outputs: analysis.used_outputs,
            error,
        })
    }
}
