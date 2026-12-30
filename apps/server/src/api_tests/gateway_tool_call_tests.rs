//! Streamed tool calls through the gateway for every pair of different formats.

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{
        Method, Request, StatusCode,
        header::{AUTHORIZATION, CONTENT_TYPE, COOKIE},
    },
};
use serde_json::{Value, json};
use tower::ServiceExt;

use crate::db::{ApiKeyInput, ProviderConnectionInput};

use super::helpers::{
    PASSWORD, cookie_from, localhost_entry, login, response_json, setup_outbound_db_router,
    spawn_http_script_server,
};

const CHAT: &str = "openai";
const CLAUDE: &str = "claude";
const RESPONSES: &str = "openai-responses";
const FORMATS: [&str; 3] = [CHAT, CLAUDE, RESPONSES];

/// The two calls every fake upstream answers with, as `(id, name, arguments)`.
fn expected_calls() -> Vec<(String, String, Value)> {
    vec![
        (
            "call_a".to_owned(),
            "read".to_owned(),
            json!({ "path": "a.ts" }),
        ),
        (
            "call_b".to_owned(),
            "write".to_owned(),
            json!({ "path": "b.ts" }),
        ),
    ]
}

fn http_ok(content_type: &str, body: &str) -> String {
    format!(
        "HTTP/1.1 200 OK\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

fn sse(events: &[Value], done: &str) -> String {
    let frames: String = events
        .iter()
        .map(|event| format!("data: {event}\n\n"))
        .collect();
    http_ok("text/event-stream", &(frames + done))
}

fn upstream_sse(format: &str) -> String {
    let chat = |delta: Value| json!({ "id": "up_1", "model": "m", "choices": [{ "index": 0, "delta": delta }] });
    match format {
        CHAT => sse(
            &[
                chat(json!({ "role": "assistant", "content": "Looking." })),
                chat(
                    json!({ "tool_calls": [{ "index": 0, "id": "call_a", "type": "function", "function": { "name": "read", "arguments": "" } }] }),
                ),
                chat(
                    json!({ "tool_calls": [{ "index": 0, "function": { "arguments": "{\"path\":" } }] }),
                ),
                chat(json!({ "tool_calls": [
                    { "index": 1, "id": "call_b", "type": "function", "function": { "name": "write", "arguments": "{\"path\":\"b.ts\"}" } },
                    { "index": 0, "function": { "arguments": "\"a.ts\"}" } }
                ] })),
                json!({ "id": "up_1", "model": "m", "choices": [{ "index": 0, "delta": {}, "finish_reason": "tool_calls" }] }),
                json!({ "id": "up_1", "model": "m", "choices": [], "usage": { "prompt_tokens": 14, "completion_tokens": 6 } }),
            ],
            "data: [DONE]\n\n",
        ),
        CLAUDE => sse(
            &[
                json!({ "type": "message_start", "message": { "id": "up_1", "model": "m", "usage": { "input_tokens": 14 } } }),
                json!({ "type": "content_block_start", "index": 0, "content_block": { "type": "text", "text": "" } }),
                json!({ "type": "content_block_delta", "index": 0, "delta": { "type": "text_delta", "text": "Looking." } }),
                json!({ "type": "content_block_stop", "index": 0 }),
                json!({ "type": "content_block_start", "index": 1, "content_block": { "type": "tool_use", "id": "call_a", "name": "read", "input": {} } }),
                json!({ "type": "content_block_delta", "index": 1, "delta": { "type": "input_json_delta", "partial_json": "{\"path\":" } }),
                json!({ "type": "content_block_delta", "index": 1, "delta": { "type": "input_json_delta", "partial_json": "\"a.ts\"}" } }),
                json!({ "type": "content_block_stop", "index": 1 }),
                json!({ "type": "content_block_start", "index": 2, "content_block": { "type": "tool_use", "id": "call_b", "name": "write", "input": {} } }),
                json!({ "type": "content_block_delta", "index": 2, "delta": { "type": "input_json_delta", "partial_json": "{\"path\":\"b.ts\"}" } }),
                json!({ "type": "content_block_stop", "index": 2 }),
                json!({ "type": "message_delta", "delta": { "stop_reason": "tool_use" }, "usage": { "output_tokens": 6 } }),
                json!({ "type": "message_stop" }),
            ],
            "",
        ),
        _ => sse(
            &[
                json!({ "type": "response.created", "response": { "id": "up_1", "model": "m" } }),
                json!({ "type": "response.output_text.delta", "output_index": 0, "delta": "Looking." }),
                json!({ "type": "response.output_item.added", "output_index": 1, "item": { "type": "function_call", "id": "fc_x", "call_id": "call_a", "name": "read", "arguments": "" } }),
                json!({ "type": "response.function_call_arguments.delta", "output_index": 1, "item_id": "fc_x", "delta": "{\"path\":" }),
                json!({ "type": "response.function_call_arguments.delta", "output_index": 1, "item_id": "fc_x", "delta": "\"a.ts\"}" }),
                json!({ "type": "response.output_item.done", "output_index": 1, "item": { "type": "function_call", "id": "fc_x", "call_id": "call_a", "name": "read", "arguments": "{\"path\":\"a.ts\"}" } }),
                json!({ "type": "response.output_item.done", "output_index": 2, "item": { "type": "function_call", "id": "fc_y", "call_id": "call_b", "name": "write", "arguments": "{\"path\":\"b.ts\"}" } }),
                json!({ "type": "response.completed", "response": { "id": "up_1", "usage": { "input_tokens": 14, "output_tokens": 6 } } }),
            ],
            "",
        ),
    }
}

fn upstream_json(format: &str) -> String {
    let body = match format {
        CHAT => json!({
            "id": "up_1", "object": "chat.completion", "model": "m",
            "choices": [{ "index": 0, "finish_reason": "tool_calls", "message": { "role": "assistant", "content": "Looking.", "tool_calls": [
                { "id": "call_a", "type": "function", "function": { "name": "read", "arguments": "{\"path\":\"a.ts\"}" } },
                { "id": "call_b", "type": "function", "function": { "name": "write", "arguments": "{\"path\":\"b.ts\"}" } }
            ] } }],
            "usage": { "prompt_tokens": 14, "completion_tokens": 6 }
        }),
        CLAUDE => json!({
            "id": "up_1", "type": "message", "role": "assistant", "model": "m", "stop_reason": "tool_use",
            "content": [
                { "type": "text", "text": "Looking." },
                { "type": "tool_use", "id": "call_a", "name": "read", "input": { "path": "a.ts" } },
                { "type": "tool_use", "id": "call_b", "name": "write", "input": { "path": "b.ts" } }
            ],
            "usage": { "input_tokens": 14, "output_tokens": 6 }
        }),
        _ => json!({
            "id": "up_1", "object": "response", "status": "completed", "model": "m",
            "output": [
                { "type": "message", "role": "assistant", "content": [{ "type": "output_text", "text": "Looking." }] },
                { "type": "function_call", "call_id": "call_a", "name": "read", "arguments": "{\"path\":\"a.ts\"}" },
                { "type": "function_call", "call_id": "call_b", "name": "write", "arguments": "{\"path\":\"b.ts\"}" }
            ],
            "usage": { "input_tokens": 14, "output_tokens": 6 }
        }),
    };
    http_ok("application/json", &body.to_string())
}

/// A follow-up request that returns the results of both calls, as an agent sends it.
fn request_body(client: &str, upstream: &str) -> (&'static str, Value) {
    let model = format!("{upstream}/m");
    match client {
        CHAT => (
            "/v1/chat/completions",
            json!({ "model": model, "stream": true, "messages": [
                { "role": "user", "content": "go" },
                { "role": "assistant", "content": "Looking.", "tool_calls": [
                    { "id": "call_a", "type": "function", "function": { "name": "read", "arguments": "{\"path\":\"a.ts\"}" } },
                    { "id": "call_b", "type": "function", "function": { "name": "write", "arguments": "{\"path\":\"b.ts\"}" } }
                ] },
                { "role": "tool", "tool_call_id": "call_a", "content": "result-a" },
                { "role": "tool", "tool_call_id": "call_b", "content": "result-b" }
            ] }),
        ),
        CLAUDE => (
            "/v1/messages",
            json!({ "model": model, "stream": true, "max_tokens": 64, "messages": [
                { "role": "user", "content": "go" },
                { "role": "assistant", "content": [
                    { "type": "tool_use", "id": "call_a", "name": "read", "input": { "path": "a.ts" } },
                    { "type": "tool_use", "id": "call_b", "name": "write", "input": { "path": "b.ts" } }
                ] },
                { "role": "user", "content": [
                    { "type": "tool_result", "tool_use_id": "call_a", "content": "result-a" },
                    { "type": "tool_result", "tool_use_id": "call_b", "content": "result-b" }
                ] }
            ] }),
        ),
        _ => (
            "/v1/responses",
            json!({ "model": model, "stream": true, "input": [
                { "type": "message", "role": "user", "content": "go" },
                { "type": "function_call", "call_id": "call_a", "name": "read", "arguments": "{\"path\":\"a.ts\"}" },
                { "type": "function_call", "call_id": "call_b", "name": "write", "arguments": "{\"path\":\"b.ts\"}" },
                { "type": "function_call_output", "call_id": "call_a", "output": "result-a" },
                { "type": "function_call_output", "call_id": "call_b", "output": "result-b" }
            ] }),
        ),
    }
}

async fn ask(router: &Router, client: &str, upstream: &str) -> Vec<Value> {
    let (path, body) = request_body(client, upstream);
    let request = Request::builder()
        .method(Method::POST)
        .uri(path)
        .header(AUTHORIZATION, "Bearer sk-tools")
        .header(CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let response = router.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = to_bytes(response.into_body(), 256 * 1024).await.unwrap();
    std::str::from_utf8(&bytes)
        .unwrap()
        .lines()
        .filter_map(|line| line.strip_prefix("data: "))
        .filter(|data| *data != "[DONE]")
        .map(|data| serde_json::from_str(data).unwrap())
        .collect()
}

/// What an agent of `client` format would run, read the way its SDK reads the stream.
fn calls_seen(client: &str, events: &[Value]) -> Vec<(String, String, Value)> {
    let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    let mut calls: Vec<(String, String, String)> = Vec::new();
    let mut open_block = None;
    for event in events {
        match (client, event["type"].as_str().unwrap_or("")) {
            (CHAT, _) => {
                for call in event["choices"][0]["delta"]["tool_calls"]
                    .as_array()
                    .into_iter()
                    .flatten()
                {
                    let index = call["index"].as_u64().unwrap() as usize;
                    if index == calls.len() {
                        calls.push((
                            text(&call["id"]),
                            text(&call["function"]["name"]),
                            String::new(),
                        ));
                    }
                    calls[index]
                        .2
                        .push_str(&text(&call["function"]["arguments"]));
                }
            }
            (CLAUDE, "content_block_start") => {
                assert_eq!(open_block, None, "blocks must not overlap");
                open_block = Some(event["index"].clone());
                let block = &event["content_block"];
                if block["type"] == "tool_use" {
                    calls.push((text(&block["id"]), text(&block["name"]), String::new()));
                }
            }
            (CLAUDE, "content_block_delta") => {
                assert_eq!(open_block.as_ref(), Some(&event["index"]));
                if event["delta"]["type"] == "input_json_delta" {
                    let part = text(&event["delta"]["partial_json"]);
                    calls.last_mut().unwrap().2.push_str(&part);
                }
            }
            (CLAUDE, "content_block_stop") => {
                assert_eq!(open_block.take().as_ref(), Some(&event["index"]));
            }
            (RESPONSES, "response.output_item.done") => {
                let item = &event["item"];
                if item["type"] == "function_call" {
                    calls.push((
                        text(&item["call_id"]),
                        text(&item["name"]),
                        text(&item["arguments"]),
                    ));
                }
            }
            _ => {}
        }
    }
    assert_eq!(open_block, None, "every block must be closed");
    calls
        .into_iter()
        .map(|(id, name, arguments)| (id, name, serde_json::from_str(&arguments).unwrap()))
        .collect()
}

fn assert_ends_as_tool_use(client: &str, events: &[Value], case: &str) {
    let ending = match client {
        CHAT => events
            .iter()
            .find_map(|e| e["choices"][0]["finish_reason"].as_str()),
        CLAUDE => events
            .iter()
            .find_map(|e| e["delta"]["stop_reason"].as_str()),
        _ => events.last().and_then(|e| e["type"].as_str()),
    };
    let expected = match client {
        CHAT => "tool_calls",
        CLAUDE => "tool_use",
        _ => "response.completed",
    };
    assert_eq!(ending, Some(expected), "{case}");
}

#[tokio::test]
async fn streamed_tool_calls_survive_every_format_pair() {
    let hosts = ["chat.example", "claude.example", "responses.example"];
    let mut ports = Vec::new();
    let mut captured = Vec::new();
    for format in FORMATS {
        // Two other client formats, each with a stream and a plain JSON answer.
        let answers = vec![
            upstream_sse(format),
            upstream_json(format),
            upstream_sse(format),
            upstream_json(format),
        ];
        let (port, requests, _handle) = spawn_http_script_server(answers).await;
        ports.push(port);
        captured.push(requests);
    }
    let (root, db, keys, router) = setup_outbound_db_router(
        "api-tool-calls",
        91u8,
        1_765_324_800,
        "127.0.0.1:4391",
        hosts.map(localhost_entry).to_vec(),
        ports.clone(),
    )
    .await;
    db.upsert_api_key(
        keys.as_ref(),
        &ApiKeyInput {
            id: "key-tools".to_owned(),
            plaintext_key: "sk-tools".to_owned(),
            name: "Tools".to_owned(),
            machine_id: None,
            is_active: true,
            created_at: "2026-12-10T00:00:00Z".to_owned(),
            access_restricted: false,
            access_allow: None,
        },
    )
    .await
    .unwrap();
    for ((format, host), port) in FORMATS.iter().zip(hosts).zip(&ports) {
        db.upsert_provider_connection(
            keys.as_ref(),
            &ProviderConnectionInput {
                id: format!("conn-{format}"),
                provider: (*format).to_owned(),
                auth_type: "apikey".to_owned(),
                name: format!("Tools {format}"),
                email: None,
                priority: 10,
                is_active: true,
                data: json!({ "baseUrl": format!("http://{host}:{port}/v1"), "apiKey": "up-key" }),
                created_at: "2026-12-10T00:00:00Z".to_owned(),
                updated_at: "2026-12-10T00:00:00Z".to_owned(),
            },
        )
        .await
        .unwrap();
    }

    for (upstream, requests) in FORMATS.iter().zip(&captured) {
        for client in FORMATS.iter().filter(|client| *client != upstream) {
            for kind in ["stream", "json"] {
                let case = format!("{upstream} {kind} to {client}");
                let events = ask(&router, client, upstream).await;
                assert_eq!(calls_seen(client, &events), expected_calls(), "{case}");
                assert_ends_as_tool_use(client, &events, &case);
                let sent = requests.lock().unwrap().last().unwrap().clone();
                for part in ["call_a", "call_b", "result-a", "result-b"] {
                    assert!(sent.contains(part), "{case}: {part} not in {sent}");
                }
            }
        }
    }

    let cookie = cookie_from(&login(&router, PASSWORD).await);
    let usage = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/usage")
                .header(COOKIE, &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let usage = response_json(usage).await;
    assert_eq!(usage["totalRequests"], 12);
    assert_eq!(usage["totalPromptTokens"], 14 * 12);
    assert_eq!(usage["totalCompletionTokens"], 6 * 12);
    let _ = std::fs::remove_dir_all(root);
}
