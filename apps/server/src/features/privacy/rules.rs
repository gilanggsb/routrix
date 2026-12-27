//! The compiled detectors that apply under one policy.
//!
//! A `RuleSet` is built from a `PrivacyPolicy` and cached next to it. Scan, guard rescan, and
//! stored-text masking all take the same `RuleSet`, so the guard always rescans with the
//! rules that found the values. It is kept out of `PrivacyPolicy` so the policy stays a plain
//! value that can be compared.

use std::time::Instant;

use super::cache::{self, CacheKey};
use super::custom_rules::CompiledRules;
pub use super::dedupe::dedupe_findings;
use super::detector::{self, Detector, DetectorFailure, INFERENCE_BUDGET, ScanOpts};
use super::ner::address_cues::AddressCueDetector;
use super::pii::TextHit;
use super::policy::PrivacyPolicy;
use super::rule_controls::CompiledControls;
use super::types::Finding;

/// Built-in personal-data detectors, the key-shape heuristic, the catalog, and the custom
/// rules of the policy, as one detector list.
pub struct RuleSet {
    detectors: Vec<Box<dyn Detector>>,
    controls: CompiledControls,
    /// The policy the set was built from. It decides which action wins when findings overlap.
    policy: PrivacyPolicy,
    /// Scan-cache version of `policy` and the detectors. A different policy never reuses cached
    /// hits.
    version: [u8; 32],
    /// A detector runs a model (NER): scanning is slow and can fail, see `try_scan_text`.
    fallible: bool,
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
        let version = cache::policy_version(&policy);
        Self {
            detectors: detector::built_in_detectors(custom),
            controls,
            policy,
            version,
            fallible: false,
        }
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

    /// Builds the rule set for a policy, compiling its enabled custom rules. When the policy
    /// turns NER on, the address cues join the detectors (they need no model).
    pub fn from_policy(policy: &PrivacyPolicy) -> Self {
        Self::from_policy_with_ner(policy, None)
    }

    /// Like `from_policy`, plus the model detector (rebuild when the model changes).
    pub fn from_policy_with_ner(policy: &PrivacyPolicy, ner: Option<Box<dyn Detector>>) -> Self {
        let mut rules = Self::build(
            CompiledRules::build(&policy.custom_rules),
            CompiledControls::build(&policy.controls),
            policy.clone(),
        );
        if policy.ner.enabled {
            rules.detectors.push(Box::new(AddressCueDetector));
            rules.detectors.extend(ner);
        }
        rules.fallible = rules.detectors.iter().any(|d| d.is_fallible());
        rules.fold_detector_versions();
        rules
    }

    /// True when a scan runs a model, so callers must not run it on an async worker.
    pub fn runs_inference(&self) -> bool {
        self.fallible
    }

    /// Merges overlapping findings, using the policy this set was built from.
    pub fn dedupe(&self, findings: Vec<Finding>) -> Vec<Finding> {
        dedupe_findings(findings, &self.policy)
    }

    /// Hits in one string, sorted by start position. Not deduplicated against known
    /// credentials. Results are cached per text and policy version (positions only). Never
    /// runs the model: use `try_scan_text` for that.
    pub fn scan_text(&self, text: &str) -> Vec<TextHit> {
        if self.fallible {
            // The cache holds results with model hits, so this partial result stays out of it.
            return self.scan_text_uncached(text);
        }
        self.try_scan_text(text).unwrap_or_default()
    }

    /// Like `scan_text`, with the model detector. `Err` when the model could not scan.
    pub fn try_scan_text(&self, text: &str) -> Result<Vec<TextHit>, DetectorFailure> {
        self.try_scan_text_with(text, ScanOpts::default())
    }

    /// Loads the model so the request deadline starts after it. The deadline is `None` when no
    /// detector runs a model.
    pub fn begin_inference(&self) -> Result<Option<Instant>, DetectorFailure> {
        if !self.fallible {
            return Ok(None);
        }
        for detector in self.detectors.iter().filter(|d| d.is_fallible()) {
            detector.warm()?;
        }
        Ok(Some(Instant::now() + INFERENCE_BUDGET))
    }

    /// True when the cache holds the result of `text` under this rule set, so a scan needs no
    /// model. Without a model detector the answer is true (nothing to skip).
    pub fn is_cached(&self, text: &str) -> bool {
        !self.fallible || cache::global().contains(&CacheKey::new(self.version, text))
    }

    /// Test hook: drops the cached result of `text`, like an eviction.
    #[cfg(test)]
    pub(super) fn forget_cached(&self, text: &str) {
        cache::global().forget(&CacheKey::new(self.version, text));
    }

    /// `try_scan_text` with a request deadline, or without the model (`regex_only`).
    pub fn try_scan_text_with(
        &self,
        text: &str,
        opts: ScanOpts,
    ) -> Result<Vec<TextHit>, DetectorFailure> {
        if opts.regex_only && self.fallible {
            return Ok(self.scan_text_uncached(text));
        }
        #[cfg(test)]
        if !opts.regex_only && text.contains("__force_privacy_ner_failure__") {
            return Err(DetectorFailure {
                detector: "ner",
                reason: "timeout",
            });
        }
        let key = CacheKey::new(self.version, text);
        if let Some(hits) = cache::global().get(&key) {
            return Ok(hits);
        }
        if opts.cache_only {
            return Err(DetectorFailure {
                detector: "cache",
                reason: "miss",
            });
        }
        let hits = self.collect(text, true, opts.deadline)?;
        cache::global().put(key, &hits);
        Ok(hits)
    }

    pub(super) fn scan_text_uncached(&self, text: &str) -> Vec<TextHit> {
        self.collect(text, false, None).unwrap_or_default()
    }

    /// Sorted hits after the rule controls. A fallible detector takes part only with
    /// `with_model`.
    fn collect(
        &self,
        text: &str,
        with_model: bool,
        deadline: Option<Instant>,
    ) -> Result<Vec<TextHit>, DetectorFailure> {
        let mut hits = Vec::new();
        for detector in &self.detectors {
            if !detector.is_fallible() {
                hits.extend(detector.scan(text));
            } else if with_model {
                hits.extend(detector.try_scan_until(text, deadline)?);
            }
        }
        self.controls.retain(text, &mut hits);
        hits.sort_by_key(|hit| (hit.range.start, hit.range.end));
        Ok(hits)
    }
}
