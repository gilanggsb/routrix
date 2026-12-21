use serde_json::json;

use super::policy::{Action, Mode, PrivacyPolicy, validate_settings_patch};
use super::types::Category;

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
        Category::Credential,
    ] {
        assert_eq!(policy.action_for(category), Some(Action::LogOnly));
    }
}

#[test]
fn recommended_blocks_only_credentials() {
    let policy = PrivacyPolicy::recommended();
    assert_eq!(policy.action_for(Category::Credential), Some(Action::Block));
    assert_eq!(policy.action_for(Category::Email), Some(Action::LogOnly));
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
    policy.categories.remove(&Category::Email);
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
