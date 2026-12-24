use serde_json::{Value, json};

use crate::stream::SseFrame;

use super::*;

mod fallback_tests;
mod image_canary_trace_tests;
mod image_matrix_tests;
mod image_parse_tests;
mod render_matrix_tests;
mod render_text_tests;
mod stream_support;
mod stream_to_claude_tests;
mod stream_to_responses_tests;

#[test]
fn translate_roundtrip_openai_claude_and_responses_requests_tools_and_streams() {
    let openai_req = json!({
        "model": "gpt-4o",
        "stream": true,
        "temperature": 0.2,
        "max_tokens": 256,
        "messages": [
            { "role": "system", "content": "Be concise." },
            { "role": "user", "content": "Weather in Jakarta?", "encrypted_content": "strip-me" }
        ],
        "tools": [{
            "type": "function",
            "function": {
                "name": "get_weather",
                "description": "Fetch weather",
                "parameters": { "type": "object", "properties": { "city": { "type": "string" } } }
            }
        }]
    });

    let claude_req =
        translate_request(FormatLabel::OpenAi, FormatLabel::Claude, &openai_req).unwrap();
    assert_eq!(claude_req["system"], "Be concise.");
    assert_eq!(claude_req["max_tokens"], 256);
    assert_eq!(claude_req["messages"][0]["role"], "user");
    assert_eq!(claude_req["messages"][0]["content"], "Weather in Jakarta?");
    assert!(claude_req["messages"][0].get("encrypted_content").is_none());
    assert_eq!(claude_req["tools"][0]["name"], "get_weather");
    assert_eq!(
        claude_req["tools"][0]["input_schema"]["properties"]["city"]["type"],
        "string"
    );

    let responses_req = translate_request(
        FormatLabel::OpenAi,
        FormatLabel::OpenAiResponses,
        &openai_req,
    )
    .unwrap();
    assert_eq!(responses_req["instructions"], "Be concise.");
    assert_eq!(responses_req["max_output_tokens"], 256);
    assert_eq!(responses_req["input"][0]["role"], "user");
    assert!(responses_req["input"][0].get("encrypted_content").is_none());
    assert_eq!(responses_req["tools"][0]["name"], "get_weather");

    let claude_resp = json!({
        "id": "msg_1",
        "type": "message",
        "role": "assistant",
        "model": "claude-sonnet",
        "stop_reason": "tool_use",
        "content": [
            { "type": "thinking", "thinking": "Let me check" },
            { "type": "text", "text": "Checking Jakarta" },
            { "type": "tool_use", "id": "toolu_1", "name": "get_weather", "input": { "city": "Jakarta" } }
        ],
        "usage": { "input_tokens": 11, "output_tokens": 7 }
    });

    let as_openai =
        translate_response(FormatLabel::Claude, FormatLabel::OpenAi, &claude_resp).unwrap();
    assert_eq!(
        as_openai["choices"][0]["message"]["content"],
        "Checking Jakarta"
    );
    assert_eq!(
        as_openai["choices"][0]["message"]["reasoning_content"],
        "Let me check"
    );
    assert_eq!(
        as_openai["choices"][0]["message"]["tool_calls"][0]["id"],
        "toolu_1"
    );
    assert_eq!(
        as_openai["choices"][0]["message"]["tool_calls"][0]["function"]["name"],
        "get_weather"
    );
    assert_eq!(as_openai["choices"][0]["finish_reason"], "tool_calls");
    assert_eq!(as_openai["usage"]["prompt_tokens"], 11);
    assert_eq!(as_openai["usage"]["completion_tokens"], 7);

    let as_responses = translate_response(
        FormatLabel::Claude,
        FormatLabel::OpenAiResponses,
        &claude_resp,
    )
    .unwrap();
    assert_eq!(as_responses["object"], "response");
    assert_eq!(as_responses["usage"]["input_tokens"], 11);
    assert_eq!(as_responses["usage"]["output_tokens"], 7);

    let mut st = StreamTranslatorState::default();
    let claude_frames = vec![
        SseFrame {
            event: Some("message_start".to_owned()),
            data: json!({"type":"message_start","message":{"id":"msg_s1","model":"claude-sonnet","usage":{"input_tokens":4,"output_tokens":0}}}).to_string(),
            id: None,
            retry: None,
        },
        SseFrame {
            event: Some("content_block_start".to_owned()),
            data: json!({"type":"content_block_start","index":0,"content_block":{"type":"tool_use","id":"toolu_s1","name":"get_weather"}}).to_string(),
            id: None,
            retry: None,
        },
        SseFrame {
            event: Some("content_block_delta".to_owned()),
            data: json!({"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":"{\"city\":\"Jakarta\"}"}}).to_string(),
            id: None,
            retry: None,
        },
        SseFrame {
            event: Some("message_delta".to_owned()),
            data: json!({"type":"message_delta","delta":{"stop_reason":"tool_use"},"usage":{"output_tokens":5}}).to_string(),
            id: None,
            retry: None,
        },
    ];
    let mut openai_frames = Vec::new();
    for f in &claude_frames {
        openai_frames.extend(translate_sse_event(
            FormatLabel::Claude,
            FormatLabel::OpenAi,
            f,
            &mut st,
        ));
    }
    assert!(
        openai_frames
            .iter()
            .any(|f| { f.data.contains("toolu_s1") && f.data.contains("get_weather") })
    );
    assert!(openai_frames.iter().any(|f| f.is_done()));
    assert!(openai_frames.iter().any(|f| {
        serde_json::from_str::<Value>(&f.data)
            .ok()
            .and_then(|v| v.get("usage")?.get("prompt_tokens")?.as_i64())
            == Some(4)
    }));

    let aggregated =
        aggregate_sse_to_client_json(FormatLabel::Claude, FormatLabel::OpenAi, &claude_frames)
            .unwrap();
    assert_eq!(
        aggregated["choices"][0]["message"]["tool_calls"][0]["function"]["arguments"],
        "{\"city\":\"Jakarta\"}"
    );
    assert_eq!(aggregated["choices"][0]["finish_reason"], "tool_calls");
}

#[test]
fn translate_rejects_malformed_requests_and_extracts_usage_tokens() {
    assert_eq!(
        translate_request(
            FormatLabel::OpenAi,
            FormatLabel::Claude,
            &json!({ "messages": [{ "role": "user", "content": "hi" }] }),
        ),
        Err(TranslationError::InvalidPayload)
    );
    assert_eq!(
        translate_request(
            FormatLabel::OpenAi,
            FormatLabel::Claude,
            &json!({ "model": "gpt-4o", "messages": [] }),
        ),
        Err(TranslationError::InvalidPayload)
    );
    assert_eq!(
        translate_request(
            FormatLabel::OpenAiResponses,
            FormatLabel::OpenAi,
            &json!({ "model": "gpt-4.1" }),
        ),
        Err(TranslationError::InvalidPayload)
    );

    assert_eq!(
        extract_usage_tokens(
            FormatLabel::OpenAi,
            &json!({ "usage": { "prompt_tokens": 12, "completion_tokens": 8 } }),
        ),
        (12, 8)
    );
    assert_eq!(
        extract_usage_tokens(
            FormatLabel::Claude,
            &json!({ "usage": { "input_tokens": 15, "output_tokens": 9 } }),
        ),
        (15, 9)
    );
}

#[test]
fn format_label_recognizes_9router_compatible_provider_ids() {
    assert_eq!(
        FormatLabel::from_provider("anthropic-compatible-38f1805f-5a46-4b6f-8dce-39a67b44988e"),
        FormatLabel::Claude
    );
    assert_eq!(
        FormatLabel::from_provider("openai-compatible-chat-5963c2c0-91bb-4c99-ac83-b55a0904f397"),
        FormatLabel::OpenAi
    );
    assert_eq!(
        FormatLabel::from_provider("openai-responses-custom"),
        FormatLabel::OpenAiResponses
    );
}

#[test]
fn extract_and_translate_preserves_cached_tokens_across_formats() {
    assert_eq!(
        extract_usage_tokens_with_cached(
            FormatLabel::OpenAi,
            &json!({ "usage": { "prompt_tokens": 100, "completion_tokens": 20, "prompt_tokens_details": { "cached_tokens": 40 } } })
        ),
        (100, 20, 40)
    );
    assert_eq!(
        extract_usage_tokens_with_cached(
            FormatLabel::Claude,
            &json!({ "usage": { "input_tokens": 80, "output_tokens": 15, "cache_read_input_tokens": 25 } })
        ),
        (80, 15, 25)
    );
    assert_eq!(
        extract_usage_tokens_with_cached(
            FormatLabel::OpenAiResponses,
            &json!({ "usage": { "input_tokens": 90, "output_tokens": 10, "input_tokens_details": { "cached_tokens": 30 } } })
        ),
        (90, 10, 30)
    );

    let claude_start = SseFrame {
        event: Some("message_start".to_owned()),
        data: json!({
            "type": "message_start",
            "message": { "id": "msg_c", "model": "claude-sonnet", "usage": { "input_tokens": 50, "cache_read_input_tokens": 20 } }
        })
        .to_string(),
        id: None,
        retry: None,
    };
    assert_eq!(
        extract_sse_usage_tokens(
            FormatLabel::Claude,
            &serde_json::from_str(&claude_start.data).unwrap()
        ),
        (50, 0, 20)
    );
    let mut state = StreamTranslatorState::default();
    let _ = translate_sse_event(
        FormatLabel::Claude,
        FormatLabel::OpenAi,
        &claude_start,
        &mut state,
    );
    let claude_delta = SseFrame {
        event: Some("message_delta".to_owned()),
        data: json!({
            "type": "message_delta",
            "delta": { "stop_reason": "end_turn" },
            "usage": { "output_tokens": 12 }
        })
        .to_string(),
        id: None,
        retry: None,
    };
    let out = translate_sse_event(
        FormatLabel::Claude,
        FormatLabel::OpenAi,
        &claude_delta,
        &mut state,
    );
    let delta_json: Value = serde_json::from_str(&out[0].data).unwrap();
    assert_eq!(
        delta_json["usage"]["prompt_tokens_details"]["cached_tokens"],
        20
    );
}

fn subagent_parameters_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "agent": { "type": "string" },
            "description": { "type": "string" },
            "prompt": { "type": "string" },
            "model": { "type": "string" },
            "sessionID": { "type": "string", "pattern": "^ses" }
        },
        "required": ["agent", "description", "prompt"]
    })
}

fn build_subagent_request(format: FormatLabel, strict: Option<bool>) -> Value {
    let params = subagent_parameters_schema();
    match format {
        FormatLabel::OpenAi => {
            let mut func = serde_json::Map::new();
            func.insert("name".to_owned(), Value::String("subagent".to_owned()));
            func.insert(
                "description".to_owned(),
                Value::String("Run a subagent task".to_owned()),
            );
            func.insert("parameters".to_owned(), params);
            if let Some(strict_val) = strict {
                func.insert("strict".to_owned(), Value::Bool(strict_val));
            }
            json!({
                "model": "gpt-4o",
                "messages": [{ "role": "user", "content": "Inspect repository" }],
                "tools": [{ "type": "function", "function": Value::Object(func) }]
            })
        }
        FormatLabel::OpenAiResponses => {
            let mut tool = serde_json::Map::new();
            tool.insert("type".to_owned(), Value::String("function".to_owned()));
            tool.insert("name".to_owned(), Value::String("subagent".to_owned()));
            tool.insert(
                "description".to_owned(),
                Value::String("Run a subagent task".to_owned()),
            );
            tool.insert("parameters".to_owned(), params);
            if let Some(strict_val) = strict {
                tool.insert("strict".to_owned(), Value::Bool(strict_val));
            }
            json!({
                "model": "gpt-4o",
                "input": [{ "role": "user", "content": "Inspect repository" }],
                "tools": [Value::Object(tool)]
            })
        }
        FormatLabel::Claude => unreachable!("matrix covers Chat and Responses"),
    }
}

fn rendered_tool_object(format: FormatLabel, body: &Value) -> &serde_json::Map<String, Value> {
    match format {
        FormatLabel::OpenAi => body["tools"][0]["function"]
            .as_object()
            .expect("rendered OpenAI Chat function tool"),
        FormatLabel::OpenAiResponses => body["tools"][0]
            .as_object()
            .expect("rendered OpenAI Responses function tool"),
        FormatLabel::Claude => unreachable!("matrix covers Chat and Responses"),
    }
}

const CHAT_RESPONSES_DIRECTIONS: [(FormatLabel, FormatLabel); 4] = [
    (FormatLabel::OpenAi, FormatLabel::OpenAi),
    (FormatLabel::OpenAi, FormatLabel::OpenAiResponses),
    (FormatLabel::OpenAiResponses, FormatLabel::OpenAiResponses),
    (FormatLabel::OpenAiResponses, FormatLabel::OpenAi),
];

const STRICT_CASES: [Option<bool>; 3] = [None, Some(false), Some(true)];

/// Translation-only characterization test: verifies `parameters` equality
/// (including optional `model`/`sessionID`, `required`, and `sessionID.pattern`)
/// across all Chat/Responses directions and `strict` inputs.
/// Does not validate whether optional parameters are accepted by upstream strict mode.
#[test]
fn subagent_tool_parameters_preserved_across_chat_and_responses_matrix() {
    let expected_params = subagent_parameters_schema();

    for (from, to) in CHAT_RESPONSES_DIRECTIONS {
        for strict in STRICT_CASES {
            let inbound = build_subagent_request(from, strict);
            let outbound =
                translate_request(from, to, &inbound).expect("subagent translation should succeed");
            let tool = rendered_tool_object(to, &outbound);

            assert_eq!(
                tool.get("name").and_then(Value::as_str),
                Some("subagent"),
                "direction={from:?}->{to:?} strict={strict:?}"
            );
            assert_eq!(
                tool.get("parameters"),
                Some(&expected_params),
                "parameters drifted for direction={from:?}->{to:?} strict={strict:?}"
            );
            let params = tool.get("parameters").expect("parameters present");
            assert_eq!(
                params["required"],
                json!(["agent", "description", "prompt"]),
                "required fields changed for direction={from:?}->{to:?} strict={strict:?}"
            );
            assert_eq!(
                params["properties"]["sessionID"]["pattern"],
                json!("^ses"),
                "sessionID pattern changed for direction={from:?}->{to:?} strict={strict:?}"
            );
            assert_eq!(params["properties"]["model"]["type"], json!("string"));
            assert_eq!(params["properties"]["sessionID"]["type"], json!("string"));
        }
    }
}

/// Separate translation-only test for `strict` presence and value across all
/// Chat and Responses directions (`None -> absent`, `Some(b) -> Some(b)`).
#[test]
fn subagent_tool_strict_presence_and_value_across_chat_and_responses_matrix() {
    for (from, to) in CHAT_RESPONSES_DIRECTIONS {
        for strict in STRICT_CASES {
            let inbound = build_subagent_request(from, strict);
            let outbound =
                translate_request(from, to, &inbound).expect("subagent translation should succeed");
            let tool = rendered_tool_object(to, &outbound);
            let expected = strict.map(Value::Bool);

            assert_eq!(
                tool.get("strict"),
                expected.as_ref(),
                "strict mismatch for direction={from:?}->{to:?} strict={strict:?}"
            );
        }
    }
}

#[test]
fn subagent_tool_strict_edge_cases_non_bool_nested_and_claude() {
    let params = subagent_parameters_schema();

    // Non-boolean `strict` values at the trust boundary must be ignored (omitted outbound).
    for bad_strict in [Value::Null, json!("false"), json!(1)] {
        let chat_in = json!({
            "model": "gpt-4o",
            "messages": [{ "role": "user", "content": "Inspect" }],
            "tools": [{
                "type": "function",
                "function": {
                    "name": "subagent",
                    "description": "Run subagent",
                    "parameters": params,
                    "strict": bad_strict
                }
            }]
        });
        for to in [FormatLabel::OpenAi, FormatLabel::OpenAiResponses] {
            let out = translate_request(FormatLabel::OpenAi, to, &chat_in).unwrap();
            assert_eq!(
                rendered_tool_object(to, &out).get("strict"),
                None,
                "non-bool strict should be ignored for OpenAi->{to:?}"
            );
        }

        let resp_in = json!({
            "model": "gpt-4o",
            "input": [{ "role": "user", "content": "Inspect" }],
            "tools": [{
                "type": "function",
                "name": "subagent",
                "description": "Run subagent",
                "parameters": params,
                "strict": bad_strict
            }]
        });
        for to in [FormatLabel::OpenAi, FormatLabel::OpenAiResponses] {
            let out = translate_request(FormatLabel::OpenAiResponses, to, &resp_in).unwrap();
            assert_eq!(
                rendered_tool_object(to, &out).get("strict"),
                None,
                "non-bool strict should be ignored for Responses->{to:?}"
            );
        }
    }

    // Responses nested `function` wrapper with `strict` preserves boolean across both targets.
    for strict_val in [false, true] {
        let nested_resp_in = json!({
            "model": "gpt-4o",
            "input": [{ "role": "user", "content": "Inspect" }],
            "tools": [{
                "type": "function",
                "function": {
                    "name": "subagent",
                    "description": "Run subagent",
                    "parameters": params,
                    "strict": strict_val
                }
            }]
        });
        for to in [FormatLabel::OpenAi, FormatLabel::OpenAiResponses] {
            let out = translate_request(FormatLabel::OpenAiResponses, to, &nested_resp_in).unwrap();
            assert_eq!(
                rendered_tool_object(to, &out).get("strict"),
                Some(&Value::Bool(strict_val)),
                "nested Responses strict={strict_val} should be preserved for target={to:?}"
            );
        }
    }

    // Claude target omits OpenAI-specific `strict` while keeping `input_schema` intact.
    for from in [FormatLabel::OpenAi, FormatLabel::OpenAiResponses] {
        for strict in [Some(false), Some(true)] {
            let inbound = build_subagent_request(from, strict);
            let claude_out = translate_request(from, FormatLabel::Claude, &inbound).unwrap();
            let tool = claude_out["tools"][0].as_object().expect("claude tool");
            assert_eq!(tool.get("strict"), None);
            assert_eq!(tool.get("input_schema"), Some(&params));
        }
    }
}

fn upstream_frames(events: &[Value]) -> Vec<SseFrame> {
    events
        .iter()
        .map(|data| SseFrame {
            event: data["type"].as_str().map(str::to_owned),
            data: data.to_string(),
            id: None,
            retry: None,
        })
        .collect()
}

fn chat_chunks(from: FormatLabel, events: &[Value]) -> Vec<Value> {
    let mut state = StreamTranslatorState::default();
    upstream_frames(events)
        .iter()
        .flat_map(|f| translate_sse_event(from, FormatLabel::OpenAi, f, &mut state))
        .filter_map(|f| serde_json::from_str(&f.data).ok())
        .collect()
}

fn tool_deltas(chunks: &[Value]) -> Vec<Value> {
    chunks
        .iter()
        .filter_map(|c| c["choices"][0]["delta"]["tool_calls"].as_array())
        .flatten()
        .cloned()
        .collect()
}

fn finish_reason(chunks: &[Value]) -> &str {
    chunks
        .iter()
        .find_map(|c| c["choices"][0]["finish_reason"].as_str())
        .expect("finish_reason")
}

fn opening_delta(index: u64, id: &str, name: &str) -> Value {
    json!({ "index": index, "id": id, "type": "function", "function": { "name": name, "arguments": "" } })
}

fn arguments_delta(index: u64, part: &str) -> Value {
    json!({ "index": index, "function": { "arguments": part } })
}

fn function_call_item(output_index: u64, kind: &str, arguments: &str) -> Value {
    json!({
        "type": kind,
        "output_index": output_index,
        "item": {
            "type": "function_call",
            "id": format!("fc_{output_index}"),
            "call_id": format!("call_{output_index}"),
            "name": "read",
            "arguments": arguments
        }
    })
}

fn arguments_event(output_index: u64, kind: &str, field: &str, text: &str) -> Value {
    let mut event = json!({
        "type": format!("response.function_call_arguments.{kind}"),
        "output_index": output_index,
        "item_id": format!("fc_{output_index}")
    });
    event[field] = json!(text);
    event
}

const ADDED: &str = "response.output_item.added";
const ITEM_DONE: &str = "response.output_item.done";

#[test]
fn responses_tool_calls_get_contiguous_indexes_and_one_id_each() {
    let events = [
        json!({ "type": "response.created", "response": { "id": "resp_1", "model": "gpt-5" } }),
        json!({ "type": ADDED, "output_index": 0, "item": { "type": "reasoning", "id": "rs_1" } }),
        function_call_item(1, ADDED, ""),
        arguments_event(1, "delta", "delta", "{\"path\":"),
        arguments_event(1, "delta", "delta", "\"a\"}"),
        arguments_event(1, "done", "arguments", "{\"path\":\"a\"}"),
        function_call_item(1, ITEM_DONE, "{\"path\":\"a\"}"),
        function_call_item(2, ADDED, ""),
        arguments_event(2, "delta", "delta", "{\"path\":\"b\"}"),
        function_call_item(2, ITEM_DONE, "{\"path\":\"b\"}"),
        json!({ "type": "response.completed", "response": { "id": "resp_1" } }),
    ];
    let chunks = chat_chunks(FormatLabel::OpenAiResponses, &events);
    assert_eq!(
        tool_deltas(&chunks),
        vec![
            opening_delta(0, "call_1", "read"),
            arguments_delta(0, "{\"path\":"),
            arguments_delta(0, "\"a\"}"),
            opening_delta(1, "call_2", "read"),
            arguments_delta(1, "{\"path\":\"b\"}"),
        ]
    );
    assert_eq!(finish_reason(&chunks), "tool_calls");

    let aggregated = aggregate_sse_to_client_json(
        FormatLabel::OpenAiResponses,
        FormatLabel::OpenAi,
        &upstream_frames(&events),
    )
    .unwrap();
    let choice = &aggregated["choices"][0];
    assert_eq!(choice["finish_reason"], "tool_calls");
    for (position, id, arguments) in [
        (0, "call_1", "{\"path\":\"a\"}"),
        (1, "call_2", "{\"path\":\"b\"}"),
    ] {
        let call = &choice["message"]["tool_calls"][position];
        assert_eq!(call["id"], id);
        assert_eq!(call["function"]["name"], "read");
        assert_eq!(call["function"]["arguments"], arguments);
    }
}

#[test]
fn responses_arguments_from_done_events_are_sent_exactly_once() {
    let full = "{\"q\":\"é\"}";
    let cases = [
        // Only `function_call_arguments.done`, then the item repeats it.
        vec![
            function_call_item(0, ADDED, ""),
            arguments_event(0, "done", "arguments", full),
            function_call_item(0, ITEM_DONE, full),
        ],
        // Only `output_item.done`.
        vec![
            function_call_item(0, ADDED, ""),
            function_call_item(0, ITEM_DONE, full),
        ],
        // A partial delta, completed by the item.
        vec![
            function_call_item(0, ADDED, ""),
            arguments_event(0, "delta", "delta", "{\"q\":"),
            function_call_item(0, ITEM_DONE, full),
        ],
        // No `output_item.added` at all.
        vec![
            arguments_event(0, "delta", "delta", "{\"q\":"),
            function_call_item(0, ITEM_DONE, full),
        ],
    ];
    for events in cases {
        let deltas = tool_deltas(&chat_chunks(FormatLabel::OpenAiResponses, &events));
        assert_eq!(deltas[0]["id"], "call_0", "{events:?}");
        assert_eq!(deltas[0]["function"]["name"], "read", "{events:?}");
        let joined: String = deltas
            .iter()
            .filter_map(|d| d["function"]["arguments"].as_str())
            .collect();
        assert_eq!(joined, full, "{events:?}");
    }
}

#[test]
fn responses_finish_reason_follows_how_the_answer_ended() {
    let text = json!({ "type": "response.output_text.delta", "output_index": 0, "delta": "Hi" });
    let completed = json!({ "type": "response.completed", "response": {} });

    let chunks = chat_chunks(
        FormatLabel::OpenAiResponses,
        &[text.clone(), completed.clone()],
    );
    assert_eq!(finish_reason(&chunks), "stop");

    // Text before the call, and a call without arguments.
    let chunks = chat_chunks(
        FormatLabel::OpenAiResponses,
        &[
            text,
            function_call_item(1, ADDED, ""),
            function_call_item(1, ITEM_DONE, ""),
            completed,
        ],
    );
    assert_eq!(
        tool_deltas(&chunks),
        vec![opening_delta(0, "call_1", "read")]
    );
    assert_eq!(finish_reason(&chunks), "tool_calls");

    for (reason, expected) in [
        ("max_output_tokens", "length"),
        ("content_filter", "content_filter"),
    ] {
        let chunks = chat_chunks(
            FormatLabel::OpenAiResponses,
            &[
                function_call_item(0, ADDED, ""),
                json!({ "type": "response.incomplete", "response": { "incomplete_details": { "reason": reason } } }),
            ],
        );
        assert_eq!(finish_reason(&chunks), expected);
    }
}

fn claude_tool_block(index: u64, id: &str, input: Value) -> Value {
    json!({ "type": "content_block_start", "index": index, "content_block": { "type": "tool_use", "id": id, "name": "read", "input": input } })
}

fn claude_input_delta(index: u64, part: &str) -> Value {
    json!({ "type": "content_block_delta", "index": index, "delta": { "type": "input_json_delta", "partial_json": part } })
}

fn claude_block_end(index: u64) -> Value {
    json!({ "type": "content_block_stop", "index": index })
}

fn claude_stop(reason: &str) -> Value {
    json!({ "type": "message_delta", "delta": { "stop_reason": reason } })
}

#[test]
fn claude_tool_calls_get_contiguous_indexes_and_keep_start_input_once() {
    let events = [
        json!({ "type": "content_block_delta", "index": 0, "delta": { "type": "text_delta", "text": "Reading" } }),
        // Input only on the block start.
        claude_tool_block(1, "toolu_a", json!({ "path": "a" })),
        claude_input_delta(1, ""),
        claude_block_end(1),
        // Input on the block start and again as deltas.
        claude_tool_block(2, "toolu_b", json!({ "path": "b" })),
        claude_input_delta(2, "{\"path\":\"b\"}"),
        claude_block_end(2),
        // No arguments at all.
        claude_tool_block(3, "toolu_c", json!({})),
        claude_block_end(3),
        claude_stop("tool_use"),
    ];
    let chunks = chat_chunks(FormatLabel::Claude, &events);
    assert_eq!(
        tool_deltas(&chunks),
        vec![
            opening_delta(0, "toolu_a", "read"),
            arguments_delta(0, ""),
            arguments_delta(0, "{\"path\":\"a\"}"),
            opening_delta(1, "toolu_b", "read"),
            arguments_delta(1, "{\"path\":\"b\"}"),
            opening_delta(2, "toolu_c", "read"),
        ]
    );
    assert_eq!(finish_reason(&chunks), "tool_calls");
}

#[test]
fn claude_finish_reason_reports_tool_calls_only_for_a_normal_end() {
    for (stop, expected) in [
        ("end_turn", "tool_calls"),
        ("stop_sequence", "tool_calls"),
        ("max_tokens", "length"),
        ("model_context_window_exceeded", "length"),
        ("refusal", "content_filter"),
        ("pause_turn", "stop"),
    ] {
        let chunks = chat_chunks(
            FormatLabel::Claude,
            &[
                claude_tool_block(0, "toolu_a", json!({})),
                claude_stop(stop),
            ],
        );
        assert_eq!(finish_reason(&chunks), expected, "{stop}");
    }
    let chunks = chat_chunks(FormatLabel::Claude, &[claude_stop("end_turn")]);
    assert_eq!(finish_reason(&chunks), "stop");
}

#[test]
fn claude_start_input_survives_a_missing_block_stop() {
    let chunks = chat_chunks(
        FormatLabel::Claude,
        &[
            claude_tool_block(0, "toolu_1", json!({ "path": "a.ts" })),
            claude_tool_block(1, "toolu_2", json!({ "path": "b.ts" })),
            claude_stop("tool_use"),
        ],
    );
    let arguments: Vec<Value> = tool_deltas(&chunks)
        .into_iter()
        .filter(|delta| delta.get("id").is_none())
        .collect();
    assert_eq!(
        arguments,
        [
            arguments_delta(0, "{\"path\":\"a.ts\"}"),
            arguments_delta(1, "{\"path\":\"b.ts\"}"),
        ]
    );
    assert_eq!(finish_reason(&chunks), "tool_calls");
}

fn chat_frame(delta: Value, finish: Option<&str>) -> SseFrame {
    SseFrame {
        event: None,
        data: json!({ "id": "chatcmpl-1", "model": "gpt", "choices": [{ "index": 0, "delta": delta, "finish_reason": finish }] })
            .to_string(),
        id: None,
        retry: None,
    }
}

fn raw_frame(data: &str) -> SseFrame {
    SseFrame {
        event: None,
        data: data.to_owned(),
        id: None,
        retry: None,
    }
}

fn tool_chunk(calls: Value) -> SseFrame {
    chat_frame(json!({ "tool_calls": calls }), None)
}

fn text_chunk(text: &str) -> SseFrame {
    chat_frame(json!({ "content": text }), None)
}

fn finish_chunk(reason: &str) -> SseFrame {
    chat_frame(json!({}), Some(reason))
}

fn event_data(frames: &[SseFrame]) -> Vec<Value> {
    frames
        .iter()
        .map(|f| {
            let data: Value = serde_json::from_str(&f.data).unwrap();
            assert_eq!(f.event.as_deref(), data["type"].as_str());
            data
        })
        .collect()
}

/// The Claude events for a Chat stream that ends with `[DONE]`.
fn claude_events(chunks: &[SseFrame]) -> Vec<Value> {
    let mut state = StreamTranslatorState::default();
    let done = raw_frame("[DONE]");
    let frames: Vec<SseFrame> = chunks
        .iter()
        .chain([&done])
        .flat_map(|f| translate_sse_event(FormatLabel::OpenAi, FormatLabel::Claude, f, &mut state))
        .collect();
    event_data(&frames)
}

fn text_start(index: u64) -> Value {
    json!({ "type": "content_block_start", "index": index, "content_block": { "type": "text", "text": "" } })
}

fn tool_start(index: u64, id: &str, name: &str) -> Value {
    json!({ "type": "content_block_start", "index": index, "content_block": { "type": "tool_use", "id": id, "name": name, "input": {} } })
}

fn text_piece(index: u64, text: &str) -> Value {
    json!({ "type": "content_block_delta", "index": index, "delta": { "type": "text_delta", "text": text } })
}

fn json_piece(index: u64, part: &str) -> Value {
    claude_input_delta(index, part)
}

fn block_stop(index: u64) -> Value {
    claude_block_end(index)
}

/// The content block events, without the message envelope.
fn blocks(events: &[Value]) -> Vec<Value> {
    events
        .iter()
        .filter(|e| e["type"].as_str().unwrap().starts_with("content_block"))
        .cloned()
        .collect()
}

fn stop_reason(events: &[Value]) -> &str {
    events
        .iter()
        .find_map(|e| e["delta"]["stop_reason"].as_str())
        .expect("stop_reason")
}

fn call(index: u64, id: &str, name: &str, arguments: &str) -> Value {
    json!({ "index": index, "id": id, "type": "function", "function": { "name": name, "arguments": arguments } })
}

#[test]
fn claude_client_gets_a_complete_event_sequence_for_text_and_two_tools() {
    let events = claude_events(&[
        chat_frame(json!({ "role": "assistant" }), None),
        text_chunk("Read"),
        text_chunk("ing"),
        tool_chunk(json!([call(0, "call_a", "read", "")])),
        tool_chunk(json!([arguments_delta(0, "{\"path\":")])),
        tool_chunk(json!([arguments_delta(0, "\"a\"}")])),
        tool_chunk(json!([call(1, "call_b", "read", "{\"path\":\"b\"}")])),
        finish_chunk("tool_calls"),
    ]);
    assert_eq!(
        events,
        vec![
            json!({ "type": "message_start", "message": {
                "id": "chatcmpl-1", "type": "message", "role": "assistant", "model": "gpt",
                "content": [], "stop_reason": null, "stop_sequence": null,
                "usage": { "input_tokens": 0, "output_tokens": 0 }
            } }),
            text_start(0),
            text_piece(0, "Read"),
            text_piece(0, "ing"),
            block_stop(0),
            tool_start(1, "call_a", "read"),
            json_piece(1, "{\"path\":"),
            json_piece(1, "\"a\"}"),
            block_stop(1),
            tool_start(2, "call_b", "read"),
            json_piece(2, "{\"path\":\"b\"}"),
            block_stop(2),
            json!({ "type": "message_delta", "delta": { "stop_reason": "tool_use" }, "usage": { "output_tokens": 0 } }),
            json!({ "type": "message_stop" }),
        ]
    );
}

#[test]
fn claude_blocks_stay_sequential_when_tool_arguments_interleave() {
    let events = claude_events(&[
        tool_chunk(json!([call(0, "call_a", "read", "{\"path\":")])),
        tool_chunk(json!([call(1, "call_b", "grep", "{\"q\":")])),
        text_chunk("after "),
        tool_chunk(json!([arguments_delta(1, "\"b\"}")])),
        tool_chunk(json!([arguments_delta(0, "\"a\"}")])),
        text_chunk("tools"),
        finish_chunk("tool_calls"),
    ]);
    assert_eq!(
        blocks(&events),
        vec![
            tool_start(0, "call_a", "read"),
            json_piece(0, "{\"path\":"),
            json_piece(0, "\"a\"}"),
            block_stop(0),
            tool_start(1, "call_b", "grep"),
            json_piece(1, "{\"q\":\"b\"}"),
            block_stop(1),
            text_start(2),
            text_piece(2, "after tools"),
            block_stop(2),
        ]
    );
}

#[test]
fn claude_tool_block_waits_for_its_name_and_gets_an_id() {
    let events = claude_events(&[
        tool_chunk(json!([{ "index": 0, "function": { "arguments": "{\"a\":" } }])),
        text_chunk("later"),
        tool_chunk(json!([{ "index": 0, "function": { "name": "read", "arguments": "1}" } }])),
        // A call that never gets a name is written at the end with an empty one.
        tool_chunk(json!([{ "index": 1, "id": "call_x", "function": { "arguments": "{}" } }])),
        finish_chunk("tool_calls"),
    ]);
    assert_eq!(
        blocks(&events),
        vec![
            tool_start(0, "call_0", "read"),
            json_piece(0, "{\"a\":1}"),
            block_stop(0),
            text_start(1),
            text_piece(1, "later"),
            block_stop(1),
            tool_start(2, "call_x", ""),
            json_piece(2, "{}"),
            block_stop(2),
        ]
    );

    let events = claude_events(&[
        tool_chunk(json!([{ "index": 0, "function": { "arguments": "{}" } }])),
        tool_chunk(json!([{ "index": 0, "id": "call_late", "function": { "name": "read" } }])),
    ]);
    assert_eq!(blocks(&events)[0], tool_start(0, "call_late", "read"));
}

#[test]
fn claude_tool_deltas_without_an_index_keep_their_own_call() {
    let events = claude_events(&[
        tool_chunk(
            json!([{ "id": "call_a", "function": { "name": "read", "arguments": "{\"a\":" } }]),
        ),
        tool_chunk(
            json!([{ "id": "call_b", "function": { "name": "grep", "arguments": "{\"b\":" } }]),
        ),
        tool_chunk(json!([{ "id": "call_a", "function": { "arguments": "1}" } }])),
        tool_chunk(json!([{ "id": "call_b", "function": { "arguments": "2" } }])),
        // Neither index nor id: the last call.
        tool_chunk(json!([{ "function": { "arguments": "}" } }])),
        finish_chunk("tool_calls"),
    ]);
    assert_eq!(
        blocks(&events),
        vec![
            tool_start(0, "call_a", "read"),
            json_piece(0, "{\"a\":"),
            json_piece(0, "1}"),
            block_stop(0),
            tool_start(1, "call_b", "grep"),
            json_piece(1, "{\"b\":2}"),
            block_stop(1),
        ]
    );
}

#[test]
fn claude_tool_calls_that_reuse_an_index_are_not_merged() {
    let events = claude_events(&[
        tool_chunk(json!([call(0, "call_a", "read", "{\"a\":1}")])),
        tool_chunk(json!([call(0, "call_b", "grep", "{\"b\":2}")])),
        finish_chunk("tool_calls"),
    ]);
    assert_eq!(
        blocks(&events),
        vec![
            tool_start(0, "call_a", "read"),
            json_piece(0, "{\"a\":1}"),
            block_stop(0),
            tool_start(1, "call_b", "grep"),
            json_piece(1, "{\"b\":2}"),
            block_stop(1),
        ]
    );
}

#[test]
fn claude_stop_reason_follows_the_finish_and_the_tool_calls() {
    for (finish, tools, expected) in [
        ("stop", true, "tool_use"),
        ("tool_calls", true, "tool_use"),
        ("content_filter", true, "end_turn"),
        ("length", true, "max_tokens"),
        ("stop", false, "end_turn"),
        ("tool_calls", false, "end_turn"),
        ("content_filter", false, "end_turn"),
        ("length", false, "max_tokens"),
    ] {
        let mut chunks = vec![finish_chunk(finish)];
        if tools {
            chunks.insert(0, tool_chunk(json!([call(0, "call_a", "read", "{}")])));
        }
        assert_eq!(
            stop_reason(&claude_events(&chunks)),
            expected,
            "{finish} tools={tools}"
        );
    }
}

#[test]
fn claude_message_delta_waits_for_late_usage_and_closes_once() {
    let usage = raw_frame(
        &json!({ "choices": [], "usage": { "prompt_tokens": 9, "completion_tokens": 4, "prompt_tokens_details": { "cached_tokens": 3 } } })
            .to_string(),
    );
    // The upstream `[DONE]` is followed by the one `claude_events` adds.
    let events = claude_events(&[finish_chunk("stop"), usage, raw_frame("[DONE]")]);
    let kinds: Vec<&str> = events.iter().map(|e| e["type"].as_str().unwrap()).collect();
    assert_eq!(kinds, ["message_start", "message_delta", "message_stop"]);
    assert_eq!(
        events[1]["usage"],
        json!({ "input_tokens": 9, "output_tokens": 4, "cache_read_input_tokens": 3 })
    );
}

#[test]
fn claude_client_gets_one_closing_from_a_responses_upstream() {
    let mut state = StreamTranslatorState::default();
    let frames: Vec<SseFrame> = upstream_frames(&[
        json!({ "type": "response.created", "response": { "id": "resp_1", "model": "gpt-5" } }),
        function_call_item(0, ADDED, ""),
        function_call_item(0, ITEM_DONE, "{\"path\":\"a\"}"),
        json!({ "type": "response.completed", "response": { "usage": { "input_tokens": 5, "output_tokens": 2 } } }),
    ])
    .iter()
    .chain([&raw_frame("[DONE]")])
    .flat_map(|f| {
        translate_sse_event(
            FormatLabel::OpenAiResponses,
            FormatLabel::Claude,
            f,
            &mut state,
        )
    })
    .collect();
    let events = event_data(&frames);
    assert_eq!(
        blocks(&events),
        vec![
            tool_start(0, "call_0", "read"),
            json_piece(0, "{\"path\":\"a\"}"),
            block_stop(0),
        ]
    );
    assert_eq!(events.len(), 6);
    assert_eq!(
        events[4],
        json!({ "type": "message_delta", "delta": { "stop_reason": "tool_use" }, "usage": { "input_tokens": 5, "output_tokens": 2 } })
    );
}

#[test]
fn claude_stream_that_holds_too_much_is_marked_and_never_closed() {
    let mut state = StreamTranslatorState::default();
    state.limit_held_bytes(8);
    let mut send = |frame: SseFrame| {
        let out = translate_sse_event(FormatLabel::OpenAi, FormatLabel::Claude, &frame, &mut state);
        (out, state.exceeded())
    };
    // What streams live is not held.
    let (_, exceeded) = send(tool_chunk(json!([call(0, "call_a", "read", "0123456789")])));
    assert!(!exceeded);
    let (_, exceeded) = send(text_chunk("12345678"));
    assert!(!exceeded);
    let (_, exceeded) = send(tool_chunk(json!([call(1, "call_b", "read", "9")])));
    assert!(exceeded);
    let (out, _) = send(finish_chunk("tool_calls"));
    assert!(out.is_empty());
    let (out, _) = send(raw_frame("[DONE]"));
    assert!(out.is_empty());
    assert!(state.missing_done_frame().is_none());
}

#[test]
fn claude_done_without_a_finish_reason_does_not_complete_a_tool_call() {
    let message_stop = json!({ "type": "message_stop" });
    let partial = tool_chunk(json!([call(0, "call_a", "read", "{\"path\":")]));
    let error = raw_frame(&json!({ "error": { "message": "boom" } }).to_string());
    for tail in [vec![], vec![error]] {
        let mut chunks = vec![text_chunk("Read"), partial.clone()];
        chunks.extend(tail);
        assert_eq!(
            claude_events(&chunks)[1..],
            [
                text_start(0),
                text_piece(0, "Read"),
                block_stop(0),
                tool_start(1, "call_a", "read"),
                json_piece(1, "{\"path\":"),
                message_stop.clone(),
            ]
        );
    }
    // A text block is still closed.
    assert_eq!(
        claude_events(&[text_chunk("Hi")])[1..],
        [
            text_start(0),
            text_piece(0, "Hi"),
            block_stop(0),
            message_stop
        ]
    );
}

fn send_to_responses(state: &mut StreamTranslatorState, frames: &[SseFrame]) -> Vec<Value> {
    let out: Vec<SseFrame> = frames
        .iter()
        .flat_map(|f| {
            translate_sse_event(FormatLabel::OpenAi, FormatLabel::OpenAiResponses, f, state)
        })
        .collect();
    event_data(&out)
}

/// The Responses events for a Chat stream that ends with `[DONE]`.
fn responses_events(chunks: &[SseFrame]) -> Vec<Value> {
    let mut frames = chunks.to_vec();
    frames.push(raw_frame("[DONE]"));
    send_to_responses(&mut StreamTranslatorState::default(), &frames)
}

fn of_type<'a>(events: &'a [Value], kind: &str) -> Vec<&'a Value> {
    events.iter().filter(|e| e["type"] == kind).collect()
}

/// The items of every `output_item.done`.
fn done_items(events: &[Value]) -> Vec<Value> {
    of_type(events, ITEM_DONE)
        .iter()
        .map(|e| e["item"].clone())
        .collect()
}

fn closing(events: &[Value]) -> &Value {
    events.last().expect("closing event")
}

fn message_item(n: u64, status: &str, text: Option<&str>) -> Value {
    let content: Vec<Value> = text.into_iter().map(output_text).collect();
    json!({ "type": "message", "id": format!("msg_{n}"), "status": status, "role": "assistant", "content": content })
}

fn output_text(text: &str) -> Value {
    json!({ "type": "output_text", "text": text, "annotations": [] })
}

fn tool_item(n: u64, status: &str, call_id: &str, name: &str, arguments: &str) -> Value {
    json!({ "type": "function_call", "id": format!("fc_{n}"), "call_id": call_id, "name": name, "arguments": arguments, "status": status })
}

#[test]
fn responses_client_gets_a_complete_event_sequence_for_text_and_two_tools() {
    let events = responses_events(&[
        chat_frame(json!({ "role": "assistant" }), None),
        text_chunk("Read"),
        text_chunk("ing"),
        tool_chunk(json!([call(0, "call_a", "read", "")])),
        tool_chunk(json!([arguments_delta(0, "{\"path\":")])),
        tool_chunk(json!([arguments_delta(0, "\"a\"}")])),
        tool_chunk(json!([call(1, "call_b", "grep", "{\"q\":\"b\"}")])),
        finish_chunk("tool_calls"),
    ]);
    let message = message_item(0, "completed", Some("Reading"));
    let read = tool_item(1, "completed", "call_a", "read", "{\"path\":\"a\"}");
    let grep = tool_item(2, "completed", "call_b", "grep", "{\"q\":\"b\"}");
    let text_event = |kind: &str, field: &str, value: Value| {
        let mut event =
            json!({ "type": kind, "item_id": "msg_0", "output_index": 0, "content_index": 0 });
        event[field] = value;
        event
    };
    let arguments_event = |kind: &str, n: u64, field: &str, value: &str| {
        let mut event = json!({ "type": format!("response.function_call_arguments.{kind}"), "item_id": format!("fc_{n}"), "output_index": n });
        event[field] = json!(value);
        event
    };
    let done_arguments = |n: u64, name: &str, arguments: &str| {
        let mut event = arguments_event("done", n, "arguments", arguments);
        event["name"] = json!(name);
        event
    };
    let item_event =
        |kind: &str, n: u64, item: &Value| json!({ "type": kind, "output_index": n, "item": item });
    let mut expected = vec![
        json!({ "type": "response.created", "response": { "id": "chatcmpl-1", "object": "response", "status": "in_progress", "model": "gpt", "output": [] } }),
        item_event(ADDED, 0, &message_item(0, "in_progress", None)),
        text_event("response.content_part.added", "part", output_text("")),
        text_event("response.output_text.delta", "delta", json!("Read")),
        text_event("response.output_text.delta", "delta", json!("ing")),
        text_event("response.output_text.done", "text", json!("Reading")),
        text_event("response.content_part.done", "part", output_text("Reading")),
        item_event(ITEM_DONE, 0, &message),
        item_event(ADDED, 1, &tool_item(1, "in_progress", "call_a", "read", "")),
        arguments_event("delta", 1, "delta", "{\"path\":"),
        arguments_event("delta", 1, "delta", "\"a\"}"),
        item_event(ADDED, 2, &tool_item(2, "in_progress", "call_b", "grep", "")),
        arguments_event("delta", 2, "delta", "{\"q\":\"b\"}"),
        done_arguments(1, "read", "{\"path\":\"a\"}"),
        item_event(ITEM_DONE, 1, &read),
        done_arguments(2, "grep", "{\"q\":\"b\"}"),
        item_event(ITEM_DONE, 2, &grep),
        json!({ "type": "response.completed", "response": {
            "id": "chatcmpl-1", "object": "response", "status": "completed", "model": "gpt",
            "output": [message, read, grep],
            "usage": { "input_tokens": 0, "output_tokens": 0, "total_tokens": 0 }
        } }),
    ];
    for (number, event) in expected.iter_mut().enumerate() {
        event["sequence_number"] = json!(number);
    }
    assert_eq!(events, expected);
}

#[test]
fn responses_interleaved_arguments_stream_live_and_text_after_a_tool_is_new() {
    let mut state = StreamTranslatorState::default();
    let mut live = Vec::new();
    for chunk in [
        tool_chunk(json!([call(0, "call_a", "read", "{\"path\":")])),
        tool_chunk(json!([call(1, "call_b", "grep", "{\"q\":")])),
        text_chunk("after"),
        tool_chunk(json!([arguments_delta(1, "\"b\"}")])),
        tool_chunk(json!([arguments_delta(0, "\"a\"}")])),
    ] {
        live.extend(send_to_responses(&mut state, &[chunk]));
    }
    let deltas: Vec<(u64, &str)> = of_type(&live, "response.function_call_arguments.delta")
        .iter()
        .map(|e| {
            (
                e["output_index"].as_u64().unwrap(),
                e["delta"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        deltas,
        [
            (0, "{\"path\":"),
            (1, "{\"q\":"),
            (1, "\"b\"}"),
            (0, "\"a\"}")
        ]
    );
    assert!(of_type(&live, ITEM_DONE).is_empty());

    let end = send_to_responses(
        &mut state,
        &[finish_chunk("tool_calls"), raw_frame("[DONE]")],
    );
    assert_eq!(
        closing(&end)["response"]["output"],
        json!([
            tool_item(0, "completed", "call_a", "read", "{\"path\":\"a\"}"),
            tool_item(1, "completed", "call_b", "grep", "{\"q\":\"b\"}"),
            message_item(2, "completed", Some("after")),
        ])
    );
    assert_eq!(done_items(&end).len(), 3);
}

#[test]
fn responses_tool_item_waits_for_its_name_and_unnamed_calls_come_last() {
    let events = responses_events(&[
        tool_chunk(json!([{ "index": 0, "function": { "arguments": "{\"a\":" } }])),
        tool_chunk(json!([call(1, "call_b", "grep", "{}")])),
        tool_chunk(json!([{ "index": 0, "function": { "name": "read", "arguments": "1}" } }])),
        // An id that comes after the item was added does not change its `call_id`.
        tool_chunk(json!([{ "index": 0, "id": "call_late", "function": { "arguments": " " } }])),
        tool_chunk(json!([{ "index": 2, "id": "call_x", "function": { "arguments": "{}" } }])),
        // No index: matched by id.
        tool_chunk(json!([{ "id": "call_b", "function": { "arguments": " " } }])),
        text_chunk("end"),
        finish_chunk("tool_calls"),
    ]);
    let added: Vec<u64> = of_type(&events, ADDED)
        .iter()
        .map(|e| e["output_index"].as_u64().unwrap())
        .collect();
    assert_eq!(added, [0, 1, 2, 3]);
    assert_eq!(
        closing(&events)["response"]["output"],
        json!([
            tool_item(0, "completed", "call_b", "grep", "{} "),
            tool_item(1, "completed", "call_0", "read", "{\"a\":1} "),
            message_item(2, "completed", Some("end")),
            tool_item(3, "completed", "call_x", "", "{}"),
        ])
    );
}

#[test]
fn responses_cut_off_answer_is_incomplete_without_a_runnable_tool_call() {
    for (finish, reason) in [
        ("length", "max_output_tokens"),
        ("content_filter", "content_filter"),
    ] {
        let events = responses_events(&[
            text_chunk("Read"),
            tool_chunk(json!([call(0, "call_a", "read", "{\"path\":")])),
            text_chunk("cut"),
            finish_chunk(finish),
        ]);
        let messages = [
            message_item(0, "completed", Some("Read")),
            message_item(2, "completed", Some("cut")),
        ];
        assert_eq!(done_items(&events), messages, "{finish}");
        assert!(of_type(&events, "response.function_call_arguments.done").is_empty());
        let last = closing(&events);
        assert_eq!(last["type"], "response.incomplete");
        assert_eq!(last["response"]["status"], "incomplete");
        assert_eq!(last["response"]["incomplete_details"]["reason"], reason);
        assert_eq!(last["response"]["output"], json!(messages));
        assert!(of_type(&events, "response.completed").is_empty());
    }
}

#[test]
fn responses_done_without_a_finish_reason_does_not_complete_a_tool_call() {
    let events = responses_events(&[
        text_chunk("Read"),
        tool_chunk(json!([call(0, "call_a", "read", "{\"path\":")])),
    ]);
    assert_eq!(
        done_items(&events),
        [message_item(0, "completed", Some("Read"))]
    );
    let last = closing(&events);
    assert_eq!(last["type"], "response.incomplete");
    assert!(last["response"].get("incomplete_details").is_none());

    let events = responses_events(&[text_chunk("Hi")]);
    assert_eq!(closing(&events)["type"], "response.completed");
    assert_eq!(done_items(&events).len(), 1);
}

#[test]
fn responses_closing_waits_for_late_usage_and_is_sent_once() {
    let usage = raw_frame(
        &json!({ "choices": [], "usage": { "prompt_tokens": 9, "completion_tokens": 4, "prompt_tokens_details": { "cached_tokens": 3 } } })
            .to_string(),
    );
    let mut state = StreamTranslatorState::default();
    let open = send_to_responses(&mut state, &[text_chunk("Hi")]);
    // Without a finish reason an upstream EOF must not close the stream.
    assert!(state.missing_done_frame().is_none());
    assert!(of_type(&open, ITEM_DONE).is_empty());

    let held = send_to_responses(&mut state, &[finish_chunk("stop"), usage]);
    assert!(held.is_empty(), "{held:?}");
    let done = state.missing_done_frame().expect("closing is owed");

    let end = send_to_responses(&mut state, &[done, raw_frame("[DONE]")]);
    assert_eq!(of_type(&end, "response.completed").len(), 1);
    assert_eq!(closing(&end)["type"], "response.completed");
    assert_eq!(
        closing(&end)["response"]["usage"],
        json!({ "input_tokens": 9, "output_tokens": 4, "total_tokens": 13, "input_tokens_details": { "cached_tokens": 3 } })
    );
    assert!(state.missing_done_frame().is_none());
}

#[test]
fn responses_stream_keeps_the_id_it_sent_for_later_frames() {
    let mut state = StreamTranslatorState::default();
    let events = send_to_responses(&mut state, &[text_chunk("Hi")]);
    assert_eq!(state.response_id.as_deref(), Some("chatcmpl-1"));
    assert_eq!(events[0]["response"]["id"], "chatcmpl-1");

    let mut state = StreamTranslatorState::default();
    let events = send_to_responses(&mut state, &[raw_frame("[DONE]")]);
    assert_eq!(events[0]["response"]["id"], "resp_stream");
    assert_eq!(state.response_id.as_deref(), Some("resp_stream"));
}

#[test]
fn responses_client_gets_the_tool_call_of_a_claude_upstream() {
    let mut state = StreamTranslatorState::default();
    let frames: Vec<SseFrame> = upstream_frames(&[
        json!({ "type": "message_start", "message": { "id": "msg_up", "model": "claude" } }),
        claude_tool_block(0, "toolu_a", json!({})),
        claude_input_delta(0, "{\"path\":\"a\"}"),
        claude_block_end(0),
        claude_stop("tool_use"),
        json!({ "type": "message_stop" }),
    ])
    .iter()
    .flat_map(|f| {
        translate_sse_event(
            FormatLabel::Claude,
            FormatLabel::OpenAiResponses,
            f,
            &mut state,
        )
    })
    .collect();
    let events = event_data(&frames);
    assert_eq!(
        closing(&events)["response"]["output"],
        json!([tool_item(
            0,
            "completed",
            "toolu_a",
            "read",
            "{\"path\":\"a\"}"
        )])
    );
}

#[test]
fn responses_stream_that_holds_too_much_is_marked_and_never_closed() {
    let mut state = StreamTranslatorState::default();
    state.limit_held_bytes(8);
    send_to_responses(&mut state, &[text_chunk("1234")]);
    send_to_responses(
        &mut state,
        &[tool_chunk(json!([call(0, "call_a", "read", "5678")]))],
    );
    assert!(!state.exceeded());
    // The total counts, also for what already reached the client.
    send_to_responses(&mut state, &[text_chunk("9")]);
    assert!(state.exceeded());
    let out = send_to_responses(
        &mut state,
        &[finish_chunk("tool_calls"), raw_frame("[DONE]")],
    );
    assert!(out.is_empty(), "{out:?}");
    assert!(state.missing_done_frame().is_none());
}

#[test]
fn json_answers_cut_short_never_offer_a_complete_tool_call() {
    let cut_off = json!({
        "id": "up_1",
        "model": "m",
        "choices": [{ "index": 0, "finish_reason": "length", "message": { "role": "assistant", "content": null, "tool_calls": [
            { "id": "call_a", "type": "function", "function": { "name": "read", "arguments": "{\"path\":" } }
        ] } }]
    });
    let render = |client: FormatLabel| {
        let body = translate_response(FormatLabel::OpenAi, client, &cut_off).unwrap();
        event_data(&render_json_as_sse_frames(client, &body))
    };

    let events = render(FormatLabel::OpenAiResponses);
    assert_eq!(closing(&events)["type"], "response.incomplete");
    assert_eq!(
        closing(&events)["response"]["incomplete_details"]["reason"],
        "max_output_tokens"
    );
    assert!(
        !events
            .iter()
            .any(|event| event["type"] == "response.output_item.done")
    );

    let events = render(FormatLabel::Claude);
    let end = events
        .iter()
        .find(|event| event["type"] == "message_delta")
        .unwrap();
    assert_eq!(end["delta"]["stop_reason"], "max_tokens");
}

#[test]
fn incomplete_responses_json_is_not_reported_as_finished() {
    for (reason, finish) in [
        ("max_output_tokens", "length"),
        ("content_filter", "content_filter"),
    ] {
        let body = json!({
            "id": "up_1", "model": "m", "status": "incomplete",
            "incomplete_details": { "reason": reason },
            "output": [{ "type": "function_call", "call_id": "call_a", "name": "read", "arguments": "{" }]
        });
        let chat =
            translate_response(FormatLabel::OpenAiResponses, FormatLabel::OpenAi, &body).unwrap();
        assert_eq!(chat["choices"][0]["finish_reason"], finish);
    }
}
