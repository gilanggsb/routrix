use serde_json::{Value, json};

use super::super::*;
use super::stream_support::calls_of;

fn openai_json_with_tools(content: Value) -> Value {
    json!({
        "id": "chatcmpl-1",
        "model": "m",
        "choices": [{
            "index": 0,
            "message": {
                "role": "assistant",
                "content": content,
                "tool_calls": [
                    { "id": "call_a", "type": "function",
                      "function": { "name": "get_weather", "arguments": "{\"city\":\"Jakarta\"}" } },
                    { "id": "call_b", "type": "function",
                      "function": { "name": "get_time", "arguments": "{\"tz\":\"UTC\"}" } }
                ]
            },
            "finish_reason": "tool_calls"
        }],
        "usage": { "prompt_tokens": 3, "completion_tokens": 5, "total_tokens": 8 }
    })
}

#[test]
fn openai_stream_fallback_emits_tool_calls() {
    let upstream = openai_json_with_tools(Value::Null);
    let frames = render_json_as_sse_frames(FormatLabel::OpenAi, &upstream);
    assert!(frames.last().unwrap().is_done());
    let agg =
        aggregate_sse_to_client_json(FormatLabel::OpenAi, FormatLabel::OpenAi, &frames).unwrap();
    assert_eq!(
        agg["choices"][0]["message"]["tool_calls"],
        upstream["choices"][0]["message"]["tool_calls"]
    );
    assert_eq!(agg["choices"][0]["finish_reason"], "tool_calls");
}

#[test]
fn openai_stream_fallback_emits_text_then_tool_calls() {
    let upstream = openai_json_with_tools(json!("hello"));
    let frames = render_json_as_sse_frames(FormatLabel::OpenAi, &upstream);
    let first: Value = serde_json::from_str(&frames[0].data).unwrap();
    assert_eq!(first["choices"][0]["delta"]["content"], "hello");
    let second: Value = serde_json::from_str(&frames[1].data).unwrap();
    assert!(second["choices"][0]["delta"]["tool_calls"].is_array());
    let agg =
        aggregate_sse_to_client_json(FormatLabel::OpenAi, FormatLabel::OpenAi, &frames).unwrap();
    assert_eq!(agg["choices"][0]["message"]["content"], "hello");
    assert_eq!(
        agg["choices"][0]["message"]["tool_calls"],
        upstream["choices"][0]["message"]["tool_calls"]
    );
}

#[test]
fn openai_stream_fallback_without_tool_calls_is_single_chunk() {
    let upstream = json!({
        "id": "chatcmpl-2", "model": "m",
        "choices": [{ "index": 0, "message": { "role": "assistant", "content": "hi" }, "finish_reason": "stop" }]
    });
    let frames = render_json_as_sse_frames(FormatLabel::OpenAi, &upstream);
    assert_eq!(frames.len(), 2);
    let first: Value = serde_json::from_str(&frames[0].data).unwrap();
    assert_eq!(
        first["choices"][0]["delta"],
        json!({ "role": "assistant", "content": "hi" })
    );
    assert_eq!(first["choices"][0]["finish_reason"], "stop");
    assert!(frames[1].is_done());
}

#[test]
fn json_fallback_keeps_tool_calls_for_claude_and_responses() {
    let upstream = openai_json_with_tools(json!("hello"));
    for client in [FormatLabel::Claude, FormatLabel::OpenAiResponses] {
        let client_json = translate_response(FormatLabel::OpenAi, client, &upstream).unwrap();
        let frames = render_json_as_sse_frames(client, &client_json);
        let agg = aggregate_sse_to_client_json(client, FormatLabel::OpenAi, &frames).unwrap();
        assert_eq!(agg["choices"][0]["message"]["content"], "hello");
        let calls = calls_of(&agg);
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].0, "call_a");
        assert_eq!(calls[1].1, "get_time");
        assert_eq!(calls[1].2, "{\"tz\":\"UTC\"}");
    }
}
