use serde_json::{Value, json};

use crate::stream::SseFrame;

use super::{
    FormatLabel, StreamTranslatorState,
    response::response_to_openai,
    sse_from_upstream::{done_frame, openai_chunk_frame},
};

pub(super) fn sse_event(event: &str, data: Value) -> SseFrame {
    SseFrame {
        event: Some(event.to_owned()),
        data: data.to_string(),
        id: None,
        retry: None,
    }
}

/// Streams a complete JSON answer to a client that asked for a stream.
pub fn render_json_as_sse_frames(client_format: FormatLabel, client_json: &Value) -> Vec<SseFrame> {
    let openai =
        response_to_openai(client_format, client_json).unwrap_or_else(|_| client_json.clone());
    let answer = answer_chunk(&openai);
    let mut state = StreamTranslatorState::default();
    let mut frames = match client_format {
        FormatLabel::OpenAi => vec![answer],
        FormatLabel::Claude => state.claude.write(&answer),
        FormatLabel::OpenAiResponses => state.responses.write(&answer),
    };
    frames.extend(finish_frames_for(client_format, &mut state));
    if client_format == FormatLabel::OpenAiResponses {
        keep_original_response(&mut frames, client_json);
    }
    frames
}

/// The whole answer as one Chat chunk.
fn answer_chunk(openai: &Value) -> SseFrame {
    let text_at = |path: &str| openai.pointer(path).and_then(Value::as_str);
    let mut delta = json!({
        "role": "assistant",
        "content": text_at("/choices/0/message/content").unwrap_or(""),
    });
    let calls = openai
        .pointer("/choices/0/message/tool_calls")
        .and_then(Value::as_array)
        .filter(|calls| !calls.is_empty());
    if let Some(calls) = calls {
        let mut calls = calls.clone();
        for (index, call) in calls.iter_mut().enumerate() {
            if let Some(call) = call.as_object_mut() {
                call.insert("index".to_owned(), json!(index));
            }
        }
        delta["tool_calls"] = Value::Array(calls);
    }
    openai_chunk_frame(
        text_at("/id").unwrap_or("chatcmpl-single"),
        text_at("/model").unwrap_or(""),
        delta,
        Some(text_at("/choices/0/finish_reason").unwrap_or("stop")),
        openai.get("usage").cloned(),
    )
}

/// The upstream body has fields and items, such as reasoning, that the stream does not carry.
fn keep_original_response(frames: &mut [SseFrame], client_json: &Value) {
    if let Some(last) = frames.last_mut()
        && last.event.as_deref() == Some("response.completed")
        && let Ok(mut data) = serde_json::from_str::<Value>(&last.data)
    {
        data["response"] = client_json.clone();
        last.data = data.to_string();
    }
}

pub(super) fn finish_frames_for(
    to: FormatLabel,
    state: &mut StreamTranslatorState,
) -> Vec<SseFrame> {
    match to {
        FormatLabel::OpenAi => vec![done_frame()],
        FormatLabel::Claude => state.claude.close(),
        FormatLabel::OpenAiResponses => state.responses.close(),
    }
}
