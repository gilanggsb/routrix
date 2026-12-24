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
/// Matches the catalog rule `github-pat`; not part of `user_text()`.
const CATALOG_SECRET: &str = "ghp_Zk3Qw8Lm2Xv9Rt5Yb7Nc4Hd6Jf1Sg0Pa8UeK";

fn planted() -> [&'static str; 5] {
    [EMAIL, NIK, CARD, PROVIDER_SECRET, CATALOG_SECRET]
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

fn bad_request_wire(payload: &str) -> String {
    format!(
        "HTTP/1.1 400 Bad Request\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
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

mod block_and_log_tests;
mod catalog_tests;
mod guard_failure_policy_tests;
mod key_policy_tests;
mod metadata_combo_tests;
mod ner_failure_tests;
mod preview_tests;
mod provider_streams;
mod request_fixtures;
mod request_redaction_preset_tests;
mod request_redaction_tests;
mod restore_nonstream_tests;
mod restore_stream_tests;
mod stream_fixtures;
