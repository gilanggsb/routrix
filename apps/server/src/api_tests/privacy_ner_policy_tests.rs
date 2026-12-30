//! The `ner` setting of the global policy: PATCH, validation, GET round trip, no per-key value.

use std::sync::Arc;

use axum::http::{Method, StatusCode};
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
    features::privacy::{key_override::validate_key_override, types::Category},
    keys::{ExternalKeyProvider, InMemoryKeyProvider},
};

#[tokio::test]
async fn ner_setting_patches_validates_round_trips_and_defaults_off() {
    let root = temp_test_dir("privacy-ner-policy");
    let db = Arc::new(Database::open(&root).await.unwrap());
    let keys: Arc<dyn ExternalKeyProvider> =
        Arc::new(InMemoryKeyProvider::single(1, [44; 32]).unwrap());
    db.migrate(keys.as_ref()).await.unwrap();
    let (router, state) = production_router_and_state_for_test(
        Some(auth_config(CookieTransport::LoopbackHttp)),
        Some(db.clone()),
        Some(keys),
        Arc::new(ManualClock::new(1_735_689_600)),
    );
    let router = router.layer(axum::extract::connect_info::MockConnectInfo(
        "127.0.0.1:4321".parse::<std::net::SocketAddr>().unwrap(),
    ));
    let cookie = cookie_from(&login(&router, PASSWORD).await);
    let csrf = csrf_for(&router, &cookie).await;
    let patch = |body: Value| {
        authed_request(
            Method::PATCH,
            "/api/settings",
            &cookie,
            &csrf,
            &body.to_string(),
        )
    };

    // An old policy without `ner` is off, with the default thresholds.
    let old = router
        .clone()
        .oneshot(patch(json!({"privacyFirewall": {"mode": "redact"}})))
        .await
        .unwrap();
    assert_eq!(old.status(), StatusCode::OK);
    let policy = state.privacy_policy().await;
    assert!(!policy.ner.enabled);
    assert_eq!(policy.ner.thresholds.person(), 0.5);
    assert_eq!(policy.ner.thresholds.address(), 0.3);
    let text = "Kirim ke Jl. Melati No. 5, RT 03/RW 07 hari ini";
    // The address cues do not need NER, so they are on even now.
    let off_hits = state.privacy_active().await.unwrap().rules.scan_text(text);
    assert_eq!(off_hits.len(), 1);
    assert_eq!(off_hits[0].category, Category::Address);

    // On, with one threshold changed: applied at once, and the address cues still report once.
    let on = json!({"privacyFirewall": {"mode": "redact", "ner": {"enabled": true, "thresholds": {"address": 0.2}}}});
    assert_eq!(
        router.clone().oneshot(patch(on)).await.unwrap().status(),
        StatusCode::OK
    );
    let policy = state.privacy_policy().await;
    assert!(policy.ner.enabled);
    assert_eq!(policy.ner.thresholds.person(), 0.5);
    assert_eq!(policy.ner.thresholds.address(), 0.2);
    let rules = state.privacy_active().await.unwrap().rules.clone();
    let hits = rules.scan_text(text);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].category, Category::Address);
    // No model is installed in a test: the model detector is absent, so scans do not run it.
    assert!(!rules.runs_inference());

    // GET returns what was stored.
    let get = axum::http::Request::builder()
        .uri("/api/settings")
        .header("cookie", &cookie)
        .body(axum::body::Body::empty())
        .unwrap();
    let body = response_json(router.clone().oneshot(get).await.unwrap()).await;
    assert_eq!(body["privacyFirewall"]["ner"]["enabled"], true);
    assert_eq!(body["privacyFirewall"]["ner"]["thresholds"]["address"], 0.2);

    // Bad values are 400 and the policy stays.
    for bad in [
        json!({"enabled": "yes"}),
        json!({"enabled": true, "thresholds": {"person": 2}}),
        json!({"enabled": true, "thresholds": {"person": 0.01}}),
        json!({"enabled": true, "extra": 1}),
    ] {
        let res = router
            .clone()
            .oneshot(patch(
                json!({"privacyFirewall": {"mode": "redact", "ner": bad}}),
            ))
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::BAD_REQUEST);
    }
    assert!(state.privacy_policy().await.ner.enabled);

    // Not per key: an override cannot carry `ner`.
    assert!(validate_key_override(&json!({"ner": {"enabled": true}})).is_err());

    // Turning it off again keeps the cues.
    let off = json!({"privacyFirewall": {"mode": "redact", "ner": {"enabled": false}}});
    assert_eq!(
        router.clone().oneshot(patch(off)).await.unwrap().status(),
        StatusCode::OK
    );
    assert!(!state.privacy_policy().await.ner.enabled);
    assert_eq!(
        state
            .privacy_active()
            .await
            .unwrap()
            .rules
            .scan_text(text)
            .len(),
        1
    );
    db.close().await;
    let _ = std::fs::remove_dir_all(root);
}
