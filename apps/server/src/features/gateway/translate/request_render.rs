use serde_json::{Map, Value, json};

use super::{FormatLabel, NormalizedChatRequest};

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
    for msg in &req.messages {
        rendered_msgs.push(render_openai_message(msg));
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

fn render_openai_message(msg: &super::NormalizedMessage) -> Value {
    let mut m = Map::new();
    m.insert("role".to_owned(), Value::String(msg.role.clone()));
    m.insert("content".to_owned(), Value::String(msg.text()));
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
    let rendered_msgs: Vec<Value> = req.messages.iter().map(render_claude_message).collect();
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

fn render_claude_message(msg: &super::NormalizedMessage) -> Value {
    let text = msg.text();
    if msg.role == "tool" {
        return json!({
            "role": "user",
            "content": [{
                "type": "tool_result",
                "tool_use_id": msg.tool_call_id.clone().unwrap_or_else(|| "call_0".to_owned()),
                "content": text,
            }]
        });
    }
    if msg.tool_calls.is_empty() {
        return json!({
            "role": if msg.role == "assistant" { "assistant" } else { "user" },
            "content": text,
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
    for msg in &req.messages {
        let text = msg.text();
        if msg.role == "tool" {
            input_items.push(json!({
                "type": "function_call_output",
                "call_id": msg.tool_call_id.clone().unwrap_or_else(|| "call_0".to_owned()),
                "output": text,
            }));
        } else {
            if !text.is_empty() || msg.tool_calls.is_empty() {
                input_items.push(json!({ "role": msg.role, "content": text }));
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
