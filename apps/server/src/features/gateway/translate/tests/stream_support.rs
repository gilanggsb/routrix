use serde_json::{Value, json};

use crate::stream::SseFrame;

use super::super::sse_from_upstream::done_frame;
use super::super::*;

pub(super) fn chunk(delta: Value, finish: Option<&str>) -> SseFrame {
    SseFrame {
        event: None,
        data: json!({
            "id": "chatcmpl-t", "model": "m",
            "choices": [{ "index": 0, "delta": delta, "finish_reason": finish }]
        })
        .to_string(),
        id: None,
        retry: None,
    }
}

pub(super) fn tool_chunk(
    index: usize,
    id: Option<&str>,
    name: Option<&str>,
    args: &str,
) -> SseFrame {
    let mut call = json!({ "index": index, "function": { "arguments": args } });
    if let Some(id) = id {
        call["id"] = json!(id);
    }
    if let Some(name) = name {
        call["function"]["name"] = json!(name);
    }
    chunk(json!({ "tool_calls": [call] }), None)
}

/// Text, then two parallel tool calls (arguments split over chunks, the second without an
/// id), then the finish chunk and `[DONE]`.
pub(super) fn openai_turn_with_tools() -> Vec<SseFrame> {
    vec![
        chunk(json!({ "role": "assistant", "content": "he" }), None),
        chunk(json!({ "content": "llo" }), None),
        tool_chunk(0, Some("call_a"), Some("get_weather"), ""),
        tool_chunk(0, None, None, "{\"city\":"),
        tool_chunk(0, None, None, "\"Jakarta\"}"),
        tool_chunk(1, None, Some("get_time"), "{\"tz\":\"UTC\"}"),
        chunk(json!({}), Some("tool_calls")),
        done_frame(),
    ]
}

pub(super) fn translate_all(to: FormatLabel, frames: &[SseFrame]) -> Vec<SseFrame> {
    let mut state = StreamTranslatorState::default();
    frames
        .iter()
        .flat_map(|f| translate_sse_event(FormatLabel::OpenAi, to, f, &mut state))
        .collect()
}

pub(super) fn event_types(frames: &[SseFrame]) -> Vec<String> {
    frames
        .iter()
        .map(|f| {
            let v: Value = serde_json::from_str(&f.data).unwrap();
            v["type"].as_str().unwrap().to_owned()
        })
        .collect()
}

fn expected_tool_calls() -> Value {
    json!([
        { "id": "call_a", "type": "function",
          "function": { "name": "get_weather", "arguments": "{\"city\":\"Jakarta\"}" } },
        { "id": "call_1", "type": "function",
          "function": { "name": "get_time", "arguments": "{\"tz\":\"UTC\"}" } }
    ])
}

/// Same calls (id, name, arguments) whatever indices the aggregator gave them.
pub(super) fn calls_of(agg: &Value) -> Vec<(Value, Value, Value)> {
    agg["choices"][0]["message"]["tool_calls"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| {
            (
                c["id"].clone(),
                c["function"]["name"].clone(),
                c["function"]["arguments"].clone(),
            )
        })
        .collect()
}

pub(super) fn assert_same_calls(agg: &Value) {
    let expected = expected_tool_calls();
    let expected = calls_of(&json!({ "choices": [{ "message": { "tool_calls": expected } }] }));
    assert_eq!(calls_of(agg), expected);
}
