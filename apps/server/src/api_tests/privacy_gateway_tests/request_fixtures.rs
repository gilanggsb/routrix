//! Request-side redaction helpers and the non-stream client senders.

use super::*;

// ---- Redaction (phase 2, request side) ----

pub(super) const GUARD_MARKER: &str = "__force_privacy_guard_failure__";

pub(super) struct Reply {
    pub(super) status: StatusCode,
    pub(super) header: Option<String>,
    pub(super) body: String,
}

/// Sends one chat request with `content` as the user text.
pub(super) async fn send_text(router: &Router, stream: bool, content: &str) -> Reply {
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
pub(super) fn upstream_body(f: &Fixture) -> String {
    let hits = f.hits.lock().unwrap();
    assert_eq!(hits.len(), 1);
    hits[0]
        .split_once("\r\n\r\n")
        .map(|(_, body)| body.to_owned())
        .unwrap_or_default()
}

pub(super) async fn wait_for_rows(f: &Fixture) -> Vec<(i64, Value)> {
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

pub(super) fn redact_all() -> Value {
    json!({"mode": "redact"})
}

// ---- Redaction (phase 2, non-streaming restore) ----

/// A scripted upstream answer in the provider's own format. The text and the tool call both
/// carry the email placeholder, and the tool argument value is wrapped in JSON quotes.
pub(super) fn provider_answer(provider: &str) -> Value {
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
pub(super) async fn send_client(router: &Router, client: &str, model: &str, text: &str) -> Reply {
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
pub(super) fn tool_arguments(client: &str, body: &Value) -> Value {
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

pub(super) fn answer_text(client: &str, body: &Value) -> String {
    match client {
        "claude" => body["content"][0]["text"].as_str(),
        "openai-responses" => body["output"][0]["content"][0]["text"].as_str(),
        _ => body["choices"][0]["message"]["content"].as_str(),
    }
    .unwrap_or_default()
    .to_owned()
}
