use serde_json::{Value, json};

use crate::stream::SseFrame;

use super::*;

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

#[test]
fn render_from_normalized_matches_translate_request() {
    let all_formats = [
        FormatLabel::OpenAi,
        FormatLabel::Claude,
        FormatLabel::OpenAiResponses,
    ];
    let params = subagent_parameters_schema();

    let openai_fixtures = vec![
        json!({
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
        }),
        build_subagent_request(FormatLabel::OpenAi, None),
        build_subagent_request(FormatLabel::OpenAi, Some(false)),
        build_subagent_request(FormatLabel::OpenAi, Some(true)),
    ];

    let claude_fixtures = vec![
        json!({
            "model": "claude-sonnet",
            "stream": false,
            "temperature": 0.5,
            "max_tokens": 512,
            "system": "Answer carefully.",
            "messages": [
                { "role": "user", "content": "Check status" },
                {
                    "role": "assistant",
                    "content": [
                        { "type": "thinking", "thinking": "Checking now" },
                        { "type": "text", "text": "Calling tool" },
                        { "type": "tool_use", "id": "toolu_1", "name": "subagent", "input": { "agent": "explore", "description": "d", "prompt": "p" } }
                    ]
                },
                {
                    "role": "user",
                    "content": [
                        { "type": "tool_result", "tool_use_id": "toolu_1", "content": "done" }
                    ]
                }
            ],
            "tools": [{
                "name": "subagent",
                "description": "Run a subagent task",
                "input_schema": params
            }]
        }),
        json!({
            "model": "claude-sonnet",
            "messages": [{ "role": "user", "content": "Simple hello" }]
        }),
    ];

    let responses_fixtures = vec![
        json!({
            "model": "gpt-4.1",
            "instructions": "Be brief.",
            "input": "Hello world",
            "stream": true
        }),
        json!({
            "model": "gpt-4.1",
            "instructions": "Use tools.",
            "input": [
                { "role": "user", "content": "Run task" },
                { "type": "function_call", "call_id": "call_1", "name": "subagent", "arguments": "{\"prompt\":\"go\"}" },
                { "type": "function_call_output", "call_id": "call_1", "output": "ok" }
            ],
            "tools": [{
                "type": "function",
                "function": {
                    "name": "subagent",
                    "description": "Run a subagent task",
                    "parameters": params,
                    "strict": true
                }
            }]
        }),
        build_subagent_request(FormatLabel::OpenAiResponses, None),
        build_subagent_request(FormatLabel::OpenAiResponses, Some(false)),
        build_subagent_request(FormatLabel::OpenAiResponses, Some(true)),
    ];

    let matrix: Vec<(FormatLabel, Vec<Value>)> = vec![
        (FormatLabel::OpenAi, openai_fixtures),
        (FormatLabel::Claude, claude_fixtures),
        (FormatLabel::OpenAiResponses, responses_fixtures),
    ];

    let candidate_models = ["original-kept", "candidate-a", "candidate-b"];

    for (from, fixtures) in matrix {
        for inbound in fixtures {
            let normalized = parse_request(from, &inbound)
                .expect("valid fixture should parse into NormalizedChatRequest");
            for to in all_formats {
                for (idx, candidate_model) in candidate_models.iter().enumerate() {
                    let mut prepared_json = inbound.clone();
                    let target_model = if idx == 0 {
                        normalized.model.clone()
                    } else {
                        (*candidate_model).to_owned()
                    };
                    if let Some(obj) = prepared_json.as_object_mut() {
                        obj.insert("model".to_owned(), Value::String(target_model.clone()));
                    }
                    let expected = translate_request(from, to, &prepared_json)
                        .expect("translate_request should succeed");

                    let mut prepared_norm = normalized.clone();
                    prepared_norm.model = target_model;
                    let actual = render_request(to, &prepared_norm);

                    assert_eq!(
                        actual, expected,
                        "mismatch for {from:?}->{to:?} model={candidate_model}"
                    );
                }
            }
        }
    }

    for (from, bad) in [
        (
            FormatLabel::OpenAi,
            json!({ "messages": [{ "role": "user", "content": "hi" }] }),
        ),
        (
            FormatLabel::OpenAi,
            json!({ "model": "gpt-4o", "messages": [] }),
        ),
        (
            FormatLabel::Claude,
            json!({ "model": "claude-sonnet", "messages": [] }),
        ),
        (FormatLabel::OpenAiResponses, json!({ "model": "gpt-4.1" })),
    ] {
        assert_eq!(
            parse_request(from, &bad),
            Err(TranslationError::InvalidPayload)
        );
        for to in all_formats {
            assert_eq!(
                translate_request(from, to, &bad),
                Err(TranslationError::InvalidPayload)
            );
        }
    }
}
