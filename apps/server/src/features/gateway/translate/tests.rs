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
