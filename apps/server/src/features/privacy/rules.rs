//! The compiled detectors that apply under one policy.
//!
//! A `RuleSet` is built from a `PrivacyPolicy` and cached next to it. Scan, guard rescan, and
//! stored-text masking all take the same `RuleSet`, so the guard always rescans with the
//! rules that found the values. It is kept out of `PrivacyPolicy` so the policy stays a plain
//! value that can be compared.

use std::collections::HashMap;
use std::sync::OnceLock;

use super::pii::{Detectors, TextHit};
use super::policy::PrivacyPolicy;
use super::types::{Category, FieldPath, Finding};
use super::walk;
use crate::translate::NormalizedChatRequest;

fn shared_pii() -> &'static Detectors {
    static PII: OnceLock<Detectors> = OnceLock::new();
    PII.get_or_init(Detectors::new)
}

/// Built-in personal-data detectors plus the slots for the rules added later.
pub struct RuleSet {
    pii: &'static Detectors,
    #[cfg(test)]
    test_detectors: Vec<fn(&str) -> Vec<TextHit>>,
    // Slot (T2): key-shape heuristic detector, category `secret`, rule id `heuristic-key-shape`.
    // Slot (T3): compiled custom rules from the policy, category chosen per rule.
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
            #[cfg(test)]
            test_detectors: Vec::new(),
        }
    }

    /// Built-in detectors plus one extra detector, to prove which rule set a stage used.
    #[cfg(test)]
    pub(super) fn with_test_detector(detector: fn(&str) -> Vec<TextHit>) -> Self {
        let mut rules = Self::built_in();
        rules.test_detectors.push(detector);
        rules
    }

    /// Builds the rule set for a policy. Rules that need compiling (custom rules) will be
    /// read from the policy here.
    pub fn from_policy(_policy: &PrivacyPolicy) -> Self {
        Self::built_in()
    }

    /// Hits in one string, sorted by start position. Not deduplicated against known
    /// credentials.
    pub fn scan_text(&self, text: &str) -> Vec<TextHit> {
        let mut hits = self.pii.scan_text(text);
        // Slots: extend `hits` with heuristic and custom rule hits here.
        #[cfg(test)]
        for detector in &self.test_detectors {
            hits.extend(detector(text));
        }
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

/// Higher wins when two findings overlap: credential > custom > heuristic > personal data.
fn priority(category: Category, rule_id: &str) -> u8 {
    match category {
        Category::Credential => 3,
        Category::Secret if rule_id.starts_with("heuristic-") => 1,
        Category::Secret => 2,
        _ => 0,
    }
}

/// Merges overlapping findings of the same field into one finding per merged span. The
/// winner is the highest priority, then the longest. Its range grows to the whole span so no
/// fragment of a loser stays. Surviving findings keep their order.
pub fn dedupe_findings(findings: Vec<Finding>) -> Vec<Finding> {
    let mut by_field: HashMap<&FieldPath, Vec<usize>> = HashMap::new();
    for (index, finding) in findings.iter().enumerate() {
        by_field.entry(&finding.field).or_default().push(index);
    }
    let mut dropped = vec![false; findings.len()];
    let mut ranges: Vec<Option<std::ops::Range<usize>>> = vec![None; findings.len()];
    for indexes in by_field.values_mut() {
        indexes.sort_by_key(|&i| {
            (
                findings[i].range.start,
                std::cmp::Reverse(findings[i].range.end),
            )
        });
        let mut cluster: Vec<usize> = Vec::new();
        let mut span_end = 0usize;
        let mut flush = |cluster: &mut Vec<usize>, span_end: usize| {
            if cluster.len() > 1 {
                let winner = *cluster
                    .iter()
                    .max_by_key(|&&i| {
                        let f = &findings[i];
                        (
                            priority(f.category, f.rule_id),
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
        };
        for &i in indexes.iter() {
            let range = &findings[i].range;
            if !cluster.is_empty() && range.start >= span_end {
                flush(&mut cluster, span_end);
            }
            if cluster.is_empty() {
                span_end = range.end;
            } else {
                span_end = span_end.max(range.end);
            }
            cluster.push(i);
        }
        flush(&mut cluster, span_end);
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
