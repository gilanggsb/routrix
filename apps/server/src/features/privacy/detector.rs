//! One source of text hits behind one trait.
//!
//! `RuleSet` sums the hits of every detector, in list order, before the rule controls and the
//! sort run. A detector reports where it matches (`scan`), how strong it ranks when findings
//! overlap (`priority`, the base rank of its source; the merge itself still ranks per finding),
//! and a part of the scan-cache version (`version_part`), so a detector with its own state never
//! shares cached hits with a different state. `scan` may be slow: callers run it inline for
//! small text and in `spawn_blocking` for large text.
//!
//! A detector that can fail (the NER model: timeout, load error) is `is_fallible`. Its hits come
//! only from `try_scan`; its `scan` finds nothing, so the infallible path (stored-text masking,
//! rule preview) never runs a model. A `try_scan` error is a guard failure and follows
//! `onGuardFailure`.

use std::sync::OnceLock;
use std::time::{Duration, Instant};

use super::catalog;
use super::custom_rules::CompiledRules;
use super::heuristic;
use super::pii::{Detectors, TextHit};

/// Time one request may spend in model inference, after the model is loaded.
pub const INFERENCE_BUDGET: Duration = Duration::from_secs(10);

/// How one scan runs. The default scans with every detector and no request deadline.
#[derive(Debug, Clone, Copy, Default)]
pub struct ScanOpts {
    /// The request deadline for model inference. `None`: a detector uses its own budget.
    pub deadline: Option<Instant>,
    /// Skip the fallible detectors (the model): regex detectors only, nothing cached.
    pub regex_only: bool,
    /// Answer from the scan cache only: a miss is an error and the model never loads.
    pub cache_only: bool,
}

/// Why a fallible detector could not scan. Names only, never a value from the text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DetectorFailure {
    pub detector: &'static str,
    pub reason: &'static str,
}

pub trait Detector: Send + Sync {
    /// Stable name, for tests and logs.
    #[allow(dead_code)]
    fn name(&self) -> &'static str;

    /// Base rank of this source when findings overlap. Higher wins. The merge still ranks per
    /// finding (`rules::priority`); a later detector (NER) is ranked from here.
    #[allow(dead_code)]
    fn priority(&self) -> u8;

    /// Bytes mixed into the scan-cache version. Empty when the detector has no state of its own
    /// (its rules are already part of the policy).
    fn version_part(&self) -> Vec<u8> {
        Vec::new()
    }

    /// Hits in one string. Not sorted, not deduplicated.
    fn scan(&self, text: &str) -> Vec<TextHit>;

    /// True when only `try_scan` finds hits and it can fail or take long (runs a model).
    fn is_fallible(&self) -> bool {
        false
    }

    /// Hits in one string, or why the detector could not scan.
    fn try_scan(&self, text: &str) -> Result<Vec<TextHit>, DetectorFailure> {
        Ok(self.scan(text))
    }

    /// Like `try_scan`, but a model run stops at `deadline` when one is given.
    fn try_scan_until(
        &self,
        text: &str,
        _deadline: Option<Instant>,
    ) -> Result<Vec<TextHit>, DetectorFailure> {
        self.try_scan(text)
    }

    /// Loads what the detector needs (the model), so the request deadline starts after it.
    fn warm(&self) -> Result<(), DetectorFailure> {
        Ok(())
    }
}

fn shared_pii() -> &'static Detectors {
    static PII: OnceLock<Detectors> = OnceLock::new();
    PII.get_or_init(Detectors::new)
}

/// Personal data: email, phone, card, and the like.
struct PiiDetector(&'static Detectors);

impl Detector for PiiDetector {
    fn name(&self) -> &'static str {
        "pii"
    }
    fn priority(&self) -> u8 {
        0
    }
    fn scan(&self, text: &str) -> Vec<TextHit> {
        self.0.scan_text(text)
    }
}

/// Key-shaped strings that no known provider format matches.
struct HeuristicDetector;

impl Detector for HeuristicDetector {
    fn name(&self) -> &'static str {
        "heuristic"
    }
    fn priority(&self) -> u8 {
        1
    }
    fn scan(&self, text: &str) -> Vec<TextHit> {
        heuristic::scan_text(text)
    }
}

/// The enabled custom rules of the policy.
struct CustomDetector(CompiledRules);

impl Detector for CustomDetector {
    fn name(&self) -> &'static str {
        "custom"
    }
    fn priority(&self) -> u8 {
        2
    }
    fn scan(&self, text: &str) -> Vec<TextHit> {
        self.0.scan_text(text)
    }
}

/// The built-in provider credential catalog.
struct CatalogDetector;

impl Detector for CatalogDetector {
    fn name(&self) -> &'static str {
        "catalog"
    }
    fn priority(&self) -> u8 {
        2
    }
    fn scan(&self, text: &str) -> Vec<TextHit> {
        catalog::scan_text(text)
    }
}

/// The built-in detectors in scan order: personal data, heuristic, custom rules, catalog.
pub fn built_in_detectors(custom: CompiledRules) -> Vec<Box<dyn Detector>> {
    vec![
        Box::new(PiiDetector(shared_pii())),
        Box::new(HeuristicDetector),
        Box::new(CustomDetector(custom)),
        Box::new(CatalogDetector),
    ]
}

/// A test-only detector from a plain function.
#[cfg(test)]
pub(super) struct FnDetector(pub fn(&str) -> Vec<TextHit>);

#[cfg(test)]
impl Detector for FnDetector {
    fn name(&self) -> &'static str {
        "test"
    }
    fn priority(&self) -> u8 {
        0
    }
    fn version_part(&self) -> Vec<u8> {
        (self.0 as usize).to_le_bytes().to_vec()
    }
    fn scan(&self, text: &str) -> Vec<TextHit> {
        (self.0)(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn built_in_list_matches_the_old_sources() {
        let list = built_in_detectors(CompiledRules::default());
        let names: Vec<_> = list.iter().map(|d| d.name()).collect();
        assert_eq!(names, ["pii", "heuristic", "custom", "catalog"]);
        let priorities: Vec<_> = list.iter().map(|d| d.priority()).collect();
        assert_eq!(priorities, [0, 1, 2, 2]);
        assert!(list.iter().all(|d| d.version_part().is_empty()));
    }
}
