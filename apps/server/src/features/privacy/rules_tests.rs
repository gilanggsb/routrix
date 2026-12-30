//! Rule set and overlap-merge tests. Assertions compare categories and ranges only.

use super::guard::{GuardReason, check};
use super::known::KnownCredentials;
use super::pii::TextHit;
use super::policy::{Mode, PrivacyPolicy};
use super::redact::redact_request;
use super::rules::{RuleSet, dedupe_findings};
use super::{Category, FieldPath, Finding, scan_all};
use crate::translate::{ContentPart, NormalizedChatRequest, NormalizedMessage};

const MARKER: &str = "zzsecretvalue";

fn marker_detector(text: &str) -> Vec<TextHit> {
    text.match_indices(MARKER)
        .map(|(start, found)| TextHit {
            category: Category::Secret,
            rule_id: "test-marker".into(),
            range: start..start + found.len(),
        })
        .collect()
}

fn request(content: &str) -> NormalizedChatRequest {
    NormalizedChatRequest {
        model: "m".into(),
        system: None,
        messages: vec![NormalizedMessage {
            role: "user".into(),
            content: ContentPart::from_text(content.into()),
            reasoning_content: None,
            tool_calls: Vec::new(),
            tool_call_id: None,
        }],
        tools: Vec::new(),
        stream: false,
        temperature: None,
        max_tokens: None,
    }
}

fn finding(category: Category, rule_id: &str, range: std::ops::Range<usize>) -> Finding {
    Finding {
        category,
        rule_id: rule_id.into(),
        field: FieldPath::new().key("messages").index(0).key("content"),
        range,
    }
}

fn redact_policy() -> PrivacyPolicy {
    PrivacyPolicy {
        mode: Mode::Redact,
        categories: std::collections::HashMap::new(),
        custom_rules: Vec::new(),
        controls: Default::default(),
        on_guard_failure: Default::default(),
        ner: Default::default(),
    }
}

#[test]
fn overlapping_findings_count_once_and_the_most_specific_wins() {
    let merged = dedupe_findings(
        vec![
            finding(Category::Email, "pii-email", 0..20),
            finding(Category::Credential, "known-key", 5..15),
            finding(Category::Secret, "heuristic-key-shape", 10..30),
            finding(Category::Phone, "pii-phone", 40..50),
        ],
        &PrivacyPolicy::default(),
    );
    assert_eq!(merged.len(), 2);
    assert_eq!(merged[0].category, Category::Credential);
    assert_eq!(merged[0].range, 0..30);
    assert_eq!(merged[1].category, Category::Phone);
    assert_eq!(merged[1].range, 40..50);
}

#[test]
fn custom_beats_heuristic_and_pii_and_longest_breaks_a_tie() {
    let merged = dedupe_findings(
        vec![
            finding(Category::Secret, "heuristic-key-shape", 0..30),
            finding(Category::Secret, "custom-a", 5..10),
            finding(Category::Email, "pii-email", 0..8),
        ],
        &PrivacyPolicy::default(),
    );
    assert_eq!(merged.len(), 1);
    assert_eq!(&*merged[0].rule_id, "custom-a");
    let tie = dedupe_findings(
        vec![
            finding(Category::Email, "pii-email", 0..10),
            finding(Category::Ip, "pii-ip", 2..6),
        ],
        &PrivacyPolicy::default(),
    );
    assert_eq!(tie.len(), 1);
    assert_eq!(&*tie[0].rule_id, "pii-email");
}

#[test]
fn touching_and_separate_findings_stay_separate() {
    let merged = dedupe_findings(
        vec![
            finding(Category::Email, "pii-email", 0..5),
            finding(Category::Phone, "pii-phone", 5..10),
        ],
        &PrivacyPolicy::default(),
    );
    assert_eq!(merged.len(), 2);
}

#[test]
fn scan_all_counts_an_overlap_between_rules_once() {
    let rules = RuleSet::with_test_detector(|text| {
        // Covers the whole email the PII detector also finds.
        text.find("a@corp-test.id")
            .map(|start| {
                vec![TextHit {
                    category: Category::Secret,
                    rule_id: "test-wide".into(),
                    range: start..start + "a@corp-test.id".len(),
                }]
            })
            .unwrap_or_default()
    });
    let req = request("mail a@corp-test.id now");
    let findings = scan_all(&req, &rules, &KnownCredentials::default());
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].category, Category::Secret);
}

#[test]
fn guard_rescan_uses_the_rule_set_that_scanned() {
    let rules = RuleSet::with_test_detector(marker_detector);
    let original = request(&format!("token {MARKER} end"));
    let known = KnownCredentials::default();
    let findings = scan_all(&original, &rules, &known);
    assert_eq!(findings.len(), 1);
    let mut redacted = original.clone();
    let map = redact_request(&mut redacted, &findings, &redact_policy());
    assert!(!map.is_empty());
    assert!(check(&original, &redacted, &map, &redact_policy(), &rules, &known).is_ok());
    // The value is still there: the same rule set finds it again.
    let error = check(&original, &original, &map, &redact_policy(), &rules, &known).unwrap_err();
    assert_eq!(error.reason, GuardReason::RescanFoundValue);
    assert_eq!(error.category, Some(Category::Secret));
    // A rule set without the detector cannot see it, which is why one set is shared.
    let blind = check(
        &original,
        &original,
        &map,
        &redact_policy(),
        &RuleSet::built_in(),
        &known,
    )
    .unwrap_err();
    assert_ne!(blind.reason, GuardReason::RescanFoundValue);
}

const ADDRESS: &str = "Jl. Melati No. 5, RT 03/RW 07";

fn found<'a>(rules: &RuleSet, text: &'a str) -> Vec<(&'static str, &'a str)> {
    rules
        .scan_text(text)
        .into_iter()
        .map(|h| (h.category.as_str(), &text[h.range]))
        .collect()
}

#[test]
fn address_cues_run_once_with_ner_off() {
    let rules = RuleSet::from_policy(&PrivacyPolicy::default());
    let text = format!("Antar ke {ADDRESS} segera.");
    assert_eq!(found(&rules, &text), [("address", ADDRESS)]);
    assert!(found(&rules, "Saya lahir di Kota Mekarjaya.").is_empty());
}

#[test]
fn disabled_rules_turns_the_address_cues_off() {
    let mut policy = PrivacyPolicy::default();
    let text = format!("Kirim ke {ADDRESS} besok.");
    // Scanned first with the cue on: the disabled policy must not reuse those cached hits.
    assert_eq!(found(&RuleSet::from_policy(&policy), &text).len(), 1);
    policy
        .controls
        .disabled_rules
        .insert("ner-address-cue".into());
    assert!(found(&RuleSet::from_policy(&policy), &text).is_empty());
}

#[test]
fn address_cue_overlaps_keep_the_merge_order() {
    let policy = redact_policy();
    let cue = || finding(Category::Address, "ner-address-cue", 0..30);
    for (category, rule) in [
        (Category::Person, "custom-client"),
        (Category::Credential, "routrix-known-credential"),
    ] {
        let merged = dedupe_findings(vec![cue(), finding(category, rule, 5..10)], &policy);
        assert_eq!(merged.len(), 1);
        assert_eq!(&*merged[0].rule_id, rule);
        assert_eq!(merged[0].range, 0..30);
    }
}
