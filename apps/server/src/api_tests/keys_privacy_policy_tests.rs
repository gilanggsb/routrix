//! Keys API: the per-key `privacyPolicy` override (GET, PUT set and clear, 400 shape).

use std::sync::Arc;

use axum::{
    Router,
    http::{Method, StatusCode},
};
use serde_json::{Value, json};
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

async fn setup() -> (Router, String, String) {
    let root = temp_test_dir("keys-privacy-policy");
    let db = Arc::new(Database::open(&root).await.unwrap());
    let keys: Arc<dyn ExternalKeyProvider> =
        Arc::new(InMemoryKeyProvider::single(1, [44; 32]).unwrap());
    db.migrate(keys.as_ref()).await.unwrap();
    db.insert_api_key(
        keys.as_ref(),
        "k1",
        "sk-keys-privacy-policy-0123456789abcdef",
        "Key one",
        "2025-01-01T00:00:00Z",
    )
    .await
    .unwrap();
    let (router, _state) = production_router_and_state_for_test(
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
    (router, cookie, csrf)
}

async fn put(router: &Router, cookie: &str, csrf: &str, body: Value) -> (StatusCode, Value) {
    let res = router
        .clone()
        .oneshot(authed_request(
            Method::PUT,
            "/api/keys/k1",
            cookie,
            csrf,
            &body.to_string(),
        ))
        .await
        .unwrap();
    (res.status(), response_json(res).await)
}

async fn get_key(router: &Router, cookie: &str, csrf: &str) -> Value {
    let res = router
        .clone()
        .oneshot(authed_request(
            Method::GET,
            "/api/keys/k1",
            cookie,
            csrf,
            "",
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    response_json(res).await["apiKey"].clone()
}

#[tokio::test]
async fn policy_is_null_by_default_then_set_read_and_cleared() {
    let (router, cookie, csrf) = setup().await;
    assert_eq!(
        get_key(&router, &cookie, &csrf).await["privacyPolicy"],
        Value::Null
    );

    let policy = json!({
        "mode": "redact",
        "categories": {"email": "log_only"},
        "disabledRules": ["generic-api-key"],
        "ruleActions": {"github-pat": "block"},
        "onGuardFailure": "fail_open",
    });
    let (status, body) = put(&router, &cookie, &csrf, json!({"privacyPolicy": policy})).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["apiKey"]["privacyPolicy"], policy);
    assert_eq!(
        get_key(&router, &cookie, &csrf).await["privacyPolicy"],
        policy
    );

    // A PUT without the field keeps the override.
    let (status, _) = put(&router, &cookie, &csrf, json!({"name": "Renamed"})).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        get_key(&router, &cookie, &csrf).await["privacyPolicy"],
        policy
    );

    // null clears it.
    let (status, body) = put(&router, &cookie, &csrf, json!({"privacyPolicy": null})).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["apiKey"]["privacyPolicy"], Value::Null);
    assert_eq!(
        get_key(&router, &cookie, &csrf).await["privacyPolicy"],
        Value::Null
    );
}

#[tokio::test]
async fn invalid_policy_gives_the_privacy_400_shape_and_stores_nothing() {
    let (router, cookie, csrf) = setup().await;
    let secret = "sk-should-never-be-echoed-123456";
    let cases = [
        json!({"allowlist": {"literals": [secret]}}),
        json!({"customRules": []}),
        json!({"mode": "loud"}),
        json!({"categories": {"credential": "log_only"}}),
        json!({"ruleActions": {"a": "nope"}}),
        json!({"unknown": secret}),
    ];
    for policy in cases {
        let (status, body) = put(&router, &cookie, &csrf, json!({"privacyPolicy": policy})).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{policy}");
        assert_eq!(body["error"], "invalid privacy policy", "{policy}");
        assert!(body.get("ruleId").is_some() && body.get("field").is_some());
        assert!(body["reason"].is_string());
        assert!(!body.to_string().contains(secret));
    }
    // A non-object value is rejected too.
    let (status, _) = put(&router, &cookie, &csrf, json!({"privacyPolicy": "block"})).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(
        get_key(&router, &cookie, &csrf).await["privacyPolicy"],
        Value::Null
    );
}

#[tokio::test]
async fn unknown_key_is_not_found() {
    let (router, cookie, csrf) = setup().await;
    let res = router
        .clone()
        .oneshot(authed_request(
            Method::PUT,
            "/api/keys/missing",
            &cookie,
            &csrf,
            r#"{"privacyPolicy":{"mode":"block"}}"#,
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::NOT_FOUND);
}
