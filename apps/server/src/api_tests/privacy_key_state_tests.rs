//! Effective policy of a key at state level: no key, field inheritance, global changes.

use std::sync::Arc;

use serde_json::json;

use super::helpers::{auth_config, temp_test_dir};
use crate::{
    api::{ManualClock, production_router_and_state_for_test},
    auth::CookieTransport,
    db::{ApiKeyAccessRecord, Database},
    features::privacy::{
        policy::{Action, GuardFailure, Mode},
        types::Category,
    },
    keys::{ExternalKeyProvider, InMemoryKeyProvider},
};

fn record(policy: Option<&str>) -> ApiKeyAccessRecord {
    ApiKeyAccessRecord {
        id: "k-state".into(),
        name: "State".into(),
        is_active: true,
        access_restricted: false,
        access_allow: None,
        daily_token_limit: None,
        monthly_token_limit: None,
        lifetime_token_limit: None,
        rpm_limit: None,
        concurrent_limit: None,
        privacy_policy: policy.map(str::to_owned),
    }
}

#[tokio::test]
async fn no_key_uses_global_and_global_changes_reach_keys_with_an_override() {
    let root = temp_test_dir("privacy-key-state");
    let db = Arc::new(Database::open(&root).await.unwrap());
    let keys: Arc<dyn ExternalKeyProvider> =
        Arc::new(InMemoryKeyProvider::single(1, [43; 32]).unwrap());
    db.migrate(keys.as_ref()).await.unwrap();
    let (_router, state) = production_router_and_state_for_test(
        Some(auth_config(CookieTransport::LoopbackHttp)),
        Some(db.clone()),
        Some(keys),
        Arc::new(ManualClock::new(1_735_689_600)),
    );
    let set_global = |policy: serde_json::Value| {
        let db = db.clone();
        let state = state.clone();
        async move {
            let patch = json!({ "privacyFirewall": policy });
            db.patch_settings(patch.as_object().unwrap()).await.unwrap();
            state.invalidate_privacy_policy();
        }
    };
    set_global(json!({"mode": "block", "categories": {"email": "log_only"}})).await;

    // Local Chat and other requests without a key: the global policy.
    let none = state.privacy_active_for(None).await.unwrap();
    assert_eq!(none.policy.mode, Mode::Block);

    // The key sets mode and onGuardFailure only: it inherits the global categories.
    let key = record(Some(r#"{"mode":"redact","onGuardFailure":"fail_open"}"#));
    let first = state.privacy_active_for(Some(&key)).await.unwrap();
    assert_eq!(first.policy.mode, Mode::Redact);
    assert_eq!(first.policy.on_guard_failure, GuardFailure::FailOpen);
    assert_eq!(
        first.policy.action_for(Category::Email),
        Some(Action::LogOnly)
    );
    assert_eq!(
        first.policy.action_for(Category::Credential),
        Some(Action::Block)
    );

    // A global change shows on the next request for the same key text.
    set_global(json!({"mode": "block", "categories": {"email": "block"}})).await;
    let second = state.privacy_active_for(Some(&key)).await.unwrap();
    assert_eq!(
        second.policy.action_for(Category::Email),
        Some(Action::Block)
    );
    assert_eq!(second.policy.mode, Mode::Redact);
    // The same key without an override follows the global policy again.
    let plain = state.privacy_active_for(Some(&record(None))).await.unwrap();
    assert_eq!(plain.policy.mode, Mode::Block);
    db.close().await;
    let _ = std::fs::remove_dir_all(root);
}
