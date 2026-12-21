use serde_json::{Value, json};

use crate::stream::SseFrame;

use super::{
    FormatLabel, StreamTranslatorState, extract_usage_tokens_with_cached,
    response::response_to_openai,
    sse_from_upstream::{done_frame, openai_chunk_frame},
};

fn sse_event(event: &str, data: Value) -> SseFrame {
    SseFrame {
        event: Some(event.to_owned()),
        data: data.to_string(),
        id: None,
        retry: None,
    }
}

pub(super) fn openai_sse_to_claude(
    oa: &SseFrame,
    state: &mut StreamTranslatorState,
) -> Vec<SseFrame> {
    if oa.is_done() {
        return vec![sse_event("message_stop", json!({ "type": "message_stop" }))];
    }
    let Ok(val) = serde_json::from_str::<Value>(&oa.data) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    if !state.started {
        state.started = true;
        let id = val
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("msg_stream");
        let model = val.get("model").and_then(Value::as_str).unwrap_or("");
        out.push(sse_event(
            "message_start",
            json!({
                "type": "message_start",
                "message": { "id": id, "type": "message", "role": "assistant", "model": model }
            }),
        ));
    }
    if let Some(choice) = val
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|c| c.first())
    {
        append_openai_choice_to_claude(choice, &mut out);
    }
    out
}

fn append_openai_choice_to_claude(choice: &Value, out: &mut Vec<SseFrame>) {
    if let Some(text) = choice
        .get("delta")
        .and_then(|d| d.get("content"))
        .and_then(Value::as_str)
        && !text.is_empty()
    {
        out.push(sse_event(
            "content_block_delta",
            json!({
                "type": "content_block_delta",
                "index": 0,
                "delta": { "type": "text_delta", "text": text }
            }),
        ));
    }
    if let Some(finish) = choice.get("finish_reason").and_then(Value::as_str) {
        let stop_reason = match finish {
            "tool_calls" => "tool_use",
            "length" => "max_tokens",
            _ => "end_turn",
        };
        out.push(sse_event(
            "message_delta",
            json!({ "type": "message_delta", "delta": { "stop_reason": stop_reason } }),
        ));
    }
}

pub(super) fn openai_sse_to_responses(
    oa: &SseFrame,
    state: &mut StreamTranslatorState,
) -> Vec<SseFrame> {
    if oa.is_done() {
        return vec![sse_event(
            "response.completed",
            json!({ "type": "response.completed", "response": { "status": "completed" } }),
        )];
    }
    let Ok(val) = serde_json::from_str::<Value>(&oa.data) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    if !state.started {
        state.started = true;
        out.push(sse_event(
            "response.created",
            json!({
                "type": "response.created",
                "response": {
                    "id": val.get("id").and_then(Value::as_str).unwrap_or("resp_stream"),
                    "model": val.get("model").and_then(Value::as_str).unwrap_or(""),
                }
            }),
        ));
    }
    if let Some(text) = val
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|c| c.first())
        .and_then(|c| c.get("delta"))
        .and_then(|d| d.get("content"))
        .and_then(Value::as_str)
        && !text.is_empty()
    {
        out.push(sse_event(
            "response.output_text.delta",
            json!({ "type": "response.output_text.delta", "delta": text }),
        ));
    }
    out
}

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

    match client_format {
        FormatLabel::OpenAi => {
            let tool_deltas: Vec<Value> = choice
                .and_then(|c| c.get("message"))
                .and_then(|m| m.get("tool_calls"))
                .and_then(Value::as_array)
                .map(|calls| {
                    calls
                        .iter()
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
                })
                .unwrap_or_default();
            if tool_deltas.is_empty() {
                vec![
                    openai_chunk_frame(
                        id,
                        model,
                        json!({ "role": "assistant", "content": text }),
                        Some(finish),
                        usage,
                    ),
                    done_frame(),
                ]
            } else {
                let mut frames = Vec::new();
                let mut tool_delta = json!({ "tool_calls": tool_deltas });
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
        }
        FormatLabel::Claude => render_claude_sse_frames(id, model, text, finish, client_json),
        FormatLabel::OpenAiResponses => vec![
            sse_event(
                "response.created",
                json!({ "type": "response.created", "response": { "id": id, "model": model } }),
            ),
            sse_event(
                "response.output_text.delta",
                json!({ "type": "response.output_text.delta", "delta": text }),
            ),
            sse_event(
                "response.completed",
                json!({ "type": "response.completed", "response": client_json }),
            ),
        ],
    }
}

fn render_claude_sse_frames(
    id: &str,
    model: &str,
    text: &str,
    finish: &str,
    client_json: &Value,
) -> Vec<SseFrame> {
    let (in_tok, out_tok, cached_tok) =
        extract_usage_tokens_with_cached(FormatLabel::Claude, client_json);
    let stop_reason = if finish == "tool_calls" {
        "tool_use"
    } else {
        "end_turn"
    };
    let mut start_usage = serde_json::Map::new();
    start_usage.insert("input_tokens".to_owned(), json!(in_tok));
    start_usage.insert("output_tokens".to_owned(), json!(0));
    if cached_tok > 0 {
        start_usage.insert("cache_read_input_tokens".to_owned(), json!(cached_tok));
    }
    vec![
        sse_event(
            "message_start",
            json!({
                "type": "message_start",
                "message": { "id": id, "type": "message", "role": "assistant", "model": model, "usage": Value::Object(start_usage) }
            }),
        ),
        sse_event(
            "content_block_delta",
            json!({
                "type": "content_block_delta",
                "index": 0,
                "delta": { "type": "text_delta", "text": text }
            }),
        ),
        sse_event(
            "message_delta",
            json!({
                "type": "message_delta",
                "delta": { "stop_reason": stop_reason },
                "usage": { "output_tokens": out_tok }
            }),
        ),
        sse_event("message_stop", json!({ "type": "message_stop" })),
    ]
}

pub(super) fn finish_frames_for(to: FormatLabel, _state: &StreamTranslatorState) -> Vec<SseFrame> {
    match to {
        FormatLabel::OpenAi => vec![done_frame()],
        FormatLabel::Claude => vec![sse_event("message_stop", json!({ "type": "message_stop" }))],
        FormatLabel::OpenAiResponses => vec![sse_event(
            "response.completed",
            json!({ "type": "response.completed", "response": { "status": "completed" } }),
        )],
    }
}
