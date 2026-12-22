use serde_json::{Value, json};

use super::super::*;
use super::{build_subagent_request, subagent_parameters_schema};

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
