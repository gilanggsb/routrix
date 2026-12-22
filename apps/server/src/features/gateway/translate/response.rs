use serde_json::{Map, Value, json};

use super::{
    FormatLabel, TranslationError, extract_usage_tokens_with_cached,
    request_parse::extract_text_field,
};

pub(super) fn response_to_openai(
    from: FormatLabel,
    body: &Value,
) -> Result<Value, TranslationError> {
    let obj = body.as_object().ok_or(TranslationError::InvalidPayload)?;
    match from {
        FormatLabel::OpenAi => Ok(body.clone()),
        FormatLabel::Claude => claude_response_to_openai(body, obj),
        FormatLabel::OpenAiResponses => responses_response_to_openai(body, obj),
    }
}

fn claude_response_to_openai(
    body: &Value,
    obj: &Map<String, Value>,
) -> Result<Value, TranslationError> {
    let id = obj
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or("msg_unknown");
    let model = obj.get("model").and_then(Value::as_str).unwrap_or("");
    let blocks = obj
        .get("content")
        .and_then(Value::as_array)
        .ok_or(TranslationError::InvalidPayload)?;
    let (text_parts, thinking_parts, tool_calls) = extract_claude_response_blocks(blocks);
    let finish_reason = match obj.get("stop_reason").and_then(Value::as_str) {
        Some("tool_use") => "tool_calls",
        Some("max_tokens" | "model_context_window_exceeded") => "length",
        Some("refusal") => "content_filter",
        Some("end_turn") | Some("stop_sequence") | None => "stop",
        Some(other) => other,
    };
    let (prompt_tokens, completion_tokens, cached_tokens) =
        extract_usage_tokens_with_cached(FormatLabel::Claude, body);
    Ok(build_openai_completion(
        id,
        model,
        &text_parts,
        &thinking_parts,
        tool_calls,
        finish_reason,
        prompt_tokens,
        completion_tokens,
        cached_tokens,
    ))
}

fn extract_claude_response_blocks(blocks: &[Value]) -> (Vec<String>, Vec<String>, Vec<Value>) {
    let mut text_parts = Vec::new();
    let mut thinking_parts = Vec::new();
    let mut tool_calls = Vec::new();
    for blk in blocks {
        let Some(b) = blk.as_object() else { continue };
        match b.get("type").and_then(Value::as_str) {
            Some("text") => {
                if let Some(t) = b.get("text").and_then(Value::as_str) {
                    text_parts.push(t.to_owned());
                }
            }
            Some("thinking") => {
                if let Some(t) = b.get("thinking").and_then(Value::as_str) {
                    thinking_parts.push(t.to_owned());
                }
            }
            Some("tool_use") => {
                let tc_id = b.get("id").and_then(Value::as_str).unwrap_or("call_0");
                let name = b.get("name").and_then(Value::as_str).unwrap_or("");
                let args = b
                    .get("input")
                    .map(|v| serde_json::to_string(v).unwrap_or_default())
                    .unwrap_or_else(|| "{}".to_owned());
                tool_calls.push(json!({
                    "id": tc_id,
                    "type": "function",
                    "function": { "name": name, "arguments": args }
                }));
            }
            _ => {}
        }
    }
    (text_parts, thinking_parts, tool_calls)
}

fn responses_response_to_openai(
    body: &Value,
    obj: &Map<String, Value>,
) -> Result<Value, TranslationError> {
    let id = obj
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or("resp_unknown");
    let model = obj.get("model").and_then(Value::as_str).unwrap_or("");
    let output = obj
        .get("output")
        .and_then(Value::as_array)
        .ok_or(TranslationError::InvalidPayload)?;
    let (text_parts, thinking_parts, tool_calls) = extract_responses_output_items(output);
    let cut_short = obj.get("status").and_then(Value::as_str) == Some("incomplete");
    let finish_reason = match body
        .pointer("/incomplete_details/reason")
        .and_then(Value::as_str)
    {
        Some("content_filter") if cut_short => "content_filter",
        _ if cut_short => "length",
        _ if tool_calls.is_empty() => "stop",
        _ => "tool_calls",
    };
    let (prompt_tokens, completion_tokens, cached_tokens) =
        extract_usage_tokens_with_cached(FormatLabel::OpenAiResponses, body);
    Ok(build_openai_completion(
        id,
        model,
        &text_parts,
        &thinking_parts,
        tool_calls,
        finish_reason,
        prompt_tokens,
        completion_tokens,
        cached_tokens,
    ))
}

fn extract_responses_output_items(output: &[Value]) -> (Vec<String>, Vec<String>, Vec<Value>) {
    let mut text_parts = Vec::new();
    let mut thinking_parts = Vec::new();
    let mut tool_calls = Vec::new();
    for item in output {
        let Some(entry) = item.as_object() else {
            continue;
        };
        match entry.get("type").and_then(Value::as_str) {
            Some("message") => text_parts.push(extract_text_field(entry.get("content"))),
            Some("reasoning") => thinking_parts.push(extract_text_field(entry.get("summary"))),
            Some("function_call") => {
                let tc_id = entry
                    .get("call_id")
                    .or_else(|| entry.get("id"))
                    .and_then(Value::as_str)
                    .unwrap_or("call_0");
                let name = entry.get("name").and_then(Value::as_str).unwrap_or("");
                let args = entry
                    .get("arguments")
                    .and_then(Value::as_str)
                    .unwrap_or("{}");
                tool_calls.push(json!({
                    "id": tc_id,
                    "type": "function",
                    "function": { "name": name, "arguments": args }
                }));
            }
            _ => {}
        }
    }
    (text_parts, thinking_parts, tool_calls)
}

#[allow(clippy::too_many_arguments)]
fn build_openai_completion(
    id: &str,
    model: &str,
    text_parts: &[String],
    thinking_parts: &[String],
    tool_calls: Vec<Value>,
    finish_reason: &str,
    prompt_tokens: i64,
    completion_tokens: i64,
    cached_tokens: i64,
) -> Value {
    let mut message = Map::new();
    message.insert("role".to_owned(), Value::String("assistant".to_owned()));
    message.insert("content".to_owned(), Value::String(text_parts.join("")));
    if !thinking_parts.is_empty() {
        message.insert(
            "reasoning_content".to_owned(),
            Value::String(thinking_parts.join("\n")),
        );
    }
    if !tool_calls.is_empty() {
        message.insert("tool_calls".to_owned(), Value::Array(tool_calls));
    }
    let mut usage = Map::new();
    usage.insert("prompt_tokens".to_owned(), json!(prompt_tokens));
    usage.insert("completion_tokens".to_owned(), json!(completion_tokens));
    usage.insert(
        "total_tokens".to_owned(),
        json!(prompt_tokens + completion_tokens),
    );
    if cached_tokens > 0 {
        usage.insert(
            "prompt_tokens_details".to_owned(),
            json!({ "cached_tokens": cached_tokens }),
        );
    }
    json!({
        "id": id,
        "object": "chat.completion",
        "model": model,
        "choices": [{
            "index": 0,
            "message": Value::Object(message),
            "finish_reason": finish_reason,
        }],
        "usage": Value::Object(usage)
    })
}
