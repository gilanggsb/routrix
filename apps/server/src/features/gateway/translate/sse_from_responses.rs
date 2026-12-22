use serde_json::{Value, json};

use crate::stream::SseFrame;

use super::{
    StreamTranslatorState,
    sse_from_upstream::{
        done_frame, normal_finish, open_tool_call, openai_chunk_frame, tool_arguments_frame,
        tool_position,
    },
};

pub(super) fn responses_sse_to_openai(
    frame: &SseFrame,
    state: &mut StreamTranslatorState,
) -> Vec<SseFrame> {
    let Ok(val) = serde_json::from_str::<Value>(&frame.data) else {
        return Vec::new();
    };
    let kind = frame
        .event
        .as_deref()
        .or_else(|| val.get("type").and_then(Value::as_str))
        .unwrap_or("");
    if kind == "response.created"
        && let Some(resp) = val.get("response").and_then(Value::as_object)
    {
        if let Some(rid) = resp.get("id").and_then(Value::as_str) {
            state.response_id = Some(rid.to_owned());
        }
        if let Some(mdl) = resp.get("model").and_then(Value::as_str) {
            state.model = Some(mdl.to_owned());
        }
    }
    let id = state
        .response_id
        .as_deref()
        .unwrap_or("chatcmpl-resp")
        .to_owned();
    let model = state.model.as_deref().unwrap_or("").to_owned();

    match kind {
        "response.created" => {
            vec![openai_chunk_frame(
                &id,
                &model,
                json!({ "role": "assistant" }),
                None,
                None,
            )]
        }
        "response.output_item.added" => responses_output_item_added(&val, &id, &model, state),
        "response.output_text.delta" => {
            let delta = val.get("delta").and_then(Value::as_str).unwrap_or("");
            vec![openai_chunk_frame(
                &id,
                &model,
                json!({ "content": delta }),
                None,
                None,
            )]
        }
        "response.function_call_arguments.delta" => {
            responses_tool_arguments_delta(&val, &id, &model, state)
        }
        "response.function_call_arguments.done" => {
            let full = val.get("arguments").and_then(Value::as_str).unwrap_or("");
            responses_unsent_arguments(output_index(&val), full, &id, &model, state)
        }
        "response.output_item.done" => responses_output_item_done(&val, &id, &model, state),
        "response.completed" => responses_completed(&val, &id, &model, normal_finish(state), state),
        // A token or content limit, not an error.
        "response.incomplete" => {
            let finish = match val
                .pointer("/response/incomplete_details/reason")
                .and_then(Value::as_str)
            {
                Some("content_filter") => "content_filter",
                _ => "length",
            };
            responses_completed(&val, &id, &model, finish, state)
        }
        _ => Vec::new(),
    }
}

fn output_index(val: &Value) -> usize {
    val.get("output_index").and_then(Value::as_u64).unwrap_or(0) as usize
}

fn function_call_item(val: &Value) -> Option<&Value> {
    val.get("item")
        .filter(|item| item.get("type").and_then(Value::as_str) == Some("function_call"))
}

/// A delta for a call that was never added is skipped: `output_item.done` still has it all.
fn responses_tool_arguments_delta(
    val: &Value,
    id: &str,
    model: &str,
    state: &mut StreamTranslatorState,
) -> Vec<SseFrame> {
    let delta = val.get("delta").and_then(Value::as_str).unwrap_or("");
    let Some(index) = tool_position(state, output_index(val)) else {
        return Vec::new();
    };
    state.tool_calls[index].arguments_sent += delta.len();
    vec![tool_arguments_frame(id, model, index, delta)]
}

/// Sends only the part of the complete `arguments` that no delta carried.
fn responses_unsent_arguments(
    upstream_index: usize,
    full: &str,
    id: &str,
    model: &str,
    state: &mut StreamTranslatorState,
) -> Vec<SseFrame> {
    let Some(index) = tool_position(state, upstream_index) else {
        return Vec::new();
    };
    let call = &mut state.tool_calls[index];
    let Some(rest) = full.get(call.arguments_sent..).filter(|r| !r.is_empty()) else {
        return Vec::new();
    };
    call.arguments_sent = full.len();
    vec![tool_arguments_frame(id, model, index, rest)]
}

fn responses_output_item_added(
    val: &Value,
    id: &str,
    model: &str,
    state: &mut StreamTranslatorState,
) -> Vec<SseFrame> {
    let Some(item) = function_call_item(val) else {
        return Vec::new();
    };
    let call_id = item
        .get("call_id")
        .or_else(|| item.get("id"))
        .and_then(Value::as_str);
    let name = item.get("name").and_then(Value::as_str).unwrap_or("");
    vec![open_tool_call(
        state,
        output_index(val),
        call_id,
        name,
        id,
        model,
    )]
}

fn responses_output_item_done(
    val: &Value,
    id: &str,
    model: &str,
    state: &mut StreamTranslatorState,
) -> Vec<SseFrame> {
    let Some(item) = function_call_item(val) else {
        return Vec::new();
    };
    let upstream_index = output_index(val);
    let mut frames = if tool_position(state, upstream_index).is_none() {
        responses_output_item_added(val, id, model, state)
    } else {
        Vec::new()
    };
    let full = item.get("arguments").and_then(Value::as_str).unwrap_or("");
    frames.extend(responses_unsent_arguments(
        upstream_index,
        full,
        id,
        model,
        state,
    ));
    frames
}

fn responses_completed(
    val: &Value,
    id: &str,
    model: &str,
    finish: &str,
    state: &mut StreamTranslatorState,
) -> Vec<SseFrame> {
    let usage = val
        .get("response")
        .and_then(|r| r.get("usage"))
        .and_then(Value::as_object)
        .map(|u| {
            let in_tok = u
                .get("input_tokens")
                .and_then(Value::as_i64)
                .unwrap_or(0)
                .max(0);
            let out_tok = u
                .get("output_tokens")
                .and_then(Value::as_i64)
                .unwrap_or(0)
                .max(0);
            let cached_tok = u
                .get("input_tokens_details")
                .and_then(|d| d.get("cached_tokens"))
                .and_then(Value::as_i64)
                .unwrap_or(0)
                .max(0);
            let mut usage_obj = serde_json::Map::new();
            usage_obj.insert("prompt_tokens".to_owned(), json!(in_tok));
            usage_obj.insert("completion_tokens".to_owned(), json!(out_tok));
            usage_obj.insert("total_tokens".to_owned(), json!(in_tok + out_tok));
            if cached_tok > 0 {
                usage_obj.insert(
                    "prompt_tokens_details".to_owned(),
                    json!({ "cached_tokens": cached_tok }),
                );
            }
            Value::Object(usage_obj)
        });
    let mut frames = vec![openai_chunk_frame(
        id,
        model,
        json!({}),
        Some(finish),
        usage,
    )];
    if !state.sent_done {
        state.sent_done = true;
        frames.push(done_frame());
    }
    frames
}
