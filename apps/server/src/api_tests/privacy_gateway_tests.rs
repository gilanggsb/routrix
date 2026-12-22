//! Privacy firewall in the gateway: every mode must keep planted values out of the
//! database, the console log, and the block response. Assertions compare booleans and
//! counts only, so a failure never prints a planted value.

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{
        Method, Request, StatusCode,
        header::{AUTHORIZATION, CONTENT_TYPE},
    },
};
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, Row};
use tower::ServiceExt;

use crate::{
    db::{ApiKeyInput, Database, ProviderConnectionInput},
    shared::console_log::console_log,
};

use super::helpers::{
    PASSWORD, authed_request, cookie_from, csrf_for, localhost_entry, login,
    setup_outbound_db_router, spawn_http_script_server,
};

const EMAIL: &str = "planted.person@corp-test.id";
const NIK: &str = "3201011501900001";
const CARD: &str = "4111 1111 1111 1111";
const PROVIDER_SECRET: &str = "prov-secret-0123456789abcdef";

fn planted() -> [&'static str; 4] {
    [EMAIL, NIK, CARD, PROVIDER_SECRET]
}

fn user_text() -> String {
    format!("mail {EMAIL}, id {NIK}, pay {CARD}, key {PROVIDER_SECRET}")
}

async fn set_policy(db: &Database, policy: Value) {
    let patch = json!({ "privacyFirewall": policy });
    db.patch_settings(patch.as_object().unwrap()).await.unwrap();
}

async fn seed(db: &Database, keys: &dyn crate::keys::ExternalKeyProvider, port: u16) {
    seed_provider(db, keys, port, "openai").await;
}

async fn seed_provider(
    db: &Database,
    keys: &dyn crate::keys::ExternalKeyProvider,
    port: u16,
    provider: &str,
) {
    db.upsert_api_key(
        keys,
        &ApiKeyInput {
            id: "k-pub".to_owned(),
            plaintext_key: "sk-live-wire".to_owned(),
            name: "Wire Key".to_owned(),
            machine_id: None,
            is_active: true,
            created_at: "2026-12-10T00:00:00Z".to_owned(),
            access_restricted: false,
            access_allow: None,
        },
    )
    .await
    .unwrap();
    db.upsert_provider_connection(
        keys,
        &ProviderConnectionInput {
            id: "conn-rl".to_owned(),
            provider: provider.to_owned(),
            auth_type: "apikey".to_owned(),
            name: "RL".to_owned(),
            email: None,
            priority: 20,
            is_active: true,
            data: json!({ "baseUrl": format!("http://rl.example:{port}/v1"), "apiKey": PROVIDER_SECRET }),
            created_at: "2026-12-10T00:00:00Z".to_owned(),
            updated_at: "2026-12-10T00:00:00Z".to_owned(),
        },
    )
    .await
    .unwrap();
}

fn json_wire(payload: &str) -> String {
    format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
        payload.len()
    )
}

fn ok_json() -> String {
    json!({"id":"t","object":"chat.completion","model":"gpt-primary",
        "choices":[{"index":0,"message":{"role":"assistant","content":"ok"},"finish_reason":"stop"}],
        "usage":{"prompt_tokens":3,"completion_tokens":1,"total_tokens":4}})
    .to_string()
}

fn ok_sse() -> String {
    let payload = "data: {\"id\":\"t\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"ok\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n";
    format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
        payload.len()
    )
}

async fn send(router: &Router, stream: bool) -> (StatusCode, String) {
    let body = json!({
        "model": "openai/gpt-primary",
        "stream": stream,
        "messages": [{"role": "user", "content": user_text()}]
    });
    let response = router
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
    (status, String::from_utf8_lossy(&bytes).into_owned())
}

/// True when any cell of any table contains a planted value.
async fn db_contains_planted(db: &Database) -> bool {
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%'",
    )
    .fetch_all(&db.pool)
    .await
    .unwrap();
    for table in tables {
        let columns: Vec<String> =
            sqlx::query(AssertSqlSafe(format!("PRAGMA table_info(\"{table}\")")))
                .fetch_all(&db.pool)
                .await
                .unwrap()
                .iter()
                .map(|row| row.get::<String, _>("name"))
                .collect();
        for column in columns {
            let cells: Vec<Option<String>> = sqlx::query_scalar(AssertSqlSafe(format!(
                "SELECT CAST(\"{column}\" AS TEXT) FROM \"{table}\""
            )))
            .fetch_all(&db.pool)
            .await
            .unwrap();
            if cells
                .into_iter()
                .flatten()
                .any(|cell| planted().iter().any(|value| cell.contains(value)))
            {
                return true;
            }
        }
    }
    false
}

fn console_contains_planted() -> bool {
    console_log().snapshot().iter().any(|entry| {
        let text = serde_json::to_string(entry).unwrap_or_default();
        planted().iter().any(|value| text.contains(value))
    })
}

async fn details(db: &Database) -> Vec<(i64, Value)> {
    sqlx::query("SELECT status, data FROM requestDetails ORDER BY timestamp, id")
        .fetch_all(&db.pool)
        .await
        .unwrap()
        .iter()
        .map(|row| {
            let data: String = row.get("data");
            (row.get("status"), serde_json::from_str(&data).unwrap())
        })
        .collect()
}

struct Fixture {
    root: std::path::PathBuf,
    db: std::sync::Arc<Database>,
    router: Router,
    hits: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    server: tokio::task::JoinHandle<()>,
}

async fn fixture(name: &str, key_byte: u8, policy: Option<Value>, wire: String) -> Fixture {
    let (port, hits, server) = spawn_http_script_server(vec![wire]).await;
    let (root, db, keys, router) = setup_outbound_db_router(
        name,
        key_byte,
        1_765_325_000,
        "127.0.0.1:4315",
        vec![localhost_entry("rl.example")],
        vec![port],
    )
    .await;
    seed(&db, keys.as_ref(), port).await;
    if let Some(policy) = policy {
        set_policy(&db, policy).await;
    }
    Fixture {
        root,
        db,
        router,
        hits,
        server,
    }
}

async fn finish(f: Fixture) {
    f.server.abort();
    f.db.close().await;
    let _ = std::fs::remove_dir_all(f.root);
}

#[tokio::test]
async fn log_only_forwards_original_and_records_counts_only() {
    let f = fixture("privacy-log-only", 71, None, json_wire(&ok_json())).await;
    let (status, _) = send(&f.router, false).await;
    assert_eq!(status, StatusCode::OK);
    let upstream = f.hits.lock().unwrap().clone();
    assert_eq!(upstream.len(), 1);
    assert!(upstream[0].contains(EMAIL) && upstream[0].contains(NIK));

    let rows = details(&f.db).await;
    assert_eq!(rows.len(), 1);
    let privacy = &rows[0].1["privacy"];
    assert_eq!(privacy["mode"], "log_only");
    assert_eq!(privacy["blocked"], false);
    let findings = privacy["findings"].as_object().unwrap();
    assert!(findings.keys().any(|k| k.starts_with("email:")));
    assert!(findings.keys().any(|k| k.starts_with("nik:")));
    assert!(findings.keys().any(|k| k.starts_with("card:")));
    assert!(findings.keys().any(|k| k.starts_with("credential:")));
    assert!(privacy["scanMs"].is_number());
    assert!(!db_contains_planted(&f.db).await);
    assert!(!console_contains_planted());
    finish(f).await;
}

#[tokio::test]
async fn block_returns_400_with_types_and_never_calls_upstream() {
    let policy = json!({"mode": "block", "categories": {"email": "block", "credential": "block", "phone": "log_only", "nik": "log_only", "card": "log_only", "ip": "log_only"}});
    let f = fixture("privacy-block", 72, Some(policy), json_wire(&ok_json())).await;
    let (status, body) = send(&f.router, false).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let parsed: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(parsed["error"], "sensitive data blocked");
    assert_eq!(parsed["code"], "privacy_blocked");
    assert_eq!(parsed["types"], json!(["credential", "email"]));
    assert!(!planted().iter().any(|value| body.contains(value)));
    assert!(f.hits.lock().unwrap().is_empty());

    let rows = details(&f.db).await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].0, 400);
    assert_eq!(rows[0].1["privacy"]["blocked"], true);
    assert_eq!(rows[0].1["privacy"]["mode"], "block");
    assert!(!db_contains_planted(&f.db).await);
    assert!(!console_contains_planted());
    finish(f).await;
}

#[tokio::test]
async fn findings_only_in_log_only_categories_never_block() {
    let policy = json!({"mode": "block", "categories": {"credential": "block", "email": "log_only", "phone": "log_only", "nik": "log_only", "card": "log_only", "ip": "log_only"}});
    let f = fixture("privacy-partial", 73, Some(policy), json_wire(&ok_json())).await;
    let body = json!({
        "model": "openai/gpt-primary",
        "messages": [{"role": "user", "content": format!("mail {EMAIL} id {NIK}")}]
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
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(f.hits.lock().unwrap().len(), 1);
    let rows = details(&f.db).await;
    assert_eq!(rows[0].1["privacy"]["blocked"], false);
    assert!(!db_contains_planted(&f.db).await);
    finish(f).await;
}

#[tokio::test]
async fn off_mode_has_no_privacy_object() {
    let f = fixture(
        "privacy-off",
        74,
        Some(json!({"mode": "off"})),
        json_wire(&ok_json()),
    )
    .await;
    let (status, _) = send(&f.router, false).await;
    assert_eq!(status, StatusCode::OK);
    let rows = details(&f.db).await;
    assert_eq!(rows.len(), 1);
    assert!(rows[0].1.get("privacy").is_none());
    assert!(!db_contains_planted(&f.db).await);
    assert!(!console_contains_planted());
    finish(f).await;
}

#[tokio::test]
async fn stream_records_privacy_counts_without_values() {
    let f = fixture("privacy-stream", 75, None, ok_sse()).await;
    let (status, _) = send(&f.router, true).await;
    assert_eq!(status, StatusCode::OK);
    let mut rows = details(&f.db).await;
    for _ in 0..50 {
        if !rows.is_empty() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        rows = details(&f.db).await;
    }
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].1["privacy"]["mode"], "log_only");
    assert!(rows[0].1["privacy"]["findings"].as_object().unwrap().len() >= 3);
    assert!(!db_contains_planted(&f.db).await);
    assert!(!console_contains_planted());
    finish(f).await;
}

fn bad_request_wire(payload: &str) -> String {
    format!(
        "HTTP/1.1 400 Bad Request\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
        payload.len()
    )
}

async fn error_preview_body(f: &Fixture) -> String {
    let (status, _) = send(&f.router, false).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let rows = details(&f.db).await;
    assert_eq!(rows.len(), 1);
    let body = &rows[0].1["provider"]["response"]["body"];
    match body {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

#[tokio::test]
async fn upstream_error_echo_is_masked_in_the_stored_preview() {
    for (name, key_byte, policy) in [
        ("privacy-echo-log", 76u8, None),
        ("privacy-echo-off", 77u8, Some(json!({"mode": "off"}))),
    ] {
        let payload =
            json!({"error": {"message": format!("bad input: {EMAIL} {NIK} {PROVIDER_SECRET}")}})
                .to_string();
        let f = fixture(name, key_byte, policy, bad_request_wire(&payload)).await;
        let preview = error_preview_body(&f).await;
        assert!(preview.contains("[REDACTED:"));
        assert!(!planted().iter().any(|value| preview.contains(value)));
        assert!(!db_contains_planted(&f.db).await);
        assert!(!console_contains_planted());
        finish(f).await;
    }
}

async fn preview_for_payload(name: &str, payload: &str) -> String {
    let f = fixture(name, 78, None, bad_request_wire(payload)).await;
    let preview = error_preview_body(&f).await;
    assert!(!db_contains_planted(&f.db).await);
    finish(f).await;
    preview
}

#[tokio::test]
async fn value_split_by_the_preview_cut_is_not_stored_in_part() {
    // Cut exactly at, one byte into, and just past the email.
    let email_len = EMAIL.len();
    for start in [4095usize, 4096 - email_len, 4096 - email_len / 2, 4096] {
        let payload = format!("{} {EMAIL} {}", "x".repeat(start - 1), "y".repeat(200));
        let preview = preview_for_payload("privacy-echo-cut", &payload).await;
        assert!(preview.contains("…[truncated]"));
        assert!(!preview.contains("planted"));
        assert!(!preview.contains("corp-test"));
    }
}

#[tokio::test]
async fn multibyte_character_at_the_cut_keeps_valid_utf8() {
    let payload = format!("{}{}", "a".repeat(4095), "é".repeat(20));
    let preview = preview_for_payload("privacy-echo-utf8", &payload).await;
    let kept = preview
        .strip_suffix("…[truncated]")
        .expect("truncated marker");
    assert_eq!(kept.len(), 4095);
    assert!(kept.chars().all(|c| c == 'a'));
}

#[tokio::test]
async fn redaction_heavy_body_shows_no_partial_value_at_the_tail() {
    let email = format!("{}@corp-test.id", "planted".repeat(8));
    let payload = vec![email.as_str(); 400].join(" ");
    assert!(payload.len() > 12 * 1024);
    let preview = preview_for_payload("privacy-echo-heavy", &payload).await;
    assert!(preview.contains("…[truncated]"));
    assert!(preview.len() < 4096);
    assert!(preview.contains("[REDACTED:email]"));
    assert!(!preview.contains("planted"));
    assert!(!preview.contains("corp-test"));
    assert!(!preview.contains('@'));
}

#[tokio::test]
async fn read_cut_inside_a_value_stores_no_part_of_it() {
    // The read keeps 4096 + 8192 - 512 bytes. Place that cut inside an email
    // (one byte in, middle, one byte before the end) so the read_cut path decides.
    let email = format!("{}@corp-test.id", "planted".repeat(8));
    let len = email.len();
    let cut = 4096 + 8192 - 512;
    for inside in [1usize, len / 2, len - 1] {
        let k = 160usize;
        let prefix_len = cut - inside - 1 - k * (len + 1);
        let mut payload = format!("{} ", "z".repeat(prefix_len));
        payload.push_str(&vec![email.as_str(); 200].join(" "));
        let start = prefix_len + 1 + k * (len + 1);
        assert!(start < cut && cut < start + len);
        let preview = preview_for_payload("privacy-echo-readcut", &payload).await;
        assert!(preview.ends_with("…[truncated]"));
        assert!(preview.len() < 4096);
        assert!(!preview.contains("planted"));
        assert!(!preview.contains("corp-test"));
        assert!(!preview.contains('@'));
    }
}

#[tokio::test]
async fn inline_scan_panic_returns_500_and_records_no_values() {
    let f = fixture("privacy-panic", 79, None, json_wire(&ok_json())).await;
    let body = json!({
        "model": "openai/gpt-primary",
        "messages": [{"role": "user", "content": format!("__force_privacy_scan_panic__ {}", user_text())}]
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
    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    let text = String::from_utf8_lossy(&bytes);
    assert!(text.contains("privacy_internal_error"));
    assert!(!planted().iter().any(|value| text.contains(value)));
    assert!(f.hits.lock().unwrap().is_empty());
    let rows = details(&f.db).await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].0, 500);
    assert_eq!(rows[0].1["privacy"]["guardError"]["reason"], "scan_panic");
    assert_eq!(rows[0].1["privacy"]["guardError"]["stage"], "scan");
    assert!(!db_contains_planted(&f.db).await);
    assert!(!console_contains_planted());
    finish(f).await;
}

#[tokio::test]
async fn local_chat_without_api_key_id_follows_the_global_policy() {
    let policy = json!({"mode": "block", "categories": {"email": "block", "credential": "block", "phone": "log_only", "nik": "log_only", "card": "log_only", "ip": "log_only"}});
    let f = fixture("privacy-local", 80, Some(policy), json_wire(&ok_json())).await;
    let cookie = cookie_from(&login(&f.router, PASSWORD).await);
    let csrf = csrf_for(&f.router, &cookie).await;
    let body = json!({
        "model": "openai/gpt-primary",
        "stream": false,
        "messages": [{"role": "user", "content": user_text()}]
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
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    let parsed: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(parsed["code"], "privacy_blocked");
    assert!(f.hits.lock().unwrap().is_empty());
    assert!(!db_contains_planted(&f.db).await);
    assert!(!console_contains_planted());
    finish(f).await;
}

// ---- Redaction (phase 2, request side) ----

const GUARD_MARKER: &str = "__force_privacy_guard_failure__";

struct Reply {
    status: StatusCode,
    header: Option<String>,
    body: String,
}

/// Sends one chat request with `content` as the user text.
async fn send_text(router: &Router, stream: bool, content: &str) -> Reply {
    let body = json!({
        "model": "openai/gpt-primary",
        "stream": stream,
        "messages": [{"role": "user", "content": content}]
    });
    let response = router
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
    let header = response
        .headers()
        .get("x-routrix-privacy")
        .map(|v| v.to_str().unwrap().to_owned());
    let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    Reply {
        status,
        header,
        body: String::from_utf8_lossy(&bytes).into_owned(),
    }
}

/// The JSON body of the single captured upstream request. The headers carry the provider
/// key, so only the body is checked for planted values.
fn upstream_body(f: &Fixture) -> String {
    let hits = f.hits.lock().unwrap();
    assert_eq!(hits.len(), 1);
    hits[0]
        .split_once("\r\n\r\n")
        .map(|(_, body)| body.to_owned())
        .unwrap_or_default()
}

async fn wait_for_rows(f: &Fixture) -> Vec<(i64, Value)> {
    let mut rows = details(&f.db).await;
    for _ in 0..50 {
        if !rows.is_empty() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        rows = details(&f.db).await;
    }
    rows
}

fn redact_all() -> Value {
    json!({"mode": "redact"})
}

#[tokio::test]
async fn redact_sends_placeholders_upstream() {
    for (name, key_byte, stream, wire) in [
        ("privacy-redact-json", 81u8, false, json_wire(&ok_json())),
        ("privacy-redact-sse", 82u8, true, ok_sse()),
    ] {
        let f = fixture(name, key_byte, Some(redact_all()), wire).await;
        let reply = send_text(&f.router, stream, &user_text()).await;
        assert_eq!(reply.status, StatusCode::OK);
        let upstream = upstream_body(&f);
        assert!(!planted().iter().any(|value| upstream.contains(value)));
        for placeholder in ["<RTX_EMAIL_1>", "<RTX_NIK_1_0001>", "<RTX_CARD_1_1111>"] {
            assert!(upstream.contains(placeholder));
        }
        assert!(upstream.contains("<RTX_SECRET_1>"));
        let header = reply.header.expect("privacy header");
        assert!(header.starts_with("redacted=4;"));
        assert!(header.ends_with("restored=0;unresolved=0"));
        let rows = wait_for_rows(&f).await;
        assert_eq!(rows[0].1["privacy"]["redacted"], 4);
        assert!(rows[0].1["privacy"].get("guardError").is_none());
        assert!(!db_contains_planted(&f.db).await);
        assert!(!console_contains_planted());
        finish(f).await;
    }
}

#[tokio::test]
async fn guard_failure_returns_500_and_sends_nothing() {
    let f = fixture(
        "privacy-guard-500",
        83,
        Some(redact_all()),
        json_wire(&ok_json()),
    )
    .await;
    let reply = send_text(&f.router, false, &format!("{GUARD_MARKER} {}", user_text())).await;
    assert_eq!(reply.status, StatusCode::INTERNAL_SERVER_ERROR);
    let parsed: Value = serde_json::from_str(&reply.body).unwrap();
    assert_eq!(parsed["error"], "privacy check failed");
    assert_eq!(parsed["code"], "privacy_internal_error");
    assert!(
        parsed["requestId"]
            .as_str()
            .is_some_and(|id| !id.is_empty())
    );
    assert!(!planted().iter().any(|value| reply.body.contains(value)));
    assert!(f.hits.lock().unwrap().is_empty());

    let rows = details(&f.db).await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].0, 500);
    let error = &rows[0].1["privacy"]["guardError"];
    assert_eq!(error["stage"], "guard");
    assert_eq!(error["reason"], "roundtrip_mismatch");
    assert_eq!(error["field"], "messages[0].content");
    assert_eq!(rows[0].1["request"]["requestId"], parsed["requestId"]);
    assert!(!db_contains_planted(&f.db).await);
    assert!(!console_contains_planted());
    finish(f).await;
}

#[tokio::test]
async fn guard_failure_is_logged_without_values() {
    let f = fixture(
        "privacy-guard-log",
        84,
        Some(redact_all()),
        json_wire(&ok_json()),
    )
    .await;
    let reply = send_text(&f.router, false, &format!("{GUARD_MARKER} {}", user_text())).await;
    let parsed: Value = serde_json::from_str(&reply.body).unwrap();
    let request_id = parsed["requestId"].as_str().unwrap().to_owned();
    let lines: Vec<String> = console_log()
        .snapshot()
        .iter()
        .filter_map(|entry| serde_json::to_string(entry).ok())
        .filter(|line| line.contains(&request_id) && line.contains("privacy check failed"))
        .collect();
    assert_eq!(lines.len(), 1);
    for part in [
        "\"warn\"",
        "stage=guard",
        "reason=roundtrip_mismatch",
        "field=messages[0].content",
    ] {
        assert!(lines[0].contains(part));
    }
    assert!(!planted().iter().any(|value| lines[0].contains(value)));
    finish(f).await;
}

#[tokio::test]
async fn log_only_shadow_sends_original_and_records_result() {
    let f = fixture("privacy-shadow-ok", 85, None, json_wire(&ok_json())).await;
    let reply = send_text(&f.router, false, &user_text()).await;
    assert_eq!(reply.status, StatusCode::OK);
    let upstream = upstream_body(&f);
    assert!(upstream.contains(EMAIL) && upstream.contains(NIK) && upstream.contains(CARD));
    assert!(!upstream.contains("RTX_"));
    assert_eq!(
        reply.header.as_deref(),
        Some("redacted=0;restored=0;unresolved=0")
    );
    let rows = details(&f.db).await;
    assert_eq!(rows[0].1["privacy"]["shadow"], json!({"ok": true}));
    assert!(rows[0].1["privacy"].get("redacted").is_none());
    assert!(!db_contains_planted(&f.db).await);
    finish(f).await;

    // A shadow failure never rejects the request: the original is still sent, and the
    // failure is recorded and logged.
    let f = fixture("privacy-shadow-fail", 86, None, json_wire(&ok_json())).await;
    let reply = send_text(&f.router, false, &format!("{GUARD_MARKER} {}", user_text())).await;
    assert_eq!(reply.status, StatusCode::OK);
    assert!(upstream_body(&f).contains(EMAIL));
    let rows = details(&f.db).await;
    let shadow = &rows[0].1["privacy"]["shadow"];
    assert_eq!(shadow["ok"], false);
    assert_eq!(shadow["reason"], "roundtrip_mismatch");
    assert!(rows[0].1["privacy"].get("guardError").is_none());
    assert!(
        console_log()
            .snapshot()
            .iter()
            .filter_map(|entry| serde_json::to_string(entry).ok())
            .any(|line| line.contains("shadow redaction check failed")
                && line.contains("reason=roundtrip_mismatch"))
    );
    assert!(!db_contains_planted(&f.db).await);
    assert!(!console_contains_planted());
    finish(f).await;
}

#[tokio::test]
async fn log_only_categories_are_not_rewritten_and_no_hint_is_added() {
    let policy = json!({"mode": "redact", "categories": {"email": "log_only", "nik": "log_only", "card": "log_only", "credential": "log_only", "phone": "log_only", "ip": "log_only"}});
    let f = fixture(
        "privacy-redact-logonly-cats",
        87,
        Some(policy),
        json_wire(&ok_json()),
    )
    .await;
    let reply = send_text(&f.router, false, &user_text()).await;
    assert_eq!(reply.status, StatusCode::OK);
    let upstream = upstream_body(&f);
    assert!(upstream.contains(EMAIL));
    assert!(!upstream.contains("RTX_"));
    assert_eq!(
        reply.header.as_deref(),
        Some("redacted=0;restored=0;unresolved=0")
    );
    finish(f).await;
}

const PHONE: &str = "081234567890";
const IP: &str = "10.20.30.40";

fn personal_text() -> String {
    format!("mail {EMAIL}, id {NIK}, pay {CARD}, call {PHONE}, host {IP}")
}

#[tokio::test]
async fn recommended_preset_redacts_personal_data() {
    let f = fixture(
        "privacy-preset-redacts",
        91,
        Some(crate::features::privacy::policy::PrivacyPolicy::recommended().to_value()),
        json_wire(&ok_json()),
    )
    .await;
    let reply = send_text(&f.router, false, &personal_text()).await;
    assert_eq!(reply.status, StatusCode::OK);
    let upstream = upstream_body(&f);
    for value in [EMAIL, NIK, CARD, PHONE] {
        assert!(
            !upstream.contains(value),
            "a planted value reached upstream"
        );
    }
    assert!(upstream.contains(IP));
    let rows = wait_for_rows(&f).await;
    assert_eq!(rows[0].1["privacy"]["mode"], "log_only");
    assert_eq!(rows[0].1["privacy"]["redacted"], 4);
    assert!(rows[0].1["privacy"].get("shadow").is_none());
    finish(f).await;
}

#[tokio::test]
async fn log_only_category_only_runs_shadow() {
    let f = fixture("privacy-logonly-shadow", 92, None, json_wire(&ok_json())).await;
    let reply = send_text(&f.router, false, &personal_text()).await;
    assert_eq!(reply.status, StatusCode::OK);
    let upstream = upstream_body(&f);
    assert!(upstream.contains(EMAIL) && upstream.contains(IP));
    let rows = wait_for_rows(&f).await;
    assert_eq!(rows[0].1["privacy"]["shadow"], json!({"ok": true}));
    assert!(rows[0].1["privacy"].get("redacted").is_none());
    finish(f).await;
}

#[tokio::test]
async fn mixed_redact_and_log_only_redacts_only_redact_categories() {
    let policy = json!({"mode": "log_only", "categories": {"email": "redact"}});
    let f = fixture("privacy-mixed", 93, Some(policy), json_wire(&ok_json())).await;
    let reply = send_text(&f.router, false, &personal_text()).await;
    assert_eq!(reply.status, StatusCode::OK);
    let upstream = upstream_body(&f);
    assert!(!upstream.contains(EMAIL));
    assert!(upstream.contains(NIK) && upstream.contains(CARD) && upstream.contains(IP));
    let rows = wait_for_rows(&f).await;
    assert_eq!(rows[0].1["privacy"]["redacted"], 1);
    assert!(rows[0].1["privacy"].get("shadow").is_none());
    finish(f).await;
}

#[tokio::test]
async fn off_mode_sets_no_privacy_header() {
    let f = fixture(
        "privacy-off-header",
        88,
        Some(json!({"mode": "off"})),
        json_wire(&ok_json()),
    )
    .await;
    let reply = send_text(&f.router, false, &user_text()).await;
    assert_eq!(reply.status, StatusCode::OK);
    assert!(reply.header.is_none());
    assert!(upstream_body(&f).contains(EMAIL));
    finish(f).await;
}

#[tokio::test]
async fn block_still_wins_over_redact() {
    let policy =
        json!({"mode": "redact", "categories": {"credential": "block", "email": "redact"}});
    let f = fixture(
        "privacy-block-wins",
        89,
        Some(policy),
        json_wire(&ok_json()),
    )
    .await;
    let reply = send_text(&f.router, false, &user_text()).await;
    assert_eq!(reply.status, StatusCode::BAD_REQUEST);
    let parsed: Value = serde_json::from_str(&reply.body).unwrap();
    assert_eq!(parsed["code"], "privacy_blocked");
    assert!(f.hits.lock().unwrap().is_empty());
    let rows = details(&f.db).await;
    assert_eq!(rows[0].1["privacy"]["blocked"], true);
    assert!(rows[0].1["privacy"].get("redacted").is_none());
    assert!(!db_contains_planted(&f.db).await);
    finish(f).await;
}

#[tokio::test]
async fn local_chat_redacts_with_global_policy() {
    let f = fixture(
        "privacy-local-redact",
        90,
        Some(redact_all()),
        json_wire(&ok_json()),
    )
    .await;
    let cookie = cookie_from(&login(&f.router, PASSWORD).await);
    let csrf = csrf_for(&f.router, &cookie).await;
    let body = json!({
        "model": "openai/gpt-primary",
        "stream": false,
        "messages": [{"role": "user", "content": user_text()}]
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
    assert_eq!(response.status(), StatusCode::OK);
    let upstream = upstream_body(&f);
    assert!(!planted().iter().any(|value| upstream.contains(value)));
    assert!(upstream.contains("<RTX_EMAIL_1>"));
    assert!(!db_contains_planted(&f.db).await);
    finish(f).await;
}

// ---- Redaction (phase 2, non-streaming restore) ----

/// A scripted upstream answer in the provider's own format. The text and the tool call both
/// carry the email placeholder, and the tool argument value is wrapped in JSON quotes.
fn provider_answer(provider: &str) -> Value {
    match provider {
        "claude" => json!({"id":"m1","type":"message","role":"assistant","model":"gpt-primary",
            "content":[
                {"type":"text","text":"mail <RTX_EMAIL_1> done"},
                {"type":"tool_use","id":"tu1","name":"send","input":{"to":"<RTX_EMAIL_1>"}}],
            "stop_reason":"tool_use","usage":{"input_tokens":3,"output_tokens":1}}),
        "openai-responses" => {
            json!({"id":"r1","object":"response","model":"gpt-primary","status":"completed",
            "output":[
                {"type":"message","role":"assistant","content":[{"type":"output_text","text":"mail <RTX_EMAIL_1> done"}]},
                {"type":"function_call","call_id":"c1","name":"send","arguments":"{\"to\":\"<RTX_EMAIL_1>\"}"}],
            "usage":{"input_tokens":3,"output_tokens":1,"total_tokens":4}})
        }
        _ => json!({"id":"t","object":"chat.completion","model":"gpt-primary",
            "choices":[{"index":0,"finish_reason":"tool_calls","message":{"role":"assistant",
                "content":"mail <RTX_EMAIL_1> done",
                "tool_calls":[{"id":"c1","type":"function","function":{"name":"send","arguments":"{\"to\":\"<RTX_EMAIL_1>\"}"}}]}}],
            "usage":{"prompt_tokens":3,"completion_tokens":1,"total_tokens":4}}),
    }
}

/// Sends a non-streaming request to the endpoint of `client` format.
async fn send_client(router: &Router, client: &str, model: &str, text: &str) -> Reply {
    let (uri, body) = match client {
        "claude" => (
            "/v1/messages",
            json!({"model": model, "max_tokens": 64, "messages": [{"role": "user", "content": text}]}),
        ),
        "openai-responses" => ("/v1/responses", json!({"model": model, "input": text})),
        _ => (
            "/v1/chat/completions",
            json!({"model": model, "messages": [{"role": "user", "content": text}]}),
        ),
    };
    let response = router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri(uri)
                .header(AUTHORIZATION, "Bearer sk-live-wire")
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let header = response
        .headers()
        .get("x-routrix-privacy")
        .map(|v| v.to_str().unwrap().to_owned());
    let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    Reply {
        status,
        header,
        body: String::from_utf8_lossy(&bytes).into_owned(),
    }
}

/// The tool call argument object of a client format response: JSON text for OpenAI Chat
/// and Responses, an object for Claude.
fn tool_arguments(client: &str, body: &Value) -> Value {
    let text_or_object = |value: &Value| match value {
        Value::String(text) => serde_json::from_str(text).expect("tool arguments are valid JSON"),
        other => other.clone(),
    };
    match client {
        "claude" => text_or_object(&body["content"][1]["input"]),
        "openai-responses" => text_or_object(&body["output"][1]["arguments"]),
        _ => {
            text_or_object(&body["choices"][0]["message"]["tool_calls"][0]["function"]["arguments"])
        }
    }
}

fn answer_text(client: &str, body: &Value) -> String {
    match client {
        "claude" => body["content"][0]["text"].as_str(),
        "openai-responses" => body["output"][0]["content"][0]["text"].as_str(),
        _ => body["choices"][0]["message"]["content"].as_str(),
    }
    .unwrap_or_default()
    .to_owned()
}

#[tokio::test]
async fn restores_text_and_tool_args_for_each_client_format() {
    let formats = ["openai", "claude", "openai-responses"];
    let mut key_byte = 100u8;
    for client in formats {
        for provider in formats {
            key_byte += 1;
            let name = format!("privacy-restore-{client}-{provider}");
            let wire = json_wire(&provider_answer(provider).to_string());
            let (port, hits, server) = spawn_http_script_server(vec![wire]).await;
            let (root, db, keys, router) = setup_outbound_db_router(
                &name,
                key_byte,
                1_765_325_000,
                "127.0.0.1:4315",
                vec![localhost_entry("rl.example")],
                vec![port],
            )
            .await;
            seed_provider(&db, keys.as_ref(), port, provider).await;
            set_policy(&db, redact_all()).await;
            let f = Fixture {
                root,
                db,
                router,
                hits,
                server,
            };

            let model = format!("{provider}/gpt-primary");
            let reply = send_client(&f.router, client, &model, &format!("mail {EMAIL}")).await;
            let case = format!("{client} client, {provider} provider");
            assert_eq!(reply.status, StatusCode::OK, "{case}");
            assert!(!upstream_body(&f).contains(EMAIL), "{case}");

            let body: Value = serde_json::from_str(&reply.body).expect("json body");
            assert!(!reply.body.contains("RTX_"), "{case}: placeholder left");
            assert_eq!(
                answer_text(client, &body),
                format!("mail {EMAIL} done"),
                "{case}"
            );
            assert_eq!(
                tool_arguments(client, &body)["to"].as_str() == Some(EMAIL),
                true,
                "{case}: tool arguments"
            );
            assert_eq!(
                reply.header.as_deref(),
                Some("redacted=1;restored=2;unresolved=0"),
                "{case}"
            );
            let rows = wait_for_rows(&f).await;
            assert_eq!(rows[0].1["privacy"]["restore"]["restored"], 2, "{case}");
            assert_eq!(rows[0].1["privacy"]["restore"]["restoreInvalid"], 0);
            assert!(!db_contains_planted(&f.db).await, "{case}");
            finish(f).await;
        }
    }
}

#[tokio::test]
async fn invented_and_lowercase_placeholders_are_counted_not_restored() {
    let answer = json!({"id":"t","object":"chat.completion","model":"gpt-primary",
        "choices":[{"index":0,"finish_reason":"stop","message":{"role":"assistant",
            "content":"<RTX_EMAIL_1> <RTX_EMAIL_9> <rtx_email_1>"}}],
        "usage":{"prompt_tokens":3,"completion_tokens":1,"total_tokens":4}});
    let f = fixture(
        "privacy-restore-unresolved",
        120,
        Some(redact_all()),
        json_wire(&answer.to_string()),
    )
    .await;
    let reply = send_text(&f.router, false, &format!("mail {EMAIL}")).await;
    let body: Value = serde_json::from_str(&reply.body).unwrap();
    assert_eq!(
        body["choices"][0]["message"]["content"],
        format!("{EMAIL} <RTX_EMAIL_9> <rtx_email_1>")
    );
    assert_eq!(
        reply.header.as_deref(),
        Some("redacted=1;restored=1;unresolved=1")
    );
    let rows = wait_for_rows(&f).await;
    assert_eq!(rows[0].1["privacy"]["restore"]["nearMiss"], 1);
    finish(f).await;
}

#[tokio::test]
async fn log_only_response_is_not_touched_by_restore() {
    let f = fixture("privacy-restore-logonly", 121, None, json_wire(&ok_json())).await;
    let reply = send_text(&f.router, false, &user_text()).await;
    assert_eq!(
        reply.header.as_deref(),
        Some("redacted=0;restored=0;unresolved=0")
    );
    let rows = details(&f.db).await;
    assert!(rows[0].1["privacy"].get("restore").is_none());
    finish(f).await;
}

#[tokio::test]
async fn restore_invalid_keeps_placeholders_and_is_reported() {
    let answer = json!({"id":"t","object":"chat.completion","model":"gpt-primary",
        "choices":[{"index":0,"finish_reason":"tool_calls","message":{"role":"assistant",
            "content":"mail <RTX_EMAIL_1> done",
            "tool_calls":[{"id":"c1","type":"function","function":{"name":"send",
                "arguments":"{\"to\":\"<RTX_EMAIL_1>\",\"m\":\"__force_restore_invalid__\"}"}}]}}],
        "usage":{"prompt_tokens":3,"completion_tokens":1,"total_tokens":4}});
    let f = fixture(
        "privacy-restore-invalid",
        122,
        Some(redact_all()),
        json_wire(&answer.to_string()),
    )
    .await;
    let reply = send_text(&f.router, false, &format!("mail {EMAIL}")).await;
    assert_eq!(reply.status, StatusCode::OK);
    // Restored once, in `content`; the invalid tool arguments keep the placeholder.
    assert_eq!(
        reply.body.matches(EMAIL).count(),
        1,
        "value restored only in content"
    );
    let body: Value = serde_json::from_str(&reply.body).unwrap();
    let message = &body["choices"][0]["message"];
    assert_eq!(message["content"], format!("mail {EMAIL} done"));
    let arguments = message["tool_calls"][0]["function"]["arguments"]
        .as_str()
        .unwrap();
    assert!(arguments.contains("<RTX_EMAIL_1>"));
    assert!(!arguments.contains(EMAIL));
    assert_eq!(
        reply.header.as_deref(),
        Some("redacted=1;restored=1;unresolved=0;restore_invalid=1")
    );
    let rows = wait_for_rows(&f).await;
    assert_eq!(rows[0].1["privacy"]["restore"]["restoreInvalid"], 1);
    assert_eq!(rows[0].1["privacy"]["restore"]["restored"], 1);
    assert!(!db_contains_planted(&f.db).await);
    assert!(!console_contains_planted());
    finish(f).await;
}

// ---- Redaction (phase 2, streaming restore) ----

fn sse_wire(frames: &[(Option<&str>, Value)]) -> String {
    let mut payload = String::new();
    for (event, data) in frames {
        if let Some(event) = event {
            payload.push_str(&format!("event: {event}\n"));
        }
        payload.push_str(&format!("data: {data}\n\n"));
    }
    sse_payload_wire(&payload)
}

fn sse_payload_wire(payload: &str) -> String {
    format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
        payload.len()
    )
}

/// What the provider says: text and one tool call, each cut in the middle of the email
/// placeholder. `end` adds the closing frames (and `[DONE]` for OpenAI).
fn provider_stream(provider: &str, end: bool) -> String {
    const TEXT: [&str; 2] = ["mail <RTX_EM", "AIL_1> done"];
    const ARGS: [&str; 2] = ["{\"to\":\"<RT", "X_EMAIL_1>\"}"];
    match provider {
        "claude" => {
            let mut frames = vec![
                (
                    Some("message_start"),
                    json!({"type":"message_start","message":{"id":"m1","type":"message","role":"assistant","model":"gpt-primary","content":[],"usage":{"input_tokens":3,"output_tokens":0}}}),
                ),
                (
                    Some("content_block_start"),
                    json!({"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}),
                ),
                (
                    Some("content_block_delta"),
                    json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":TEXT[0]}}),
                ),
                (
                    Some("content_block_delta"),
                    json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":TEXT[1]}}),
                ),
                (
                    Some("content_block_stop"),
                    json!({"type":"content_block_stop","index":0}),
                ),
                (
                    Some("content_block_start"),
                    json!({"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"tu1","name":"send","input":{}}}),
                ),
                (
                    Some("content_block_delta"),
                    json!({"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":ARGS[0]}}),
                ),
                (
                    Some("content_block_delta"),
                    json!({"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":ARGS[1]}}),
                ),
                (
                    Some("content_block_stop"),
                    json!({"type":"content_block_stop","index":1}),
                ),
            ];
            if end {
                frames.push((Some("message_delta"), json!({"type":"message_delta","delta":{"stop_reason":"tool_use"},"usage":{"output_tokens":7}})));
                frames.push((Some("message_stop"), json!({"type":"message_stop"})));
            }
            sse_wire(&frames)
        }
        "openai-responses" => {
            let mut frames = vec![
                (
                    Some("response.created"),
                    json!({"type":"response.created","response":{"id":"r1","object":"response","model":"gpt-primary","status":"in_progress","output":[]}}),
                ),
                (
                    Some("response.output_item.added"),
                    json!({"type":"response.output_item.added","output_index":0,"item":{"type":"message","id":"i0","role":"assistant","content":[]}}),
                ),
                (
                    Some("response.output_text.delta"),
                    json!({"type":"response.output_text.delta","item_id":"i0","output_index":0,"content_index":0,"delta":TEXT[0]}),
                ),
                (
                    Some("response.output_text.delta"),
                    json!({"type":"response.output_text.delta","item_id":"i0","output_index":0,"content_index":0,"delta":TEXT[1]}),
                ),
                (
                    Some("response.output_text.done"),
                    json!({"type":"response.output_text.done","item_id":"i0","output_index":0,"content_index":0,"text":"mail <RTX_EMAIL_1> done"}),
                ),
                (
                    Some("response.output_item.added"),
                    json!({"type":"response.output_item.added","output_index":1,"item":{"type":"function_call","id":"i1","call_id":"c1","name":"send","arguments":""}}),
                ),
                (
                    Some("response.function_call_arguments.delta"),
                    json!({"type":"response.function_call_arguments.delta","item_id":"i1","output_index":1,"delta":ARGS[0]}),
                ),
                (
                    Some("response.function_call_arguments.delta"),
                    json!({"type":"response.function_call_arguments.delta","item_id":"i1","output_index":1,"delta":ARGS[1]}),
                ),
                (
                    Some("response.function_call_arguments.done"),
                    json!({"type":"response.function_call_arguments.done","item_id":"i1","output_index":1,"arguments":ARGS.concat()}),
                ),
            ];
            if end {
                frames.push((Some("response.completed"), json!({"type":"response.completed","response":{"id":"r1","object":"response","model":"gpt-primary","status":"completed","output":[
                    {"type":"message","role":"assistant","content":[{"type":"output_text","text":"mail <RTX_EMAIL_1> done"}]},
                    {"type":"function_call","call_id":"c1","name":"send","arguments":ARGS.concat()}],
                    "usage":{"input_tokens":3,"output_tokens":7,"total_tokens":10}}})));
            }
            sse_wire(&frames)
        }
        _ => {
            let chunk = |delta: Value, finish: Value| json!({"id":"t","object":"chat.completion.chunk","model":"gpt-primary","choices":[{"index":0,"delta":delta,"finish_reason":finish}]});
            let call = |args: &str, first: bool| {
                let mut call = json!({"index":0,"function":{"arguments":args}});
                if first {
                    call["id"] = json!("c1");
                    call["type"] = json!("function");
                    call["function"]["name"] = json!("send");
                }
                json!({"tool_calls":[call]})
            };
            let mut frames = vec![
                chunk(json!({"role":"assistant","content":TEXT[0]}), Value::Null),
                chunk(json!({"content":TEXT[1]}), Value::Null),
                chunk(call(ARGS[0], true), Value::Null),
                chunk(call(ARGS[1], false), Value::Null),
            ];
            if end {
                frames.push(chunk(json!({}), json!("tool_calls")));
                frames.push(json!({"id":"t","object":"chat.completion.chunk","model":"gpt-primary","choices":[],"usage":{"prompt_tokens":3,"completion_tokens":7,"total_tokens":10}}));
            }
            let mut payload = String::new();
            for data in &frames {
                payload.push_str(&format!("data: {data}\n\n"));
            }
            if end {
                payload.push_str("data: [DONE]\n\n");
            }
            sse_payload_wire(&payload)
        }
    }
}

/// Sends a streaming request to the endpoint of `client` format and reads the whole body.
async fn send_client_stream(router: &Router, client: &str, model: &str, text: &str) -> Reply {
    let (uri, mut body) = match client {
        "claude" => (
            "/v1/messages",
            json!({"model": model, "max_tokens": 64, "messages": [{"role": "user", "content": text}]}),
        ),
        "openai-responses" => ("/v1/responses", json!({"model": model, "input": text})),
        _ => (
            "/v1/chat/completions",
            json!({"model": model, "messages": [{"role": "user", "content": text}]}),
        ),
    };
    body["stream"] = json!(true);
    let response = router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri(uri)
                .header(AUTHORIZATION, "Bearer sk-live-wire")
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let header = response
        .headers()
        .get("x-routrix-privacy")
        .map(|v| v.to_str().unwrap().to_owned());
    let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    Reply {
        status,
        header,
        body: String::from_utf8_lossy(&bytes).into_owned(),
    }
}

fn sse_data_frames(body: &str) -> Vec<Value> {
    body.split("\n\n")
        .flat_map(|block| block.lines())
        .filter_map(|line| line.strip_prefix("data: "))
        .filter_map(|data| serde_json::from_str(data).ok())
        .collect()
}

/// Joins the text deltas and the tool argument deltas of a client format stream.
fn streamed_text_and_args(client: &str, body: &str) -> (String, String) {
    let (mut text, mut args) = (String::new(), String::new());
    for frame in sse_data_frames(body) {
        let push = |target: &mut String, value: &Value| {
            if let Some(part) = value.as_str() {
                target.push_str(part);
            }
        };
        match client {
            "claude" => {
                push(&mut text, &frame["delta"]["text"]);
                push(&mut args, &frame["delta"]["partial_json"]);
            }
            "openai-responses" => match frame["type"].as_str() {
                Some("response.output_text.delta") => push(&mut text, &frame["delta"]),
                Some("response.function_call_arguments.delta") => push(&mut args, &frame["delta"]),
                _ => {}
            },
            _ => {
                let delta = &frame["choices"][0]["delta"];
                push(&mut text, &delta["content"]);
                push(&mut args, &delta["tool_calls"][0]["function"]["arguments"]);
            }
        }
    }
    (text, args)
}

/// A fixture whose provider has the given format and answers with `wire`.
async fn provider_fixture(name: &str, key_byte: u8, provider: &str, wire: String) -> Fixture {
    let (port, hits, server) = spawn_http_script_server(vec![wire]).await;
    let (root, db, keys, router) = setup_outbound_db_router(
        name,
        key_byte,
        1_765_325_000,
        "127.0.0.1:4315",
        vec![localhost_entry("rl.example")],
        vec![port],
    )
    .await;
    seed_provider(&db, keys.as_ref(), port, provider).await;
    set_policy(&db, redact_all()).await;
    Fixture {
        root,
        db,
        router,
        hits,
        server,
    }
}

async fn usage_tokens(db: &Database) -> (i64, i64) {
    let row = sqlx::query("SELECT promptTokens, completionTokens FROM usageHistory")
        .fetch_one(&db.pool)
        .await
        .unwrap();
    (row.get("promptTokens"), row.get("completionTokens"))
}

/// The full-text events of a Responses stream carry the restored message and arguments,
/// because clients read the message from `output_item.done` or `response.completed`.
/// A Responses provider passes its own events through, so only a translated stream must have
/// all of them (`translated`).
fn assert_responses_full_text_events(case: &str, body: &str, translated: bool) {
    let want = format!("mail {EMAIL} done");
    let mut seen = Vec::new();
    for frame in sse_data_frames(body) {
        let kind = frame["type"].as_str().unwrap_or_default().to_owned();
        let message_text = |item: &Value| {
            (item["type"] == "message")
                .then(|| item["content"][0]["text"].as_str().map(str::to_owned))
        };
        match kind.as_str() {
            "response.output_text.done" => {
                assert!(
                    frame["text"].as_str() == Some(want.as_str()),
                    "{case}: {kind}"
                );
            }
            "response.content_part.done" => {
                assert!(
                    frame["part"]["text"].as_str() == Some(want.as_str()),
                    "{case}: {kind}"
                );
            }
            "response.output_item.done" => {
                if let Some(text) = message_text(&frame["item"]) {
                    assert!(text.as_deref() == Some(want.as_str()), "{case}: {kind}");
                } else {
                    let args: Value =
                        serde_json::from_str(frame["item"]["arguments"].as_str().unwrap_or(""))
                            .unwrap_or_else(|_| panic!("{case}: item arguments are not JSON"));
                    assert!(
                        args["to"].as_str() == Some(EMAIL),
                        "{case}: {kind} arguments"
                    );
                }
            }
            "response.completed" => {
                let output = frame["response"]["output"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default();
                let texts: Vec<_> = output.iter().filter_map(message_text).collect();
                assert_eq!(texts.len(), 1, "{case}: completed message");
                assert!(
                    texts[0].as_deref() == Some(want.as_str()),
                    "{case}: completed text"
                );
                let calls: Vec<_> = output
                    .iter()
                    .filter(|i| i["type"] == "function_call")
                    .collect();
                assert_eq!(calls.len(), 1, "{case}: completed calls");
                let args: Value =
                    serde_json::from_str(calls[0]["arguments"].as_str().unwrap_or("")).unwrap();
                assert!(
                    args["to"].as_str() == Some(EMAIL),
                    "{case}: completed arguments"
                );
            }
            _ => {}
        }
        seen.push(kind);
    }
    if translated {
        for kind in [
            "response.output_text.done",
            "response.content_part.done",
            "response.output_item.done",
            "response.completed",
        ] {
            assert!(seen.iter().any(|k| k == kind), "{case}: no {kind}");
        }
    }
}

/// One `: x-routrix-privacy` comment, with the final counts, right before the final frame.
fn assert_privacy_comment(case: &str, client: &str, body: &str) {
    const PREFIX: &str = ": x-routrix-privacy redacted=1;restored=";
    assert_eq!(body.matches(": x-routrix-privacy").count(), 1, "{case}");
    let start = body
        .find(PREFIX)
        .unwrap_or_else(|| panic!("{case}: no comment"));
    let end = start + body[start..].find("\n\n").expect("comment ends") + 2;
    assert!(
        body[start..end].ends_with(";unresolved=0\n\n"),
        "{case}: counts"
    );
    let restored: u64 = body[start + PREFIX.len()..end]
        .split(';')
        .next()
        .and_then(|n| n.parse().ok())
        .unwrap_or_else(|| panic!("{case}: restored count"));
    assert!(restored >= 2, "{case}: restored count too low");
    let final_frame = match client {
        "claude" => "event: message_stop\n",
        "openai-responses" => "event: response.completed\n",
        _ => "data: [DONE]\n",
    };
    assert!(
        body[end..].starts_with(final_frame),
        "{case}: comment is not right before the final frame"
    );
}

#[tokio::test]
async fn stream_restore_matrix() {
    let formats = ["openai", "claude", "openai-responses"];
    let mut key_byte = 130u8;
    for client in formats {
        for provider in formats {
            key_byte += 1;
            let case = format!("{client} client, {provider} provider");
            let f = provider_fixture(
                &format!("privacy-stream-{client}-{provider}"),
                key_byte,
                provider,
                provider_stream(provider, true),
            )
            .await;
            let model = format!("{provider}/gpt-primary");
            let reply =
                send_client_stream(&f.router, client, &model, &format!("mail {EMAIL}")).await;
            assert_eq!(reply.status, StatusCode::OK, "{case}");
            assert!(!upstream_body(&f).contains(EMAIL), "{case}");
            assert!(!reply.body.contains("RTX_"), "{case}: placeholder left");

            let (text, args) = streamed_text_and_args(client, &reply.body);
            assert!(text == format!("mail {EMAIL} done"), "{case}: text differs");
            let args: Value = serde_json::from_str(&args)
                .unwrap_or_else(|_| panic!("{case}: tool arguments are not valid JSON"));
            assert!(args["to"].as_str() == Some(EMAIL), "{case}: tool arguments");
            if client == "openai-responses" {
                assert_responses_full_text_events(&case, &reply.body, provider != client);
            }

            assert_privacy_comment(&case, client, &reply.body);

            // Headers went out before the first frame: only `redacted` is known there.
            let header = reply.header.as_deref().unwrap_or_default();
            assert!(header.starts_with("redacted=1;"), "{case}");
            let rows = wait_for_rows(&f).await;
            let restore = &rows[0].1["privacy"]["restore"];
            assert!(
                restore["restored"].as_u64().unwrap() >= 2,
                "{case}: restored"
            );
            assert_eq!(restore["unresolved"], 0, "{case}");
            assert_eq!(restore["unparsedFrames"], 0, "{case}");
            assert_eq!(usage_tokens(&f.db).await, (3, 7), "{case}: usage");
            assert!(!db_contains_planted(&f.db).await, "{case}");
            assert!(!console_contains_planted(), "{case}");
            finish(f).await;
        }
    }
}

#[tokio::test]
async fn usage_counts_unchanged_with_restore() {
    let mut tokens = Vec::new();
    for (name, key_byte, policy) in [
        ("privacy-stream-usage-redact", 150u8, Some(redact_all())),
        ("privacy-stream-usage-off", 151u8, None),
    ] {
        let f = fixture(name, key_byte, policy, provider_stream("openai", true)).await;
        let reply =
            send_client_stream(&f.router, "openai", "openai/gpt-primary", &user_text()).await;
        assert_eq!(reply.status, StatusCode::OK);
        wait_for_rows(&f).await;
        tokens.push(usage_tokens(&f.db).await);
        finish(f).await;
    }
    assert_eq!(tokens[0], (3, 7));
    assert_eq!(tokens[0], tokens[1]);
}

#[tokio::test]
async fn stream_without_done_releases_the_held_tail() {
    // The upstream cuts off in the middle of a possible placeholder and sends no `[DONE]`.
    let payload = "data: {\"id\":\"t\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"mail <RTX_EMAIL_1> and <RTX_EM\"}}]}\n\n";
    let f = fixture(
        "privacy-stream-no-done",
        152,
        Some(redact_all()),
        sse_payload_wire(payload),
    )
    .await;
    let reply = send_client_stream(
        &f.router,
        "openai",
        "openai/gpt-primary",
        &format!("mail {EMAIL}"),
    )
    .await;
    assert_eq!(reply.status, StatusCode::OK);
    let (text, _) = streamed_text_and_args("openai", &reply.body);
    assert!(text == format!("mail {EMAIL} and <RTX_EM"), "text differs");
    finish(f).await;
}

#[tokio::test]
async fn escaped_angle_brackets_in_tool_args_are_restored() {
    // Some providers write `\u003c` for `<` inside the JSON text of tool arguments.
    let chunk = |args: &str| {
        json!({"id":"t","choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"id":"c1","type":"function",
            "function":{"name":"send","arguments":args}}]}}]})
    };
    let payload = format!(
        "data: {}\n\ndata: {}\n\ndata: [DONE]\n\n",
        chunk("{\"to\":\"\\u003cRTX_EM"),
        chunk("AIL_1\\u003e\"}")
    );
    let f = fixture(
        "privacy-stream-escape",
        153,
        Some(redact_all()),
        sse_payload_wire(&payload),
    )
    .await;
    let reply = send_client_stream(
        &f.router,
        "openai",
        "openai/gpt-primary",
        &format!("mail {EMAIL}"),
    )
    .await;
    assert_eq!(reply.status, StatusCode::OK);
    assert!(!reply.body.contains("RTX_"));
    let (_, args) = streamed_text_and_args("openai", &reply.body);
    let args: Value = serde_json::from_str(&args).expect("tool arguments are valid JSON");
    assert!(args["to"].as_str() == Some(EMAIL));
    finish(f).await;
}

#[tokio::test]
async fn non_sse_upstream_is_restored_when_the_client_streams() {
    let f = provider_fixture(
        "privacy-stream-fake",
        154,
        "openai",
        json_wire(&provider_answer("openai").to_string()),
    )
    .await;
    let reply = send_client_stream(
        &f.router,
        "openai",
        "openai/gpt-primary",
        &format!("mail {EMAIL}"),
    )
    .await;
    assert_eq!(reply.status, StatusCode::OK);
    assert!(!reply.body.contains("RTX_"));
    let (text, args) = streamed_text_and_args("openai", &reply.body);
    assert!(text == format!("mail {EMAIL} done"), "text differs");
    let args: Value = serde_json::from_str(&args).expect("tool arguments are valid JSON");
    assert!(args["to"].as_str() == Some(EMAIL));
    finish(f).await;
}

/// Every table and the console, after streams of all formats, hold no planted value. The
/// matrix test scans after each case; this one adds the text-heavy planted set.
#[tokio::test]
async fn db_and_logs_hold_no_planted_value() {
    let f = fixture(
        "privacy-stream-scan",
        155,
        Some(redact_all()),
        provider_stream("openai", true),
    )
    .await;
    let reply = send_client_stream(&f.router, "openai", "openai/gpt-primary", &user_text()).await;
    assert_eq!(reply.status, StatusCode::OK);
    assert!(!upstream_body(&f).contains(NIK));
    wait_for_rows(&f).await;
    assert!(!db_contains_planted(&f.db).await);
    assert!(!console_contains_planted());
    finish(f).await;
}

/// Like `spawn_http_script_server`, but writes the answer in tiny TCP chunks so the SSE
/// parser sees `data:` lines and placeholders cut at arbitrary bytes.
async fn spawn_chunked_server(
    response: String,
    chunk: usize,
) -> (
    u16,
    std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    tokio::task::JoinHandle<()>,
) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let captured = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let seen = std::sync::Arc::clone(&captured);
    let handle = tokio::spawn(async move {
        let Ok((mut socket, _)) = listener.accept().await else {
            return;
        };
        let mut buf = [0u8; 4096];
        let n = socket.read(&mut buf).await.unwrap_or(0);
        seen.lock()
            .unwrap()
            .push(String::from_utf8_lossy(&buf[..n]).to_string());
        let _ = socket.set_nodelay(true);
        for part in response.as_bytes().chunks(chunk) {
            if socket.write_all(part).await.is_err() {
                return;
            }
            let _ = socket.flush().await;
            tokio::time::sleep(std::time::Duration::from_millis(1)).await;
        }
        let _ = socket.shutdown().await;
    });
    (port, captured, handle)
}

#[tokio::test]
async fn stream_restore_survives_tiny_tcp_chunks() {
    for (key_byte, chunk) in [(160u8, 1usize), (161, 3), (162, 7)] {
        let (port, hits, server) =
            spawn_chunked_server(provider_stream("openai", true), chunk).await;
        let (root, db, keys, router) = setup_outbound_db_router(
            &format!("privacy-stream-tcp-{chunk}"),
            key_byte,
            1_765_325_000,
            "127.0.0.1:4315",
            vec![localhost_entry("rl.example")],
            vec![port],
        )
        .await;
        seed_provider(&db, keys.as_ref(), port, "openai").await;
        set_policy(&db, redact_all()).await;
        let f = Fixture {
            root,
            db,
            router,
            hits,
            server,
        };
        let reply = send_client_stream(
            &f.router,
            "openai",
            "openai/gpt-primary",
            &format!("mail {EMAIL}"),
        )
        .await;
        assert_eq!(reply.status, StatusCode::OK, "chunk {chunk}");
        assert!(
            !reply.body.contains("RTX_"),
            "chunk {chunk}: placeholder left"
        );
        let (text, args) = streamed_text_and_args("openai", &reply.body);
        assert!(
            text == format!("mail {EMAIL} done"),
            "chunk {chunk}: text differs"
        );
        let args: Value = serde_json::from_str(&args)
            .unwrap_or_else(|_| panic!("chunk {chunk}: tool arguments are not valid JSON"));
        assert!(
            args["to"].as_str() == Some(EMAIL),
            "chunk {chunk}: tool arguments"
        );
        wait_for_rows(&f).await;
        assert_eq!(usage_tokens(&f.db).await, (3, 7), "chunk {chunk}: usage");
        assert!(!db_contains_planted(&f.db).await, "chunk {chunk}");
        finish(f).await;
    }
}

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
    let response = f
        .router
        .clone()
        .oneshot(authed_request(
            Method::PUT,
            "/api/providers/conn-other",
            &cookie,
            &csrf,
            &put.to_string(),
        ))
        .await
        .unwrap();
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
