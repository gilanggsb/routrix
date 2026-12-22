//! Writes a stream of Chat chunks as Claude Messages events.

use serde_json::{Value, json};

use crate::stream::SseFrame;

use super::{
    sse_to_client::sse_event,
    sse_to_common::{
        MAX_HELD_BYTES, StreamItem, StreamUsage, ToolCall, ToolDelta, warn_nameless_tool,
    },
};

#[derive(Debug, Default)]
pub(super) struct ClaudeStream {
    /// Content in the order it first appeared. Only the head item streams live.
    items: Vec<Item>,
    head: usize,
    head_open: bool,
    /// Index of the open or next block.
    block_index: usize,
    held_bytes: usize,
    /// Replaces `MAX_HELD_BYTES` in tests.
    pub(super) held_limit: Option<usize>,
    pub(super) exceeded: bool,
    started: bool,
    finish: Option<String>,
    usage: StreamUsage,
    closed: bool,
    /// Gateway request id, for log lines.
    request_id: String,
}

#[derive(Debug, Default)]
struct Item {
    /// `None` is a text block.
    call: Option<ToolCall>,
    /// Text or arguments not written yet.
    held: String,
}

impl StreamItem for Item {
    fn tool_call(&self) -> Option<&ToolCall> {
        self.call.as_ref()
    }
}

impl ClaudeStream {
    pub(super) fn for_request(request_id: &str) -> Self {
        Self {
            request_id: request_id.to_owned(),
            ..Self::default()
        }
    }

    pub(super) fn write(&mut self, chunk: &SseFrame) -> Vec<SseFrame> {
        if chunk.is_done() {
            return self.close();
        }
        let mut out = Vec::new();
        if self.closed || self.exceeded {
            return out;
        }
        let Ok(val) = serde_json::from_str::<Value>(&chunk.data) else {
            return out;
        };
        self.usage.read(&val);
        self.start(&val, &mut out);
        if let Some(choice) = val.pointer("/choices/0") {
            self.read_choice(choice, &mut out);
        }
        self.exceeded = self.held_bytes > self.held_limit.unwrap_or(MAX_HELD_BYTES);
        out
    }

    /// The upstream gave its finish reason, but the client has no closing events.
    pub(super) fn awaits_end(&self) -> bool {
        self.finish.is_some() && !self.closed && !self.exceeded
    }

    /// Ends the client stream, once.
    pub(super) fn close(&mut self) -> Vec<SseFrame> {
        let mut out = Vec::new();
        if self.closed || self.exceeded {
            return out;
        }
        self.closed = true;
        self.start(&Value::Null, &mut out);
        if self.finish.is_some() {
            self.advance(true, &mut out);
            out.push(self.message_delta());
        } else {
            self.stop_open_text(&mut out);
        }
        out.push(sse_event("message_stop", json!({ "type": "message_stop" })));
        out
    }

    /// Without a finish reason a tool call may be partial, so only text is closed.
    fn stop_open_text(&self, out: &mut Vec<SseFrame>) {
        if self.head_open && self.items[self.head].call.is_none() {
            out.push(block_event("content_block_stop", self.block_index, None));
        }
    }

    fn message_delta(&self) -> SseFrame {
        let mut usage = json!({ "output_tokens": self.usage.output_tokens });
        if self.usage.input_tokens > 0 {
            usage["input_tokens"] = json!(self.usage.input_tokens);
        }
        if self.usage.cached_tokens > 0 {
            usage["cache_read_input_tokens"] = json!(self.usage.cached_tokens);
        }
        sse_event(
            "message_delta",
            json!({ "type": "message_delta", "delta": { "stop_reason": self.stop_reason() }, "usage": usage }),
        )
    }

    fn stop_reason(&self) -> &'static str {
        let called = self.items.iter().any(|item| item.call.is_some());
        match self.finish.as_deref() {
            Some("length") => "max_tokens",
            // A cut-off answer: its tool calls must not be run.
            Some("content_filter") => "end_turn",
            _ if called => "tool_use",
            _ => "end_turn",
        }
    }

    fn start(&mut self, val: &Value, out: &mut Vec<SseFrame>) {
        if self.started {
            return;
        }
        self.started = true;
        let id = val.get("id").and_then(Value::as_str);
        let model = val.get("model").and_then(Value::as_str);
        out.push(sse_event(
            "message_start",
            json!({
                "type": "message_start",
                "message": {
                    "id": id.unwrap_or("msg_stream"),
                    "type": "message",
                    "role": "assistant",
                    "model": model.unwrap_or(""),
                    "content": [],
                    "stop_reason": null,
                    "stop_sequence": null,
                    "usage": { "input_tokens": self.usage.input_tokens, "output_tokens": self.usage.output_tokens }
                }
            }),
        ));
    }

    fn read_choice(&mut self, choice: &Value, out: &mut Vec<SseFrame>) {
        if let Some(text) = choice.pointer("/delta/content").and_then(Value::as_str)
            && !text.is_empty()
        {
            if self.items.last().is_none_or(|item| item.call.is_some()) {
                self.items.push(Item::default());
            }
            self.hold(self.items.len() - 1, text);
            self.advance(false, out);
        }
        let calls = choice
            .pointer("/delta/tool_calls")
            .and_then(Value::as_array);
        for delta in calls.into_iter().flatten() {
            self.read_tool_delta(delta);
            self.advance(false, out);
        }
        if let Some(finish) = choice.get("finish_reason").and_then(Value::as_str) {
            self.finish = Some(finish.to_owned());
        }
    }

    fn hold(&mut self, position: usize, part: &str) {
        self.items[position].held.push_str(part);
        self.held_bytes += part.len();
    }

    fn read_tool_delta(&mut self, delta: &Value) {
        let delta = ToolDelta::read(delta);
        let position = delta.find_call(&self.items).unwrap_or_else(|| {
            self.items.push(Item {
                call: Some(ToolCall {
                    index: delta.index,
                    ..ToolCall::default()
                }),
                held: String::new(),
            });
            self.items.len() - 1
        });
        if let Some(call) = self.items[position].call.as_mut() {
            delta.fill(call);
        }
        if let Some(arguments) = delta.arguments {
            self.hold(position, arguments);
        }
    }

    /// Writes from the head item on. A text block closes once another item
    /// follows it. A tool block stays open until the end, because more of its
    /// arguments may still come.
    fn advance(&mut self, at_end: bool, out: &mut Vec<SseFrame>) {
        let count = self.items.len();
        while self.head < count {
            if !self.head_open {
                // A tool without a name blocks the rest until the end.
                let Some(block) = self.head_block(at_end) else {
                    return;
                };
                out.push(block_event(
                    "content_block_start",
                    self.block_index,
                    Some(("content_block", block)),
                ));
                self.head_open = true;
            }
            let item = &mut self.items[self.head];
            let is_tool = item.call.is_some();
            let part = std::mem::take(&mut item.held);
            if !part.is_empty() {
                self.held_bytes -= part.len();
                let delta = if is_tool {
                    json!({ "type": "input_json_delta", "partial_json": part })
                } else {
                    json!({ "type": "text_delta", "text": part })
                };
                out.push(block_event(
                    "content_block_delta",
                    self.block_index,
                    Some(("delta", delta)),
                ));
            }
            if !at_end && (is_tool || self.head + 1 == count) {
                return;
            }
            out.push(block_event("content_block_stop", self.block_index, None));
            self.head_open = false;
            self.head += 1;
            self.block_index += 1;
        }
    }

    /// The `content_block` that opens the head item, once it can be opened.
    fn head_block(&self, at_end: bool) -> Option<Value> {
        let Some(call) = &self.items[self.head].call else {
            return Some(json!({ "type": "text", "text": "" }));
        };
        let earlier_calls = self.items[..self.head]
            .iter()
            .filter(|item| item.call.is_some())
            .count();
        if call.name.is_empty() {
            if !at_end {
                return None;
            }
            warn_nameless_tool(&self.request_id, call, earlier_calls);
        }
        let id = call
            .id
            .clone()
            .unwrap_or_else(|| format!("call_{earlier_calls}"));
        Some(json!({ "type": "tool_use", "id": id, "name": call.name, "input": {} }))
    }
}

fn block_event(kind: &str, index: usize, field: Option<(&str, Value)>) -> SseFrame {
    let mut data = json!({ "type": kind, "index": index });
    if let Some((key, value)) = field {
        data[key] = value;
    }
    sse_event(kind, data)
}
