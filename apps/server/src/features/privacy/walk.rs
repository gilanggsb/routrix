use serde_json::Value;

use super::types::FieldPath;
use crate::translate::{ContentPart, NormalizedChatRequest};

/// Calls `visit` for every text field of the request that can carry user data.
/// Tool call ids are skipped: they are structure, and the matching `tool_call_id` on the
/// tool result is never visited, so rewriting one side would break the pair upstream.
/// Tool call arguments are parsed as JSON and every string inside is visited decoded;
/// invalid JSON is visited as plain text.
pub fn walk_request(req: &NormalizedChatRequest, visit: &mut dyn FnMut(&FieldPath, &str)) {
    if let Some(system) = &req.system {
        visit(&FieldPath::new().key("system"), system);
    }
    for (i, message) in req.messages.iter().enumerate() {
        let base = FieldPath::new().key("messages").index(i);
        for (k, part) in message.content.iter().enumerate() {
            if let ContentPart::Text(text) = part {
                visit(&content_path(&base, message.content.len(), k), text);
            }
        }
        if let Some(reasoning) = &message.reasoning_content {
            visit(&base.clone().key("reasoning_content"), reasoning);
        }
        for (j, call) in message.tool_calls.iter().enumerate() {
            let call_path = base.clone().key("tool_calls").index(j);
            visit(&call_path.clone().key("name"), &call.name);
            let args_path = call_path.key("arguments");
            match serde_json::from_str::<Value>(&call.arguments) {
                Ok(value) => walk_value(&value, &mut args_path.clone(), visit),
                Err(_) => visit(&args_path, &call.arguments),
            }
        }
    }
    for (i, tool) in req.tools.iter().enumerate() {
        let base = FieldPath::new().key("tools").index(i);
        visit(&base.clone().key("name"), &tool.name);
        if let Some(description) = &tool.description {
            visit(&base.clone().key("description"), description);
        }
        walk_value(&tool.parameters, &mut base.key("parameters"), visit);
    }
}

/// `messages[i].content` for a lone part, `messages[i].content[k]` when there are several.
fn content_path(base: &FieldPath, part_count: usize, part: usize) -> FieldPath {
    let path = base.clone().key("content");
    if part_count > 1 {
        path.index(part)
    } else {
        path
    }
}

fn walk_value(value: &Value, path: &mut FieldPath, visit: &mut dyn FnMut(&FieldPath, &str)) {
    match value {
        Value::String(text) => visit(path, text),
        Value::Number(number) => visit(path, &number.to_string()),
        Value::Array(items) => {
            for (i, item) in items.iter().enumerate() {
                path.push_index(i);
                walk_value(item, path, visit);
                path.pop();
            }
        }
        Value::Object(map) => {
            for (key, item) in map {
                path.push_key(key);
                walk_value(item, path, visit);
                path.pop();
            }
        }
        Value::Bool(_) | Value::Null => {}
    }
}

/// Same fields, same order, and same decoded text as `walk_request`, but `visit` may rewrite
/// the text. `visit` returns `true` when it changed the text. Finding ranges from
/// `walk_request` therefore line up with the text passed here.
///
/// Tool call arguments are parsed, string leaves are visited decoded, and the JSON is
/// serialized again only when a leaf changed. Invalid JSON is visited as raw text.
pub fn walk_request_mut(
    req: &mut NormalizedChatRequest,
    visit: &mut dyn FnMut(&FieldPath, &mut String) -> bool,
) {
    if let Some(system) = &mut req.system {
        visit(&FieldPath::new().key("system"), system);
    }
    for (i, message) in req.messages.iter_mut().enumerate() {
        let base = FieldPath::new().key("messages").index(i);
        let part_count = message.content.len();
        for (k, part) in message.content.iter_mut().enumerate() {
            if let ContentPart::Text(text) = part {
                visit(&content_path(&base, part_count, k), text);
            }
        }
        if let Some(reasoning) = &mut message.reasoning_content {
            visit(&base.clone().key("reasoning_content"), reasoning);
        }
        for (j, call) in message.tool_calls.iter_mut().enumerate() {
            let call_path = base.clone().key("tool_calls").index(j);
            visit(&call_path.clone().key("name"), &mut call.name);
            let args_path = call_path.key("arguments");
            match serde_json::from_str::<Value>(&call.arguments) {
                Ok(mut value) => {
                    if walk_value_mut(&mut value, &mut args_path.clone(), visit) {
                        call.arguments = value.to_string();
                    }
                }
                Err(_) => {
                    visit(&args_path, &mut call.arguments);
                }
            }
        }
    }
    for (i, tool) in req.tools.iter_mut().enumerate() {
        let base = FieldPath::new().key("tools").index(i);
        visit(&base.clone().key("name"), &mut tool.name);
        if let Some(description) = &mut tool.description {
            visit(&base.clone().key("description"), description);
        }
        walk_value_mut(&mut tool.parameters, &mut base.key("parameters"), visit);
    }
}

/// Returns `true` when any leaf changed.
fn walk_value_mut(
    value: &mut Value,
    path: &mut FieldPath,
    visit: &mut dyn FnMut(&FieldPath, &mut String) -> bool,
) -> bool {
    let mut changed = false;
    match value {
        Value::String(text) => changed = visit(path, text),
        Value::Number(number) => {
            // A number is visited as text. A rewritten number becomes a JSON string.
            let mut text = number.to_string();
            if visit(path, &mut text) {
                *value = Value::String(text);
                changed = true;
            }
        }
        Value::Array(items) => {
            for (i, item) in items.iter_mut().enumerate() {
                path.push_index(i);
                changed |= walk_value_mut(item, path, visit);
                path.pop();
            }
        }
        Value::Object(map) => {
            for (key, item) in map.iter_mut() {
                path.push_key(key);
                changed |= walk_value_mut(item, path, visit);
                path.pop();
            }
        }
        Value::Bool(_) | Value::Null => {}
    }
    changed
}
