//! The compiled detectors that apply under one policy.
//!
//! A `RuleSet` is built from a `PrivacyPolicy` and cached next to it. Scan, guard rescan, and
//! stored-text masking all take the same `RuleSet`, so the guard always rescans with the
//! rules that found the values. It is kept out of `PrivacyPolicy` so the policy stays a plain
//! value that can be compared.

use std::collections::HashMap;

use super::cache::{self, CacheKey};
use super::catalog;
use super::custom_rules::{CompiledRules, RULE_ID_PREFIX};
use super::detector::{self, Detector, DetectorFailure};
use super::ner::address_cues::AddressCueDetector;
use super::pii::TextHit;
use super::policy::{Action, PrivacyPolicy};
use super::rule_controls::CompiledControls;
use super::types::{Category, FieldPath, Finding};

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
        #[cfg(test)]
        if text.contains("__force_privacy_ner_failure__") {
            return Err(DetectorFailure {
                detector: "ner",
                reason: "timeout",
            });
        }
        let key = CacheKey::new(self.version, text);
        if let Some(hits) = cache::global().get(&key) {
            return Ok(hits);
        }
        let hits = self.collect(text, true)?;
        cache::global().put(key, &hits);
        Ok(hits)
    }

    pub(super) fn scan_text_uncached(&self, text: &str) -> Vec<TextHit> {
        self.collect(text, false).unwrap_or_default()
    }

    /// Sorted hits after the rule controls. A fallible detector takes part only with
    /// `with_model`.
    fn collect(&self, text: &str, with_model: bool) -> Result<Vec<TextHit>, DetectorFailure> {
        let mut hits = Vec::new();
        for detector in &self.detectors {
            if !detector.is_fallible() {
                hits.extend(detector.scan(text));
            } else if with_model {
                hits.extend(detector.try_scan(text)?);
            }
        }
        self.controls.retain(text, &mut hits);
        hits.sort_by_key(|hit| (hit.range.start, hit.range.end));
        Ok(hits)
    }
}

/// Higher wins when two findings overlap: credential > custom = catalog > heuristic = NER >
/// personal data.
fn priority(category: Category, rule_id: &str) -> u8 {
    if rule_id.starts_with(RULE_ID_PREFIX) || rule_id.starts_with(catalog::RULE_ID_PREFIX) {
        return 2;
    }
    match category {
        Category::Credential => 3,
        Category::Secret if rule_id.starts_with("heuristic-") => 1,
        Category::Secret => 2,
        Category::Person | Category::Address => 1,
        _ => 0,
    }
}

/// Block > redact > log only. Off (no action) ranks lowest.
fn strictness(policy: &PrivacyPolicy, finding: &Finding) -> u8 {
    match policy.action_for_finding(finding) {
        Some(Action::Block) => 2,
        Some(Action::Redact) => 1,
        Some(Action::LogOnly) | None => 0,
    }
}

/// Picks the winner of one overlapping cluster, drops the rest and grows the winner's range.
fn resolve_cluster(
    findings: &[Finding],
    policy: &PrivacyPolicy,
    cluster: &mut Vec<usize>,
    span_end: usize,
    dropped: &mut [bool],
    ranges: &mut [Option<std::ops::Range<usize>>],
) {
    if cluster.len() > 1 {
        let winner = *cluster
            .iter()
            .max_by_key(|&&i| {
                let f = &findings[i];
                (
                    strictness(policy, f),
                    priority(f.category, &f.rule_id),
                    f.range.end - f.range.start,
                    std::cmp::Reverse(i),
                )
            })
            .expect("cluster is not empty");
        let start = findings[cluster[0]].range.start;
        ranges[winner] = Some(start..span_end);
        for &i in cluster.iter() {
            dropped[i] = i != winner;
        }
    }
    cluster.clear();
}

/// Groups the findings of one field into overlapping clusters and resolves each.
fn merge_field_clusters(
    findings: &[Finding],
    policy: &PrivacyPolicy,
    indexes: &mut [usize],
    dropped: &mut [bool],
    ranges: &mut [Option<std::ops::Range<usize>>],
) {
    indexes.sort_by_key(|&i| {
        (
            findings[i].range.start,
            std::cmp::Reverse(findings[i].range.end),
        )
    });
    let mut cluster: Vec<usize> = Vec::new();
    let mut span_end = 0usize;
    for &i in indexes.iter() {
        let range = &findings[i].range;
        if !cluster.is_empty() && range.start >= span_end {
            resolve_cluster(findings, policy, &mut cluster, span_end, dropped, ranges);
        }
        if cluster.is_empty() {
            span_end = range.end;
        } else {
            span_end = span_end.max(range.end);
        }
        cluster.push(i);
    }
    resolve_cluster(findings, policy, &mut cluster, span_end, dropped, ranges);
}

/// Merges overlapping findings of the same field into one finding per merged span. The
/// winner has the strictest action under `policy` (so a weak rule can never downgrade a
/// block), then the highest priority, then the longest. Its range grows to the whole span so no
/// fragment of a loser stays. Surviving findings keep their order.
pub fn dedupe_findings(findings: Vec<Finding>, policy: &PrivacyPolicy) -> Vec<Finding> {
    let mut by_field: HashMap<&FieldPath, Vec<usize>> = HashMap::new();
    for (index, finding) in findings.iter().enumerate() {
        by_field.entry(&finding.field).or_default().push(index);
    }
    let mut dropped = vec![false; findings.len()];
    let mut ranges: Vec<Option<std::ops::Range<usize>>> = vec![None; findings.len()];
    for indexes in by_field.values_mut() {
        merge_field_clusters(&findings, policy, indexes, &mut dropped, &mut ranges);
    }
    findings
        .into_iter()
        .enumerate()
        .filter_map(|(i, mut finding)| {
            if dropped[i] {
                return None;
            }
            if let Some(range) = ranges[i].take() {
                finding.range = range;
            }
            Some(finding)
        })
        .collect()
}
