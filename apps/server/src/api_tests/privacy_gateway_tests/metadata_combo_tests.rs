//! Response metadata and combo/non-candidate privacy cases.

use super::request_fixtures::*;
use super::*;

#[tokio::test]
async fn non_stream_success_records_response_metadata() {
    let f = fixture("response-meta-json", 91, None, json_wire(&ok_json())).await;
    let (status, _) = send(&f.router, false).await;
    assert_eq!(status, StatusCode::OK);
    let rows = details(&f.db).await;
    let response = &rows[0].1["response"];
    assert_eq!(response["status"], 200);
    assert_eq!(response["stream"], false);
    assert_eq!(response["finishReason"], "stop");
    assert_eq!(
        response["usage"],
        json!({"prompt": 3, "completion": 1, "cached": 0})
    );
    assert!(response["latencyMs"].is_number());
    assert!(response["firstByteMs"].is_null());
    assert!(rows[0].1["provider"]["response"]["headers"].is_object());
    finish(f).await;
}

#[tokio::test]
async fn non_stream_without_finish_reason_or_usage_records_nulls() {
    let bare = json!({"id":"t","object":"chat.completion","model":"gpt-primary",
        "choices":[{"index":0,"message":{"role":"assistant","content":"ok"}}]})
    .to_string();
    let f = fixture("response-meta-bare", 92, None, json_wire(&bare)).await;
    let (status, _) = send(&f.router, false).await;
    assert_eq!(status, StatusCode::OK);
    let rows = details(&f.db).await;
    let response = &rows[0].1["response"];
    assert_eq!(response["status"], 200);
    assert!(response["finishReason"].is_null());
    assert!(response["usage"].is_null());
    finish(f).await;
}

#[tokio::test]
async fn stream_success_records_response_metadata() {
    let f = fixture("response-meta-stream", 93, None, ok_sse()).await;
    let (status, _) = send(&f.router, true).await;
    assert_eq!(status, StatusCode::OK);
    let rows = wait_for_rows(&f).await;
    let response = &rows[0].1["response"];
    assert_eq!(response["status"], 200);
    assert_eq!(response["stream"], true);
    assert_eq!(response["finishReason"], "stop");
    assert!(response["usage"].is_null());
    assert!(response["latencyMs"].is_number());
    assert!(response["firstByteMs"].is_number());
    finish(f).await;
}

#[tokio::test]
async fn upstream_error_records_response_metadata() {
    let f = fixture(
        "response-meta-error",
        94,
        None,
        bad_request_wire(r#"{"error":"nope"}"#),
    )
    .await;
    let (status, _) = send(&f.router, false).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let rows = details(&f.db).await;
    let response = &rows[0].1["response"];
    assert_eq!(response["status"], 400);
    assert_eq!(response["stream"], false);
    assert!(response["finishReason"].is_null() && response["usage"].is_null());
    assert!(!rows[0].1["provider"]["response"]["body"].is_null());
    finish(f).await;
}

#[tokio::test]
async fn privacy_block_records_response_metadata() {
    let policy = json!({"mode": "block", "categories": {"email": "block", "credential": "block", "phone": "log_only", "nik": "log_only", "card": "log_only", "ip": "log_only"}});
    let f = fixture(
        "response-meta-block",
        95,
        Some(policy),
        json_wire(&ok_json()),
    )
    .await;
    let (status, _) = send(&f.router, true).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let rows = details(&f.db).await;
    let response = &rows[0].1["response"];
    assert_eq!(response["status"], 400);
    assert_eq!(response["stream"], true);
    assert!(response["usage"].is_null() && response["firstByteMs"].is_null());
    finish(f).await;
}

/// A fallback combo whose members all use the connection that holds the planted secret.
async fn seed_combo(db: &Database) {
    db.upsert_combo(&crate::db::ComboInput {
        id: "combo-think".to_owned(),
        name: "Think".to_owned(),
        kind: "fallback".to_owned(),
        models: json!(["openai/gpt-primary", "openai/gpt-fast"]),
        created_at: "2026-12-10T00:00:00Z".to_owned(),
        updated_at: "2026-12-10T00:00:00Z".to_owned(),
    })
    .await
    .unwrap();
}

async fn combo_dashboard_block(name: &str, key_byte: u8, stream: bool, guard_failure: bool) {
    let policy = if guard_failure {
        redact_all()
    } else {
        json!({"mode": "block", "categories": {"email": "block", "credential": "block", "phone": "log_only", "nik": "log_only", "card": "log_only", "ip": "log_only"}})
    };
    let f = fixture(name, key_byte, Some(policy), json_wire(&ok_json())).await;
    seed_combo(&f.db).await;
    let cookie = cookie_from(&login(&f.router, PASSWORD).await);
    let csrf = csrf_for(&f.router, &cookie).await;
    let content = if guard_failure {
        format!("{GUARD_MARKER} {}", user_text())
    } else {
        format!("please use {PROVIDER_SECRET} for this")
    };
    let body = json!({
        "model": "Think",
        "apiKeyId": "k-pub",
        "stream": stream,
        "messages": [{"role": "user", "content": content}]
    });
    let response = f
        .router
        .clone()
        .oneshot(authed_request(
            Method::POST,
            "/api/dashboard/chat/completions",
            &cookie,
            &csrf,
            &body.to_string(),
        ))
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    let parsed: Value = serde_json::from_slice(&bytes).unwrap();
    if guard_failure {
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(parsed["code"], "privacy_internal_error");
    } else {
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(parsed["code"], "privacy_blocked");
    }
    assert!(f.hits.lock().unwrap().is_empty());
    assert_eq!(details(&f.db).await.len(), 1);
    finish(f).await;
}

#[tokio::test]
async fn combo_privacy_block_reaches_the_client_without_fallback() {
    combo_dashboard_block("combo-block-json", 96, false, false).await;
    combo_dashboard_block("combo-block-sse", 97, true, false).await;
}

#[tokio::test]
async fn combo_guard_failure_reaches_the_client_without_fallback() {
    combo_dashboard_block("combo-guard-json", 98, false, true).await;
    combo_dashboard_block("combo-guard-sse", 99, true, true).await;
}

const OTHER_SECRET: &str = "other-secret-fedcba9876543210";
const KNOWN_KEY: &str = "credential:routrix-known-credential";

/// An active connection of another provider: not a candidate of `openai/gpt-primary`.
async fn seed_non_candidate(db: &Database, keys: &dyn crate::keys::ExternalKeyProvider) {
    db.upsert_provider_connection(
        keys,
        &ProviderConnectionInput {
            id: "conn-other".to_owned(),
            provider: "anthropic".to_owned(),
            auth_type: "apikey".to_owned(),
            name: "Other".to_owned(),
            email: None,
            priority: 5,
            is_active: true,
            data: json!({ "baseUrl": "http://other.example:1/v1", "apiKey": OTHER_SECRET }),
            created_at: "2026-12-10T00:00:00Z".to_owned(),
            updated_at: "2026-12-10T00:00:00Z".to_owned(),
        },
    )
    .await
    .unwrap();
}

async fn send_other_secret(f: &Fixture) -> (StatusCode, Value) {
    let body = json!({
        "model": "openai/gpt-primary",
        "messages": [{"role": "user", "content": format!("use {OTHER_SECRET} here")}]
    });
    let response = f
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/v1/chat/completions")
                .header(AUTHORIZATION, "Bearer sk-live-wire")
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

#[tokio::test]
async fn secret_of_a_non_candidate_connection_is_blocked_then_forgotten_on_deactivate() {
    let policy = json!({"mode": "block", "categories": {"credential": "block"}});
    let f = fixture(
        "privacy-non-candidate",
        100,
        Some(policy),
        json_wire(&ok_json()),
    )
    .await;
    let keys = crate::keys::InMemoryKeyProvider::single(1, [100; 32]).unwrap();
    seed_non_candidate(&f.db, &keys).await;

    let (status, body) = send_other_secret(&f).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "privacy_blocked");
    assert!(f.hits.lock().unwrap().is_empty());
    let rows = details(&f.db).await;
    let findings = rows[0].1["privacy"]["findings"].as_object().unwrap();
    assert!(findings.keys().any(|k| k == KNOWN_KEY));

    // Deactivate through the API: the cached secrets must be dropped.
    let cookie = cookie_from(&login(&f.router, PASSWORD).await);
    let csrf = csrf_for(&f.router, &cookie).await;
    let put = json!({
        "provider": "anthropic", "authType": "apikey", "name": "Other", "isActive": false,
        "data": {}
    });
    let put_body = put.to_string();
    let mut request = authed_request(
        Method::PUT,
        "/api/providers/conn-other",
        &cookie,
        &csrf,
        &put_body,
    );
    // Dropping baseUrl moves the kept key to the provider default.
    request.headers_mut().insert(
        crate::shared::http::REAUTH_PASSWORD_HEADER,
        PASSWORD.parse().unwrap(),
    );
    let response = f.router.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);

    let _ = send_other_secret(&f).await;
    let mut rows = details(&f.db).await;
    for _ in 0..50 {
        if rows.len() >= 2 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        rows = details(&f.db).await;
    }
    assert_eq!(rows.len(), 2);
    let known_rows = rows
        .iter()
        .filter(|(_, row)| {
            row["privacy"]["findings"]
                .as_object()
                .is_some_and(|m| m.keys().any(|k| k == KNOWN_KEY))
        })
        .count();
    assert_eq!(known_rows, 1);
    finish(f).await;
}
