use serde_json::{Map, Value, json};

use crate::stream::{SseFrame, StreamError, aggregate_openai_sse_to_json};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormatLabel {
    OpenAi,
    Claude,
    OpenAiResponses,
}

impl FormatLabel {
    pub fn from_provider(provider: &str) -> Self {
        let lower = provider.trim().to_ascii_lowercase();
        if lower == "claude" || lower == "anthropic" || lower.starts_with("anthropic-compatible") {
            Self::Claude
        } else if lower == "openai-responses"
            || lower == "codex"
            || lower == "responses"
            || lower.starts_with("openai-responses")
        {
            Self::OpenAiResponses
        } else {
            Self::OpenAi
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TranslationError {
    InvalidPayload,
    UnsupportedFormat,
}

#[derive(Debug, Clone, PartialEq)]
pub struct NormalizedChatRequest {
    pub model: String,
    pub system: Option<String>,
    pub messages: Vec<NormalizedMessage>,
    pub tools: Vec<NormalizedTool>,
    pub stream: bool,
    pub temperature: Option<f64>,
    pub max_tokens: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NormalizedMessage {
    pub role: String,
    pub content: String,
    pub reasoning_content: Option<String>,
    pub tool_calls: Vec<NormalizedToolCall>,
    pub tool_call_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NormalizedToolCall {
    pub id: String,
    pub name: String,
    pub arguments: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct NormalizedTool {
    pub name: String,
    pub description: Option<String>,
    pub parameters: Value,
}

#[derive(Debug, Default)]
pub struct StreamTranslatorState {
    pub response_id: Option<String>,
    pub model: Option<String>,
    pub input_tokens: i64,
    pub started: bool,
    pub sent_done: bool,
    pub tool_ids_by_index: Vec<(usize, String, String)>,
}

pub fn translate_request(
    from: FormatLabel,
    to: FormatLabel,
    body: &Value,
) -> Result<Value, TranslationError> {
    let normalized = parse_request(from, body)?;
    Ok(render_request(to, &normalized))
}

pub fn translate_response(
    from: FormatLabel,
    to: FormatLabel,
    body: &Value,
) -> Result<Value, TranslationError> {
    let openai = response_to_openai(from, body)?;
    Ok(openai_to_response(to, &openai))
}

pub fn translate_sse_event(
    from: FormatLabel,
    to: FormatLabel,
    frame: &SseFrame,
    state: &mut StreamTranslatorState,
) -> Vec<SseFrame> {
    if from == to {
        return vec![frame.clone()];
    }
    if frame.is_done() {
        if state.sent_done {
            return Vec::new();
        }
        state.sent_done = true;
        return finish_frames_for(to, state);
    }

    let openai_frames = match from {
        FormatLabel::OpenAi => vec![frame.clone()],
        FormatLabel::Claude => claude_sse_to_openai(frame, state),
        FormatLabel::OpenAiResponses => responses_sse_to_openai(frame, state),
    };

    match to {
        FormatLabel::OpenAi => openai_frames,
        FormatLabel::Claude => {
            let mut out = Vec::new();
            for oa in &openai_frames {
                out.extend(openai_sse_to_claude(oa, state));
            }
            out
        }
        FormatLabel::OpenAiResponses => {
            let mut out = Vec::new();
            for oa in &openai_frames {
                out.extend(openai_sse_to_responses(oa, state));
            }
            out
        }
    }
}

pub fn aggregate_sse_to_client_json(
    provider_fmt: FormatLabel,
    client_fmt: FormatLabel,
    frames: &[SseFrame],
) -> Result<Value, StreamError> {
    let openai_json = if provider_fmt == FormatLabel::OpenAi {
        aggregate_openai_sse_to_json(frames)?
    } else {
        let mut state = StreamTranslatorState::default();
        let mut openai_frames = Vec::new();
        for frame in frames {
            openai_frames.extend(translate_sse_event(
                provider_fmt,
                FormatLabel::OpenAi,
                frame,
                &mut state,
            ));
        }
        aggregate_openai_sse_to_json(&openai_frames)?
    };
    translate_response(FormatLabel::OpenAi, client_fmt, &openai_json)
        .map_err(|_| StreamError::InvalidJson)
}

pub fn extract_usage_tokens(format: FormatLabel, response_json: &Value) -> (i64, i64) {
    let Some(usage) = response_json.get("usage").and_then(Value::as_object) else {
        return (0, 0);
    };
    match format {
        FormatLabel::OpenAi => (
            usage
                .get("prompt_tokens")
                .and_then(Value::as_i64)
                .unwrap_or(0)
                .max(0),
            usage
                .get("completion_tokens")
                .and_then(Value::as_i64)
                .unwrap_or(0)
                .max(0),
        ),
        FormatLabel::Claude | FormatLabel::OpenAiResponses => (
            usage
                .get("input_tokens")
                .and_then(Value::as_i64)
                .unwrap_or(0)
                .max(0),
            usage
                .get("output_tokens")
                .and_then(Value::as_i64)
                .unwrap_or(0)
                .max(0),
        ),
    }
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

fn parse_request(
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
        FormatLabel::OpenAi => {
            let raw_msgs = obj
                .get("messages")
                .and_then(Value::as_array)
                .ok_or(TranslationError::InvalidPayload)?;
            if raw_msgs.is_empty() {
                return Err(TranslationError::InvalidPayload);
            }
            for item in raw_msgs {
                let msg = item.as_object().ok_or(TranslationError::InvalidPayload)?;
                let role = msg
                    .get("role")
                    .and_then(Value::as_str)
                    .ok_or(TranslationError::InvalidPayload)?;
                let content = extract_text_field(msg.get("content"));
                if role == "system" || role == "developer" {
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
                let tool_call_id = msg
                    .get("tool_call_id")
                    .and_then(Value::as_str)
                    .map(str::to_owned);
                let reasoning_content = msg
                    .get("reasoning_content")
                    .and_then(Value::as_str)
                    .map(str::to_owned);
                messages.push(NormalizedMessage {
                    role: role.to_owned(),
                    content,
                    reasoning_content,
                    tool_calls,
                    tool_call_id,
                });
            }
        }
        FormatLabel::Claude => {
            if let Some(sys) = obj.get("system") {
                let text = extract_text_field(Some(sys));
                if !text.is_empty() {
                    system_parts.push(text);
                }
            }
            let raw_msgs = obj
                .get("messages")
                .and_then(Value::as_array)
                .ok_or(TranslationError::InvalidPayload)?;
            if raw_msgs.is_empty() {
                return Err(TranslationError::InvalidPayload);
            }
            for item in raw_msgs {
                let msg = item.as_object().ok_or(TranslationError::InvalidPayload)?;
                let role = msg
                    .get("role")
                    .and_then(Value::as_str)
                    .ok_or(TranslationError::InvalidPayload)?;
                match msg.get("content") {
                    Some(Value::Array(blocks)) => {
                        let mut text_acc = Vec::new();
                        let mut reasoning_acc = Vec::new();
                        let mut calls = Vec::new();
                        let mut tool_results = Vec::new();
                        for blk in blocks {
                            let Some(b) = blk.as_object() else {
                                continue;
                            };
                            match b.get("type").and_then(Value::as_str) {
                                Some("text") => {
                                    if let Some(t) = b.get("text").and_then(Value::as_str) {
                                        text_acc.push(t.to_owned());
                                    }
                                }
                                Some("thinking") => {
                                    if let Some(t) = b.get("thinking").and_then(Value::as_str) {
                                        reasoning_acc.push(t.to_owned());
                                    }
                                }
                                Some("tool_use") => {
                                    let id = b
                                        .get("id")
                                        .and_then(Value::as_str)
                                        .unwrap_or("call_0")
                                        .to_owned();
                                    let name = b
                                        .get("name")
                                        .and_then(Value::as_str)
                                        .unwrap_or("")
                                        .to_owned();
                                    let arguments = b
                                        .get("input")
                                        .map(|v| serde_json::to_string(v).unwrap_or_default())
                                        .unwrap_or_else(|| "{}".to_owned());
                                    calls.push(NormalizedToolCall {
                                        id,
                                        name,
                                        arguments,
                                    });
                                }
                                Some("tool_result") => {
                                    let call_id = b
                                        .get("tool_use_id")
                                        .and_then(Value::as_str)
                                        .map(str::to_owned);
                                    let res_text = extract_text_field(b.get("content"));
                                    tool_results.push((call_id, res_text));
                                }
                                _ => {}
                            }
                        }
                        if !text_acc.is_empty() || !calls.is_empty() || !reasoning_acc.is_empty() {
                            messages.push(NormalizedMessage {
                                role: role.to_owned(),
                                content: text_acc.join("\n"),
                                reasoning_content: if reasoning_acc.is_empty() {
                                    None
                                } else {
                                    Some(reasoning_acc.join("\n"))
                                },
                                tool_calls: calls,
                                tool_call_id: None,
                            });
                        }
                        for (call_id, res_text) in tool_results {
                            messages.push(NormalizedMessage {
                                role: "tool".to_owned(),
                                content: res_text,
                                reasoning_content: None,
                                tool_calls: Vec::new(),
                                tool_call_id: call_id,
                            });
                        }
                    }
                    other => {
                        messages.push(NormalizedMessage {
                            role: role.to_owned(),
                            content: extract_text_field(other),
                            reasoning_content: None,
                            tool_calls: Vec::new(),
                            tool_call_id: None,
                        });
                    }
                }
            }
        }
        FormatLabel::OpenAiResponses => {
            if let Some(inst) = obj.get("instructions").and_then(Value::as_str)
                && !inst.trim().is_empty()
            {
                system_parts.push(inst.to_owned());
            }
            match obj.get("input") {
                Some(Value::String(prompt)) => {
                    messages.push(NormalizedMessage {
                        role: "user".to_owned(),
                        content: prompt.clone(),
                        reasoning_content: None,
                        tool_calls: Vec::new(),
                        tool_call_id: None,
                    });
                }
                Some(Value::Array(items)) if !items.is_empty() => {
                    for item in items {
                        let Some(entry) = item.as_object() else {
                            return Err(TranslationError::InvalidPayload);
                        };
                        match entry.get("type").and_then(Value::as_str) {
                            Some("function_call") => {
                                let id = entry
                                    .get("call_id")
                                    .or_else(|| entry.get("id"))
                                    .and_then(Value::as_str)
                                    .unwrap_or("call_0")
                                    .to_owned();
                                let name = entry
                                    .get("name")
                                    .and_then(Value::as_str)
                                    .unwrap_or("")
                                    .to_owned();
                                let arguments = entry
                                    .get("arguments")
                                    .and_then(Value::as_str)
                                    .unwrap_or("{}")
                                    .to_owned();
                                messages.push(NormalizedMessage {
                                    role: "assistant".to_owned(),
                                    content: String::new(),
                                    reasoning_content: None,
                                    tool_calls: vec![NormalizedToolCall {
                                        id,
                                        name,
                                        arguments,
                                    }],
                                    tool_call_id: None,
                                });
                            }
                            Some("function_call_output") => {
                                let call_id = entry
                                    .get("call_id")
                                    .and_then(Value::as_str)
                                    .map(str::to_owned);
                                let content = extract_text_field(entry.get("output"));
                                messages.push(NormalizedMessage {
                                    role: "tool".to_owned(),
                                    content,
                                    reasoning_content: None,
                                    tool_calls: Vec::new(),
                                    tool_call_id: call_id,
                                });
                            }
                            _ => {
                                let role =
                                    entry.get("role").and_then(Value::as_str).unwrap_or("user");
                                let content = extract_text_field(entry.get("content"));
                                if role == "system" || role == "developer" {
                                    if !content.is_empty() {
                                        system_parts.push(content);
                                    }
                                } else {
                                    messages.push(NormalizedMessage {
                                        role: role.to_owned(),
                                        content,
                                        reasoning_content: None,
                                        tool_calls: Vec::new(),
                                        tool_call_id: None,
                                    });
                                }
                            }
                        }
                    }
                }
                _ => return Err(TranslationError::InvalidPayload),
            }
        }
    }

    let tools = parse_tools(from, obj.get("tools").and_then(Value::as_array));
    let system = if system_parts.is_empty() {
        None
    } else {
        Some(system_parts.join("\n"))
    };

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

fn render_request(to: FormatLabel, req: &NormalizedChatRequest) -> Value {
    match to {
        FormatLabel::OpenAi => {
            let mut rendered_msgs = Vec::new();
            if let Some(sys) = &req.system {
                rendered_msgs.push(json!({ "role": "system", "content": sys }));
            }
            for msg in &req.messages {
                let mut m = Map::new();
                m.insert("role".to_owned(), Value::String(msg.role.clone()));
                m.insert("content".to_owned(), Value::String(msg.content.clone()));
                if let Some(tc_id) = &msg.tool_call_id {
                    m.insert("tool_call_id".to_owned(), Value::String(tc_id.clone()));
                }
                if !msg.tool_calls.is_empty() {
                    let calls: Vec<Value> = msg
                        .tool_calls
                        .iter()
                        .map(|tc| {
                            json!({
                                "id": tc.id,
                                "type": "function",
                                "function": { "name": tc.name, "arguments": tc.arguments }
                            })
                        })
                        .collect();
                    m.insert("tool_calls".to_owned(), Value::Array(calls));
                }
                rendered_msgs.push(Value::Object(m));
            }
            let mut out = Map::new();
            out.insert("model".to_owned(), Value::String(req.model.clone()));
            out.insert("messages".to_owned(), Value::Array(rendered_msgs));
            out.insert("stream".to_owned(), Value::Bool(req.stream));
            if let Some(t) = req.temperature {
                out.insert("temperature".to_owned(), json!(t));
            }
            if let Some(max) = req.max_tokens {
                out.insert("max_tokens".to_owned(), json!(max));
            }
            if !req.tools.is_empty() {
                let tools: Vec<Value> = req
                    .tools
                    .iter()
                    .map(|tool| {
                        let mut func = Map::new();
                        func.insert("name".to_owned(), Value::String(tool.name.clone()));
                        if let Some(desc) = &tool.description {
                            func.insert("description".to_owned(), Value::String(desc.clone()));
                        }
                        func.insert("parameters".to_owned(), tool.parameters.clone());
                        json!({ "type": "function", "function": Value::Object(func) })
                    })
                    .collect();
                out.insert("tools".to_owned(), Value::Array(tools));
            }
            Value::Object(out)
        }
        FormatLabel::Claude => {
            let mut rendered_msgs = Vec::new();
            for msg in &req.messages {
                if msg.role == "tool" {
                    rendered_msgs.push(json!({
                        "role": "user",
                        "content": [{
                            "type": "tool_result",
                            "tool_use_id": msg.tool_call_id.clone().unwrap_or_else(|| "call_0".to_owned()),
                            "content": msg.content,
                        }]
                    }));
                } else if msg.tool_calls.is_empty() {
                    rendered_msgs.push(json!({
                        "role": if msg.role == "assistant" { "assistant" } else { "user" },
                        "content": msg.content,
                    }));
                } else {
                    let mut blocks = Vec::new();
                    if !msg.content.is_empty() {
                        blocks.push(json!({ "type": "text", "text": msg.content }));
                    }
                    for tc in &msg.tool_calls {
                        let parsed_input: Value =
                            serde_json::from_str(&tc.arguments).unwrap_or_else(|_| json!({}));
                        blocks.push(json!({
                            "type": "tool_use",
                            "id": tc.id,
                            "name": tc.name,
                            "input": parsed_input,
                        }));
                    }
                    rendered_msgs.push(json!({
                        "role": "assistant",
                        "content": blocks,
                    }));
                }
            }
            let mut out = Map::new();
            out.insert("model".to_owned(), Value::String(req.model.clone()));
            if let Some(sys) = &req.system {
                out.insert("system".to_owned(), Value::String(sys.clone()));
            }
            out.insert("messages".to_owned(), Value::Array(rendered_msgs));
            out.insert("stream".to_owned(), Value::Bool(req.stream));
            out.insert(
                "max_tokens".to_owned(),
                json!(req.max_tokens.unwrap_or(4096)),
            );
            if let Some(t) = req.temperature {
                out.insert("temperature".to_owned(), json!(t));
            }
            if !req.tools.is_empty() {
                let tools: Vec<Value> = req
                    .tools
                    .iter()
                    .map(|tool| {
                        let mut item = Map::new();
                        item.insert("name".to_owned(), Value::String(tool.name.clone()));
                        if let Some(desc) = &tool.description {
                            item.insert("description".to_owned(), Value::String(desc.clone()));
                        }
                        item.insert("input_schema".to_owned(), tool.parameters.clone());
                        Value::Object(item)
                    })
                    .collect();
                out.insert("tools".to_owned(), Value::Array(tools));
            }
            Value::Object(out)
        }
        FormatLabel::OpenAiResponses => {
            let mut input_items = Vec::new();
            for msg in &req.messages {
                if msg.role == "tool" {
                    input_items.push(json!({
                        "type": "function_call_output",
                        "call_id": msg.tool_call_id.clone().unwrap_or_else(|| "call_0".to_owned()),
                        "output": msg.content,
                    }));
                } else {
                    if !msg.content.is_empty() || msg.tool_calls.is_empty() {
                        input_items.push(json!({
                            "role": msg.role,
                            "content": msg.content,
                        }));
                    }
                    for tc in &msg.tool_calls {
                        input_items.push(json!({
                            "type": "function_call",
                            "call_id": tc.id,
                            "name": tc.name,
                            "arguments": tc.arguments,
                        }));
                    }
                }
            }
            let mut out = Map::new();
            out.insert("model".to_owned(), Value::String(req.model.clone()));
            if let Some(sys) = &req.system {
                out.insert("instructions".to_owned(), Value::String(sys.clone()));
            }
            out.insert("input".to_owned(), Value::Array(input_items));
            out.insert("stream".to_owned(), Value::Bool(req.stream));
            if let Some(t) = req.temperature {
                out.insert("temperature".to_owned(), json!(t));
            }
            if let Some(max) = req.max_tokens {
                out.insert("max_output_tokens".to_owned(), json!(max));
            }
            if !req.tools.is_empty() {
                let tools: Vec<Value> = req
                    .tools
                    .iter()
                    .map(|tool| {
                        let mut item = Map::new();
                        item.insert("type".to_owned(), Value::String("function".to_owned()));
                        item.insert("name".to_owned(), Value::String(tool.name.clone()));
                        if let Some(desc) = &tool.description {
                            item.insert("description".to_owned(), Value::String(desc.clone()));
                        }
                        item.insert("parameters".to_owned(), tool.parameters.clone());
                        Value::Object(item)
                    })
                    .collect();
                out.insert("tools".to_owned(), Value::Array(tools));
            }
            Value::Object(out)
        }
    }
}

fn response_to_openai(from: FormatLabel, body: &Value) -> Result<Value, TranslationError> {
    let obj = body.as_object().ok_or(TranslationError::InvalidPayload)?;
    match from {
        FormatLabel::OpenAi => Ok(body.clone()),
        FormatLabel::Claude => {
            let id = obj
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or("msg_unknown");
            let model = obj.get("model").and_then(Value::as_str).unwrap_or("");
            let blocks = obj
                .get("content")
                .and_then(Value::as_array)
                .ok_or(TranslationError::InvalidPayload)?;
            let mut text_parts = Vec::new();
            let mut thinking_parts = Vec::new();
            let mut tool_calls = Vec::new();
            for blk in blocks {
                let Some(b) = blk.as_object() else {
                    continue;
                };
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
            let finish_reason = match obj.get("stop_reason").and_then(Value::as_str) {
                Some("tool_use") => "tool_calls",
                Some("max_tokens") => "length",
                Some("end_turn") | Some("stop_sequence") | None => "stop",
                Some(other) => other,
            };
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
            let (prompt_tokens, completion_tokens) =
                extract_usage_tokens(FormatLabel::Claude, body);
            Ok(json!({
                "id": id,
                "object": "chat.completion",
                "model": model,
                "choices": [{
                    "index": 0,
                    "message": Value::Object(message),
                    "finish_reason": finish_reason,
                }],
                "usage": {
                    "prompt_tokens": prompt_tokens,
                    "completion_tokens": completion_tokens,
                    "total_tokens": prompt_tokens + completion_tokens,
                }
            }))
        }
        FormatLabel::OpenAiResponses => {
            let id = obj
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or("resp_unknown");
            let model = obj.get("model").and_then(Value::as_str).unwrap_or("");
            let output = obj
                .get("output")
                .and_then(Value::as_array)
                .ok_or(TranslationError::InvalidPayload)?;
            let mut text_parts = Vec::new();
            let mut thinking_parts = Vec::new();
            let mut tool_calls = Vec::new();
            for item in output {
                let Some(entry) = item.as_object() else {
                    continue;
                };
                match entry.get("type").and_then(Value::as_str) {
                    Some("message") => {
                        text_parts.push(extract_text_field(entry.get("content")));
                    }
                    Some("reasoning") => {
                        thinking_parts.push(extract_text_field(entry.get("summary")));
                    }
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
            let finish_reason = if tool_calls.is_empty() {
                "stop"
            } else {
                "tool_calls"
            };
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
            let (prompt_tokens, completion_tokens) =
                extract_usage_tokens(FormatLabel::OpenAiResponses, body);
            Ok(json!({
                "id": id,
                "object": "chat.completion",
                "model": model,
                "choices": [{
                    "index": 0,
                    "message": Value::Object(message),
                    "finish_reason": finish_reason,
                }],
                "usage": {
                    "prompt_tokens": prompt_tokens,
                    "completion_tokens": completion_tokens,
                    "total_tokens": prompt_tokens + completion_tokens,
                }
            }))
        }
    }
}

fn openai_to_response(to: FormatLabel, openai: &Value) -> Value {
    match to {
        FormatLabel::OpenAi => openai.clone(),
        FormatLabel::Claude => {
            let id = openai
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or("msg_converted");
            let model = openai.get("model").and_then(Value::as_str).unwrap_or("");
            let msg = openai
                .get("choices")
                .and_then(Value::as_array)
                .and_then(|c| c.first())
                .and_then(|c| c.get("message"))
                .and_then(Value::as_object);
            let finish_reason = openai
                .get("choices")
                .and_then(Value::as_array)
                .and_then(|c| c.first())
                .and_then(|c| c.get("finish_reason"))
                .and_then(Value::as_str);
            let mut content = Vec::new();
            if let Some(m) = msg {
                if let Some(thinking) = m.get("reasoning_content").and_then(Value::as_str)
                    && !thinking.is_empty()
                {
                    content.push(json!({ "type": "thinking", "thinking": thinking }));
                }
                if let Some(text) = m.get("content").and_then(Value::as_str)
                    && !text.is_empty()
                {
                    content.push(json!({ "type": "text", "text": text }));
                }
                if let Some(calls) = m.get("tool_calls").and_then(Value::as_array) {
                    for tc in calls {
                        let tc_id = tc.get("id").and_then(Value::as_str).unwrap_or("call_0");
                        let name = tc
                            .get("function")
                            .and_then(|f| f.get("name"))
                            .and_then(Value::as_str)
                            .unwrap_or("");
                        let input_val: Value = tc
                            .get("function")
                            .and_then(|f| f.get("arguments"))
                            .and_then(Value::as_str)
                            .and_then(|s| serde_json::from_str(s).ok())
                            .unwrap_or_else(|| json!({}));
                        content.push(json!({
                            "type": "tool_use",
                            "id": tc_id,
                            "name": name,
                            "input": input_val,
                        }));
                    }
                }
            }
            let stop_reason = match finish_reason {
                Some("tool_calls") => "tool_use",
                Some("length") => "max_tokens",
                _ => "end_turn",
            };
            let (in_tok, out_tok) = extract_usage_tokens(FormatLabel::OpenAi, openai);
            json!({
                "id": id,
                "type": "message",
                "role": "assistant",
                "model": model,
                "content": content,
                "stop_reason": stop_reason,
                "usage": { "input_tokens": in_tok, "output_tokens": out_tok }
            })
        }
        FormatLabel::OpenAiResponses => {
            let id = openai
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or("resp_converted");
            let model = openai.get("model").and_then(Value::as_str).unwrap_or("");
            let msg = openai
                .get("choices")
                .and_then(Value::as_array)
                .and_then(|c| c.first())
                .and_then(|c| c.get("message"))
                .and_then(Value::as_object);
            let mut output = Vec::new();
            if let Some(m) = msg {
                if let Some(thinking) = m.get("reasoning_content").and_then(Value::as_str)
                    && !thinking.is_empty()
                {
                    output.push(json!({
                        "type": "reasoning",
                        "summary": [{ "type": "summary_text", "text": thinking }]
                    }));
                }
                if let Some(text) = m.get("content").and_then(Value::as_str)
                    && !text.is_empty()
                {
                    output.push(json!({
                        "type": "message",
                        "role": "assistant",
                        "content": [{ "type": "output_text", "text": text }]
                    }));
                }
                if let Some(calls) = m.get("tool_calls").and_then(Value::as_array) {
                    for tc in calls {
                        let tc_id = tc.get("id").and_then(Value::as_str).unwrap_or("call_0");
                        let name = tc
                            .get("function")
                            .and_then(|f| f.get("name"))
                            .and_then(Value::as_str)
                            .unwrap_or("");
                        let args = tc
                            .get("function")
                            .and_then(|f| f.get("arguments"))
                            .and_then(Value::as_str)
                            .unwrap_or("{}");
                        output.push(json!({
                            "type": "function_call",
                            "call_id": tc_id,
                            "name": name,
                            "arguments": args,
                        }));
                    }
                }
            }
            let (in_tok, out_tok) = extract_usage_tokens(FormatLabel::OpenAi, openai);
            json!({
                "id": id,
                "object": "response",
                "status": "completed",
                "model": model,
                "output": output,
                "usage": {
                    "input_tokens": in_tok,
                    "output_tokens": out_tok,
                    "total_tokens": in_tok + out_tok
                }
            })
        }
    }
}

fn claude_sse_to_openai(frame: &SseFrame, state: &mut StreamTranslatorState) -> Vec<SseFrame> {
    let Ok(val) = serde_json::from_str::<Value>(&frame.data) else {
        return Vec::new();
    };
    let kind = frame
        .event
        .as_deref()
        .or_else(|| val.get("type").and_then(Value::as_str))
        .unwrap_or("");
    if kind == "message_start"
        && let Some(m) = val.get("message").and_then(Value::as_object)
    {
        if let Some(mid) = m.get("id").and_then(Value::as_str) {
            state.response_id = Some(mid.to_owned());
        }
        if let Some(mdl) = m.get("model").and_then(Value::as_str) {
            state.model = Some(mdl.to_owned());
        }
        if let Some(in_tok) = m
            .get("usage")
            .and_then(|u| u.get("input_tokens"))
            .and_then(Value::as_i64)
        {
            state.input_tokens = in_tok.max(0);
        }
    }
    let id = state
        .response_id
        .as_deref()
        .unwrap_or("chatcmpl-claude")
        .to_owned();
    let model = state.model.as_deref().unwrap_or("").to_owned();

    match kind {
        "message_start" => {
            vec![openai_chunk_frame(
                &id,
                &model,
                json!({ "role": "assistant" }),
                None,
                None,
            )]
        }
        "content_block_start" => {
            let idx = val.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
            let Some(blk) = val.get("content_block").and_then(Value::as_object) else {
                return Vec::new();
            };
            if blk.get("type").and_then(Value::as_str) == Some("tool_use") {
                let tc_id = blk
                    .get("id")
                    .and_then(Value::as_str)
                    .unwrap_or("call_0")
                    .to_owned();
                let name = blk
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                state
                    .tool_ids_by_index
                    .push((idx, tc_id.clone(), name.clone()));
                return vec![openai_chunk_frame(
                    &id,
                    &model,
                    json!({
                        "tool_calls": [{
                            "index": idx,
                            "id": tc_id,
                            "type": "function",
                            "function": { "name": name, "arguments": "" }
                        }]
                    }),
                    None,
                    None,
                )];
            }
            Vec::new()
        }
        "content_block_delta" => {
            let idx = val.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
            let Some(delta) = val.get("delta").and_then(Value::as_object) else {
                return Vec::new();
            };
            match delta.get("type").and_then(Value::as_str) {
                Some("text_delta") => {
                    let text = delta.get("text").and_then(Value::as_str).unwrap_or("");
                    vec![openai_chunk_frame(
                        &id,
                        &model,
                        json!({ "content": text }),
                        None,
                        None,
                    )]
                }
                Some("thinking_delta") => {
                    let text = delta.get("thinking").and_then(Value::as_str).unwrap_or("");
                    vec![openai_chunk_frame(
                        &id,
                        &model,
                        json!({ "reasoning_content": text }),
                        None,
                        None,
                    )]
                }
                Some("input_json_delta") => {
                    let part = delta
                        .get("partial_json")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    let tc_id = state
                        .tool_ids_by_index
                        .iter()
                        .find(|(i, _, _)| *i == idx)
                        .map(|(_, tid, _)| tid.clone())
                        .unwrap_or_else(|| format!("call_{idx}"));
                    vec![openai_chunk_frame(
                        &id,
                        &model,
                        json!({
                            "tool_calls": [{
                                "index": idx,
                                "id": tc_id,
                                "type": "function",
                                "function": { "arguments": part }
                            }]
                        }),
                        None,
                        None,
                    )]
                }
                _ => Vec::new(),
            }
        }
        "message_delta" => {
            let stop = val
                .get("delta")
                .and_then(|d| d.get("stop_reason"))
                .and_then(Value::as_str);
            let finish = match stop {
                Some("tool_use") => "tool_calls",
                Some("max_tokens") => "length",
                _ => "stop",
            };
            let usage = val.get("usage").and_then(Value::as_object).map(|u| {
                let in_tok = u
                    .get("input_tokens")
                    .and_then(Value::as_i64)
                    .unwrap_or(state.input_tokens)
                    .max(state.input_tokens);
                let out_tok = u.get("output_tokens").and_then(Value::as_i64).unwrap_or(0);
                json!({
                    "prompt_tokens": in_tok,
                    "completion_tokens": out_tok,
                    "total_tokens": in_tok + out_tok
                })
            });
            let mut frames = vec![openai_chunk_frame(
                &id,
                &model,
                json!({}),
                Some(finish),
                usage,
            )];
            if !state.sent_done {
                state.sent_done = true;
                frames.push(done_frame());
            }
            frames
        }
        "message_stop" => {
            if state.sent_done {
                Vec::new()
            } else {
                state.sent_done = true;
                vec![done_frame()]
            }
        }
        _ => Vec::new(),
    }
}

fn responses_sse_to_openai(frame: &SseFrame, state: &mut StreamTranslatorState) -> Vec<SseFrame> {
    let Ok(val) = serde_json::from_str::<Value>(&frame.data) else {
        return Vec::new();
    };
    let kind = frame
        .event
        .as_deref()
        .or_else(|| val.get("type").and_then(Value::as_str))
        .unwrap_or("");
    if kind == "response.created"
        && let Some(resp) = val.get("response").and_then(Value::as_object)
    {
        if let Some(rid) = resp.get("id").and_then(Value::as_str) {
            state.response_id = Some(rid.to_owned());
        }
        if let Some(mdl) = resp.get("model").and_then(Value::as_str) {
            state.model = Some(mdl.to_owned());
        }
    }
    let id = state
        .response_id
        .as_deref()
        .unwrap_or("chatcmpl-resp")
        .to_owned();
    let model = state.model.as_deref().unwrap_or("").to_owned();

    match kind {
        "response.created" => {
            vec![openai_chunk_frame(
                &id,
                &model,
                json!({ "role": "assistant" }),
                None,
                None,
            )]
        }
        "response.output_item.added" => {
            let idx = val.get("output_index").and_then(Value::as_u64).unwrap_or(0) as usize;
            if let Some(item) = val.get("item").and_then(Value::as_object)
                && item.get("type").and_then(Value::as_str) == Some("function_call")
            {
                let tc_id = item
                    .get("call_id")
                    .or_else(|| item.get("id"))
                    .and_then(Value::as_str)
                    .unwrap_or("call_0")
                    .to_owned();
                let name = item
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                state
                    .tool_ids_by_index
                    .push((idx, tc_id.clone(), name.clone()));
                return vec![openai_chunk_frame(
                    &id,
                    &model,
                    json!({
                        "tool_calls": [{
                            "index": idx,
                            "id": tc_id,
                            "type": "function",
                            "function": { "name": name, "arguments": "" }
                        }]
                    }),
                    None,
                    None,
                )];
            }
            Vec::new()
        }
        "response.output_text.delta" => {
            let delta = val.get("delta").and_then(Value::as_str).unwrap_or("");
            vec![openai_chunk_frame(
                &id,
                &model,
                json!({ "content": delta }),
                None,
                None,
            )]
        }
        "response.function_call_arguments.delta" => {
            let idx = val.get("output_index").and_then(Value::as_u64).unwrap_or(0) as usize;
            let delta = val.get("delta").and_then(Value::as_str).unwrap_or("");
            let tc_id = val
                .get("item_id")
                .and_then(Value::as_str)
                .unwrap_or("call_0");
            vec![openai_chunk_frame(
                &id,
                &model,
                json!({
                    "tool_calls": [{
                        "index": idx,
                        "id": tc_id,
                        "type": "function",
                        "function": { "arguments": delta }
                    }]
                }),
                None,
                None,
            )]
        }
        "response.completed" => {
            let usage = val
                .get("response")
                .and_then(|r| r.get("usage"))
                .and_then(Value::as_object)
                .map(|u| {
                    let in_tok = u.get("input_tokens").and_then(Value::as_i64).unwrap_or(0);
                    let out_tok = u.get("output_tokens").and_then(Value::as_i64).unwrap_or(0);
                    json!({
                        "prompt_tokens": in_tok,
                        "completion_tokens": out_tok,
                        "total_tokens": in_tok + out_tok
                    })
                });
            let mut frames = vec![openai_chunk_frame(
                &id,
                &model,
                json!({}),
                Some("stop"),
                usage,
            )];
            if !state.sent_done {
                state.sent_done = true;
                frames.push(done_frame());
            }
            frames
        }
        _ => Vec::new(),
    }
}

fn openai_sse_to_claude(oa: &SseFrame, state: &mut StreamTranslatorState) -> Vec<SseFrame> {
    if oa.is_done() {
        return vec![SseFrame {
            event: Some("message_stop".to_owned()),
            data: json!({ "type": "message_stop" }).to_string(),
            id: None,
            retry: None,
        }];
    }
    let Ok(val) = serde_json::from_str::<Value>(&oa.data) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    if !state.started {
        state.started = true;
        let id = val
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("msg_stream");
        let model = val.get("model").and_then(Value::as_str).unwrap_or("");
        out.push(SseFrame {
            event: Some("message_start".to_owned()),
            data: json!({
                "type": "message_start",
                "message": { "id": id, "type": "message", "role": "assistant", "model": model }
            })
            .to_string(),
            id: None,
            retry: None,
        });
    }
    if let Some(choice) = val
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|c| c.first())
    {
        if let Some(text) = choice
            .get("delta")
            .and_then(|d| d.get("content"))
            .and_then(Value::as_str)
            && !text.is_empty()
        {
            out.push(SseFrame {
                event: Some("content_block_delta".to_owned()),
                data: json!({
                    "type": "content_block_delta",
                    "index": 0,
                    "delta": { "type": "text_delta", "text": text }
                })
                .to_string(),
                id: None,
                retry: None,
            });
        }
        if let Some(finish) = choice.get("finish_reason").and_then(Value::as_str) {
            let stop_reason = match finish {
                "tool_calls" => "tool_use",
                "length" => "max_tokens",
                _ => "end_turn",
            };
            out.push(SseFrame {
                event: Some("message_delta".to_owned()),
                data: json!({ "type": "message_delta", "delta": { "stop_reason": stop_reason } })
                    .to_string(),
                id: None,
                retry: None,
            });
        }
    }
    out
}

fn openai_sse_to_responses(oa: &SseFrame, state: &mut StreamTranslatorState) -> Vec<SseFrame> {
    if oa.is_done() {
        return vec![SseFrame {
            event: Some("response.completed".to_owned()),
            data: json!({ "type": "response.completed", "response": { "status": "completed" } })
                .to_string(),
            id: None,
            retry: None,
        }];
    }
    let Ok(val) = serde_json::from_str::<Value>(&oa.data) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    if !state.started {
        state.started = true;
        out.push(SseFrame {
            event: Some("response.created".to_owned()),
            data: json!({
                "type": "response.created",
                "response": {
                    "id": val.get("id").and_then(Value::as_str).unwrap_or("resp_stream"),
                    "model": val.get("model").and_then(Value::as_str).unwrap_or(""),
                }
            })
            .to_string(),
            id: None,
            retry: None,
        });
    }
    if let Some(text) = val
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|c| c.first())
        .and_then(|c| c.get("delta"))
        .and_then(|d| d.get("content"))
        .and_then(Value::as_str)
        && !text.is_empty()
    {
        out.push(SseFrame {
            event: Some("response.output_text.delta".to_owned()),
            data: json!({ "type": "response.output_text.delta", "delta": text }).to_string(),
            id: None,
            retry: None,
        });
    }
    out
}

pub fn render_json_as_sse_frames(client_format: FormatLabel, client_json: &Value) -> Vec<SseFrame> {
    let openai =
        response_to_openai(client_format, client_json).unwrap_or_else(|_| client_json.clone());
    let id = openai
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or("chatcmpl-single");
    let model = openai.get("model").and_then(Value::as_str).unwrap_or("");
    let choice = openai
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|c| c.first());
    let text = choice
        .and_then(|c| c.get("message"))
        .and_then(|m| m.get("content"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let finish = choice
        .and_then(|c| c.get("finish_reason"))
        .and_then(Value::as_str)
        .unwrap_or("stop");
    let usage = openai.get("usage").cloned();

    match client_format {
        FormatLabel::OpenAi => vec![
            openai_chunk_frame(
                id,
                model,
                json!({ "role": "assistant", "content": text }),
                Some(finish),
                usage,
            ),
            done_frame(),
        ],
        FormatLabel::Claude => {
            let (in_tok, out_tok) = extract_usage_tokens(FormatLabel::Claude, client_json);
            vec![
                SseFrame {
                    event: Some("message_start".to_owned()),
                    data: json!({
                        "type": "message_start",
                        "message": { "id": id, "type": "message", "role": "assistant", "model": model, "usage": { "input_tokens": in_tok, "output_tokens": 0 } }
                    })
                    .to_string(),
                    id: None,
                    retry: None,
                },
                SseFrame {
                    event: Some("content_block_delta".to_owned()),
                    data: json!({
                        "type": "content_block_delta",
                        "index": 0,
                        "delta": { "type": "text_delta", "text": text }
                    })
                    .to_string(),
                    id: None,
                    retry: None,
                },
                SseFrame {
                    event: Some("message_delta".to_owned()),
                    data: json!({
                        "type": "message_delta",
                        "delta": { "stop_reason": if finish == "tool_calls" { "tool_use" } else { "end_turn" } },
                        "usage": { "output_tokens": out_tok }
                    })
                    .to_string(),
                    id: None,
                    retry: None,
                },
                SseFrame {
                    event: Some("message_stop".to_owned()),
                    data: json!({ "type": "message_stop" }).to_string(),
                    id: None,
                    retry: None,
                },
            ]
        }
        FormatLabel::OpenAiResponses => vec![
            SseFrame {
                event: Some("response.created".to_owned()),
                data:
                    json!({ "type": "response.created", "response": { "id": id, "model": model } })
                        .to_string(),
                id: None,
                retry: None,
            },
            SseFrame {
                event: Some("response.output_text.delta".to_owned()),
                data: json!({ "type": "response.output_text.delta", "delta": text }).to_string(),
                id: None,
                retry: None,
            },
            SseFrame {
                event: Some("response.completed".to_owned()),
                data: json!({ "type": "response.completed", "response": client_json }).to_string(),
                id: None,
                retry: None,
            },
        ],
    }
}

fn finish_frames_for(to: FormatLabel, state: &StreamTranslatorState) -> Vec<SseFrame> {
    let _ = state;
    match to {
        FormatLabel::OpenAi => vec![done_frame()],
        FormatLabel::Claude => vec![SseFrame {
            event: Some("message_stop".to_owned()),
            data: json!({ "type": "message_stop" }).to_string(),
            id: None,
            retry: None,
        }],
        FormatLabel::OpenAiResponses => vec![SseFrame {
            event: Some("response.completed".to_owned()),
            data: json!({ "type": "response.completed", "response": { "status": "completed" } })
                .to_string(),
            id: None,
            retry: None,
        }],
    }
}

fn openai_chunk_frame(
    id: &str,
    model: &str,
    delta: Value,
    finish_reason: Option<&str>,
    usage: Option<Value>,
) -> SseFrame {
    let mut obj = Map::new();
    obj.insert("id".to_owned(), Value::String(id.to_owned()));
    obj.insert(
        "object".to_owned(),
        Value::String("chat.completion.chunk".to_owned()),
    );
    if !model.is_empty() {
        obj.insert("model".to_owned(), Value::String(model.to_owned()));
    }
    obj.insert(
        "choices".to_owned(),
        json!([{ "index": 0, "delta": delta, "finish_reason": finish_reason }]),
    );
    if let Some(u) = usage {
        obj.insert("usage".to_owned(), u);
    }
    SseFrame {
        event: None,
        data: Value::Object(obj).to_string(),
        id: None,
        retry: None,
    }
}

fn done_frame() -> SseFrame {
    SseFrame {
        event: None,
        data: "[DONE]".to_owned(),
        id: None,
        retry: None,
    }
}

fn parse_openai_tool_calls(arr: &[Value]) -> Vec<NormalizedToolCall> {
    arr.iter()
        .filter_map(|item| {
            let obj = item.as_object()?;
            let id = obj.get("id").and_then(Value::as_str).unwrap_or("call_0");
            let func = obj.get("function").and_then(Value::as_object)?;
            let name = func.get("name").and_then(Value::as_str)?;
            let arguments = func
                .get("arguments")
                .and_then(Value::as_str)
                .unwrap_or("{}");
            Some(NormalizedToolCall {
                id: id.to_owned(),
                name: name.to_owned(),
                arguments: arguments.to_owned(),
            })
        })
        .collect()
}

fn parse_tools(from: FormatLabel, raw: Option<&Vec<Value>>) -> Vec<NormalizedTool> {
    let Some(arr) = raw else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|item| {
            let obj = item.as_object()?;
            match from {
                FormatLabel::OpenAi => {
                    let func = obj.get("function").and_then(Value::as_object)?;
                    Some(NormalizedTool {
                        name: func.get("name").and_then(Value::as_str)?.to_owned(),
                        description: func
                            .get("description")
                            .and_then(Value::as_str)
                            .map(str::to_owned),
                        parameters: func.get("parameters").cloned().unwrap_or_else(|| json!({})),
                    })
                }
                FormatLabel::Claude => Some(NormalizedTool {
                    name: obj.get("name").and_then(Value::as_str)?.to_owned(),
                    description: obj
                        .get("description")
                        .and_then(Value::as_str)
                        .map(str::to_owned),
                    parameters: obj
                        .get("input_schema")
                        .cloned()
                        .unwrap_or_else(|| json!({})),
                }),
                FormatLabel::OpenAiResponses => {
                    let src = obj
                        .get("function")
                        .and_then(Value::as_object)
                        .unwrap_or(obj);
                    Some(NormalizedTool {
                        name: src.get("name").and_then(Value::as_str)?.to_owned(),
                        description: src
                            .get("description")
                            .and_then(Value::as_str)
                            .map(str::to_owned),
                        parameters: src.get("parameters").cloned().unwrap_or_else(|| json!({})),
                    })
                }
            }
        })
        .collect()
}

fn extract_text_field(val: Option<&Value>) -> String {
    match val {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(|item| {
                if let Some(s) = item.as_str() {
                    Some(s.to_owned())
                } else {
                    item.get("text")
                        .or_else(|| item.get("thinking"))
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                }
            })
            .collect::<Vec<_>>()
            .join(""),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translate_roundtrip_openai_claude_and_responses_requests_tools_and_streams() {
        // 1. OpenAI -> Claude -> Responses request translation strips encrypted_content.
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

        // 2. Claude response -> OpenAI & Responses.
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

        // 3. Claude SSE stream -> OpenAI SSE frames preserving tool_call ID & index.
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
            FormatLabel::from_provider(
                "openai-compatible-chat-5963c2c0-91bb-4c99-ac83-b55a0904f397"
            ),
            FormatLabel::OpenAi
        );
        assert_eq!(
            FormatLabel::from_provider("openai-responses-custom"),
            FormatLabel::OpenAiResponses
        );
    }
}
