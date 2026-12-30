//! Custom rule validation, round trip, scanning, and overlap tests.

use serde_json::{Value, json};

use super::custom_rules::{CompiledRules, parse_rule, parse_rules};
use super::known::KnownCredentials;
use super::policy::{Action, Mode, PrivacyPolicy};
use super::rules::{RuleSet, dedupe_findings};
use super::scan_all;
use super::types::{Category, FieldPath, Finding};
use crate::translate::{ContentPart, NormalizedChatRequest, NormalizedMessage};

fn rule(id: &str) -> Value {
    json!({
        "id": id,
        "keywords": ["acme"],
        "regex": "ACME-[0-9]{4}",
        "category": "secret",
        "enabled": true
    })
}

fn policy_with(rules: Vec<Value>, categories: Value) -> PrivacyPolicy {
    PrivacyPolicy::from_value(&json!({
        "mode": "log_only",
        "categories": categories,
        "customRules": rules
    }))
    .unwrap()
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

#[test]
fn valid_rule_parses_and_round_trips() {
    let policy = policy_with(vec![rule("acme-key")], json!({"secret": "redact"}));
    assert_eq!(policy.custom_rules.len(), 1);
    assert_eq!(
        PrivacyPolicy::from_value(&policy.to_value()),
        Ok(policy.clone())
    );
    assert_eq!(policy.to_value()["customRules"][0]["id"], "acme-key");
}

#[test]
fn each_invalid_rule_is_rejected_and_names_the_rule_id() {
    let mut cases: Vec<(&str, Value)> = Vec::new();
    let mut bad = |label, patch: &dyn Fn(&mut Value)| {
        let mut value = rule("bad-rule");
        patch(&mut value);
        cases.push((label, value));
    };
    bad("no keywords", &|v| v["keywords"] = json!([]));
    bad("21 keywords", &|v| {
        v["keywords"] = json!((0..21).map(|i| format!("kw-{i}")).collect::<Vec<_>>());
    });
    bad("short keyword", &|v| v["keywords"] = json!(["ab"]));
    bad("keyword not a string", &|v| v["keywords"] = json!([5]));
    bad("regex does not compile", &|v| {
        v["regex"] = json!("(unclosed")
    });
    bad("regex too large", &|v| {
        v["regex"] = json!("(?:a{1000}){1000}")
    });
    bad("empty regex", &|v| v["regex"] = json!(""));
    bad("unknown category", &|v| v["category"] = json!("passport"));
    bad("enabled not a bool", &|v| v["enabled"] = json!("yes"));
    bad("unknown field", &|v| v["extra"] = json!(1));
    for (label, value) in cases {
        let error = parse_rule(&value).expect_err(label);
        assert_eq!(error.rule_id.as_deref(), Some("bad-rule"), "{label}");
        assert!(error.message().contains("bad-rule"), "{label}");
    }
    // Slug: uppercase and spaces are rejected.
    assert!(parse_rule(&rule("Bad Id")).is_err());
    assert!(parse_rule(&rule("")).is_err());
}

#[test]
fn list_checks_unique_ids_and_the_cap() {
    let duplicate = parse_rules(&json!([rule("a-rule"), rule("a-rule")])).unwrap_err();
    assert_eq!(duplicate.rule_id.as_deref(), Some("a-rule"));
    let fifty: Vec<Value> = (0..50).map(|i| rule(&format!("rule-{i}"))).collect();
    assert_eq!(parse_rules(&Value::Array(fifty.clone())).unwrap().len(), 50);
    let mut fifty_one = fifty;
    fifty_one.push(rule("rule-50"));
    assert!(parse_rules(&Value::Array(fifty_one)).is_err());
}

#[test]
fn regex_with_dot_and_unicode_classes_compiles() {
    let mut value = rule("dots");
    value["regex"] = json!("ACME.{2,8}");
    assert!(parse_rule(&value).is_ok());
    value["regex"] = json!(r"ACME\w+");
    assert!(parse_rule(&value).is_ok());
}

#[test]
fn rule_hits_only_after_a_keyword_and_follows_the_category() {
    let policy = policy_with(vec![rule("acme-key")], json!({"secret": "redact"}));
    let rules = RuleSet::from_policy(&policy);
    // The regex matches `ACME-1234`; the keyword `acme` is in the same text (any case).
    let hits = rules.scan_text("my ACME-1234 key");
    assert_eq!(hits.len(), 1);
    assert_eq!(&*hits[0].rule_id, "custom-acme-key");
    assert_eq!(hits[0].category, Category::Secret);
    // No keyword in the text: the regex is never tried.
    let mut spec = rule("only-regex");
    spec["keywords"] = json!(["zebra"]);
    let policy = policy_with(vec![spec], json!({}));
    assert!(
        RuleSet::from_policy(&policy)
            .scan_text("ACME-1234 here")
            .is_empty()
    );
    // A disabled rule is not compiled.
    let mut off = rule("off-rule");
    off["enabled"] = json!(false);
    let policy = policy_with(vec![off], json!({}));
    assert!(CompiledRules::build(&policy.custom_rules).is_empty());
    assert!(
        RuleSet::from_policy(&policy)
            .scan_text("ACME-1234 acme")
            .is_empty()
    );
}

#[test]
fn custom_hit_follows_its_category_action() {
    let mut email_rule = rule("mail-like");
    email_rule["category"] = json!("email");
    let policy = policy_with(vec![email_rule], json!({"email": "block"}));
    let rules = RuleSet::from_policy(&policy);
    let findings = scan_all(
        &request("see ACME-1234"),
        &rules,
        &KnownCredentials::default(),
    );
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].category, Category::Email);
    assert_eq!(policy.action_for_finding(&findings[0]), Some(Action::Block));
}

#[test]
fn lenient_load_skips_a_bad_rule_and_keeps_the_rest() {
    let stored = json!({
        "mode": "redact",
        "categories": {"secret": "block"},
        "customRules": [
            rule("good-rule"),
            {"id": "broken", "keywords": ["acme"], "regex": "(unclosed", "category": "secret"},
            "not an object",
            rule("good-rule"),
        ]
    });
    assert!(PrivacyPolicy::from_value(&stored).is_err());
    let (policy, skipped) = PrivacyPolicy::from_value_lenient(&stored).unwrap();
    assert_eq!(policy.mode, Mode::Redact);
    assert_eq!(policy.action_for(Category::Secret), Some(Action::Block));
    assert_eq!(policy.custom_rules.len(), 1);
    assert_eq!(skipped.len(), 3);
    for error in &skipped {
        // Messages hold ids and fixed reasons only.
        assert!(!error.message().contains("unclosed"));
    }
    // An unreadable custom rule list also leaves the policy in force.
    let stored = json!({"mode": "block", "customRules": "garbage"});
    let (policy, skipped) = PrivacyPolicy::from_value_lenient(&stored).unwrap();
    assert_eq!(policy.mode, Mode::Block);
    assert_eq!(skipped.len(), 1);
    // Other shape errors still fail the whole value.
    assert!(PrivacyPolicy::from_value_lenient(&json!({"mode": "loud"})).is_err());
}

#[test]
fn custom_beats_heuristic_and_pii_even_outside_the_secret_category() {
    let merged = dedupe_findings(
        vec![
            finding(Category::Email, "pii-email", 0..20),
            finding(Category::Phone, "custom-x", 5..10),
            finding(Category::Secret, "heuristic-key-shape", 0..30),
        ],
        &PrivacyPolicy::default(),
    );
    assert_eq!(merged.len(), 1);
    assert_eq!(&*merged[0].rule_id, "custom-x");
    assert_eq!(merged[0].range, 0..30);
}

#[test]
fn a_weaker_overlap_never_downgrades_a_block() {
    // Secret is redacted, email is blocked, credential only logged.
    let policy = policy_with(
        vec![],
        json!({"secret": "redact", "email": "block", "credential": "log_only"}),
    );
    let merged = dedupe_findings(
        vec![
            finding(Category::Secret, "heuristic-key-shape", 0..30),
            finding(Category::Email, "pii-email", 5..15),
        ],
        &policy,
    );
    assert_eq!(merged.len(), 1);
    assert_eq!(policy.action_for_finding(&merged[0]), Some(Action::Block));
    // A heuristic hit on a blocked secret is capped to redact, so a real block still wins.
    let capped = policy_with(vec![], json!({"secret": "block", "email": "redact"}));
    let merged = dedupe_findings(
        vec![
            finding(Category::Secret, "heuristic-key-shape", 0..30),
            finding(Category::Email, "pii-email", 5..15),
        ],
        &capped,
    );
    assert_eq!(merged.len(), 1);
    assert_eq!(merged[0].category, Category::Secret);
    // A credential keeps its block against an overlapping redacted heuristic hit.
    let policy = policy_with(vec![], json!({"credential": "block", "secret": "redact"}));
    let merged = dedupe_findings(
        vec![
            finding(Category::Secret, "heuristic-key-shape", 0..30),
            finding(Category::Credential, "routrix-known-credential", 10..20),
        ],
        &policy,
    );
    assert_eq!(merged.len(), 1);
    assert_eq!(policy.action_for_finding(&merged[0]), Some(Action::Block));
}
