//! Server-side usage tool loop for the dashboard chat.
//!
//! Every round goes through `execute_gateway_chat`, so the privacy firewall scans the
//! tool results like any other message. Tool rounds run non-streamed upstream. The
//! caller's `stream` flag only decides how the final answer is returned.

use std::sync::Arc;

use axum::{
    body::{Body, Bytes, to_bytes},
    http::{HeaderMap, HeaderValue, StatusCode, header::CONTENT_TYPE},
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};
use tokio_stream::StreamExt;

use crate::{
    db::{ApiKeyAccessRecord, Database},
    features::usage::chat_tool::{AliasMap, run_usage_tool, usage_tool_definitions},
    keys::ExternalKeyProvider,
    routes,
    shared::http::{ProductionState, monitoring::IngressMetadata},
};

use super::{executor::execute_gateway_chat, translate::FormatLabel};

/// Tool rounds per turn. After this many, the model must answer without tools.
pub(crate) const MAX_TOOL_ROUNDS: usize = 4;
const MAX_ROUND_BYTES: usize = 4 * 1024 * 1024;
const TOOLS_UNSUPPORTED_NOTICE: &str =
    "This model or provider does not accept tools, so the usage tool was skipped.";
const FORCED_FINAL_PROMPT: &str =
    "Tool limit reached. Do not call more tools. Answer now with the data you already have.";
const ROUND_LIMIT_NOTICE: &str = "Usage tool round limit reached. The answer may be incomplete.";

/// True only when the client asked for it and the global setting allows it.
pub(super) fn usage_access_enabled(settings: &Value, attach_usage: bool) -> bool {
    attach_usage
        && settings
            .get("chatUsageAccess")
            .and_then(Value::as_bool)
            .unwrap_or(false)
}

pub(super) struct DashboardChat<'a> {
    pub(super) state: &'a ProductionState,
    pub(super) db: &'a Arc<Database>,
    pub(super) keys: &'a dyn ExternalKeyProvider,
    pub(super) api_key: Option<&'a ApiKeyAccessRecord>,
    pub(super) headers: &'a HeaderMap,
    pub(super) ingress: IngressMetadata,
}

impl DashboardChat<'_> {
    async fn call(&self, body: Value) -> Response {
        execute_gateway_chat(
            self.state,
            self.db,
            self.keys,
            self.api_key,
            FormatLabel::OpenAi,
            self.headers,
            self.ingress.clone(),
            body,
            routes::DASHBOARD_CHAT_COMPLETIONS,
        )
        .await
    }
}

fn tool_specs() -> Value {
    Value::Array(
        usage_tool_definitions()
            .into_iter()
            .map(|def| {
                json!({"type": "function", "function": {
                    "name": def.name,
                    "description": def.description,
                    "parameters": def.parameters,
                }})
            })
            .collect(),
    )
}

fn sse_frame(value: &Value) -> String {
    format!("data: {value}\n\n")
}

fn routrix_frame(payload: Value) -> String {
    sse_frame(&json!({ "routrix": payload }))
}

/// Statuses a provider answers with when it does not take `tools`.
fn rejects_tools(status: StatusCode) -> bool {
    matches!(
        status,
        StatusCode::BAD_REQUEST
            | StatusCode::NOT_FOUND
            | StatusCode::UNSUPPORTED_MEDIA_TYPE
            | StatusCode::UNPROCESSABLE_ENTITY
            | StatusCode::NOT_IMPLEMENTED
    )
}

fn sse_response(body: Body) -> Response {
    let mut response = Response::new(body);
    let headers = response.headers_mut();
    headers.insert(CONTENT_TYPE, HeaderValue::from_static("text/event-stream"));
    headers.insert("cache-control", HeaderValue::from_static("no-cache"));
    response
}

/// The final answer as an OpenAI chat chunk stream, after the `routrix` events.
fn final_stream(frames: Vec<String>, last: &Value) -> Response {
    let message = &last["choices"][0]["message"];
    let mut delta = json!({"role": "assistant"});
    delta["content"] = message
        .get("content")
        .filter(|c| c.is_string())
        .cloned()
        .unwrap_or_else(|| json!(""));
    if let Some(reasoning) = message.get("reasoning_content").filter(|r| r.is_string()) {
        delta["reasoning_content"] = reasoning.clone();
    }
    let base = |choices: Value| {
        json!({
            "id": last.get("id").cloned().unwrap_or(Value::Null),
            "object": "chat.completion.chunk",
            "model": last.get("model").cloned().unwrap_or(Value::Null),
            "choices": choices,
        })
    };
    let mut out: String = frames.concat();
    out += &sse_frame(&base(json!([{"index": 0, "delta": delta, "finish_reason": null}])));
    out += &sse_frame(&base(json!([{"index": 0, "delta": {}, "finish_reason": "stop"}])));
    if let Some(usage) = last.get("usage").filter(|u| u.is_object()) {
        let mut chunk = base(json!([]));
        chunk["usage"] = usage.clone();
        out += &sse_frame(&chunk);
    }
    out += "data: [DONE]\n\n";
    sse_response(Body::from(out))
}

/// Same answer for a non-streaming client: the upstream JSON, plus the alias table.
fn final_json(mut last: Value, aliases: &AliasMap, notices: &[&str]) -> Response {
    let entries = aliases.entries();
    if !entries.is_empty() || !notices.is_empty() {
        last["routrix"] = json!({ "aliases": entries, "notices": notices });
    }
    (StatusCode::OK, axum::Json(last)).into_response()
}

/// Runs the tool loop. `body` is the dashboard request with `attachUsage` already removed.
pub(super) async fn run_tool_loop(chat: &DashboardChat<'_>, body: Value) -> Response {
    let wants_stream = body.get("stream").and_then(Value::as_bool) == Some(true);
    let Some(original_messages) = body.get("messages").and_then(Value::as_array).cloned() else {
        return chat.call(body).await;
    };
    let mut messages = original_messages;
    let mut aliases = AliasMap::default();
    let mut frames: Vec<String> = Vec::new();
    let mut notices: Vec<&str> = Vec::new();
    let mut round = 0usize;
    loop {
        let forced_final = round >= MAX_TOOL_ROUNDS;
        let mut request = body.clone();
        request["messages"] = Value::Array(messages.clone());
        request["stream"] = Value::Bool(false);
        request["tools"] = tool_specs();
        if forced_final {
            // The gateway does not carry `tool_choice`, so ask in plain words.
            if let Some(list) = request["messages"].as_array_mut() {
                list.push(json!({"role": "user", "content": FORCED_FINAL_PROMPT}));
            }
        }
        let response = chat.call(request).await;
        let status = response.status();
        if !status.is_success() {
            if round == 0 && rejects_tools(status) {
                return plain_fallback(chat, body, wants_stream).await;
            }
            return response;
        }
        let Ok(bytes) = to_bytes(response.into_body(), MAX_ROUND_BYTES).await else {
            return StatusCode::BAD_GATEWAY.into_response();
        };
        let Ok(reply) = serde_json::from_slice::<Value>(&bytes) else {
            return StatusCode::BAD_GATEWAY.into_response();
        };
        let message = reply["choices"][0]["message"].clone();
        let calls = message
            .get("tool_calls")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if calls.is_empty() || forced_final {
            if forced_final && !calls.is_empty() {
                notices.push(ROUND_LIMIT_NOTICE);
                frames.push(routrix_frame(json!({"type": "notice", "text": ROUND_LIMIT_NOTICE})));
            }
            if !aliases.entries().is_empty() {
                frames.push(routrix_frame(
                    json!({"type": "aliases", "entries": aliases.entries()}),
                ));
            }
            return if wants_stream {
                final_stream(frames, &reply)
            } else {
                final_json(reply, &aliases, &notices)
            };
        }
        messages.push(message);
        for call in &calls {
            let id = call["id"].as_str().unwrap_or_default();
            let name = call["function"]["name"].as_str().unwrap_or_default();
            let args = call["function"]["arguments"].as_str().unwrap_or("{}");
            frames.push(routrix_frame(
                json!({"type": "tool", "name": name, "status": "running"}),
            ));
            let (content, status) = match run_usage_tool(chat.db, name, args, &mut aliases).await {
                Ok(value) => (value.to_string(), "done"),
                Err(error) => (json!({"error": error.to_string()}).to_string(), "error"),
            };
            frames.push(routrix_frame(
                json!({"type": "tool", "name": name, "status": status}),
            ));
            messages.push(json!({"role": "tool", "tool_call_id": id, "content": content}));
        }
        round += 1;
    }
}

/// The upstream refused `tools`: answer the plain question and say so.
async fn plain_fallback(chat: &DashboardChat<'_>, body: Value, wants_stream: bool) -> Response {
    let response = chat.call(body).await;
    if !response.status().is_success() {
        return response;
    }
    let (mut parts, body) = response.into_parts();
    parts.headers.insert(
        "x-routrix-usage-tools",
        HeaderValue::from_static("unsupported"),
    );
    if !wants_stream {
        return Response::from_parts(parts, body);
    }
    let notice = Bytes::from(routrix_frame(
        json!({"type": "notice", "text": TOOLS_UNSUPPORTED_NOTICE}),
    ));
    let stream = tokio_stream::once(Ok::<Bytes, axum::Error>(notice)).chain(body.into_data_stream());
    Response::from_parts(parts, Body::from_stream(stream))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::features::{gateway::translate::parse_request, privacy::walk::walk_request};

    #[test]
    fn usage_access_needs_both_flags() {
        let on = json!({"chatUsageAccess": true});
        assert!(usage_access_enabled(&on, true));
        assert!(!usage_access_enabled(&on, false));
        assert!(!usage_access_enabled(&json!({"chatUsageAccess": false}), true));
        assert!(!usage_access_enabled(&json!({}), true));
    }

    #[test]
    fn tool_result_goes_through_firewall() {
        // The firewall scans the normalized request. A tool result must be one of the
        // texts it visits, or the loop would send unscanned data upstream.
        let body = json!({"model": "openai/m", "messages": [
            {"role": "user", "content": "q"},
            {"role": "assistant", "content": null, "tool_calls": [
                {"id": "call_1", "type": "function",
                 "function": {"name": "usage_stats", "arguments": "{}"}}]},
            {"role": "tool", "tool_call_id": "call_1", "content": "TOOL-RESULT-MARKER"}
        ], "tools": tool_specs()});
        let request = parse_request(FormatLabel::OpenAi, &body).unwrap();
        let mut seen = Vec::new();
        walk_request(&request, &mut |_, text| seen.push(text.to_owned()));
        assert!(seen.iter().any(|text| text == "TOOL-RESULT-MARKER"));
    }
}
