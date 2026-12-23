use std::sync::Arc;

use axum::{Router, http::Method, http::StatusCode};
use serde_json::{Value, json};
use sqlx::Row;
use tower::ServiceExt;

use super::helpers::{
    PASSWORD, auth_config, authed_request, cookie_from, csrf_for, login, production_request,
    response_json, temp_test_dir,
};
use crate::{
    api::{ManualClock, production_router_and_state_for_test},
    auth::CookieTransport,
    db::Database,
    keys::{ExternalKeyProvider, InMemoryKeyProvider},
    shared::console_log::console_log,
};

const SCAN: &str = "/api/privacy/scan";

struct Fixture {
    db: Arc<Database>,
    router: Router,
    cookie: String,
    csrf: String,
}

async fn fixture(name: &str) -> Fixture {
    let root = temp_test_dir(name);
    let db = Arc::new(Database::open(&root).await.unwrap());
    let keys: Arc<dyn ExternalKeyProvider> =
        Arc::new(InMemoryKeyProvider::single(1, [43; 32]).unwrap());
    db.migrate(keys.as_ref()).await.unwrap();
    let (router, _state) = production_router_and_state_for_test(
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
    Fixture {
        db,
        router,
        cookie,
        csrf,
    }
}

impl Fixture {
    async fn scan(&self, body: &Value) -> (StatusCode, Value) {
        let response = self
            .router
            .clone()
            .oneshot(authed_request(
                Method::POST,
                SCAN,
                &self.cookie,
                &self.csrf,
                &body.to_string(),
            ))
            .await
            .unwrap();
        let status = response.status();
        (status, response_json(response).await)
    }
}

#[tokio::test]
async fn scan_requires_auth_and_csrf() {
    let f = fixture("privacy-scan-auth").await;
    let body = json!({"text": "a@b.co"}).to_string();
    let anonymous = f
        .router
        .clone()
        .oneshot(production_request(Method::POST, SCAN, &body))
        .await
        .unwrap();
    assert_eq!(anonymous.status(), StatusCode::UNAUTHORIZED);

    let mut no_csrf = production_request(Method::POST, SCAN, &body);
    no_csrf
        .headers_mut()
        .insert(axum::http::header::COOKIE, f.cookie.parse().unwrap());
    let rejected = f.router.clone().oneshot(no_csrf).await.unwrap();
    // Same answer as PATCH /api/settings without a CSRF token.
    assert_eq!(rejected.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn scan_reports_findings_with_utf16_offsets_and_counts() {
    let f = fixture("privacy-scan-ok").await;
    // The emoji is 2 UTF-16 units and 4 UTF-8 bytes, so byte and UTF-16 offsets differ.
    let text = "\u{1F600} mail john.doe@acme-corp.io now";
    let (status, body) = f.scan(&json!({"text": text})).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["offsets"], "utf16");
    let findings = body["findings"].as_array().unwrap();
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0]["category"], "email");
    assert_eq!(findings[0]["action"], "log_only");
    let units: Vec<u16> = text.encode_utf16().collect();
    let start = findings[0]["start"].as_u64().unwrap() as usize;
    let end = findings[0]["end"].as_u64().unwrap() as usize;
    assert_eq!(
        String::from_utf16(&units[start..end]).unwrap(),
        "john.doe@acme-corp.io"
    );
    assert_eq!(body["counts"]["total"], 1);
    assert_eq!(body["counts"]["byCategory"]["email"], 1);
}

#[tokio::test]
async fn scan_rejects_text_over_64_kb() {
    let f = fixture("privacy-scan-size").await;
    let (ok, _) = f.scan(&json!({"text": "a".repeat(64 * 1024)})).await;
    assert_eq!(ok, StatusCode::OK);
    let (status, body) = f.scan(&json!({"text": "a".repeat(64 * 1024 + 1)})).await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    assert!(!body.to_string().contains("aaaa"));
}

fn acme_rule() -> Value {
    json!([{
        "id": "acme",
        "keywords": ["acmeproj"],
        "regex": "acmeproj-[0-9]+",
        "category": "secret",
        "enabled": true
    }])
}

#[tokio::test]
async fn scan_applies_unsaved_rules_not_the_saved_ones() {
    let f = fixture("privacy-scan-unsaved").await;
    let text = "token acmeproj-12345 here";
    let (_, saved) = f.scan(&json!({"text": text})).await;
    assert_eq!(saved["counts"]["total"], 0);
    let (status, preview) = f.scan(&json!({"text": text, "rules": acme_rule()})).await;
    assert_eq!(status, StatusCode::OK);
    let findings = preview["findings"].as_array().unwrap();
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0]["ruleId"], "custom-acme");
    assert_eq!(findings[0]["category"], "secret");
    assert_eq!(findings[0]["start"], 6);
    assert_eq!(findings[0]["end"], 20);
    // The preview did not save anything.
    let (_, again) = f.scan(&json!({"text": text})).await;
    assert_eq!(again["counts"]["total"], 0);
}

#[tokio::test]
async fn scan_invalid_rule_is_400_without_echoing_input() {
    let f = fixture("privacy-scan-invalid").await;
    let rules = json!([{
        "id": "bad",
        "keywords": ["secretword"],
        "regex": "(unclosed",
        "category": "secret"
    }]);
    let (status, body) = f
        .scan(&json!({"text": "SENTINEL-TEXT-1", "rules": rules}))
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["ruleId"], "bad");
    let rendered = body.to_string();
    assert!(!rendered.contains("SENTINEL-TEXT-1"));
    assert!(!rendered.contains("unclosed"));
    assert!(!rendered.contains("secretword"));
    let (status, _) = f.scan(&json!({"text": "x", "rules": "nope"})).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn scan_text_is_not_stored_or_logged() {
    let f = fixture("privacy-scan-nolog").await;
    let text = "leak-check-7731 john.doe@acme-corp.io acmeproj-99";
    let (status, _) = f.scan(&json!({"text": text, "rules": acme_rule()})).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = f
        .scan(&json!({"text": text, "rules": [{"id": "Bad Id"}]}))
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let rows = sqlx::query("SELECT COUNT(*) AS n FROM requestDetails")
        .fetch_one(&f.db.pool)
        .await
        .unwrap();
    assert_eq!(rows.get::<i64, _>("n"), 0);
    let logged = console_log().snapshot().iter().any(|entry| {
        let rendered = serde_json::to_string(entry).unwrap_or_default();
        rendered.contains("leak-check-7731") || rendered.contains("john.doe@acme-corp.io")
    });
    assert!(!logged);
}

#[tokio::test]
async fn scan_flags_provider_secrets_until_the_connection_is_deleted() {
    let f = fixture("privacy-scan-known").await;
    let keys = InMemoryKeyProvider::single(1, [43; 32]).unwrap();
    f.db.upsert_provider_connection(
        &keys,
        &crate::db::ProviderConnectionInput {
            id: "conn-known".to_owned(),
            provider: "openai".to_owned(),
            auth_type: "apikey".to_owned(),
            name: "Known".to_owned(),
            email: None,
            priority: 1,
            is_active: true,
            data: json!({ "apiKey": "stored-secret-0123456789" }),
            created_at: "2026-12-10T00:00:00Z".to_owned(),
            updated_at: "2026-12-10T00:00:00Z".to_owned(),
        },
    )
    .await
    .unwrap();
    let body = json!({"text": "use stored-secret-0123456789 now"});
    let (status, found) = f.scan(&body).await;
    assert_eq!(status, StatusCode::OK);
    let items = found["findings"].as_array().unwrap();
    assert!(
        items
            .iter()
            .any(|i| i["ruleId"] == "routrix-known-credential" && i["category"] == "credential")
    );

    let response = f
        .router
        .clone()
        .oneshot(authed_request(
            Method::DELETE,
            "/api/providers/conn-known",
            &f.cookie,
            &f.csrf,
            "",
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let (_, after) = f.scan(&body).await;
    assert!(
        after["findings"]
            .as_array()
            .unwrap()
            .iter()
            .all(|i| i["ruleId"] != "routrix-known-credential")
    );
}

#[tokio::test]
async fn scan_catalog_hit_has_utf16_offsets_and_never_echoes_the_value() {
    let f = fixture("privacy-scan-catalog").await;
    let token = "ghp_Zk3Qw8Lm2Xv9Rt5Yb7Nc4Hd6Jf1Sg0Pa8UeK";
    // Emoji (2 UTF-16 units), accents and CJK sit before and after the token.
    let text = format!("\u{1F600}\u{e9}\u{4e2d} key {token}\u{e9}\u{1F600}");
    let (status, body) = f.scan(&json!({"text": text})).await;
    assert_eq!(status, StatusCode::OK);
    let found = body["findings"].as_array().unwrap();
    let hit = found.iter().find(|i| i["ruleId"] == "catalog-github-pat");
    let hit = hit.expect("catalog finding");
    assert_eq!(hit["category"], "secret");
    let units: Vec<u16> = text.encode_utf16().collect();
    let (start, end) = (hit["start"].as_u64().unwrap(), hit["end"].as_u64().unwrap());
    let slice = &units[start as usize..end as usize];
    assert_eq!(String::from_utf16(slice).unwrap(), token);
    assert!(!body.to_string().contains(token));
    let logged = console_log()
        .snapshot()
        .iter()
        .any(|entry| serde_json::to_string(entry).is_ok_and(|text| text.contains(token)));
    assert!(!logged);
    let rows = sqlx::query("SELECT COUNT(*) AS n FROM requestDetails")
        .fetch_one(&f.db.pool)
        .await
        .unwrap();
    assert_eq!(rows.get::<i64, _>("n"), 0);
}
