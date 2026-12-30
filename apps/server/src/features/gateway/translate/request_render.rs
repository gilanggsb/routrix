use serde_json::{Map, Value, json};

use super::request_render_image::{
    ASSISTANT_MARKER, assistant_text, chat_image, claude_image, content_value,
    merge_into_claude_user, moved_user_message, push_moved, responses_image, tool_marker,
};
use super::{FormatLabel, NormalizedChatRequest, NormalizedMessage};

pub(super) fn render_request(to: FormatLabel, req: &NormalizedChatRequest) -> Value {
    match to {
        FormatLabel::OpenAi => render_openai_request(req),
        FormatLabel::Claude => render_claude_request(req),
        FormatLabel::OpenAiResponses => render_responses_request(req),
    }
}

fn render_openai_request(req: &NormalizedChatRequest) -> Value {
    let mut rendered_msgs = Vec::new();
    if let Some(sys) = &req.system {
        rendered_msgs.push(json!({ "role": "system", "content": sys }));
    }
    // Images chat cannot hold (tool, assistant) wait here for the end of the
    // tool run, then go out as one `user` message.
    let mut moved = Vec::new();
    for msg in &req.messages {
        if msg.role != "tool" && !moved.is_empty() {
            rendered_msgs.push(moved_user_message(std::mem::take(&mut moved)));
        }
        rendered_msgs.push(render_openai_message(msg));
        match msg.role.as_str() {
            "tool" if msg.has_images() => {
                push_moved(&mut moved, &tool_marker(msg), msg, "text", chat_image);
            }
            "assistant" if msg.has_images() => {
                push_moved(&mut moved, ASSISTANT_MARKER, msg, "text", chat_image);
            }
            _ => {}
        }
    }
    if !moved.is_empty() {
        rendered_msgs.push(moved_user_message(moved));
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
                if let Some(strict) = tool.strict {
                    func.insert("strict".to_owned(), Value::Bool(strict));
                }
                json!({ "type": "function", "function": Value::Object(func) })
            })
            .collect();
        out.insert("tools".to_owned(), Value::Array(tools));
    }
    Value::Object(out)
}

fn render_openai_message(msg: &NormalizedMessage) -> Value {
    let mut m = Map::new();
    m.insert("role".to_owned(), Value::String(msg.role.clone()));
    let content = if msg.role == "assistant" {
        Value::String(assistant_text(msg))
    } else if msg.role == "tool" {
        Value::String(msg.text())
    } else {
        content_value(msg, "text", chat_image)
    };
    m.insert("content".to_owned(), content);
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
    Value::Object(m)
}

fn render_claude_request(req: &NormalizedChatRequest) -> Value {
    let rendered_msgs = render_claude_messages(&req.messages);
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

fn claude_is_assistant(msg: &NormalizedMessage) -> bool {
    msg.role != "tool" && (msg.role == "assistant" || !msg.tool_calls.is_empty())
}

fn render_claude_messages(messages: &[NormalizedMessage]) -> Vec<Value> {
    let mut out = Vec::new();
    // Assistant images become a `user` turn after it. When the next turn is
    // already `user`, they join it, so roles still alternate.
    let mut moved = Vec::new();
    for msg in messages {
        let mut rendered = render_claude_message(msg);
        if !moved.is_empty() {
            let blocks = std::mem::take(&mut moved);
            if rendered["role"] == "user" {
                merge_into_claude_user(&mut rendered, blocks);
            } else {
                out.push(moved_user_message(blocks));
            }
        }
        out.push(rendered);
        if claude_is_assistant(msg) && msg.has_images() {
            push_moved(&mut moved, ASSISTANT_MARKER, msg, "text", claude_image);
        }
    }
    if !moved.is_empty() {
        out.push(moved_user_message(moved));
    }
    out
}

fn render_claude_message(msg: &NormalizedMessage) -> Value {
    if msg.role == "tool" {
        return json!({
            "role": "user",
            "content": [{
                "type": "tool_result",
                "tool_use_id": msg.tool_call_id.clone().unwrap_or_else(|| "call_0".to_owned()),
                "content": content_value(msg, "text", claude_image),
            }]
        });
    }
    let text = msg.text();
    if msg.tool_calls.is_empty() {
        let content = if claude_is_assistant(msg) {
            Value::String(assistant_text(msg))
        } else {
            content_value(msg, "text", claude_image)
        };
        return json!({
            "role": if claude_is_assistant(msg) { "assistant" } else { "user" },
            "content": content,
        });
    }
    let mut blocks = Vec::new();
    if !text.is_empty() {
        blocks.push(json!({ "type": "text", "text": text }));
    }
    for tc in &msg.tool_calls {
        let parsed_input: Value = serde_json::from_str(&tc.arguments).unwrap_or_else(|_| json!({}));
        blocks.push(json!({
            "type": "tool_use",
            "id": tc.id,
            "name": tc.name,
            "input": parsed_input,
        }));
    }
    json!({ "role": "assistant", "content": blocks })
}

fn render_responses_request(req: &NormalizedChatRequest) -> Value {
    let mut input_items = Vec::new();
    // Assistant images go out as a `user` message after its call items.
    let mut moved = Vec::new();
    for msg in &req.messages {
        if msg.role != "tool" && !moved.is_empty() {
            input_items.push(moved_user_message(std::mem::take(&mut moved)));
        }
        if msg.role == "tool" {
            input_items.push(json!({
                "type": "function_call_output",
                "call_id": msg.tool_call_id.clone().unwrap_or_else(|| "call_0".to_owned()),
                "output": content_value(msg, "input_text", responses_image),
            }));
        } else {
            let content = if msg.role == "assistant" {
                Value::String(assistant_text(msg))
            } else {
                content_value(msg, "input_text", responses_image)
            };
            if content.as_str() != Some("") || msg.tool_calls.is_empty() {
                input_items.push(json!({ "role": msg.role, "content": content }));
            }
            if msg.role == "assistant" && msg.has_images() {
                push_moved(
                    &mut moved,
                    ASSISTANT_MARKER,
                    msg,
                    "input_text",
                    responses_image,
                );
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
    if !moved.is_empty() {
        input_items.push(moved_user_message(moved));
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
                if let Some(strict) = tool.strict {
                    item.insert("strict".to_owned(), Value::Bool(strict));
                }
                Value::Object(item)
            })
            .collect();
        out.insert("tools".to_owned(), Value::Array(tools));
    }
    Value::Object(out)
}
