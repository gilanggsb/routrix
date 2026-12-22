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
    features::privacy::{
        policy::{Action, Mode, PrivacyPolicy},
        types::Category,
    },
    keys::{ExternalKeyProvider, InMemoryKeyProvider},
    shared::console_log::console_log,
};

#[tokio::test]
async fn privacy_policy_defaults_validates_patches_and_invalidates() {
    let root = temp_test_dir("privacy-policy");
    let db = Arc::new(Database::open(&root).await.unwrap());
    let keys: Arc<dyn ExternalKeyProvider> =
        Arc::new(InMemoryKeyProvider::single(1, [41; 32]).unwrap());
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
    let login_res = login(&router, PASSWORD).await;
    let cookie = cookie_from(&login_res);
    let csrf = csrf_for(&router, &cookie).await;

    // Missing key: default, cached.
    assert_eq!(*state.privacy_policy().await, PrivacyPolicy::default());

    // Unknown mode: 400, and the cache keeps serving the default.
    let bad = router
        .clone()
        .oneshot(authed_request(
            Method::PATCH,
            "/api/settings",
            &cookie,
            &csrf,
            r#"{"privacyFirewall":{"mode":"loud"}}"#,
        ))
        .await
        .unwrap();
    assert_eq!(bad.status(), StatusCode::BAD_REQUEST);
    assert_eq!(*state.privacy_policy().await, PrivacyPolicy::default());

    // Valid PATCH is visible without restart and in GET.
    let ok = router
        .clone()
        .oneshot(authed_request(
            Method::PATCH,
            "/api/settings",
            &cookie,
            &csrf,
            r#"{"privacyFirewall":{"mode":"block","categories":{"email":"log_only"}}}"#,
        ))
        .await
        .unwrap();
    assert_eq!(ok.status(), StatusCode::OK);
    let policy = state.privacy_policy().await;
    assert_eq!(policy.mode, Mode::Block);
    assert_eq!(policy.action_for(Category::Email), Some(Action::LogOnly));

    // Redact is accepted; an unknown action is still rejected.
    let redact = router
        .clone()
        .oneshot(authed_request(
            Method::PATCH,
            "/api/settings",
            &cookie,
            &csrf,
            r#"{"privacyFirewall":{"mode":"redact","categories":{"nik":"redact"}}}"#,
        ))
        .await
        .unwrap();
    assert_eq!(redact.status(), StatusCode::OK);
    let policy = state.privacy_policy().await;
    assert_eq!(policy.mode, Mode::Redact);
    assert_eq!(policy.action_for(Category::Nik), Some(Action::Redact));
    let unknown = router
        .clone()
        .oneshot(authed_request(
            Method::PATCH,
            "/api/settings",
            &cookie,
            &csrf,
            r#"{"privacyFirewall":{"mode":"block","categories":{"nik":"mask"}}}"#,
        ))
        .await
        .unwrap();
    assert_eq!(unknown.status(), StatusCode::BAD_REQUEST);
    assert_eq!(state.privacy_policy().await.mode, Mode::Redact);
    let restore = router
        .clone()
        .oneshot(authed_request(
            Method::PATCH,
            "/api/settings",
            &cookie,
            &csrf,
            r#"{"privacyFirewall":{"mode":"block","categories":{"email":"log_only"}}}"#,
        ))
        .await
        .unwrap();
    assert_eq!(restore.status(), StatusCode::OK);

    let get = router
        .clone()
        .oneshot(
            axum::http::Request::builder()
                .uri("/api/settings")
                .header("cookie", &cookie)
                .body(axum::body::Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let body = response_json(get).await;
    assert_eq!(body["privacyFirewall"]["mode"], "block");

    // Corrupt stored value: default plus one console warning per load.
    // The console log is global and shared with tests running in parallel,
    // so count only policy-load warnings written after this point.
    let last_seq = console_log()
        .snapshot()
        .iter()
        .map(|e| e.seq)
        .max()
        .unwrap_or(0);
    sqlx::query(
        "UPDATE settings SET data = json_set(data, '$.privacyFirewall', 'garbage') WHERE id = 1",
    )
    .execute(&db.pool)
    .await
    .unwrap();
    state.invalidate_privacy_policy();
    assert_eq!(*state.privacy_policy().await, PrivacyPolicy::default());
    assert_eq!(*state.privacy_policy().await, PrivacyPolicy::default());
    let policy_warnings = console_log()
        .snapshot()
        .iter()
        .filter(|e| {
            e.seq > last_seq
                && e.source == "privacy"
                && e.message.starts_with("privacy policy setting is invalid")
        })
        .count();
    assert_eq!(policy_warnings, 1);
}
