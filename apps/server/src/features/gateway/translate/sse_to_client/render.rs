use serde_json::{Value, json};

use crate::stream::SseFrame;

use super::{
    super::{
        FormatLabel, StreamTranslatorState, extract_usage_tokens_with_cached,
        response::response_to_openai,
        sse_from_upstream::{done_frame, openai_chunk_frame},
    },
    claude_blocks::ClaudeBlocks,
    common::{ToolDelta, sse_event},
    responses_items::ResponsesItems,
};

pub fn render_json_as_sse_frames(client_format: FormatLabel, client_json: &Value) -> Vec<SseFrame> {
    let openai =
        response_to_openai(client_format, client_json).unwrap_or_else(|_| client_json.clone());
    let id = openai
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or("chatcmpl-single");
    let model = openai.get("model").and_then(Value::as_str).unwrap_or("");
    let choice = openai
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|c| c.first());
    let text = choice
        .and_then(|c| c.get("message"))
        .and_then(|m| m.get("content"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let finish = choice
        .and_then(|c| c.get("finish_reason"))
        .and_then(Value::as_str)
        .unwrap_or("stop");
    let usage = openai.get("usage").cloned();
    let tool_calls = choice.map(message_tool_calls).unwrap_or_default();

    match client_format {
        FormatLabel::OpenAi => {
            render_openai_sse_frames(id, model, text, finish, &tool_calls, usage)
        }
        FormatLabel::Claude => {
            render_claude_sse_frames(id, model, text, finish, &tool_calls, client_json)
        }
        FormatLabel::OpenAiResponses => {
            render_responses_sse_frames(id, model, text, &tool_calls, client_json)
        }
    }
}

fn render_openai_sse_frames(
    id: &str,
    model: &str,
    text: &str,
    finish: &str,
    tool_calls: &[Value],
    usage: Option<Value>,
) -> Vec<SseFrame> {
    if tool_calls.is_empty() {
        return vec![
            openai_chunk_frame(
                id,
                model,
                json!({ "role": "assistant", "content": text }),
                Some(finish),
                usage,
            ),
            done_frame(),
        ];
    }
    let mut frames = Vec::new();
    let mut tool_delta = json!({ "tool_calls": tool_calls });
    if text.is_empty() {
        tool_delta["role"] = json!("assistant");
    } else {
        frames.push(openai_chunk_frame(
            id,
            model,
            json!({ "role": "assistant", "content": text }),
            None,
            None,
        ));
    }
    frames.push(openai_chunk_frame(
        id,
        model,
        tool_delta,
        Some("tool_calls"),
        usage,
    ));
    frames.push(done_frame());
    frames
}

/// `message.tool_calls` of a non-stream OpenAI choice, shaped as streamed `delta.tool_calls`.
fn message_tool_calls(choice: &Value) -> Vec<Value> {
    let calls = choice
        .get("message")
        .and_then(|m| m.get("tool_calls"))
        .and_then(Value::as_array);
    calls
        .into_iter()
        .flatten()
        .enumerate()
        .map(|(i, call)| {
            let func = call.get("function");
            json!({
                "index": i,
                "id": call.get("id").cloned().unwrap_or_else(|| json!(format!("call_{i}"))),
                "type": "function",
                "function": {
                    "name": func.and_then(|f| f.get("name")).cloned().unwrap_or_else(|| json!("")),
                    "arguments": func.and_then(|f| f.get("arguments")).cloned().unwrap_or_else(|| json!("")),
                },
            })
        })
        .collect()
}

fn render_claude_sse_frames(
    id: &str,
    model: &str,
    text: &str,
    finish: &str,
    tool_calls: &[Value],
    client_json: &Value,
) -> Vec<SseFrame> {
    let (in_tok, out_tok, cached_tok) =
        extract_usage_tokens_with_cached(FormatLabel::Claude, client_json);
    let mut start_usage = serde_json::Map::new();
    start_usage.insert("input_tokens".to_owned(), json!(in_tok));
    start_usage.insert("output_tokens".to_owned(), json!(0));
    if cached_tok > 0 {
        start_usage.insert("cache_read_input_tokens".to_owned(), json!(cached_tok));
    }
    let mut out = vec![sse_event(
        "message_start",
        json!({
            "type": "message_start",
            "message": { "id": id, "type": "message", "role": "assistant", "model": model, "usage": Value::Object(start_usage) }
        }),
    )];
    let mut blocks = ClaudeBlocks::default();
    if !text.is_empty() || tool_calls.is_empty() {
        blocks.push_text(text, &mut out);
    }
    for call in tool_calls {
        blocks.push_tool(&ToolDelta::parse(call), &mut out);
    }
    blocks.finish(&mut out);
    out.push(sse_event(
        "message_delta",
        json!({
            "type": "message_delta",
            "delta": { "stop_reason": blocks.stop_reason(finish) },
            "usage": { "output_tokens": out_tok }
        }),
    ));
    out.push(sse_event("message_stop", json!({ "type": "message_stop" })));
    out
}

fn render_responses_sse_frames(
    id: &str,
    model: &str,
    text: &str,
    tool_calls: &[Value],
    client_json: &Value,
) -> Vec<SseFrame> {
    let mut out = vec![sse_event(
        "response.created",
        json!({ "type": "response.created", "response": { "id": id, "model": model } }),
    )];
    let mut items = ResponsesItems::default();
    if !text.is_empty() || tool_calls.is_empty() {
        items.push_text(text, &mut out);
    }
    for call in tool_calls {
        items.push_tool(&ToolDelta::parse(call), &mut out);
    }
    items.finish_items(&mut out);
    out.push(sse_event(
        "response.completed",
        json!({ "type": "response.completed", "response": client_json }),
    ));
    out
}

pub(in super::super) fn finish_frames_for(
    to: FormatLabel,
    state: &mut StreamTranslatorState,
) -> Vec<SseFrame> {
    match to {
        FormatLabel::OpenAi => vec![done_frame()],
        FormatLabel::Claude => {
            let mut out = Vec::new();
            state.claude_blocks.finish(&mut out);
            out.push(sse_event("message_stop", json!({ "type": "message_stop" })));
            out
        }
        FormatLabel::OpenAiResponses => {
            let mut out = Vec::new();
            state.responses_items.finish_items(&mut out);
            let mut response = json!({ "status": "completed" });
            let output = state.responses_items.output();
            if !output.is_empty() {
                response["output"] = Value::Array(output);
            }
            out.push(sse_event(
                "response.completed",
                json!({ "type": "response.completed", "response": response }),
            ));
            out
        }
    }
}
