//! Dashboard chat usage tool: opt-in on the server, tool loop, round cap, fallback.

use std::sync::{Arc, Mutex};

use axum::{
    Router,
    body::to_bytes,
    http::{Method, StatusCode},
    response::Response,
};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio_stream::StreamExt;
use tower::ServiceExt;

use crate::{
    db::{Database, ProviderConnectionInput},
    routes,
    shared::http::ManualClock,
};

use super::helpers::{
    PASSWORD, authed_request, cookie_from, csrf_for, localhost_entry, login,
    setup_outbound_db_router_with_session, spawn_http_script_server,
};

pub(super) struct Fixture {
    root: std::path::PathBuf,
    pub(super) db: Arc<Database>,
    pub(super) router: Router,
    pub(super) hits: Arc<Mutex<Vec<String>>>,
    pub(super) clock: Arc<ManualClock>,
    server: tokio::task::JoinHandle<()>,
}

fn wire(status: &str, content_type: &str, payload: &str) -> String {
    format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
        payload.len()
    )
}

pub(super) fn tool_call_wire(name: &str, args: &str) -> String {
    tool_calls_wire(&[(name, args)])
}

/// One round that asks for several tools, as `(name, arguments)`.
pub(super) fn tool_calls_wire(calls: &[(&str, &str)]) -> String {
    let calls: Vec<Value> = (1..)
        .zip(calls)
        .map(|(n, (name, args))| {
            json!({"id": format!("call_{n}"), "type": "function",
                "function": {"name": name, "arguments": args}})
        })
        .collect();
    let payload = json!({"id": "u1", "object": "chat.completion", "model": "m",
        "choices": [{"index": 0, "finish_reason": "tool_calls", "message": {
            "role": "assistant", "content": "partial", "tool_calls": calls}}],
        "usage": {"prompt_tokens": 5, "completion_tokens": 2}});
    wire("200 OK", "application/json", &payload.to_string())
}

pub(super) fn final_wire(text: &str) -> String {
    let payload = json!({"id": "u2", "object": "chat.completion", "model": "m",
        "choices": [{"index": 0, "finish_reason": "stop",
            "message": {"role": "assistant", "content": text}}],
        "usage": {"prompt_tokens": 7, "completion_tokens": 3}});
    wire("200 OK", "application/json", &payload.to_string())
}

pub(super) async fn fixture(name: &str, key_byte: u8, answers: Vec<String>, flag: bool) -> Fixture {
    let (port, hits, server) = spawn_http_script_server(answers).await;
    let f = fixture_at(name, key_byte, port, flag).await;
    Fixture { hits, server, ..f }
}

/// A fixture whose upstream is already listening on `port`.
async fn fixture_at(name: &str, key_byte: u8, port: u16, flag: bool) -> Fixture {
    let (root, db, keys, clock, router) = setup_outbound_db_router_with_session(
        name,
        key_byte,
        1_765_325_000,
        // Longer than an approval, so a test can let one expire inside the session.
        900,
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
        hits: Arc::default(),
        clock,
        server: tokio::spawn(async {}),
    }
}

pub(super) async fn finish(f: Fixture) {
    f.server.abort();
    f.db.close().await;
    let _ = std::fs::remove_dir_all(f.root);
}

fn sse_block(delta: Value, finish: Value) -> String {
    let chunk = json!({"id": "s1", "object": "chat.completion.chunk", "model": "m",
        "choices": [{"index": 0, "delta": delta, "finish_reason": finish}]});
    format!("data: {chunk}\n\n")
}

fn sse_wire(blocks: &[String]) -> String {
    wire(
        "200 OK",
        "text/event-stream",
        &format!("{}data: [DONE]\n\n", blocks.concat()),
    )
}

pub(super) fn text_wire(parts: &[&str]) -> String {
    let mut blocks: Vec<String> = parts
        .iter()
        .map(|part| sse_block(json!({"content": part}), Value::Null))
        .collect();
    blocks.push(sse_block(json!({}), json!("stop")));
    sse_wire(&blocks)
}

/// A tool call split over two argument chunks, after some text.
fn streamed_tool_wire(preamble: &str) -> String {
    sse_wire(&[
        sse_block(
            json!({"role": "assistant", "content": preamble}),
            Value::Null,
        ),
        sse_block(
            json!({"tool_calls": [{"index": 0, "id": "call_1", "type": "function",
                "function": {"name": "usage_stats", "arguments": "{\"period\":"}}]}),
            Value::Null,
        ),
        sse_block(
            json!({"tool_calls": [{"index": 0, "function": {"arguments": "\"all\"}"}}]}),
            Value::Null,
        ),
        sse_block(json!({}), json!("tool_calls")),
    ])
}

async fn chat(f: &Fixture, attach: Value, stream: bool) -> (StatusCode, String) {
    let response = chat_response(f, attach, stream).await;
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    (status, String::from_utf8_lossy(&bytes).into_owned())
}

async fn chat_response(f: &Fixture, attach: Value, stream: bool) -> Response {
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
    f.router
        .clone()
        .oneshot(authed_request(
            Method::POST,
            routes::DASHBOARD_CHAT_COMPLETIONS,
            &cookie,
            &csrf,
            &body.to_string(),
        ))
        .await
        .unwrap()
}

pub(super) fn hits(f: &Fixture) -> Vec<String> {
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
    assert!(
        sent[1].contains("call_1"),
        "second round carries the tool result"
    );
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

/// Client-visible content deltas, in order.
fn content_chunks(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|line| line.strip_prefix("data: "))
        .filter_map(|data| serde_json::from_str::<Value>(data).ok())
        .filter_map(|v| {
            v["choices"][0]["delta"]["content"]
                .as_str()
                .filter(|c| !c.is_empty())
                .map(str::to_owned)
        })
        .collect()
}

#[tokio::test]
async fn final_round_streams_chunks() {
    let answers = vec![
        streamed_tool_wire(""),
        text_wire(&["You ", "spent ", "nothing."]),
    ];
    let f = fixture("usage-tool-chunks", 118, answers, true).await;
    let (status, text) = chat(&f, json!(true), true).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(content_chunks(&text), ["You ", "spent ", "nothing."]);
    assert!(
        !text.contains("tool_calls"),
        "tool deltas stay on the server"
    );
    assert_eq!(text.matches("data: [DONE]").count(), 1);
    let sent = hits(&f);
    assert_eq!(sent.len(), 2);
    assert!(sent[0].contains(r#""stream":true"#));
    assert!(sent[1].contains("call_1"));
    assert!(
        sent[1].contains(r#"{\"period\":\"all\"}"#),
        "arguments are joined"
    );
    finish(f).await;
}

#[tokio::test]
async fn tool_frames_arrive_before_content() {
    let answers = vec![streamed_tool_wire(""), text_wire(&["Done ", "now."])];
    let f = fixture("usage-tool-order", 119, answers, true).await;
    let (_, text) = chat(&f, json!(true), true).await;
    let running = text.find(r#""status":"running""#).unwrap();
    let done = text.find(r#""status":"done""#).unwrap();
    let content = text.find("Done ").unwrap();
    assert!(running < done && done < content);
    finish(f).await;
}

#[tokio::test]
async fn text_before_a_tool_call_is_dropped() {
    let answers = vec![streamed_tool_wire("partial"), text_wire(&["Final."])];
    let f = fixture("usage-tool-mixed", 120, answers, true).await;
    let (_, text) = chat(&f, json!(true), true).await;
    assert_eq!(content_chunks(&text), ["Final."]);
    assert!(!hits(&f)[1].contains("partial"));
    finish(f).await;
}

#[tokio::test]
async fn later_round_failure_ends_the_stream_with_an_error() {
    let failed = wire(
        "400 Bad Request",
        "application/json",
        r#"{"error":{"message":"bad round"}}"#,
    );
    let answers = vec![streamed_tool_wire(""), failed];
    let f = fixture("usage-tool-late-err", 121, answers, true).await;
    let (status, text) = chat(&f, json!(true), true).await;
    assert_eq!(status, StatusCode::OK);
    assert!(text.contains(r#""error":"#));
    assert!(text.trim_end().ends_with("data: [DONE]"));
    finish(f).await;
}

#[tokio::test]
async fn content_reaches_the_client_before_upstream_ends() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let (release, released) = tokio::sync::oneshot::channel::<()>();
    let upstream = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut buf = [0u8; 4096];
        let _ = socket.read(&mut buf).await;
        let head =
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n";
        let first = [
            sse_block(json!({"content": "early "}), Value::Null),
            sse_block(json!({"content": "bird "}), Value::Null),
        ]
        .concat();
        socket
            .write_all(format!("{head}{first}").as_bytes())
            .await
            .unwrap();
        let _ = released.await;
        let rest = sse_block(json!({"content": "late"}), json!("stop"));
        let _ = socket
            .write_all(format!("{rest}data: [DONE]\n\n").as_bytes())
            .await;
        let _ = socket.shutdown().await;
    });
    let f = fixture_at("usage-tool-live", 122, port, true).await;
    let mut body = chat_response(&f, json!(true), true)
        .await
        .into_body()
        .into_data_stream();
    let mut seen = String::new();
    let wait = std::time::Duration::from_secs(10);
    while !seen.contains("early ") {
        let chunk = tokio::time::timeout(wait, body.next()).await;
        seen += &String::from_utf8_lossy(&chunk.expect("live chunk").unwrap().unwrap());
    }
    assert!(!seen.contains("late"));
    release.send(()).unwrap();
    while let Some(chunk) = body.next().await {
        seen += &String::from_utf8_lossy(&chunk.unwrap());
    }
    assert_eq!(content_chunks(&seen), ["early ", "bird ", "late"]);
    upstream.abort();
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
    let kept =
        f.db.patch_settings(other.as_object().unwrap())
            .await
            .unwrap();
    assert_eq!(
        kept["chatUsageAccess"],
        json!(false),
        "old clients keep it off"
    );
    let on = json!({"chatUsageAccess": true});
    let projected = f.db.patch_settings(on.as_object().unwrap()).await.unwrap();
    assert_eq!(projected["chatUsageAccess"], json!(true));
    finish(f).await;
}

const KEY_REF_BODY: &str = "upstream said no: key sk-proj-SEEDEDSECRET1234567890abcdef";

/// Stores one failed request and returns the ref the model would see for it.
async fn seed_error(f: &Fixture, key_byte: u8) -> String {
    f.db.record_usage_and_detail(&crate::db::UsageRecordInput {
        timestamp: "2026-12-10T00:00:00Z".to_owned(),
        date_key: "2026-12-10".to_owned(),
        provider: Some("openai".to_owned()),
        model: Some("m".to_owned()),
        connection_id: Some("conn-rl".to_owned()),
        api_key_id: None,
        endpoint: None,
        prompt_tokens: 0,
        completion_tokens: 0,
        cached_tokens: 0,
        cost: 0.0,
        meta: None,
        detail_id: "raw-detail-id-1".to_owned(),
        status: 429,
        detail_data: json!({"provider": {"response": {"status": 429, "body": KEY_REF_BODY}}}),
    })
    .await
    .unwrap();
    crate::features::usage::chat_tool::AliasMap::new(&[key_byte; 32])
        .request_ref("raw-detail-id-1")
        .unwrap()
}

fn error_detail_call(request_ref: &str) -> String {
    let args = json!({"requestRef": request_ref}).to_string();
    tool_call_wire("usage_error_detail", &args)
}

/// Sends the turn again with the user's decision.
async fn resume(f: &Fixture, token: &str, allow: bool) -> (StatusCode, String) {
    let cookie = cookie_from(&login(&f.router, PASSWORD).await);
    send_approval(f, &cookie, token, allow).await
}

async fn send_approval(
    f: &Fixture,
    cookie: &str,
    token: &str,
    allow: bool,
) -> (StatusCode, String) {
    let csrf = csrf_for(&f.router, cookie).await;
    let body = json!({"model": "openai/m", "stream": false, "attachUsage": true,
        "approveError": {"token": token, "allow": allow},
        "messages": [{"role": "user", "content": "why did it fail?"}]});
    let request = authed_request(
        Method::POST,
        routes::DASHBOARD_CHAT_COMPLETIONS,
        cookie,
        &csrf,
        &body.to_string(),
    );
    let response = f.router.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    (status, String::from_utf8_lossy(&bytes).into_owned())
}

/// Runs the first pass on `cookie` and returns the approval frame.
pub(super) async fn pause(f: &Fixture, cookie: &str) -> Value {
    let csrf = csrf_for(&f.router, cookie).await;
    let body = json!({"model": "openai/m", "stream": true, "attachUsage": true,
        "messages": [{"role": "user", "content": "why did it fail?"}]});
    let request = authed_request(
        Method::POST,
        routes::DASHBOARD_CHAT_COMPLETIONS,
        cookie,
        &csrf,
        &body.to_string(),
    );
    let response = f.router.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    let text = String::from_utf8_lossy(&bytes).into_owned();
    assert!(text.trim_end().ends_with("data: [DONE]"), "{text}");
    assert!(!text.contains("raw-detail-id-1"), "{text}");
    assert!(!text.contains("upstream said no"), "{text}");
    text.lines()
        .filter_map(|line| line.strip_prefix("data: "))
        .filter_map(|data| serde_json::from_str::<Value>(data).ok())
        .find(|v| v["routrix"]["type"] == "approval")
        .expect("an approval frame")["routrix"]
        .clone()
}

/// The first upstream answer asks for the error body, the second is the reply.
pub(super) async fn approval_fixture(name: &str, key_byte: u8, flag: bool) -> (Fixture, String) {
    let expected_ref = crate::features::usage::chat_tool::AliasMap::new(&[key_byte; 32])
        .request_ref("raw-detail-id-1")
        .unwrap();
    let answers = vec![error_detail_call(&expected_ref), final_wire("Explained.")];
    let f = fixture(name, key_byte, answers, flag).await;
    let request_ref = seed_error(&f, key_byte).await;
    (f, request_ref)
}

#[tokio::test]
async fn approval_pauses_then_returns_masked_body() {
    let (f, request_ref) = approval_fixture("usage-approval-ok", 123, true).await;
    let cookie = cookie_from(&login(&f.router, PASSWORD).await);
    let frame = pause(&f, &cookie).await;
    assert_eq!(frame["requestRef"], request_ref.as_str());
    assert_eq!(frame["provider"], "openai");
    assert_eq!(frame["status"], 429);
    assert_eq!(hits(&f).len(), 1, "nothing goes upstream before the answer");
    let token = frame["token"].as_str().unwrap();
    assert!(!token.contains("raw-detail-id-1"));
    let (status, text) = send_approval(&f, &cookie, token, true).await;
    assert_eq!(status, StatusCode::OK, "{text}");
    assert!(text.contains("Explained."));
    let sent = hits(&f)[1].clone();
    assert!(sent.contains("upstream said no"), "{sent}");
    finish(f).await;
}

#[tokio::test]
async fn raw_error_masks_seeded_secret() {
    let (f, _) = approval_fixture("usage-approval-mask", 124, true).await;
    let cookie = cookie_from(&login(&f.router, PASSWORD).await);
    let frame = pause(&f, &cookie).await;
    let (status, _) = send_approval(&f, &cookie, frame["token"].as_str().unwrap(), true).await;
    assert_eq!(status, StatusCode::OK);
    let sent = hits(&f)[1].clone();
    assert!(sent.contains("upstream said no"), "{sent}");
    assert!(!sent.contains("SEEDEDSECRET"), "{sent}");
    finish(f).await;
}

#[tokio::test]
async fn deny_continues_without_body() {
    let (f, _) = approval_fixture("usage-approval-deny", 125, true).await;
    let cookie = cookie_from(&login(&f.router, PASSWORD).await);
    let frame = pause(&f, &cookie).await;
    let (status, text) = send_approval(&f, &cookie, frame["token"].as_str().unwrap(), false).await;
    assert_eq!(status, StatusCode::OK);
    assert!(text.contains("Explained."));
    let sent = hits(&f)[1].clone();
    assert!(sent.contains("denied"), "{sent}");
    assert!(!sent.contains("upstream said no"), "{sent}");
    finish(f).await;
}

#[tokio::test]
async fn approval_is_bound_to_the_session_and_single_use() {
    let (f, _) = approval_fixture("usage-approval-session", 126, true).await;
    let cookie = cookie_from(&login(&f.router, PASSWORD).await);
    let frame = pause(&f, &cookie).await;
    let token = frame["token"].as_str().unwrap();
    let (other, _) = resume(&f, token, true).await;
    assert_eq!(other, StatusCode::FORBIDDEN);
    let (first, _) = send_approval(&f, &cookie, token, true).await;
    assert_eq!(first, StatusCode::OK);
    let (replay, _) = send_approval(&f, &cookie, token, true).await;
    assert_eq!(replay, StatusCode::FORBIDDEN);
    assert_eq!(hits(&f).len(), 2);
    finish(f).await;
}

#[tokio::test]
async fn approval_is_rejected_after_the_flag_is_turned_off() {
    let (f, _) = approval_fixture("usage-approval-off", 127, true).await;
    let cookie = cookie_from(&login(&f.router, PASSWORD).await);
    let frame = pause(&f, &cookie).await;
    let off = json!({"chatUsageAccess": false});
    f.db.patch_settings(off.as_object().unwrap()).await.unwrap();
    let (status, _) = send_approval(&f, &cookie, frame["token"].as_str().unwrap(), true).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(hits(&f).len(), 1);
    finish(f).await;
}

#[tokio::test]
async fn chat_usage_access_round_trips_over_http() {
    let f = fixture("usage-tool-http", 128, vec![], false).await;
    let cookie = cookie_from(&login(&f.router, PASSWORD).await);
    let csrf = csrf_for(&f.router, &cookie).await;
    for (method, body) in [
        (Method::PATCH, r#"{"chatUsageAccess":true}"#),
        (Method::GET, ""),
    ] {
        let request = authed_request(method, routes::SETTINGS, &cookie, &csrf, body);
        let response = f.router.clone().oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
        let settings: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(settings["chatUsageAccess"], json!(true));
    }
    finish(f).await;
}
