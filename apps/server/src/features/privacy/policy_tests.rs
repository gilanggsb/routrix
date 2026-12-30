use serde_json::json;

use super::policy::{Action, Mode, PrivacyPolicy, validate_settings_patch};
use super::types::Category;

/// A stored policy from a release with the NER model. It must stay readable.
pub(crate) fn legacy_ner_policy() -> serde_json::Value {
    json!({
        "mode": "log_only",
        "categories": {"person": "redact", "address": "redact"},
        "disabledRules": ["ner-address"],
        "ruleActions": {"ner-person": "redact", "ner-address-cue": "redact"},
        "customRules": [{
            "id": "client-name", "keywords": ["budi"], "regex": "Budi Santoso",
            "category": "person", "enabled": true
        }],
        "onGuardFailure": "fail_closed",
        "ner": {
            "enabled": true,
            "thresholds": {"person": 0.5, "address": 0.3},
            "idleUnloadMinutes": 15,
            "concurrency": 1
        }
    })
}

#[test]
fn legacy_ner_policy_and_key_override_still_parse() {
    use super::key_override::{apply_key_override, validate_key_override};
    let stored = legacy_ner_policy();
    let (policy, skipped) = PrivacyPolicy::from_value_lenient(&stored).unwrap();
    assert!(skipped.is_empty());
    assert!(PrivacyPolicy::from_value_checked(&stored).is_ok());
    let patch = json!({ "privacyFirewall": stored });
    assert!(validate_settings_patch(patch.as_object().unwrap()).is_ok());
    assert_eq!(policy.action_for(Category::Person), Some(Action::Redact));
    assert_eq!(policy.action_for(Category::Address), Some(Action::Redact));
    assert!(policy.controls.disabled_rules.contains("ner-address"));
    assert_eq!(
        policy.controls.rule_actions.get("ner-address-cue"),
        Some(&Action::Redact)
    );
    assert_eq!(policy.custom_rules.len(), 1);

    let override_value = json!({
        "categories": {"person": "block", "address": "log_only"},
        "disabledRules": ["ner-person", "ner-address-cue"],
        "ruleActions": {"ner-address": "block"}
    });
    assert!(validate_key_override(&override_value).is_ok());
    let applied = apply_key_override(&policy, &override_value.to_string()).unwrap();
    assert_eq!(applied.action_for(Category::Person), Some(Action::Block));
    assert_eq!(applied.action_for(Category::Address), Some(Action::LogOnly));
    assert!(applied.controls.disabled_rules.contains("ner-address-cue"));
}

#[test]
fn default_is_log_only_everywhere() {
    let policy = PrivacyPolicy::default();
    assert_eq!(policy.mode, Mode::LogOnly);
    for category in [
        Category::Email,
        Category::Phone,
        Category::Nik,
        Category::Card,
        Category::Ip,
        Category::Person,
        Category::Address,
        Category::Credential,
    ] {
        assert_eq!(policy.action_for(category), Some(Action::LogOnly));
    }
}

#[test]
fn recommended_preset_matches_plan() {
    let policy = PrivacyPolicy::recommended();
    assert_eq!(policy.mode, Mode::LogOnly);
    assert_eq!(policy.action_for(Category::Credential), Some(Action::Block));
    for category in [
        Category::Nik,
        Category::Card,
        Category::Email,
        Category::Phone,
    ] {
        assert_eq!(policy.action_for(category), Some(Action::Redact));
    }
    assert_eq!(policy.action_for(Category::Ip), Some(Action::LogOnly));
    for category in [Category::Person, Category::Address] {
        assert_eq!(policy.action_for(category), Some(Action::LogOnly));
    }
}

#[test]
fn person_and_address_parse_round_trip_and_default_to_log_only() {
    let policy = PrivacyPolicy::from_value(&json!({
        "mode": "log_only",
        "categories": {"person": "redact", "address": "block"}
    }))
    .unwrap();
    assert_eq!(policy.action_for(Category::Person), Some(Action::Redact));
    assert_eq!(policy.action_for(Category::Address), Some(Action::Block));
    assert_eq!(policy.to_value()["categories"]["person"], "redact");
    assert_eq!(policy.to_value()["categories"]["address"], "block");
    assert_eq!(PrivacyPolicy::from_value(&policy.to_value()), Ok(policy));
    for (category, name, placeholder) in [
        (Category::Person, "person", "PERSON"),
        (Category::Address, "address", "ADDRESS"),
    ] {
        assert_eq!(category.as_str(), name);
        assert_eq!(category.placeholder_type(), placeholder);
        assert_eq!(
            PrivacyPolicy::default().action_for(category),
            Some(Action::LogOnly)
        );
    }
}

#[test]
fn redact_mode_parses_and_missing_category_follows_it() {
    let policy = PrivacyPolicy::from_value(
        &json!({"mode": "redact", "categories": {"credential": "block", "ip": "log_only"}}),
    )
    .unwrap();
    assert_eq!(policy.mode, Mode::Redact);
    assert_eq!(policy.action_for(Category::Email), Some(Action::Redact));
    assert_eq!(policy.action_for(Category::Credential), Some(Action::Block));
    assert_eq!(policy.action_for(Category::Ip), Some(Action::LogOnly));
    assert_eq!(PrivacyPolicy::from_value(&policy.to_value()), Ok(policy));
    let action =
        PrivacyPolicy::from_value(&json!({"mode": "log_only", "categories": {"nik": "redact"}}))
            .unwrap();
    assert_eq!(action.to_value()["categories"]["nik"], "redact");
}

#[test]
fn phase1_stored_policy_parses_unchanged() {
    let policy =
        PrivacyPolicy::from_value(&json!({"mode": "block", "categories": {"email": "log_only"}}))
            .unwrap();
    assert_eq!(policy.action_for(Category::Email), Some(Action::LogOnly));
    assert_eq!(policy.action_for(Category::Card), Some(Action::Block));
    assert_eq!(policy.action_for(Category::Person), Some(Action::Block));
    assert_eq!(policy.action_for(Category::Address), Some(Action::Block));
}

#[test]
fn person_and_address_custom_rules_and_key_override_parse() {
    use super::custom_rules::parse_rule;
    use super::key_override::{apply_key_override, validate_key_override};
    for category in ["person", "address"] {
        let rule = json!({
            "id": "example", "keywords": ["example"], "regex": "example",
            "category": category
        });
        assert_eq!(parse_rule(&rule).unwrap().category.as_str(), category);
        let override_value = json!({"categories": {(category): "redact"}});
        assert!(validate_key_override(&override_value).is_ok());
        let applied =
            apply_key_override(&PrivacyPolicy::default(), &override_value.to_string()).unwrap();
        let category = if category == "person" {
            Category::Person
        } else {
            Category::Address
        };
        assert_eq!(applied.action_for(category), Some(Action::Redact));
    }
}

#[test]
fn missing_key_gives_default() {
    assert_eq!(
        PrivacyPolicy::from_settings(&json!({"other": 1})),
        Ok(PrivacyPolicy::default())
    );
}

#[test]
fn off_overrides_categories() {
    let policy =
        PrivacyPolicy::from_value(&json!({"mode": "off", "categories": {"credential": "block"}}))
            .unwrap();
    assert_eq!(policy.action_for(Category::Credential), None);
}

#[test]
fn category_missing_from_map_falls_back_to_mode() {
    let mut policy = PrivacyPolicy::from_value(&json!({"mode": "block"})).unwrap();
    assert_eq!(policy.action_for(Category::Email), Some(Action::Block));
    policy.mode = Mode::LogOnly;
    assert_eq!(policy.action_for(Category::Email), Some(Action::LogOnly));
}

#[test]
fn value_round_trips() {
    let policy = PrivacyPolicy::recommended();
    assert_eq!(PrivacyPolicy::from_value(&policy.to_value()), Ok(policy));
}

#[test]
fn invalid_shapes_are_rejected() {
    for bad in [
        json!("block"),
        json!({"mode": "loud"}),
        json!({}),
        json!({"mode": "block", "extra": 1}),
        json!({"mode": "block", "categories": {"nope": "block"}}),
        json!({"mode": "block", "categories": {"email": "off"}}),
        json!({"mode": "block", "categories": []}),
    ] {
        assert!(PrivacyPolicy::from_value(&bad).is_err(), "{bad}");
        let patch = json!({"privacyFirewall": bad});
        assert!(validate_settings_patch(patch.as_object().unwrap()).is_err());
    }
}

#[test]
fn secret_category_parses_round_trips_and_is_in_the_preset() {
    let policy =
        PrivacyPolicy::from_value(&json!({"mode": "log_only", "categories": {"secret": "redact"}}))
            .unwrap();
    assert_eq!(policy.action_for(Category::Secret), Some(Action::Redact));
    assert_eq!(policy.to_value()["categories"]["secret"], "redact");
    assert_eq!(Category::Secret.as_str(), "secret");
    assert_eq!(Category::Secret.placeholder_type(), "SECRET");
    assert_eq!(
        PrivacyPolicy::recommended().action_for(Category::Secret),
        Some(Action::Redact)
    );
    assert_eq!(
        PrivacyPolicy::default().action_for(Category::Secret),
        Some(Action::LogOnly)
    );
}

#[test]
fn a_removed_ner_key_is_ignored_whatever_its_value_and_never_written_back() {
    use super::key_override::validate_key_override;
    for ner in [
        json!(null),
        json!(true),
        json!(7),
        json!("broken"),
        json!([]),
        json!({"enabled": "yes", "thresholds": {"person": 9}, "extra": 1}),
    ] {
        let stored = json!({"mode": "redact", "ner": ner});
        let (policy, skipped) = PrivacyPolicy::from_value_lenient(&stored).unwrap();
        assert!(skipped.is_empty(), "{stored}");
        assert!(
            PrivacyPolicy::from_value_checked(&stored).is_ok(),
            "{stored}"
        );
        let patch = json!({ "privacyFirewall": stored });
        assert!(validate_settings_patch(patch.as_object().unwrap()).is_ok());
        assert!(policy.to_value().get("ner").is_none(), "{stored}");
        // A key override never carried `ner`, and still cannot.
        assert!(validate_key_override(&json!({ "ner": ner })).is_err());
    }
    let extra = json!({"mode": "redact", "ner": {}, "extra": 1});
    assert!(PrivacyPolicy::from_value(&extra).is_err());
    assert!(PrivacyPolicy::from_value_lenient(&extra).is_err());
}
