use serde_json::{Value, json};

use crate::stream::SseFrame;

use super::super::sse_from_upstream::done_frame;
use super::super::*;
use super::stream_support::{
    assert_same_calls, calls_of, chunk, event_types, openai_turn_with_tools, tool_chunk,
    translate_all,
};

#[test]
fn openai_stream_to_claude_keeps_tool_calls() {
    let frames = translate_all(FormatLabel::Claude, &openai_turn_with_tools());
    assert_eq!(
        event_types(&frames),
        [
            "message_start",
            "content_block_start", // text
            "content_block_delta",
            "content_block_delta",
            "content_block_stop",  // text closes before the tool opens
            "content_block_start", // tool 0
            "content_block_delta",
            "content_block_delta",
            "content_block_stop",
            "content_block_start", // tool 1
            "content_block_delta",
            "content_block_stop",
            "message_delta",
            "message_stop",
        ]
    );
    let data: Vec<Value> = frames
        .iter()
        .map(|f| serde_json::from_str(&f.data).unwrap())
        .collect();
    assert_eq!(data[1]["content_block"]["type"], "text");
    assert_eq!(data[5]["content_block"]["type"], "tool_use");
    assert_eq!(data[5]["content_block"]["id"], "call_a");
    assert_eq!(data[5]["content_block"]["name"], "get_weather");
    assert_eq!(data[5]["index"], 1);
    assert_eq!(data[6]["delta"]["type"], "input_json_delta");
    assert_eq!(data[9]["index"], 2);
    assert_eq!(data[9]["content_block"]["id"], "call_1");
    assert_eq!(data[12]["delta"]["stop_reason"], "tool_use");

    let agg =
        aggregate_sse_to_client_json(FormatLabel::Claude, FormatLabel::OpenAi, &frames).unwrap();
    assert_eq!(agg["choices"][0]["message"]["content"], "hello");
    assert_same_calls(&agg);
}

#[test]
fn openai_stream_to_claude_closes_open_block_without_finish_reason() {
    let input = [chunk(json!({ "content": "hi" }), None), done_frame()];
    let types = event_types(&translate_all(FormatLabel::Claude, &input));
    assert_eq!(
        types,
        [
            "message_start",
            "content_block_start",
            "content_block_delta",
            "content_block_stop",
            "message_stop"
        ]
    );
}

#[test]
fn openai_stream_to_claude_text_after_tool_opens_a_new_block() {
    let input = [
        tool_chunk(0, Some("call_a"), Some("f"), "{}"),
        chunk(json!({ "content": "after" }), None),
        chunk(json!({}), Some("stop")),
        done_frame(),
    ];
    let frames = translate_all(FormatLabel::Claude, &input);
    let starts: Vec<Value> = frames
        .iter()
        .map(|f| serde_json::from_str::<Value>(&f.data).unwrap())
        .filter(|v| v["type"] == "content_block_start")
        .collect();
    assert_eq!(starts.len(), 2);
    assert_eq!(starts[1]["index"], 1);
    assert_eq!(starts[1]["content_block"]["type"], "text");
    // A `stop` finish that carried a tool call still ends the turn with tool_use.
    let delta = frames
        .iter()
        .map(|f| serde_json::from_str::<Value>(&f.data).unwrap())
        .find(|v| v["type"] == "message_delta")
        .unwrap();
    assert_eq!(delta["delta"]["stop_reason"], "tool_use");
}

#[test]
fn openai_stream_to_claude_interleaved_tool_deltas_keep_one_open_block() {
    let input = [
        tool_chunk(0, Some("call_a"), Some("get_weather"), "{\"city\":"),
        tool_chunk(1, Some("call_b"), Some("get_time"), "{\"tz\":"),
        tool_chunk(0, None, None, "\"Jakarta\"}"),
        tool_chunk(1, None, None, "\"UTC\"}"),
        chunk(json!({}), Some("tool_calls")),
        done_frame(),
    ];
    let frames = translate_all(FormatLabel::Claude, &input);
    assert_one_open_block_at_a_time(&frames);
    let agg =
        aggregate_sse_to_client_json(FormatLabel::Claude, FormatLabel::OpenAi, &frames).unwrap();
    let calls = calls_of(&agg);
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].0, "call_a");
    assert_eq!(calls[0].2, "{\"city\":\"Jakarta\"}");
    assert_eq!(calls[1].0, "call_b");
    assert_eq!(calls[1].2, "{\"tz\":\"UTC\"}");
}

/// At most one block is open, and no delta goes to a block that is not open.
fn assert_one_open_block_at_a_time(frames: &[SseFrame]) {
    let mut open: Option<u64> = None;
    for frame in frames {
        let event: Value = serde_json::from_str(&frame.data).unwrap();
        match event["type"].as_str().unwrap() {
            "content_block_start" => {
                assert!(open.is_none(), "a block started inside another block");
                open = event["index"].as_u64();
            }
            "content_block_delta" => assert_eq!(open, event["index"].as_u64()),
            "content_block_stop" => {
                assert_eq!(open, event["index"].as_u64());
                open = None;
            }
            _ => {}
        }
    }
    assert!(open.is_none());
}

#[test]
fn openai_stream_to_claude_holds_text_that_arrives_inside_a_tool_block() {
    let input = [
        tool_chunk(0, Some("call_a"), Some("get_weather"), "{\"city\":"),
        chunk(json!({ "content": "note " }), None),
        chunk(json!({ "content": "text" }), None),
        tool_chunk(0, None, None, "\"Jakarta\"}"),
        chunk(json!({}), Some("tool_calls")),
        done_frame(),
    ];
    let frames = translate_all(FormatLabel::Claude, &input);
    assert_one_open_block_at_a_time(&frames);
    let agg =
        aggregate_sse_to_client_json(FormatLabel::Claude, FormatLabel::OpenAi, &frames).unwrap();
    // The tool arguments are whole, and the text reached the client after the tool block.
    assert_eq!(agg["choices"][0]["message"]["content"], "note text");
    let calls = calls_of(&agg);
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].2, "{\"city\":\"Jakarta\"}");
    let types = event_types(&frames);
    let text_start = types
        .iter()
        .rposition(|t| t == "content_block_start")
        .unwrap();
    let tool_stop = types
        .iter()
        .position(|t| t == "content_block_stop")
        .unwrap();
    assert!(tool_stop < text_start);
}

#[test]
fn openai_stream_to_claude_waits_for_the_tool_name() {
    let input = [
        tool_chunk(0, Some("call_a"), None, ""),
        tool_chunk(0, None, Some("get_weather"), ""),
        tool_chunk(0, None, None, "{}"),
        chunk(json!({}), Some("tool_calls")),
        done_frame(),
    ];
    let frames = translate_all(FormatLabel::Claude, &input);
    let start = frames
        .iter()
        .map(|f| serde_json::from_str::<Value>(&f.data).unwrap())
        .find(|v| v["type"] == "content_block_start")
        .unwrap();
    assert_eq!(start["content_block"]["name"], "get_weather");
    assert_eq!(start["content_block"]["id"], "call_a");
}
