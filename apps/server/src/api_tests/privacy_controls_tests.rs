use std::sync::Arc;

use axum::http::{Method, StatusCode};
use tower::ServiceExt;

use super::helpers::{
    PASSWORD, auth_config, authed_request, cookie_from, csrf_for, login, response_json,
    temp_test_dir,
};
use crate::{
    api::{ManualClock, production_router_and_state_for_test},
    auth::CookieTransport,
    db::Database,
    keys::{ExternalKeyProvider, InMemoryKeyProvider},
};

#[tokio::test]
async fn controls_patch_round_trips_and_invalid_allowlist_is_a_field_error() {
    let root = temp_test_dir("privacy-controls");
    let db = Arc::new(Database::open(&root).await.unwrap());
    let keys: Arc<dyn ExternalKeyProvider> =
        Arc::new(InMemoryKeyProvider::single(1, [47; 32]).unwrap());
    db.migrate(keys.as_ref()).await.unwrap();
    let (router, state) = production_router_and_state_for_test(
        Some(auth_config(CookieTransport::LoopbackHttp)),
        Some(db),
        Some(keys),
        Arc::new(ManualClock::new(1_735_689_600)),
    );
    let router = router.layer(axum::extract::connect_info::MockConnectInfo(
        "127.0.0.1:4321".parse::<std::net::SocketAddr>().unwrap(),
    ));
    let cookie = cookie_from(&login(&router, PASSWORD).await);
    let csrf = csrf_for(&router, &cookie).await;
    let patch = |extra: serde_json::Value| {
        let mut policy = serde_json::json!({"mode": "redact"});
        policy
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        let body = serde_json::json!({ "privacyFirewall": policy }).to_string();
        authed_request(Method::PATCH, "/api/settings", &cookie, &csrf, &body)
    };

    let ok = router
        .clone()
        .oneshot(patch(serde_json::json!({
            "disabledRules": ["generic-api-key"],
            "allowlist": {"literals": ["a@b.id"], "regex": ["^sk-test-"]}
        })))
        .await
        .unwrap();
    assert_eq!(ok.status(), StatusCode::OK);
    let body = response_json(ok).await;
    assert_eq!(
        body["privacyFirewall"]["disabledRules"][0],
        "generic-api-key"
    );
    assert_eq!(
        body["privacyFirewall"]["allowlist"]["regex"][0],
        "^sk-test-"
    );
    assert_eq!(
        state.privacy_policy().await.controls.disabled_rules.len(),
        1
    );

    let bad = router
        .clone()
        .oneshot(patch(
            serde_json::json!({"allowlist": {"regex": ["(leaky"]}}),
        ))
        .await
        .unwrap();
    assert_eq!(bad.status(), StatusCode::BAD_REQUEST);
    let body = response_json(bad).await;
    assert_eq!(body["field"], "allowlist.regex");
    assert_eq!(body["reason"], "invalid regex");
    assert!(!body.to_string().contains("leaky"));
    assert_eq!(
        state.privacy_policy().await.controls.disabled_rules.len(),
        1
    );
}
