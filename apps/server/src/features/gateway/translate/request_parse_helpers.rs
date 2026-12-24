use serde_json::{Map, Value, json};

use super::{ContentPart, FormatLabel, NormalizedMessage, NormalizedTool, NormalizedToolCall};

pub(super) fn parse_responses_item(
    entry: &Map<String, Value>,
    system_parts: &mut Vec<String>,
    messages: &mut Vec<NormalizedMessage>,
) {
    match entry.get("type").and_then(Value::as_str) {
        Some("function_call") => messages.push(parse_responses_function_call(entry)),
        Some("function_call_output") => messages.push(NormalizedMessage {
            role: "tool".to_owned(),
            content: ContentPart::from_text(extract_text_field(entry.get("output"))),
            reasoning_content: None,
            tool_calls: Vec::new(),
            tool_call_id: entry
                .get("call_id")
                .and_then(Value::as_str)
                .map(str::to_owned),
        }),
        _ => {
            let role = entry.get("role").and_then(Value::as_str).unwrap_or("user");
            let content = extract_text_field(entry.get("content"));
            if role == "system" || role == "developer" {
                if !content.is_empty() {
                    system_parts.push(content);
                }
            } else {
                messages.push(NormalizedMessage {
                    role: role.to_owned(),
                    content: ContentPart::from_text(content),
                    reasoning_content: None,
                    tool_calls: Vec::new(),
                    tool_call_id: None,
                });
            }
        }
    }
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
