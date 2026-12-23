//! The compiled detectors that apply under one policy.
//!
//! A `RuleSet` is built from a `PrivacyPolicy` and cached next to it. Scan, guard rescan, and
//! stored-text masking all take the same `RuleSet`, so the guard always rescans with the
//! rules that found the values. It is kept out of `PrivacyPolicy` so the policy stays a plain
//! value that can be compared.

use std::collections::HashMap;
use std::sync::OnceLock;

use super::cache::{self, CacheKey};
use super::catalog;
use super::custom_rules::{CompiledRules, RULE_ID_PREFIX};
use super::heuristic;
use super::pii::{Detectors, TextHit};
use super::policy::{Action, PrivacyPolicy};
use super::rule_controls::CompiledControls;
use super::types::{Category, FieldPath, Finding};
use super::walk;
use crate::translate::NormalizedChatRequest;

fn shared_pii() -> &'static Detectors {
    static PII: OnceLock<Detectors> = OnceLock::new();
    PII.get_or_init(Detectors::new)
}

/// Built-in personal-data detectors, the key-shape heuristic, and the custom rules of the
/// policy.
pub struct RuleSet {
    pii: &'static Detectors,
    custom: CompiledRules,
    controls: CompiledControls,
    /// The policy the set was built from. It decides which action wins when findings overlap.
    policy: PrivacyPolicy,
    /// Scan-cache version of `policy`. A different policy never reuses cached hits.
    version: [u8; 32],
    #[cfg(test)]
    test_detectors: Vec<fn(&str) -> Vec<TextHit>>,
}

impl Default for RuleSet {
    fn default() -> Self {
        Self::built_in()
    }
}

impl RuleSet {
    /// Only the built-in detectors.
    pub fn built_in() -> Self {
        Self {
            pii: shared_pii(),
            custom: CompiledRules::default(),
            controls: CompiledControls::default(),
            policy: PrivacyPolicy::default(),
            version: cache::policy_version(&PrivacyPolicy::default()),
            #[cfg(test)]
            test_detectors: Vec::new(),
        }
    }

    /// Built-in detectors plus one extra detector, to prove which rule set a stage used.
    #[cfg(test)]
    pub(super) fn with_test_detector(detector: fn(&str) -> Vec<TextHit>) -> Self {
        let mut rules = Self::built_in();
        rules.test_detectors.push(detector);
        // A test detector changes what a scan finds, so it must not share cached hits.
        for (byte, salt) in rules
            .version
            .iter_mut()
            .zip((detector as usize).to_le_bytes())
        {
            *byte ^= salt;
        }
        rules
    }

    /// Builds the rule set for a policy, compiling its enabled custom rules.
    pub fn from_policy(policy: &PrivacyPolicy) -> Self {
        Self {
            custom: CompiledRules::build(&policy.custom_rules),
            controls: CompiledControls::build(&policy.controls),
            policy: policy.clone(),
            version: cache::policy_version(policy),
            ..Self::built_in()
        }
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

    pub(super) fn scan_text_uncached(&self, text: &str) -> Vec<TextHit> {
        let mut hits = self.pii.scan_text(text);
        hits.extend(heuristic::scan_text(text));
        hits.extend(self.custom.scan_text(text));
        hits.extend(catalog::scan_text(text));
        #[cfg(test)]
        for detector in &self.test_detectors {
            hits.extend(detector(text));
        }
        self.controls.retain(text, &mut hits);
        hits.sort_by_key(|hit| (hit.range.start, hit.range.end));
        hits
    }

    /// Findings of every text field of a request, in request order.
    pub fn scan_request(&self, req: &NormalizedChatRequest) -> Vec<Finding> {
        let mut findings = Vec::new();
        walk::walk_request(req, &mut |field, text| {
            for hit in self.scan_text(text) {
                findings.push(Finding {
                    category: hit.category,
                    rule_id: hit.rule_id,
                    field: field.clone(),
                    range: hit.range,
                });
            }
        });
        findings
    }
}

/// Higher wins when two findings overlap: credential > custom = catalog > heuristic > personal
/// data.
fn priority(category: Category, rule_id: &str) -> u8 {
    if rule_id.starts_with(RULE_ID_PREFIX) || rule_id.starts_with(catalog::RULE_ID_PREFIX) {
        return 2;
    }
    match category {
        Category::Credential => 3,
        Category::Secret if rule_id.starts_with("heuristic-") => 1,
        Category::Secret => 2,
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
