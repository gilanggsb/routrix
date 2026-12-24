use serde_json::{Map, Value};

pub(super) use super::request_parse_helpers::extract_text_field;
use super::{
    ContentPart, FormatLabel, NormalizedChatRequest, NormalizedMessage, NormalizedToolCall,
    TranslationError,
    request_parse_helpers::{
        claude_tool_result_parts, extract_parts, parse_claude_image, parse_openai_tool_calls,
        parse_responses_item, parse_tools,
    },
};

pub(super) fn parse_request(
    from: FormatLabel,
    body: &Value,
) -> Result<NormalizedChatRequest, TranslationError> {
    let mut cleaned = body.clone();
    strip_encrypted_content(&mut cleaned);
    let obj = cleaned
        .as_object()
        .ok_or(TranslationError::InvalidPayload)?;
    let model = obj
        .get("model")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|m| !m.is_empty())
        .ok_or(TranslationError::InvalidPayload)?
        .to_owned();
    let stream = obj.get("stream").and_then(Value::as_bool).unwrap_or(false);
    let temperature = obj.get("temperature").and_then(Value::as_f64);
    let max_tokens = obj
        .get("max_tokens")
        .or_else(|| obj.get("max_completion_tokens"))
        .or_else(|| obj.get("max_output_tokens"))
        .and_then(Value::as_u64);

    let mut system_parts = Vec::new();
    let mut messages = Vec::new();
    match from {
        FormatLabel::OpenAi => parse_openai_messages(obj, &mut system_parts, &mut messages)?,
        FormatLabel::Claude => parse_claude_messages(obj, &mut system_parts, &mut messages)?,
        FormatLabel::OpenAiResponses => {
            parse_responses_input(obj, &mut system_parts, &mut messages)?
        }
    }

    let tools = parse_tools(from, obj.get("tools").and_then(Value::as_array));
    let system = (!system_parts.is_empty()).then(|| system_parts.join("\n"));

    Ok(NormalizedChatRequest {
        model,
        system,
        messages,
        tools,
        stream,
        temperature,
        max_tokens,
    })
}

fn strip_encrypted_content(value: &mut Value) {
    match value {
        Value::Object(map) => {
            map.remove("encrypted_content");
            for val in map.values_mut() {
                strip_encrypted_content(val);
            }
        }
        Value::Array(items) => {
            for item in items {
                strip_encrypted_content(item);
            }
        }
        _ => {}
    }
}

fn parse_openai_messages(
    obj: &Map<String, Value>,
    system_parts: &mut Vec<String>,
    messages: &mut Vec<NormalizedMessage>,
) -> Result<(), TranslationError> {
    let raw_msgs = obj
        .get("messages")
        .and_then(Value::as_array)
        .filter(|arr| !arr.is_empty())
        .ok_or(TranslationError::InvalidPayload)?;
    for item in raw_msgs {
        let msg = item.as_object().ok_or(TranslationError::InvalidPayload)?;
        let role = msg
            .get("role")
            .and_then(Value::as_str)
            .ok_or(TranslationError::InvalidPayload)?;
        if role == "system" || role == "developer" {
            let content = extract_text_field(msg.get("content"));
            if !content.is_empty() {
                system_parts.push(content);
            }
            continue;
        }
        let tool_calls = msg
            .get("tool_calls")
            .and_then(Value::as_array)
            .map(|arr| parse_openai_tool_calls(arr))
            .unwrap_or_default();
        messages.push(NormalizedMessage {
            role: role.to_owned(),
            content: extract_parts(msg.get("content"))?,
            reasoning_content: msg
                .get("reasoning_content")
                .and_then(Value::as_str)
                .map(str::to_owned),
            tool_calls,
            tool_call_id: msg
                .get("tool_call_id")
                .and_then(Value::as_str)
                .map(str::to_owned),
        });
    }
    Ok(())
}

fn parse_claude_messages(
    obj: &Map<String, Value>,
    system_parts: &mut Vec<String>,
    messages: &mut Vec<NormalizedMessage>,
) -> Result<(), TranslationError> {
    if let Some(sys) = obj.get("system") {
        let text = extract_text_field(Some(sys));
        if !text.is_empty() {
            system_parts.push(text);
        }
    }
    let raw_msgs = obj
        .get("messages")
        .and_then(Value::as_array)
        .filter(|arr| !arr.is_empty())
        .ok_or(TranslationError::InvalidPayload)?;
    for item in raw_msgs {
        let msg = item.as_object().ok_or(TranslationError::InvalidPayload)?;
        let role = msg
            .get("role")
            .and_then(Value::as_str)
            .ok_or(TranslationError::InvalidPayload)?;
        match msg.get("content") {
            Some(Value::Array(blocks)) => parse_claude_blocks(role, blocks, messages)?,
            other => messages.push(NormalizedMessage {
                role: role.to_owned(),
                content: ContentPart::from_text(extract_text_field(other)),
                reasoning_content: None,
                tool_calls: Vec::new(),
                tool_call_id: None,
            }),
        }
    }
    Ok(())
}

fn parse_claude_blocks(
    role: &str,
    blocks: &[Value],
    messages: &mut Vec<NormalizedMessage>,
) -> Result<(), TranslationError> {
    let mut content = Vec::new();
    let mut reasoning_acc = Vec::new();
    let mut calls = Vec::new();
    let mut tool_results = Vec::new();
    for blk in blocks {
        if let Some(b) = blk.as_object() {
            collect_claude_block(
                b,
                &mut content,
                &mut reasoning_acc,
                &mut calls,
                &mut tool_results,
            )?;
        }
    }
    if !content.is_empty() || !calls.is_empty() || !reasoning_acc.is_empty() {
        content.retain(|part| !matches!(part, ContentPart::Text(t) if t.is_empty()));
        messages.push(NormalizedMessage {
            role: role.to_owned(),
            content,
            reasoning_content: (!reasoning_acc.is_empty()).then(|| reasoning_acc.join("\n")),
            tool_calls: calls,
            tool_call_id: None,
        });
    }
    for (call_id, res_parts) in tool_results {
        messages.push(NormalizedMessage {
            role: "tool".to_owned(),
            content: res_parts,
            reasoning_content: None,
            tool_calls: Vec::new(),
            tool_call_id: call_id,
        });
    }
    Ok(())
}

/// Text blocks join with a newline; images stay where they appeared.
fn collect_claude_block(
    b: &Map<String, Value>,
    content: &mut Vec<ContentPart>,
    reasoning_acc: &mut Vec<String>,
    calls: &mut Vec<NormalizedToolCall>,
    tool_results: &mut Vec<(Option<String>, Vec<ContentPart>)>,
) -> Result<(), TranslationError> {
    match b.get("type").and_then(Value::as_str) {
        Some("text") => {
            if let Some(t) = b.get("text").and_then(Value::as_str) {
                match content.last_mut() {
                    Some(ContentPart::Text(last)) => {
                        last.push('\n');
                        last.push_str(t);
                    }
                    _ => content.push(ContentPart::Text(t.to_owned())),
                }
            }
        }
        Some("image") => content.push(ContentPart::Image(parse_claude_image(b)?)),
        Some("thinking") => {
            if let Some(t) = b.get("thinking").and_then(Value::as_str) {
                reasoning_acc.push(t.to_owned());
            }
        }
        Some("tool_use") => calls.push(NormalizedToolCall {
            id: b
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or("call_0")
                .to_owned(),
            name: b
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned(),
            arguments: b
                .get("input")
                .map(|v| serde_json::to_string(v).unwrap_or_default())
                .unwrap_or_else(|| "{}".to_owned()),
        }),
        Some("tool_result") => {
            let call_id = b
                .get("tool_use_id")
                .and_then(Value::as_str)
                .map(str::to_owned);
            tool_results.push((call_id, claude_tool_result_parts(b.get("content"))?));
        }
        _ => {}
    }
    Ok(())
}

fn parse_responses_input(
    obj: &Map<String, Value>,
    system_parts: &mut Vec<String>,
    messages: &mut Vec<NormalizedMessage>,
) -> Result<(), TranslationError> {
    if let Some(inst) = obj.get("instructions").and_then(Value::as_str)
        && !inst.trim().is_empty()
    {
        system_parts.push(inst.to_owned());
    }
    match obj.get("input") {
        Some(Value::String(prompt)) => {
            messages.push(NormalizedMessage {
                role: "user".to_owned(),
                content: ContentPart::from_text(prompt.clone()),
                reasoning_content: None,
                tool_calls: Vec::new(),
                tool_call_id: None,
            });
            Ok(())
        }
        Some(Value::Array(items)) if !items.is_empty() => {
            for item in items {
                let entry = item.as_object().ok_or(TranslationError::InvalidPayload)?;
                parse_responses_item(entry, system_parts, messages)?;
            }
            Ok(())
        }
        _ => Err(TranslationError::InvalidPayload),
    }
}
