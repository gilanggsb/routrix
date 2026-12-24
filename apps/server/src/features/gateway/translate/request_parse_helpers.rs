use serde_json::{Map, Value, json};

use crate::shared::console_log::{LogEntry, console_log};

use super::{
    ContentPart, FormatLabel, ImagePart, ImageSource, NormalizedMessage, NormalizedTool,
    NormalizedToolCall, TranslationError,
};

pub(super) fn parse_responses_item(
    entry: &Map<String, Value>,
    system_parts: &mut Vec<String>,
    messages: &mut Vec<NormalizedMessage>,
) -> Result<(), TranslationError> {
    match entry.get("type").and_then(Value::as_str) {
        Some("function_call") => messages.push(parse_responses_function_call(entry)),
        Some("function_call_output") => messages.push(NormalizedMessage {
            role: "tool".to_owned(),
            content: extract_parts(entry.get("output"))?,
            reasoning_content: None,
            tool_calls: Vec::new(),
            tool_call_id: entry
                .get("call_id")
                .and_then(Value::as_str)
                .map(str::to_owned),
        }),
        _ => {
            let role = entry.get("role").and_then(Value::as_str).unwrap_or("user");
            if role == "system" || role == "developer" {
                let content = extract_text_field(entry.get("content"));
                if !content.is_empty() {
                    system_parts.push(content);
                }
            } else {
                messages.push(NormalizedMessage {
                    role: role.to_owned(),
                    content: extract_parts(entry.get("content"))?,
                    reasoning_content: None,
                    tool_calls: Vec::new(),
                    tool_call_id: None,
                });
            }
        }
    }
    Ok(())
}

fn parse_responses_function_call(entry: &Map<String, Value>) -> NormalizedMessage {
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
    NormalizedMessage {
        role: "assistant".to_owned(),
        content: Vec::new(),
        reasoning_content: None,
        tool_calls: vec![NormalizedToolCall {
            id,
            name,
            arguments,
        }],
        tool_call_id: None,
    }
}

pub(super) fn parse_openai_tool_calls(arr: &[Value]) -> Vec<NormalizedToolCall> {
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

pub(super) fn parse_tools(from: FormatLabel, raw: Option<&Vec<Value>>) -> Vec<NormalizedTool> {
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
                        strict: func.get("strict").and_then(Value::as_bool),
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
                    strict: obj.get("strict").and_then(Value::as_bool),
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
                        strict: src
                            .get("strict")
                            .or_else(|| obj.get("strict"))
                            .and_then(Value::as_bool),
                    })
                }
            }
        })
        .collect()
}

/// Text, thinking and images of an OpenAI chat or Responses content field, in order.
/// Neighbouring text pieces merge into one part. Part types it does not know are
/// dropped with a warning that names the type and the count, never the data.
pub(super) fn extract_parts(val: Option<&Value>) -> Result<Vec<ContentPart>, TranslationError> {
    let items = match val {
        Some(Value::String(s)) => return Ok(ContentPart::from_text(s.clone())),
        Some(Value::Array(items)) => items,
        _ => return Ok(Vec::new()),
    };
    let mut parts: Vec<ContentPart> = Vec::new();
    let mut dropped = Dropped::default();
    for item in items {
        if let Some(text) = item_text(item) {
            push_text(&mut parts, text);
            continue;
        }
        match item.get("type").and_then(Value::as_str) {
            Some("image_url" | "input_image") => {
                parts.push(ContentPart::Image(parse_image(item)?));
            }
            other => dropped.note(other),
        }
    }
    dropped.warn();
    Ok(parts)
}

fn item_text(item: &Value) -> Option<&str> {
    item.as_str().or_else(|| {
        item.get("text")
            .or_else(|| item.get("thinking"))
            .and_then(Value::as_str)
    })
}

fn push_text(parts: &mut Vec<ContentPart>, text: &str) {
    if text.is_empty() {
        return;
    }
    if let Some(ContentPart::Text(last)) = parts.last_mut() {
        last.push_str(text);
    } else {
        parts.push(ContentPart::Text(text.to_owned()));
    }
}

/// Reads chat `image_url: {url, detail}` and Responses `image_url: "..."` plus `detail`.
fn parse_image(item: &Value) -> Result<ImagePart, TranslationError> {
    let field = item.get("image_url");
    let url = match field {
        Some(Value::String(url)) => Some(url.as_str()),
        Some(obj) => obj.get("url").and_then(Value::as_str),
        None => None,
    }
    .filter(|url| !url.is_empty())
    .ok_or(TranslationError::InvalidPayload)?;
    let detail = field
        .and_then(|obj| obj.get("detail"))
        .or_else(|| item.get("detail"))
        .and_then(Value::as_str)
        .map(str::to_owned);
    Ok(ImagePart {
        source: parse_image_source(url)?,
        detail,
    })
}

fn parse_image_source(url: &str) -> Result<ImageSource, TranslationError> {
    let Some(rest) = url.strip_prefix("data:") else {
        return Ok(ImageSource::Url(url.to_owned()));
    };
    let (media_type, data) = rest
        .split_once(";base64,")
        .filter(|(media_type, data)| !media_type.is_empty() && !data.is_empty())
        .ok_or(TranslationError::InvalidPayload)?;
    Ok(ImageSource::Base64 {
        media_type: media_type.to_owned(),
        data: data.to_owned(),
    })
}

/// Parts the gateway cannot carry. Only the first type name and the count are logged.
#[derive(Default)]
struct Dropped {
    count: usize,
    first_type: Option<String>,
}

impl Dropped {
    fn note(&mut self, part_type: Option<&str>) {
        self.count += 1;
        self.first_type.get_or_insert_with(|| {
            part_type
                .unwrap_or("none")
                .chars()
                .take(MAX_LOGGED_TYPE_CHARS)
                .collect()
        });
    }

    fn warn(&self) {
        let Some(part_type) = &self.first_type else {
            return;
        };
        console_log().push_stderr(LogEntry::warn(
            "gateway",
            format!(
                "dropped {} unsupported content part(s), first type: {part_type}",
                self.count
            ),
        ));
    }
}

const MAX_LOGGED_TYPE_CHARS: usize = 40;

pub(super) fn extract_text_field(val: Option<&Value>) -> String {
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

/// Claude `image` block: `source` is `{type:"base64",media_type,data}` or `{type:"url",url}`.
pub(super) fn parse_claude_image(
    block: &Map<String, Value>,
) -> Result<ImagePart, TranslationError> {
    let source = block
        .get("source")
        .and_then(Value::as_object)
        .ok_or(TranslationError::InvalidPayload)?;
    let field = |name: &str| {
        source
            .get(name)
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
            .ok_or(TranslationError::InvalidPayload)
    };
    let source = match source.get("type").and_then(Value::as_str) {
        Some("base64") => ImageSource::Base64 {
            media_type: field("media_type")?,
            data: field("data")?,
        },
        Some("url") => ImageSource::Url(field("url")?),
        _ => return Err(TranslationError::InvalidPayload),
    };
    Ok(ImagePart {
        source,
        detail: None,
    })
}

/// Claude `tool_result.content`: a string, or text and image blocks in order.
/// Neighbouring text pieces join without a separator, as `extract_text_field` does.
pub(super) fn claude_tool_result_parts(
    val: Option<&Value>,
) -> Result<Vec<ContentPart>, TranslationError> {
    let Some(Value::Array(items)) = val else {
        return Ok(ContentPart::from_text(extract_text_field(val)));
    };
    let mut parts = Vec::new();
    for item in items {
        let is_image = item.get("type").and_then(Value::as_str) == Some("image");
        match (is_image, item.as_object()) {
            (true, Some(block)) => parts.push(ContentPart::Image(parse_claude_image(block)?)),
            _ => push_text(&mut parts, item_text(item).unwrap_or_default()),
        }
    }
    Ok(parts)
}
