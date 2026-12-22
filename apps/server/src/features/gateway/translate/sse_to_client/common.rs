use serde_json::Value;

use crate::{
    shared::console_log::{LogEntry, console_log},
    stream::SseFrame,
};

pub(super) fn sse_event(event: &str, data: Value) -> SseFrame {
    SseFrame {
        event: Some(event.to_owned()),
        data: data.to_string(),
        id: None,
        retry: None,
    }
}

/// Position of an OpenAI `tool_calls[]` entry and its fields, read once.
pub(super) struct ToolDelta<'a> {
    pub(super) index: usize,
    pub(super) id: Option<&'a str>,
    pub(super) name: Option<&'a str>,
    pub(super) arguments: &'a str,
}

impl<'a> ToolDelta<'a> {
    pub(super) fn parse(call: &'a Value) -> Self {
        let func = call.get("function");
        let text = |v: Option<&'a Value>| v.and_then(Value::as_str).filter(|s| !s.is_empty());
        Self {
            index: call.get("index").and_then(Value::as_u64).unwrap_or(0) as usize,
            id: text(call.get("id")),
            name: text(func.and_then(|f| f.get("name"))),
            arguments: func
                .and_then(|f| f.get("arguments"))
                .and_then(Value::as_str)
                .unwrap_or(""),
        }
    }

    /// Same fallback as the non-stream path: a call with no id is named after its position.
    pub(super) fn call_id(&self) -> String {
        self.id
            .map_or_else(|| format!("call_{}", self.index), str::to_owned)
    }
}

/// Log line for a tool call that ended with no name, so the client gets an empty one.
pub(super) fn warn_nameless_tool(request_id: &str, call_index: usize) {
    let mut entry = LogEntry::warn(
        "gateway",
        format!("tool call {call_index} ended with no name; it is sent with an empty name"),
    );
    if !request_id.is_empty() {
        entry = entry.request_id(request_id);
    }
    console_log().push_stderr(entry);
}

/// The `delta.tool_calls` entries of one OpenAI chunk choice.
pub(super) fn tool_deltas(choice: &Value) -> impl Iterator<Item = ToolDelta<'_>> {
    choice
        .get("delta")
        .and_then(|d| d.get("tool_calls"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(ToolDelta::parse)
}

pub(super) fn delta_text(choice: &Value) -> Option<&str> {
    choice
        .get("delta")
        .and_then(|d| d.get("content"))
        .and_then(Value::as_str)
        .filter(|t| !t.is_empty())
}

pub(super) fn first_choice(val: &Value) -> Option<&Value> {
    val.get("choices")
        .and_then(Value::as_array)
        .and_then(|c| c.first())
}
