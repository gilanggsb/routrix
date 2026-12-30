use serde_json::{Value, json};

use crate::stream::SseFrame;

use super::super::sse_from_upstream::done_frame;
use super::super::*;
use super::stream_support::{
    assert_same_calls, chunk, event_types, openai_turn_with_tools, tool_chunk, translate_all,
};

#[test]
fn openai_stream_to_responses_keeps_tool_calls() {
    let frames = translate_all(FormatLabel::OpenAiResponses, &openai_turn_with_tools());
    assert_eq!(
        event_types(&frames),
        [
            "response.created",
            "response.output_item.added", // message, output_index 0
            "response.content_part.added",
            "response.output_text.delta",
            "response.output_text.delta",
            "response.output_text.done", // text closes before the tool opens
            "response.content_part.done",
            "response.output_item.done",
            "response.output_item.added", // call_a, output_index 1
            "response.function_call_arguments.delta",
            "response.function_call_arguments.delta",
            "response.output_item.added", // call_1, output_index 2
            "response.function_call_arguments.delta",
            "response.function_call_arguments.done",
            "response.output_item.done",
            "response.function_call_arguments.done",
            "response.output_item.done",
            "response.completed",
        ]
    );
    let data: Vec<Value> = frames
        .iter()
        .map(|f| serde_json::from_str(&f.data).unwrap())
        .collect();
    assert_eq!(data[1]["item"]["type"], "message");
    assert_eq!(data[1]["output_index"], 0);
    assert_eq!(data[2]["part"]["type"], "output_text");
    for delta in [&data[3], &data[4]] {
        assert_eq!(delta["item_id"], "msg_0");
        assert_eq!(delta["output_index"], 0);
        assert_eq!(delta["content_index"], 0);
    }
    assert_eq!(data[8]["output_index"], 1);
    assert_eq!(data[8]["item"]["type"], "function_call");
    assert_eq!(data[8]["item"]["call_id"], "call_a");
    assert_eq!(data[8]["item"]["name"], "get_weather");
    assert_eq!(data[11]["output_index"], 2);
    // The message is finished with its full text in every done event.
    assert_eq!(data[5]["text"], "hello");
    assert_eq!(data[6]["part"]["text"], "hello");
    assert_eq!(data[7]["item"]["content"][0]["text"], "hello");
    assert_eq!(data[7]["item"]["id"], "msg_0");
    assert_eq!(data[13]["arguments"], "{\"city\":\"Jakarta\"}");
    assert_eq!(data[14]["item"]["arguments"], "{\"city\":\"Jakarta\"}");
    let output = data[17]["response"]["output"].as_array().unwrap();
    assert_eq!(output.len(), 3);
    assert_eq!(output[0]["type"], "message");
    assert_eq!(output[0]["content"][0]["text"], "hello");
    assert_eq!(output[2]["call_id"], "call_1");

    let agg =
        aggregate_sse_to_client_json(FormatLabel::OpenAiResponses, FormatLabel::OpenAi, &frames)
            .unwrap();
    assert_eq!(agg["choices"][0]["message"]["content"], "hello");
    assert_same_calls(&agg);
}

#[test]
fn openai_stream_to_responses_text_only_writes_a_message_item() {
    let input = [
        chunk(json!({ "content": "hi" }), None),
        chunk(json!({}), Some("stop")),
        done_frame(),
    ];
    let types = event_types(&translate_all(FormatLabel::OpenAiResponses, &input));
    assert_eq!(
        types,
        [
            "response.created",
            "response.output_item.added",
            "response.content_part.added",
            "response.output_text.delta",
            "response.output_text.done",
            "response.content_part.done",
            "response.output_item.done",
            "response.completed"
        ]
    );
}

fn parsed(frames: &[SseFrame]) -> Vec<Value> {
    frames
        .iter()
        .map(|f| serde_json::from_str(&f.data).unwrap())
        .collect()
}

/// Name arrives after the first argument deltas. The start event carries the name, and the
/// buffered arguments follow it whole.
#[test]
fn late_tool_name_is_kept() {
    let input = [
        tool_chunk(0, Some("call_late"), None, "{\"a\":"),
        tool_chunk(0, None, None, "1,"),
        tool_chunk(0, None, Some("late_name"), "\"b\":2}"),
        chunk(json!({}), Some("tool_calls")),
        done_frame(),
    ];
    let args = "{\"a\":1,\"b\":2}";

    let claude = parsed(&translate_all(FormatLabel::Claude, &input));
    let start = claude
        .iter()
        .find(|v| v["type"] == "content_block_start")
        .unwrap();
    assert_eq!(start["content_block"]["name"], "late_name");
    assert_eq!(start["content_block"]["id"], "call_late");
    let partial: String = claude
        .iter()
        .filter_map(|v| v["delta"]["partial_json"].as_str())
        .collect();
    assert_eq!(partial, args);

    let responses = parsed(&translate_all(FormatLabel::OpenAiResponses, &input));
    let added: Vec<&Value> = responses
        .iter()
        .filter(|v| v["type"] == "response.output_item.added")
        .collect();
    assert_eq!(added.len(), 1);
    assert_eq!(added[0]["item"]["name"], "late_name");
    let partial: String = responses
        .iter()
        .filter(|v| v["type"] == "response.function_call_arguments.delta")
        .filter_map(|v| v["delta"].as_str())
        .collect();
    assert_eq!(partial, args);
    let done = responses
        .iter()
        .find(|v| v["type"] == "response.completed")
        .unwrap();
    assert_eq!(done["response"]["output"][0]["name"], "late_name");
    assert_eq!(done["response"]["output"][0]["arguments"], args);
}

/// The name never arrives: one empty-name start, every argument kept, one warn.
#[test]
fn tool_without_a_name_opens_empty_at_the_end() {
    // Indices 11 and 12 are used by no other test, so each log line is this test's own.
    for (to, index) in [
        (FormatLabel::Claude, 11),
        (FormatLabel::OpenAiResponses, 12),
    ] {
        let input = [
            tool_chunk(index, Some("call_x"), None, "{\"a\":"),
            tool_chunk(index, None, None, "1}"),
            chunk(json!({}), Some("tool_calls")),
            done_frame(),
        ];
        let frames = parsed(&translate_all(to, &input));
        let (starts, partial): (usize, String) = if to == FormatLabel::Claude {
            let starts = frames
                .iter()
                .filter(|v| v["type"] == "content_block_start" && v["content_block"]["name"] == "")
                .count();
            let partial = frames
                .iter()
                .filter_map(|v| v["delta"]["partial_json"].as_str())
                .collect();
            (starts, partial)
        } else {
            let starts = frames
                .iter()
                .filter(|v| v["type"] == "response.output_item.added" && v["item"]["name"] == "")
                .count();
            let partial = frames
                .iter()
                .filter(|v| v["type"] == "response.function_call_arguments.delta")
                .filter_map(|v| v["delta"].as_str())
                .collect();
            (starts, partial)
        };
        assert_eq!(starts, 1, "{to:?}");
        assert_eq!(partial, "{\"a\":1}", "{to:?}");
        let warns = crate::shared::console_log::console_log()
            .snapshot()
            .into_iter()
            .filter(|e| {
                e.message
                    .starts_with(&format!("tool call {index} ended with no name"))
            })
            .count();
        assert_eq!(warns, 1, "{to:?}");
    }
}

#[test]
fn translator_warn_uses_gateway_request_id() {
    // Index 13 is used by no other test.
    let input = [
        tool_chunk(13, Some("call_x"), None, "{}"),
        chunk(json!({}), Some("tool_calls")),
        done_frame(),
    ];
    let mut state = StreamTranslatorState::for_request("req-gateway-13");
    for frame in &input {
        translate_sse_event(FormatLabel::OpenAi, FormatLabel::Claude, frame, &mut state);
    }
    let entry = crate::shared::console_log::console_log()
        .snapshot()
        .into_iter()
        .find(|e| e.message.starts_with("tool call 13 ended with no name"))
        .expect("warn is logged");
    // Not the upstream message id (`chatcmpl-t`).
    assert_eq!(entry.request_id.as_deref(), Some("req-gateway-13"));
}
