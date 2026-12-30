//! One source of text hits behind one trait.
//!
//! `RuleSet` sums the hits of every detector, in list order, before the rule controls and the
//! sort run. A detector reports where it matches (`scan`) and a part of the scan-cache version
//! (`version_part`), so a detector with its own state never shares cached hits with a different
//! state. `scan` may be slow: callers run it inline for small text and in `spawn_blocking` for
//! large text.

use std::sync::OnceLock;

use super::catalog;
use super::custom_rules::CompiledRules;
use super::heuristic;
use super::pii::{Detectors, TextHit};

pub trait Detector: Send + Sync {
    /// Stable name, for tests and logs.
    #[allow(dead_code)]
    fn name(&self) -> &'static str;

    /// Bytes mixed into the scan-cache version. Empty when the detector has no state of its own
    /// (its rules are already part of the policy).
    fn version_part(&self) -> Vec<u8> {
        Vec::new()
    }

    /// Hits in one string. Not sorted, not deduplicated.
    fn scan(&self, text: &str) -> Vec<TextHit>;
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
        assert!(list.iter().all(|d| d.version_part().is_empty()));
    }
}
