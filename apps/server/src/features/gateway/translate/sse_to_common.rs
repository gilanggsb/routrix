//! What the client stream writers share: reading Chat tool deltas and usage.

use serde_json::Value;

use crate::shared::console_log::{LogEntry, console_log};

use super::{FormatLabel, extract_usage_tokens_with_cached};

/// Text and arguments one stream may hold back before the relay gives up.
pub(super) const MAX_HELD_BYTES: usize = 16 * 1024 * 1024;

#[derive(Debug, Default)]
pub(super) struct ToolCall {
    pub(super) index: Option<u64>,
    pub(super) id: Option<String>,
    pub(super) name: String,
}

/// A writer's item, which is a tool call or text.
pub(super) trait StreamItem {
    fn tool_call(&self) -> Option<&ToolCall>;
}

/// One entry of a Chat `delta.tool_calls`.
pub(super) struct ToolDelta<'a> {
    pub(super) index: Option<u64>,
    id: Option<&'a str>,
    name: Option<&'a str>,
    pub(super) arguments: Option<&'a str>,
}

impl<'a> ToolDelta<'a> {
    pub(super) fn read(delta: &'a Value) -> Self {
        let text_at = |path: &str| {
            delta
                .pointer(path)
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
        };
        Self {
            index: delta.get("index").and_then(Value::as_u64),
            id: text_at("/id"),
            name: text_at("/function/name"),
            arguments: text_at("/function/arguments"),
        }
    }

    /// Takes the id and name the call does not have yet.
    pub(super) fn fill(&self, call: &mut ToolCall) {
        if call.id.is_none() {
            call.id = self.id.map(str::to_owned);
        }
        if call.name.is_empty() {
            call.name = self.name.unwrap_or("").to_owned();
        }
    }

    /// The item this delta continues. `None` starts a new call.
    pub(super) fn find_call<T: StreamItem>(&self, items: &[T]) -> Option<usize> {
        let (index, id, name) = (self.index, self.id, self.name);
        let last = |wanted: &dyn Fn(&ToolCall) -> bool| {
            items
                .iter()
                .rposition(|item| item.tool_call().is_some_and(wanted))
        };
        let same_id = |call: &ToolCall| id.is_some() && call.id.as_deref() == id;
        // An id that is new for this call can only be its own id arriving late.
        let may_continue = |position: &usize| {
            items[*position]
                .tool_call()
                .is_some_and(|c| id.is_none() || c.id.is_none() || name.is_none())
        };
        match index {
            Some(_) => last(&|c| c.index == index && same_id(c))
                .or_else(|| last(&|c| c.index == index).filter(may_continue)),
            None if id.is_some() => last(&same_id).or_else(|| {
                last(&|_| true).filter(|position| {
                    name.is_none() && items[*position].tool_call().is_some_and(|c| c.id.is_none())
                })
            }),
            None => last(&|_| true),
        }
    }
}

/// The latest token counts a Chat stream reported.
#[derive(Debug, Default)]
pub(super) struct StreamUsage {
    pub(super) input_tokens: i64,
    pub(super) output_tokens: i64,
    pub(super) cached_tokens: i64,
}

impl StreamUsage {
    pub(super) fn read(&mut self, chunk: &Value) {
        let (input, output, cached) = extract_usage_tokens_with_cached(FormatLabel::OpenAi, chunk);
        if input > 0 {
            self.input_tokens = input;
        }
        if output > 0 {
            self.output_tokens = output;
        }
        if cached > 0 {
            self.cached_tokens = cached;
        }
    }
}

/// Log line for a tool call that ended with no name, so the client gets an empty one.
pub(super) fn warn_nameless_tool(request_id: &str, call: &ToolCall, position: usize) {
    let index = call.index.map_or(position, |index| index as usize);
    let mut entry = LogEntry::warn(
        "gateway",
        format!("tool call {index} ended with no name; it is sent with an empty name"),
    );
    if !request_id.is_empty() {
        entry = entry.request_id(request_id);
    }
    console_log().push_stderr(entry);
}
