use std::collections::BTreeMap;

use serde_json::{Map, Value, json};

use super::{SseFrame, StreamError};

#[derive(Default)]
struct StreamResponseAccumulator {
    response_id: Option<String>,
    model: Option<String>,
    created: Option<u64>,
    usage: Option<Value>,
    choices: BTreeMap<usize, ChoiceAccumulator>,
    saw_chunk: bool,
}

impl StreamResponseAccumulator {
    fn absorb(&mut self, chunk: &Value) {
        self.saw_chunk = true;
        if self.response_id.is_none() {
            self.response_id = chunk.get("id").and_then(Value::as_str).map(str::to_owned);
        }
        if self.model.is_none() {
            self.model = chunk
                .get("model")
                .and_then(Value::as_str)
                .map(str::to_owned);
        }
        if self.created.is_none() {
            self.created = chunk.get("created").and_then(Value::as_u64);
        }
        if let Some(usage) = chunk.get("usage").filter(|v| v.is_object()) {
            self.usage = Some(usage.clone());
        }
        if let Some(arr) = chunk.get("choices").and_then(Value::as_array) {
            for item in arr {
                self.absorb_choice(item);
            }
        }
    }

    fn absorb_choice(&mut self, item: &Value) {
        let index = item.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
        let entry = self.choices.entry(index).or_default();
        if let Some(finish) = item.get("finish_reason").and_then(Value::as_str) {
            entry.finish_reason = Some(finish.to_owned());
        }
        if let Some(delta) = item.get("delta").and_then(Value::as_object) {
            entry.apply_delta(delta);
        }
    }

    fn into_json(self) -> Value {
        let rendered_choices: Vec<Value> = self
            .choices
            .into_iter()
            .map(|(index, acc)| acc.into_json(index))
            .collect();
        let mut out = Map::new();
        out.insert(
            "id".to_owned(),
            Value::String(
                self.response_id
                    .unwrap_or_else(|| "chatcmpl-stream".to_owned()),
            ),
        );
        out.insert(
            "object".to_owned(),
            Value::String("chat.completion".to_owned()),
        );
        if let Some(ts) = self.created {
            out.insert("created".to_owned(), json!(ts));
        }
        if let Some(model) = self.model {
            out.insert("model".to_owned(), Value::String(model));
        }
        out.insert("choices".to_owned(), Value::Array(rendered_choices));
        if let Some(usage) = self.usage {
            out.insert("usage".to_owned(), usage);
        }
        Value::Object(out)
    }
}

pub fn aggregate_openai_sse_to_json(frames: &[SseFrame]) -> Result<Value, StreamError> {
    let mut acc = StreamResponseAccumulator::default();
    for frame in frames {
        if frame.is_done() || frame.data.trim().is_empty() {
            continue;
        }
        let chunk: Value =
            serde_json::from_str(&frame.data).map_err(|_| StreamError::InvalidJson)?;
        acc.absorb(&chunk);
    }
    if !acc.saw_chunk {
        return Err(StreamError::InvalidJson);
    }
    Ok(acc.into_json())
}

#[derive(Default)]
struct ChoiceAccumulator {
    role: Option<String>,
    content: String,
    reasoning_content: String,
    finish_reason: Option<String>,
    tool_calls: BTreeMap<usize, ToolCallAccumulator>,
}

#[derive(Default)]
struct ToolCallAccumulator {
    id: Option<String>,
    kind: Option<String>,
    name: String,
    arguments: String,
}

impl ChoiceAccumulator {
    fn apply_delta(&mut self, delta: &Map<String, Value>) {
        if let Some(role) = delta.get("role").and_then(Value::as_str) {
            self.role = Some(role.to_owned());
        }
        if let Some(content) = delta.get("content").and_then(Value::as_str) {
            self.content.push_str(content);
        }
        if let Some(reasoning) = delta.get("reasoning_content").and_then(Value::as_str) {
            self.reasoning_content.push_str(reasoning);
        }
        if let Some(tools) = delta.get("tool_calls").and_then(Value::as_array) {
            for tool in tools {
                self.apply_tool_delta(tool);
            }
        }
    }

    fn apply_tool_delta(&mut self, tool: &Value) {
        let idx = tool.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
        let entry = self.tool_calls.entry(idx).or_default();
        if let Some(id) = tool.get("id").and_then(Value::as_str) {
            entry.id = Some(id.to_owned());
        }
        if let Some(kind) = tool.get("type").and_then(Value::as_str) {
            entry.kind = Some(kind.to_owned());
        }
        if let Some(func) = tool.get("function").and_then(Value::as_object) {
            if let Some(name) = func.get("name").and_then(Value::as_str) {
                entry.name.push_str(name);
            }
            if let Some(args) = func.get("arguments").and_then(Value::as_str) {
                entry.arguments.push_str(args);
            }
        }
    }

    fn into_json(self, index: usize) -> Value {
        let mut msg = Map::new();
        msg.insert(
            "role".to_owned(),
            Value::String(self.role.unwrap_or_else(|| "assistant".to_owned())),
        );
        msg.insert("content".to_owned(), Value::String(self.content));
        if !self.reasoning_content.is_empty() {
            msg.insert(
                "reasoning_content".to_owned(),
                Value::String(self.reasoning_content),
            );
        }
        if !self.tool_calls.is_empty() {
            let encoded_tools: Vec<Value> = self
                .tool_calls
                .into_iter()
                .map(|(tool_idx, tc)| tc.into_json(tool_idx))
                .collect();
            msg.insert("tool_calls".to_owned(), Value::Array(encoded_tools));
        }
        json!({
            "index": index,
            "message": Value::Object(msg),
            "finish_reason": self.finish_reason,
        })
    }
}

impl ToolCallAccumulator {
    fn into_json(self, tool_idx: usize) -> Value {
        json!({
            "id": self.id.unwrap_or_else(|| format!("call_{tool_idx}")),
            "type": self.kind.unwrap_or_else(|| "function".to_owned()),
            "function": {
                "name": self.name,
                "arguments": self.arguments,
            }
        })
    }
}
