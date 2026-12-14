use serde_json::{Value, json};

use crate::stream::SseFrame;

use super::{
    StreamTranslatorState,
    sse_from_upstream::{done_frame, emit_done_once, openai_chunk_frame},
};

pub(super) fn claude_sse_to_openai(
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
    if kind == "message_start"
        && let Some(m) = val.get("message").and_then(Value::as_object)
    {
        if let Some(mid) = m.get("id").and_then(Value::as_str) {
            state.response_id = Some(mid.to_owned());
        }
        if let Some(mdl) = m.get("model").and_then(Value::as_str) {
            state.model = Some(mdl.to_owned());
        }
        if let Some(in_tok) = m
            .get("usage")
            .and_then(|u| u.get("input_tokens"))
            .and_then(Value::as_i64)
        {
            state.input_tokens = in_tok.max(0);
        }
        if let Some(cached_tok) = m
            .get("usage")
            .and_then(|u| u.get("cache_read_input_tokens"))
            .and_then(Value::as_i64)
        {
            state.cached_tokens = cached_tok.max(0);
        }
    }
    let id = state
        .response_id
        .as_deref()
        .unwrap_or("chatcmpl-claude")
        .to_owned();
    let model = state.model.as_deref().unwrap_or("").to_owned();

    match kind {
        "message_start" => {
            vec![openai_chunk_frame(
                &id,
                &model,
                json!({ "role": "assistant" }),
                None,
                None,
            )]
        }
        "content_block_start" => claude_block_start(&val, &id, &model, state),
        "content_block_delta" => claude_block_delta(&val, &id, &model, state),
        "message_delta" => claude_message_delta(&val, &id, &model, state),
        "message_stop" => emit_done_once(state),
        _ => Vec::new(),
    }
}

fn claude_block_start(
    val: &Value,
    id: &str,
    model: &str,
    state: &mut StreamTranslatorState,
) -> Vec<SseFrame> {
    let idx = val.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
    let Some(blk) = val.get("content_block").and_then(Value::as_object) else {
        return Vec::new();
    };
    if blk.get("type").and_then(Value::as_str) != Some("tool_use") {
        return Vec::new();
    }
    let tc_id = blk
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or("call_0")
        .to_owned();
    let name = blk
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    state
        .tool_ids_by_index
        .push((idx, tc_id.clone(), name.clone()));
    vec![openai_chunk_frame(
        id,
        model,
        json!({
            "tool_calls": [{
                "index": idx,
                "id": tc_id,
                "type": "function",
                "function": { "name": name, "arguments": "" }
            }]
        }),
        None,
        None,
    )]
}

fn claude_block_delta(
    val: &Value,
    id: &str,
    model: &str,
    state: &StreamTranslatorState,
) -> Vec<SseFrame> {
    let idx = val.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
    let Some(delta) = val.get("delta").and_then(Value::as_object) else {
        return Vec::new();
    };
    match delta.get("type").and_then(Value::as_str) {
        Some("text_delta") => {
            let text = delta.get("text").and_then(Value::as_str).unwrap_or("");
            vec![openai_chunk_frame(
                id,
                model,
                json!({ "content": text }),
                None,
                None,
            )]
        }
        Some("thinking_delta") => {
            let text = delta.get("thinking").and_then(Value::as_str).unwrap_or("");
            vec![openai_chunk_frame(
                id,
                model,
                json!({ "reasoning_content": text }),
                None,
                None,
            )]
        }
        Some("input_json_delta") => claude_input_json_delta(delta, idx, id, model, state),
        _ => Vec::new(),
    }
}

fn claude_input_json_delta(
    delta: &serde_json::Map<String, Value>,
    idx: usize,
    id: &str,
    model: &str,
    state: &StreamTranslatorState,
) -> Vec<SseFrame> {
    let part = delta
        .get("partial_json")
        .and_then(Value::as_str)
        .unwrap_or("");
    let tc_id = state
        .tool_ids_by_index
        .iter()
        .find(|(i, _, _)| *i == idx)
        .map(|(_, tid, _)| tid.clone())
        .unwrap_or_else(|| format!("call_{idx}"));
    vec![openai_chunk_frame(
        id,
        model,
        json!({
            "tool_calls": [{
                "index": idx,
                "id": tc_id,
                "type": "function",
                "function": { "arguments": part }
            }]
        }),
        None,
        None,
    )]
}

fn claude_message_delta(
    val: &Value,
    id: &str,
    model: &str,
    state: &mut StreamTranslatorState,
) -> Vec<SseFrame> {
    let stop = val
        .get("delta")
        .and_then(|d| d.get("stop_reason"))
        .and_then(Value::as_str);
    let finish = match stop {
        Some("tool_use") => "tool_calls",
        Some("max_tokens") => "length",
        _ => "stop",
    };
    let usage = val.get("usage").and_then(Value::as_object).map(|u| {
        let in_tok = u
            .get("input_tokens")
            .and_then(Value::as_i64)
            .unwrap_or(state.input_tokens)
            .max(state.input_tokens);
        let out_tok = u
            .get("output_tokens")
            .and_then(Value::as_i64)
            .unwrap_or(0)
            .max(0);
        let cached_tok = u
            .get("cache_read_input_tokens")
            .and_then(Value::as_i64)
            .unwrap_or(state.cached_tokens)
            .max(state.cached_tokens);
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
