//! Dashboard chat usage tool: opt-in on the server, tool loop, round cap, fallback.

use std::sync::{Arc, Mutex};

use axum::{
    Router,
    body::to_bytes,
    http::{Method, StatusCode},
};
use serde_json::{Value, json};
use tower::ServiceExt;

use crate::{
    db::{Database, ProviderConnectionInput},
    routes,
};

use super::helpers::{
    PASSWORD, authed_request, cookie_from, csrf_for, localhost_entry, login,
    setup_outbound_db_router, spawn_http_script_server,
};

struct Fixture {
    root: std::path::PathBuf,
    db: Arc<Database>,
    router: Router,
    hits: Arc<Mutex<Vec<String>>>,
    server: tokio::task::JoinHandle<()>,
}

fn wire(status: &str, content_type: &str, payload: &str) -> String {
    format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
        payload.len()
    )
}

fn tool_call_wire(name: &str, args: &str) -> String {
    let payload = json!({"id": "u1", "object": "chat.completion", "model": "m",
        "choices": [{"index": 0, "finish_reason": "tool_calls", "message": {
            "role": "assistant", "content": "partial", "tool_calls": [
                {"id": "call_1", "type": "function", "function": {"name": name, "arguments": args}}
            ]}}],
        "usage": {"prompt_tokens": 5, "completion_tokens": 2}});
    wire("200 OK", "application/json", &payload.to_string())
}

fn final_wire(text: &str) -> String {
    let payload = json!({"id": "u2", "object": "chat.completion", "model": "m",
        "choices": [{"index": 0, "finish_reason": "stop",
            "message": {"role": "assistant", "content": text}}],
        "usage": {"prompt_tokens": 7, "completion_tokens": 3}});
    wire("200 OK", "application/json", &payload.to_string())
}

async fn fixture(name: &str, key_byte: u8, answers: Vec<String>, flag: bool) -> Fixture {
    let (port, hits, server) = spawn_http_script_server(answers).await;
    let (root, db, keys, router) = setup_outbound_db_router(
        name,
        key_byte,
        1_765_325_000,
        "127.0.0.1:4316",
        vec![localhost_entry("rl.example")],
        vec![port],
    )
    .await;
    db.upsert_provider_connection(
        keys.as_ref(),
        &ProviderConnectionInput {
            id: "conn-rl".to_owned(),
            provider: "openai".to_owned(),
            auth_type: "apikey".to_owned(),
            name: "RL".to_owned(),
            email: None,
            priority: 20,
            is_active: true,
            data: json!({"baseUrl": format!("http://rl.example:{port}/v1"), "apiKey": "up-key"}),
            created_at: "2026-12-10T00:00:00Z".to_owned(),
            updated_at: "2026-12-10T00:00:00Z".to_owned(),
        },
    )
    .await
    .unwrap();
    if flag {
        let patch = json!({"chatUsageAccess": true});
        db.patch_settings(patch.as_object().unwrap()).await.unwrap();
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

async fn chat(f: &Fixture, attach: Value, stream: bool) -> (StatusCode, String) {
    let cookie = cookie_from(&login(&f.router, PASSWORD).await);
    let csrf = csrf_for(&f.router, &cookie).await;
    let mut body = json!({
        "model": "openai/m",
        "stream": stream,
        "messages": [{"role": "user", "content": "how much did I spend?"}]
    });
    if !attach.is_null() {
        body["attachUsage"] = attach;
    }
    let response = f
        .router
        .clone()
        .oneshot(authed_request(
            Method::POST,
            routes::DASHBOARD_CHAT_COMPLETIONS,
            &cookie,
            &csrf,
            &body.to_string(),
        ))
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    (status, String::from_utf8_lossy(&bytes).into_owned())
}

fn hits(f: &Fixture) -> Vec<String> {
    f.hits.lock().unwrap().clone()
}

#[tokio::test]
async fn attach_usage_ignored_when_flag_off() {
    let f = fixture("usage-tool-off", 111, vec![final_wire("Plain.")], false).await;
    let (status, text) = chat(&f, json!(true), false).await;
    assert_eq!(status, StatusCode::OK);
    assert!(text.contains("Plain."));
    let sent = hits(&f);
    assert_eq!(sent.len(), 1);
    assert!(!sent[0].contains("usage_stats"), "tools must not be sent");
    assert!(!sent[0].contains("attachUsage"));
    finish(f).await;
}

#[tokio::test]
async fn attach_usage_is_never_forwarded_upstream() {
    let f = fixture("usage-tool-fwd", 112, vec![final_wire("Plain.")], true).await;
    let (status, _) = chat(&f, json!(false), false).await;
    assert_eq!(status, StatusCode::OK);
    let sent = hits(&f);
    assert!(!sent[0].contains("attachUsage"));
    assert!(!sent[0].contains("usage_stats"));
    finish(f).await;
}

#[tokio::test]
async fn tool_loop_executes_and_streams_final() {
    let answers = vec![
        tool_call_wire("usage_stats", r#"{"period":"all"}"#),
        final_wire("You spent nothing."),
    ];
    let f = fixture("usage-tool-loop", 113, answers, true).await;
    let (status, text) = chat(&f, json!(true), true).await;
    assert_eq!(status, StatusCode::OK);
    assert!(text.contains(r#""routrix":{"name":"usage_stats","status":"running","type":"tool"}"#));
    assert!(text.contains(r#""status":"done""#));
    assert!(text.contains("You spent nothing."));
    assert!(text.trim_end().ends_with("data: [DONE]"));
    let sent = hits(&f);
    assert_eq!(sent.len(), 2);
    assert!(sent[0].contains("usage_stats"), "first round carries tools");
    assert!(sent[1].contains("call_1"), "second round carries the tool result");
    finish(f).await;
}

#[tokio::test]
async fn tool_error_is_sent_to_model_and_chat_continues() {
    let answers = vec![tool_call_wire("drop_tables", "{}"), final_wire("Sorry.")];
    let f = fixture("usage-tool-err", 114, answers, true).await;
    let (status, text) = chat(&f, json!(true), true).await;
    assert_eq!(status, StatusCode::OK);
    assert!(text.contains(r#""status":"error""#));
    assert!(text.contains("Sorry."));
    assert!(hits(&f)[1].contains("unknown tool"));
    finish(f).await;
}

#[tokio::test]
async fn tool_loop_caps_rounds() {
    let mut answers: Vec<String> = (0..5)
        .map(|_| tool_call_wire("usage_stats", r#"{"period":"all"}"#))
        .collect();
    answers.push(final_wire("unused"));
    let f = fixture("usage-tool-cap", 115, answers, true).await;
    let (status, text) = chat(&f, json!(true), true).await;
    assert_eq!(status, StatusCode::OK);
    // 4 tool rounds, then one forced answer round.
    assert_eq!(hits(&f).len(), 5);
    assert!(text.contains("round limit"));
    assert!(hits(&f)[4].contains("Do not call more tools"));
    finish(f).await;
}

#[tokio::test]
async fn upstream_rejects_tools_falls_back() {
    let rejected = wire(
        "400 Bad Request",
        "application/json",
        r#"{"error":{"message":"tools are not supported"}}"#,
    );
    let f = fixture(
        "usage-tool-fallback",
        116,
        vec![rejected, final_wire("Plain answer.")],
        true,
    )
    .await;
    let (status, text) = chat(&f, json!(true), true).await;
    assert_eq!(status, StatusCode::OK);
    assert!(text.contains("does not accept tools"));
    assert!(text.contains("Plain answer."));
    let sent = hits(&f);
    assert_eq!(sent.len(), 2);
    assert!(sent[0].contains("usage_stats"));
    assert!(!sent[1].contains("usage_stats"));
    finish(f).await;
}

#[tokio::test]
async fn chat_usage_access_setting_defaults_off_and_validates() {
    let f = fixture("usage-tool-setting", 117, vec![], false).await;
    let projected = f.db.get_settings_projected().await.unwrap();
    assert_eq!(projected["chatUsageAccess"], json!(false));
    let bad = json!({"chatUsageAccess": "yes"});
    assert!(f.db.patch_settings(bad.as_object().unwrap()).await.is_err());
    let other = json!({"pricingSyncEnabled": false});
    let kept = f.db.patch_settings(other.as_object().unwrap()).await.unwrap();
    assert_eq!(kept["chatUsageAccess"], json!(false), "old clients keep it off");
    let on = json!({"chatUsageAccess": true});
    let projected = f.db.patch_settings(on.as_object().unwrap()).await.unwrap();
    assert_eq!(projected["chatUsageAccess"], json!(true));
    finish(f).await;
}
