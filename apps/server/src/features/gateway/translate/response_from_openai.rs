use serde_json::{Value, json};

use super::{FormatLabel, extract_usage_tokens_with_cached};

pub(super) fn openai_to_response(to: FormatLabel, openai: &Value) -> Value {
    match to {
        FormatLabel::OpenAi => openai.clone(),
        FormatLabel::Claude => openai_to_claude_response(openai),
        FormatLabel::OpenAiResponses => openai_to_responses_body(openai),
    }
}

fn openai_to_claude_response(openai: &Value) -> Value {
    let id = openai
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or("msg_converted");
    let model = openai.get("model").and_then(Value::as_str).unwrap_or("");
    let first_choice = openai
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|c| c.first());
    let msg = first_choice
        .and_then(|c| c.get("message"))
        .and_then(Value::as_object);
    let finish_reason = first_choice
        .and_then(|c| c.get("finish_reason"))
        .and_then(Value::as_str);
    let content = msg.map(openai_msg_to_claude_blocks).unwrap_or_default();
    let stop_reason = match finish_reason {
        Some("tool_calls") => "tool_use",
        Some("length") => "max_tokens",
        _ => "end_turn",
    };
    let (in_tok, out_tok, cached_tok) =
        extract_usage_tokens_with_cached(FormatLabel::OpenAi, openai);
    let mut usage = serde_json::Map::new();
    usage.insert("input_tokens".to_owned(), json!(in_tok));
    usage.insert("output_tokens".to_owned(), json!(out_tok));
    if cached_tok > 0 {
        usage.insert("cache_read_input_tokens".to_owned(), json!(cached_tok));
    }
    json!({
        "id": id,
        "type": "message",
        "role": "assistant",
        "model": model,
        "content": content,
        "stop_reason": stop_reason,
        "usage": Value::Object(usage)
    })
}

fn openai_msg_to_claude_blocks(m: &serde_json::Map<String, Value>) -> Vec<Value> {
    let mut content = Vec::new();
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
    content
}

fn openai_to_responses_body(openai: &Value) -> Value {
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
    let output = msg.map(openai_msg_to_responses_output).unwrap_or_default();
    let (in_tok, out_tok, cached_tok) =
        extract_usage_tokens_with_cached(FormatLabel::OpenAi, openai);
    let mut usage = serde_json::Map::new();
    usage.insert("input_tokens".to_owned(), json!(in_tok));
    usage.insert("output_tokens".to_owned(), json!(out_tok));
    usage.insert("total_tokens".to_owned(), json!(in_tok + out_tok));
    if cached_tok > 0 {
        usage.insert(
            "input_tokens_details".to_owned(),
            json!({ "cached_tokens": cached_tok }),
        );
    }
    let cut_reason = match openai
        .pointer("/choices/0/finish_reason")
        .and_then(Value::as_str)
    {
        Some("length") => Some("max_output_tokens"),
        Some("content_filter") => Some("content_filter"),
        _ => None,
    };
    let mut response = json!({
        "id": id,
        "object": "response",
        "status": if cut_reason.is_some() { "incomplete" } else { "completed" },
        "model": model,
        "output": output,
        "usage": Value::Object(usage)
    });
    if let Some(reason) = cut_reason {
        response["incomplete_details"] = json!({ "reason": reason });
    }
    response
}

fn openai_msg_to_responses_output(m: &serde_json::Map<String, Value>) -> Vec<Value> {
    let mut output = Vec::new();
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
    output
}
