//! The tool loop for a client that does not stream: one JSON answer at the end.

use axum::{
    body::to_bytes,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};

use crate::features::usage::chat_tool::AliasMap;

use super::{
    DashboardChat, MAX_ROUND_BYTES, MAX_TOOL_ROUNDS, ROUND_LIMIT_NOTICE, Turn, plain_fallback,
    rejects_tools,
};

/// The answer for a non-streaming client: the upstream JSON, plus the alias table.
fn final_json(
    mut last: Value,
    aliases: &AliasMap,
    notices: &[&str],
    approval: Option<Value>,
) -> Response {
    let entries = aliases.entries();
    if !entries.is_empty() || !notices.is_empty() || approval.is_some() {
        last["routrix"] = json!({ "aliases": entries, "notices": notices });
    }
    if let Some(approval) = approval {
        last["routrix"]["approval"] = approval;
    }
    (StatusCode::OK, axum::Json(last)).into_response()
}

pub(super) async fn run(chat: &DashboardChat, mut turn: Turn) -> Response {
    let mut notices: Vec<&str> = Vec::new();
    let mut round = 0usize;
    loop {
        let forced_final = round >= MAX_TOOL_ROUNDS;
        let response = chat.call(turn.request(forced_final, false)).await;
        let status = response.status();
        if !status.is_success() {
            if round == 0 && rejects_tools(status) {
                return plain_fallback(chat, turn.body, false).await;
            }
            return response;
        }
        let Ok(bytes) = to_bytes(response.into_body(), MAX_ROUND_BYTES).await else {
            return StatusCode::BAD_GATEWAY.into_response();
        };
        let Ok(mut reply) = serde_json::from_slice::<Value>(&bytes) else {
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
            }
            return final_json(reply, &turn.aliases, &notices, None);
        }
        if let Some(approval) = turn.approval_request(chat, &calls).await {
            reply["choices"][0] = json!({"index": 0, "finish_reason": "stop",
                "message": {"role": "assistant", "content": ""}});
            return final_json(reply, &turn.aliases, &notices, Some(approval));
        }
        turn.messages.push(message);
        for call in &calls {
            turn.run_call(&chat.db, call).await;
        }
        round += 1;
    }
}
