use serde_json::{Map, Value, json};

use crate::stream::SseFrame;

use super::{StreamTranslatorState, UpstreamToolCall};

pub(super) fn emit_done_once(state: &mut StreamTranslatorState) -> Vec<SseFrame> {
    if state.sent_done {
        Vec::new()
    } else {
        state.sent_done = true;
        vec![done_frame()]
    }
}

pub(super) fn tool_position(state: &StreamTranslatorState, upstream_index: usize) -> Option<usize> {
    state
        .tool_calls
        .iter()
        .position(|call| call.upstream_index == upstream_index)
}

/// Registers a tool call and builds its first chunk, the only one with `id` and `name`.
pub(super) fn open_tool_call(
    state: &mut StreamTranslatorState,
    upstream_index: usize,
    call_id: Option<&str>,
    name: &str,
    id: &str,
    model: &str,
) -> SseFrame {
    let index = state.tool_calls.len();
    state.tool_calls.push(UpstreamToolCall {
        upstream_index,
        ..UpstreamToolCall::default()
    });
    let call_id = call_id.map_or_else(|| format!("call_{index}"), str::to_owned);
    let delta = json!({
        "tool_calls": [{
            "index": index,
            "id": call_id,
            "type": "function",
            "function": { "name": name, "arguments": "" }
        }]
    });
    openai_chunk_frame(id, model, delta, None, None)
}

pub(super) fn tool_arguments_frame(id: &str, model: &str, index: usize, part: &str) -> SseFrame {
    let delta = json!({
        "tool_calls": [{ "index": index, "function": { "arguments": part } }]
    });
    openai_chunk_frame(id, model, delta, None, None)
}

/// The finish reason of an answer that was not cut short.
pub(super) fn normal_finish(state: &StreamTranslatorState) -> &'static str {
    if state.tool_calls.is_empty() {
        "stop"
    } else {
        "tool_calls"
    }
}

pub(super) fn openai_chunk_frame(
    id: &str,
    model: &str,
    delta: Value,
    finish_reason: Option<&str>,
    usage: Option<Value>,
) -> SseFrame {
    let mut obj = Map::new();
    obj.insert("id".to_owned(), Value::String(id.to_owned()));
    obj.insert(
        "object".to_owned(),
        Value::String("chat.completion.chunk".to_owned()),
    );
    if !model.is_empty() {
        obj.insert("model".to_owned(), Value::String(model.to_owned()));
    }
    obj.insert(
        "choices".to_owned(),
        json!([{ "index": 0, "delta": delta, "finish_reason": finish_reason }]),
    );
    if let Some(u) = usage {
        obj.insert("usage".to_owned(), u);
    }
    SseFrame {
        event: None,
        data: Value::Object(obj).to_string(),
        id: None,
        retry: None,
    }
}

pub(in super::super) fn done_frame() -> SseFrame {
    SseFrame {
        event: None,
        data: "[DONE]".to_owned(),
        id: None,
        retry: None,
    }
}
