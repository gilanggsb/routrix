//! The compiled detectors that apply under one policy.
//!
//! A `RuleSet` is built from a `PrivacyPolicy` and cached next to it. Scan, guard rescan, and
//! stored-text masking all take the same `RuleSet`, so the guard always rescans with the
//! rules that found the values. It is kept out of `PrivacyPolicy` so the policy stays a plain
//! value that can be compared.

use super::address_cues::AddressCueDetector;
use super::cache::{self, CacheKey};
use super::custom_rules::CompiledRules;
pub use super::dedupe::dedupe_findings;
use super::detector::{self, Detector};
use super::pii::TextHit;
use super::policy::PrivacyPolicy;
use super::rule_controls::CompiledControls;
use super::types::Finding;

/// Built-in personal-data detectors, the key-shape heuristic, the catalog, the custom rules
/// of the policy, and the address cues, as one detector list.
pub struct RuleSet {
    detectors: Vec<Box<dyn Detector>>,
    controls: CompiledControls,
    /// The policy the set was built from. It decides which action wins when findings overlap.
    policy: PrivacyPolicy,
    /// Scan-cache version of `policy` and the detectors. A different policy never reuses cached
    /// hits.
    version: [u8; 32],
}

impl Default for RuleSet {
    fn default() -> Self {
        Self::built_in()
    }
}

impl RuleSet {
    /// Only the built-in detectors.
    pub fn built_in() -> Self {
        Self::build(
            CompiledRules::default(),
            CompiledControls::default(),
            PrivacyPolicy::default(),
        )
    }

    fn build(custom: CompiledRules, controls: CompiledControls, policy: PrivacyPolicy) -> Self {
        let mut detectors = detector::built_in_detectors(custom);
        detectors.push(Box::new(AddressCueDetector));
        let mut rules = Self {
            version: cache::policy_version(&policy),
            detectors,
            controls,
            policy,
        };
        rules.fold_detector_versions();
        rules
    }

    /// Mixes the detector version parts into the cache version (none: unchanged).
    fn fold_detector_versions(&mut self) {
        for part in self.detectors.iter().map(|d| d.version_part()) {
            if part.is_empty() {
                continue;
            }
            let mut ctx = ring::digest::Context::new(&ring::digest::SHA256);
            ctx.update(&self.version);
            ctx.update(&part);
            self.version.copy_from_slice(ctx.finish().as_ref());
        }
    }

    /// Built-ins plus one extra detector, to prove which rule set a stage used.
    #[cfg(test)]
    pub(super) fn with_test_detector(detector: fn(&str) -> Vec<TextHit>) -> Self {
        let mut rules = Self::built_in();
        rules
            .detectors
            .push(Box::new(detector::FnDetector(detector)));
        rules.fold_detector_versions(); // it must not share cached hits
        rules
    }

    /// Builds the rule set for a policy, compiling its enabled custom rules.
    pub fn from_policy(policy: &PrivacyPolicy) -> Self {
        Self::build(
            CompiledRules::build(&policy.custom_rules),
            CompiledControls::build(&policy.controls),
            policy.clone(),
        )
    }

    /// Merges overlapping findings, using the policy this set was built from.
    pub fn dedupe(&self, findings: Vec<Finding>) -> Vec<Finding> {
        dedupe_findings(findings, &self.policy)
    }

    /// Hits in one string, sorted by start position. Not deduplicated against known
    /// credentials. Results are cached per text and policy version (positions only).
    pub fn scan_text(&self, text: &str) -> Vec<TextHit> {
        let key = CacheKey::new(self.version, text);
        if let Some(hits) = cache::global().get(&key) {
            return hits;
        }
        let hits = self.scan_text_uncached(text);
        cache::global().put(key, &hits);
        hits
    }

    /// Like `scan_text`, without the cache. Sorted hits after the rule controls.
    pub(super) fn scan_text_uncached(&self, text: &str) -> Vec<TextHit> {
        let mut hits = Vec::new();
        for detector in &self.detectors {
            hits.extend(detector.scan(text));
        }
        self.controls.retain(text, &mut hits);
        hits.sort_by_key(|hit| (hit.range.start, hit.range.end));
        hits
    }
}
