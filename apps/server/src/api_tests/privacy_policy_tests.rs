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

    // Corrupt stored value: an error, never the default, plus one console warning per load.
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
    assert!(state.privacy_active().await.is_err());
    assert!(state.privacy_active().await.is_err());
    let policy_warnings = console_log()
        .snapshot()
        .iter()
        .filter(|e| {
            e.seq > last_seq
                && e.source == "privacy"
                && e.message.starts_with("privacy policy setting is invalid")
        })
        .count();
    assert_eq!(policy_warnings, 2);
}

fn good_rule(id: &str) -> serde_json::Value {
    serde_json::json!({
        "id": id,
        "keywords": ["acme"],
        "regex": "ACME-[0-9]{4}",
        "category": "secret",
        "enabled": true
    })
}

#[tokio::test]
async fn custom_rules_patch_validation_round_trip_and_corrupt_rule_is_skipped() {
    let root = temp_test_dir("privacy-custom-rules");
    let db = Arc::new(Database::open(&root).await.unwrap());
    let keys: Arc<dyn ExternalKeyProvider> =
        Arc::new(InMemoryKeyProvider::single(1, [43; 32]).unwrap());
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
    let patch = |rules: serde_json::Value| {
        let body = serde_json::json!({"privacyFirewall": {
            "mode": "redact",
            "categories": {"secret": "redact"},
            "customRules": rules
        }})
        .to_string();
        authed_request(Method::PATCH, "/api/settings", &cookie, &csrf, &body)
    };

    // Valid rules are accepted, visible in the cache and in GET.
    let ok = router
        .clone()
        .oneshot(patch(serde_json::json!([good_rule("acme-key")])))
        .await
        .unwrap();
    assert_eq!(ok.status(), StatusCode::OK);
    assert_eq!(state.privacy_policy().await.custom_rules.len(), 1);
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
    assert_eq!(body["privacyFirewall"]["customRules"][0]["id"], "acme-key");

    // Each invalid case is a 400 that names the rule id and never echoes the rule text.
    let mut cases: Vec<serde_json::Value> = Vec::new();
    let mut add = |change: &dyn Fn(&mut serde_json::Value)| {
        let mut rule = good_rule("bad-rule");
        change(&mut rule);
        cases.push(serde_json::json!([rule]));
    };
    add(&|r| r["keywords"] = serde_json::json!([]));
    add(&|r| r["keywords"] = serde_json::json!(["ab"]));
    add(&|r| r["regex"] = serde_json::json!("(leaky-pattern"));
    add(&|r| r["category"] = serde_json::json!("passport"));
    cases.push(serde_json::json!([
        good_rule("bad-rule"),
        good_rule("bad-rule")
    ]));
    for rules in cases {
        let res = router.clone().oneshot(patch(rules)).await.unwrap();
        assert_eq!(res.status(), StatusCode::BAD_REQUEST);
        let body = response_json(res).await;
        assert_eq!(body["ruleId"], "bad-rule");
        assert!(!body.to_string().contains("leaky-pattern"));
    }
    let too_many: Vec<serde_json::Value> = (0..51).map(|i| good_rule(&format!("r-{i}"))).collect();
    let res = router
        .clone()
        .oneshot(patch(serde_json::Value::Array(too_many)))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);
    // The rejected patches changed nothing.
    assert_eq!(state.privacy_policy().await.custom_rules.len(), 1);

    // A corrupt stored rule is skipped with a warning (no value text); the policy stays.
    let last_seq = console_log()
        .snapshot()
        .iter()
        .map(|e| e.seq)
        .max()
        .unwrap_or(0);
    let stored = serde_json::json!({
        "mode": "block",
        "categories": {"email": "block"},
        "customRules": [
            good_rule("still-good"),
            {"id": "corrupt", "keywords": ["acme"], "regex": "(secret-regex-text", "category": "secret"}
        ]
    })
    .to_string();
    sqlx::query(
        "UPDATE settings SET data = json_set(data, '$.privacyFirewall', json(?)) WHERE id = 1",
    )
    .bind(&stored)
    .execute(&db.pool)
    .await
    .unwrap();
    state.invalidate_privacy_policy();
    let policy = state.privacy_policy().await;
    assert_eq!(policy.mode, Mode::Block);
    assert_eq!(policy.action_for(Category::Email), Some(Action::Block));
    assert_eq!(policy.custom_rules.len(), 1);
    assert_eq!(policy.custom_rules[0].id, "still-good");
    let warnings: Vec<String> = console_log()
        .snapshot()
        .iter()
        .filter(|e| e.seq > last_seq && e.source == "privacy" && e.message.contains("corrupt"))
        .map(|e| e.message.clone())
        .collect();
    assert_eq!(warnings.len(), 1);
    assert!(!warnings[0].contains("secret-regex-text"));
}

#[tokio::test]
async fn backup_with_a_legacy_ner_policy_imports_and_loads() {
    let root = temp_test_dir("privacy-legacy-backup");
    let db = Arc::new(Database::open(&root).await.unwrap());
    let keys: Arc<dyn ExternalKeyProvider> =
        Arc::new(InMemoryKeyProvider::single(1, [44; 32]).unwrap());
    db.migrate(keys.as_ref()).await.unwrap();
    let (_, state) = production_router_and_state_for_test(
        Some(auth_config(CookieTransport::LoopbackHttp)),
        Some(db.clone()),
        Some(keys.clone()),
        Arc::new(ManualClock::new(1_735_689_600)),
    );
    let patch = serde_json::json!({
        "privacyFirewall": crate::features::privacy::policy_tests::legacy_ner_policy()
    });
    db.patch_settings(patch.as_object().unwrap()).await.unwrap();
    let backup = db.export_database(keys.as_ref()).await.unwrap();
    assert!(backup["settings"]["privacyFirewall"]["ner"].is_object());
    let reset = serde_json::json!({"privacyFirewall": {"mode": "off"}});
    db.patch_settings(reset.as_object().unwrap()).await.unwrap();

    db.import_database(keys.as_ref(), &backup).await.unwrap();
    state.invalidate_privacy_policy();

    let policy = state.privacy_policy().await;
    assert_eq!(policy.mode, Mode::LogOnly);
    assert_eq!(policy.action_for(Category::Address), Some(Action::Redact));
    assert_eq!(policy.custom_rules.len(), 1);

    db.close().await;
    let _ = std::fs::remove_dir_all(&root);
}

#[tokio::test]
async fn a_broken_ner_value_never_blocks_the_policy_and_the_ner_api_is_gone() {
    let root = temp_test_dir("privacy-broken-ner");
    let db = Arc::new(Database::open(&root).await.unwrap());
    let keys: Arc<dyn ExternalKeyProvider> =
        Arc::new(InMemoryKeyProvider::single(1, [44; 32]).unwrap());
    db.migrate(keys.as_ref()).await.unwrap();
    let (router, state) = production_router_and_state_for_test(
        Some(auth_config(CookieTransport::LoopbackHttp)),
        Some(db.clone()),
        Some(keys.clone()),
        Arc::new(ManualClock::new(1_735_689_600)),
    );
    let router = router.layer(axum::extract::connect_info::MockConnectInfo(
        "127.0.0.1:4321".parse::<std::net::SocketAddr>().unwrap(),
    ));
    let cookie = cookie_from(&login(&router, PASSWORD).await);
    let csrf = csrf_for(&router, &cookie).await;
    let send = |method: Method, uri: &str, body: &str| {
        let request = authed_request(method, uri, &cookie, &csrf, body);
        router.clone().oneshot(request)
    };

    let body = r#"{"privacyFirewall":{"mode":"block","ner":"broken"}}"#;
    let patched = send(Method::PATCH, "/api/settings", body).await.unwrap();
    assert_eq!(patched.status(), StatusCode::OK);
    assert_eq!(state.privacy_policy().await.mode, Mode::Block);

    // The same value through a backup import.
    let backup = db.export_database(keys.as_ref()).await.unwrap();
    db.import_database(keys.as_ref(), &backup).await.unwrap();
    state.invalidate_privacy_policy();
    assert_eq!(state.privacy_policy().await.mode, Mode::Block);

    // A preview with unsaved rules builds on the same stored policy.
    let body = r#"{"text":"mail a.b@corp-test.id","rules":[]}"#;
    let scan = send(Method::POST, "/api/privacy/scan", body).await.unwrap();
    assert_eq!(scan.status(), StatusCode::OK);
    let scan = response_json(scan).await;
    assert_eq!(scan["counts"]["total"], 1);
    assert!(scan.get("nerPartial").is_none());

    for method in [Method::GET, Method::POST, Method::DELETE] {
        let gone = send(method, "/api/privacy/ner", "").await.unwrap();
        assert_eq!(gone.status(), StatusCode::NOT_FOUND);
    }
    db.close().await;
    let _ = std::fs::remove_dir_all(&root);
}
