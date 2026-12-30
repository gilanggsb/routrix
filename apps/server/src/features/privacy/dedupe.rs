//! Merges overlapping findings of one field: the strictest action wins, then the rank, then
//! the longest.

use std::collections::HashMap;

use super::catalog;
use super::custom_rules::RULE_ID_PREFIX;
use super::policy::{Action, PrivacyPolicy};
use super::types::{Category, FieldPath, Finding};

/// Higher wins when two findings overlap: credential > custom = catalog > heuristic = person =
/// address > other personal data.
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
