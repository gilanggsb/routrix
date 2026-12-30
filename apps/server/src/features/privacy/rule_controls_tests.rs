//! Rule controls: disabled rules, allowlist, noisy defaults, old configs.

use serde_json::json;

use super::pii::TextHit;
use super::policy::{Action, Mode, PrivacyPolicy};
use super::rules::RuleSet;
use super::types::{Category, FieldPath, Finding};

const PAT: &str = "ghp_Zk3Qw8Lm2Xv9Rt5Yb7Nc4Hd6Jf1Sg0Pa8UeK";

fn policy_with(extra: serde_json::Value) -> PrivacyPolicy {
    let mut value = json!({"mode": "redact", "categories": {"secret": "redact"}});
    value
        .as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    PrivacyPolicy::from_value(&value).unwrap()
}

fn rule_ids(policy: &PrivacyPolicy, text: &str) -> Vec<String> {
    let hits: Vec<TextHit> = RuleSet::from_policy(policy).scan_text(text);
    hits.iter().map(|h| h.rule_id.to_string()).collect()
}

fn finding(rule_id: &str) -> Finding {
    Finding {
        category: Category::Secret,
        rule_id: rule_id.into(),
        field: FieldPath::default(),
        range: 0..1,
    }
}

#[test]
fn catalog_rule_found_until_disabled() {
    let text = format!("token {PAT}");
    assert!(rule_ids(&policy_with(json!({})), &text).contains(&"catalog-github-pat".to_owned()));
    for id in ["catalog-github-pat", "github-pat"] {
        let policy = policy_with(json!({"disabledRules": [id]}));
        assert!(!rule_ids(&policy, &text).contains(&"catalog-github-pat".to_owned()));
    }
}

#[test]
fn allowlisted_literal_and_regex_are_not_reported() {
    let text = format!("token {PAT}");
    let literal = policy_with(json!({"allowlist": {"literals": [PAT]}}));
    assert!(rule_ids(&literal, &text).is_empty());
    let regex = policy_with(json!({"allowlist": {"regex": ["^ghp_Zk3"]}}));
    assert!(rule_ids(&regex, &text).is_empty());
    let other = policy_with(json!({"allowlist": {"literals": ["something-else"]}}));
    assert!(!rule_ids(&other, &text).is_empty());
}

#[test]
fn generic_api_key_defaults_to_log_only_and_can_be_overridden() {
    let mut policy = PrivacyPolicy {
        mode: Mode::Redact,
        ..Default::default()
    };
    policy.categories.insert(Category::Secret, Action::Redact);
    let f = finding("catalog-generic-api-key");
    assert_eq!(policy.action_for_finding(&f), Some(Action::LogOnly));
    assert_eq!(
        policy.action_for_finding(&finding("catalog-github-pat")),
        Some(Action::Redact)
    );
    assert_eq!(
        policy.controls.rule_action("catalog-generic-api-key"),
        Some(Action::LogOnly)
    );
    let policy = policy_with(json!({"ruleActions": {"generic-api-key": "redact"}}));
    assert_eq!(
        policy.controls.rule_action("catalog-generic-api-key"),
        Some(Action::Redact)
    );
    let policy = policy_with(json!({"ruleActions": {"catalog-github-pat": "log_only"}}));
    assert_eq!(
        policy.action_for_finding(&finding("catalog-github-pat")),
        Some(Action::LogOnly)
    );
}

#[test]
fn old_config_without_the_fields_loads_with_empty_controls() {
    let policy = PrivacyPolicy::from_value(&json!({"mode": "log_only"})).unwrap();
    assert!(policy.controls.disabled_rules.is_empty());
    assert!(policy.controls.allowlist.literals.is_empty());
    assert!(policy.controls.rule_actions.is_empty());
}

#[test]
fn controls_round_trip_through_json() {
    let policy = policy_with(json!({
        "disabledRules": ["b", "a"],
        "allowlist": {"literals": ["x"], "regex": ["^y"]},
        "ruleActions": {"generic-api-key": "block"}
    }));
    let back = PrivacyPolicy::from_value(&policy.to_value()).unwrap();
    assert_eq!(back, policy);
}

#[test]
fn invalid_controls_are_rejected_with_a_field() {
    let cases = [
        (
            json!({"allowlist": {"regex": ["(leaky"]}}),
            "allowlist.regex",
        ),
        (
            json!({"allowlist": {"literals": [""]}}),
            "allowlist.literals",
        ),
        (json!({"allowlist": {"other": []}}), "allowlist"),
        (json!({"disabledRules": "x"}), "disabledRules"),
        (
            json!({"disabledRules": ["routrix-known-credential"]}),
            "disabledRules",
        ),
        (json!({"ruleActions": {"a": "nope"}}), "ruleActions"),
    ];
    for (extra, field) in cases {
        let mut value = json!({"mode": "redact"});
        value
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        let error = PrivacyPolicy::from_value_checked(&value).unwrap_err();
        assert_eq!(error.field, Some(field));
        assert!(!error.message().contains("leaky"));
    }
}
