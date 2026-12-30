//! Scripted provider SSE answers: text and one tool call, each cut in the middle of the
//! email placeholder.

use serde_json::{Value, json};

const TEXT: [&str; 2] = ["mail <RTX_EM", "AIL_1> done"];
const ARGS: [&str; 2] = ["{\"to\":\"<RT", "X_EMAIL_1>\"}"];

pub(super) fn sse_wire(frames: &[(Option<&str>, Value)]) -> String {
    let mut payload = String::new();
    for (event, data) in frames {
        if let Some(event) = event {
            payload.push_str(&format!("event: {event}\n"));
        }
        payload.push_str(&format!("data: {data}\n\n"));
    }
    sse_payload_wire(&payload)
}

pub(super) fn sse_payload_wire(payload: &str) -> String {
    format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
        payload.len()
    )
}

/// What the provider says: text and one tool call, each cut in the middle of the email
/// placeholder. `end` adds the closing frames (and `[DONE]` for OpenAI).
pub(super) fn provider_stream(provider: &str, end: bool) -> String {
    match provider {
        "claude" => claude_stream(end),
        "openai-responses" => responses_stream(end),
        _ => chat_stream(end),
    }
}

fn claude_stream(end: bool) -> String {
    let mut frames = vec![
        (
            Some("message_start"),
            json!({"type":"message_start","message":{"id":"m1","type":"message","role":"assistant","model":"gpt-primary","content":[],"usage":{"input_tokens":3,"output_tokens":0}}}),
        ),
        (
            Some("content_block_start"),
            json!({"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}),
        ),
        (
            Some("content_block_delta"),
            json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":TEXT[0]}}),
        ),
        (
            Some("content_block_delta"),
            json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":TEXT[1]}}),
        ),
        (
            Some("content_block_stop"),
            json!({"type":"content_block_stop","index":0}),
        ),
        (
            Some("content_block_start"),
            json!({"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"tu1","name":"send","input":{}}}),
        ),
        (
            Some("content_block_delta"),
            json!({"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":ARGS[0]}}),
        ),
        (
            Some("content_block_delta"),
            json!({"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":ARGS[1]}}),
        ),
        (
            Some("content_block_stop"),
            json!({"type":"content_block_stop","index":1}),
        ),
    ];
    if end {
        frames.push((Some("message_delta"), json!({"type":"message_delta","delta":{"stop_reason":"tool_use"},"usage":{"output_tokens":7}})));
        frames.push((Some("message_stop"), json!({"type":"message_stop"})));
    }
    sse_wire(&frames)
}

fn responses_stream(end: bool) -> String {
    let mut frames = vec![
        (
            Some("response.created"),
            json!({"type":"response.created","response":{"id":"r1","object":"response","model":"gpt-primary","status":"in_progress","output":[]}}),
        ),
        (
            Some("response.output_item.added"),
            json!({"type":"response.output_item.added","output_index":0,"item":{"type":"message","id":"i0","role":"assistant","content":[]}}),
        ),
        (
            Some("response.output_text.delta"),
            json!({"type":"response.output_text.delta","item_id":"i0","output_index":0,"content_index":0,"delta":TEXT[0]}),
        ),
        (
            Some("response.output_text.delta"),
            json!({"type":"response.output_text.delta","item_id":"i0","output_index":0,"content_index":0,"delta":TEXT[1]}),
        ),
        (
            Some("response.output_text.done"),
            json!({"type":"response.output_text.done","item_id":"i0","output_index":0,"content_index":0,"text":"mail <RTX_EMAIL_1> done"}),
        ),
        (
            Some("response.output_item.added"),
            json!({"type":"response.output_item.added","output_index":1,"item":{"type":"function_call","id":"i1","call_id":"c1","name":"send","arguments":""}}),
        ),
        (
            Some("response.function_call_arguments.delta"),
            json!({"type":"response.function_call_arguments.delta","item_id":"i1","output_index":1,"delta":ARGS[0]}),
        ),
        (
            Some("response.function_call_arguments.delta"),
            json!({"type":"response.function_call_arguments.delta","item_id":"i1","output_index":1,"delta":ARGS[1]}),
        ),
        (
            Some("response.function_call_arguments.done"),
            json!({"type":"response.function_call_arguments.done","item_id":"i1","output_index":1,"arguments":ARGS.concat()}),
        ),
    ];
    if end {
        frames.push((Some("response.completed"), json!({"type":"response.completed","response":{"id":"r1","object":"response","model":"gpt-primary","status":"completed","output":[
            {"type":"message","role":"assistant","content":[{"type":"output_text","text":"mail <RTX_EMAIL_1> done"}]},
            {"type":"function_call","call_id":"c1","name":"send","arguments":ARGS.concat()}],
            "usage":{"input_tokens":3,"output_tokens":7,"total_tokens":10}}})));
    }
    sse_wire(&frames)
}

fn chat_stream(end: bool) -> String {
    let chunk = |delta: Value, finish: Value| json!({"id":"t","object":"chat.completion.chunk","model":"gpt-primary","choices":[{"index":0,"delta":delta,"finish_reason":finish}]});
    let call = |args: &str, first: bool| {
        let mut call = json!({"index":0,"function":{"arguments":args}});
        if first {
            call["id"] = json!("c1");
            call["type"] = json!("function");
            call["function"]["name"] = json!("send");
        }
        json!({"tool_calls":[call]})
    };
    let mut frames = vec![
        chunk(json!({"role":"assistant","content":TEXT[0]}), Value::Null),
        chunk(json!({"content":TEXT[1]}), Value::Null),
        chunk(call(ARGS[0], true), Value::Null),
        chunk(call(ARGS[1], false), Value::Null),
    ];
    if end {
        frames.push(chunk(json!({}), json!("tool_calls")));
        frames.push(json!({"id":"t","object":"chat.completion.chunk","model":"gpt-primary","choices":[],"usage":{"prompt_tokens":3,"completion_tokens":7,"total_tokens":10}}));
    }
    let mut payload = String::new();
    for data in &frames {
        payload.push_str(&format!("data: {data}\n\n"));
    }
    if end {
        payload.push_str("data: [DONE]\n\n");
    }
    sse_payload_wire(&payload)
}
