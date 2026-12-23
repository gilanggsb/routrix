//! Writes a stream of Chat chunks as Responses events.

use serde_json::{Value, json};

use crate::stream::SseFrame;

use super::{
    responses_item::{Item, output_text},
    sse_to_client::sse_event,
    sse_to_common::{MAX_HELD_BYTES, StreamUsage, ToolCall, ToolDelta, warn_nameless_tool},
};

#[derive(Debug, Default)]
pub(super) struct ResponsesStream {
    /// Content in the order it first appeared.
    items: Vec<Item>,
    /// Items that are never added take no index.
    next_output_index: usize,
    next_sequence: u64,
    held_bytes: usize,
    /// Replaces `MAX_HELD_BYTES` in tests.
    pub(super) held_limit: Option<usize>,
    pub(super) exceeded: bool,
    /// Sent in `response.created`. `None` until then.
    response_id: Option<String>,
    model: String,
    finish: Option<String>,
    usage: StreamUsage,
    closed: bool,
    /// Gateway request id, for log lines.
    request_id: String,
}

impl ResponsesStream {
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

    pub(super) fn response_id(&self) -> Option<&str> {
        self.response_id.as_deref()
    }

    /// The upstream gave its finish reason, but the client has no closing event.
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
        let cut_reason = match self.finish.as_deref() {
            Some("length") => Some("max_output_tokens"),
            Some("content_filter") => Some("content_filter"),
            _ => None,
        };
        // Clients run a call on its `output_item.done`, so a partial one gets none.
        let calls_complete = self.finish.is_some() && cut_reason.is_none();
        if calls_complete {
            self.add_nameless_calls(&mut out);
        }
        for position in self.added_positions() {
            let item = &self.items[position];
            if !item.done && (item.call.is_none() || calls_complete) {
                self.finish_item(position, &mut out);
            }
        }
        let called = self.items.iter().any(|item| item.call.is_some());
        let incomplete = cut_reason.is_some() || (self.finish.is_none() && called);
        self.end_response(incomplete, cut_reason, &mut out);
        out
    }

    fn emit(&mut self, kind: &str, mut data: Value, out: &mut Vec<SseFrame>) {
        data["type"] = json!(kind);
        data["sequence_number"] = json!(self.next_sequence);
        self.next_sequence += 1;
        out.push(sse_event(kind, data));
    }

    fn response(&self, status: &str, output: Vec<Value>) -> Value {
        json!({ "id": self.response_id, "object": "response", "status": status, "model": self.model, "output": output })
    }

    fn start(&mut self, val: &Value, out: &mut Vec<SseFrame>) {
        if self.response_id.is_some() {
            return;
        }
        let id = val.get("id").and_then(Value::as_str);
        self.response_id = Some(id.unwrap_or("resp_stream").to_owned());
        val.get("model")
            .and_then(Value::as_str)
            .unwrap_or("")
            .clone_into(&mut self.model);
        let response = self.response("in_progress", Vec::new());
        self.emit("response.created", json!({ "response": response }), out);
    }

    fn end_response(&mut self, incomplete: bool, reason: Option<&str>, out: &mut Vec<SseFrame>) {
        let status = if incomplete {
            "incomplete"
        } else {
            "completed"
        };
        let output = self
            .added_positions()
            .into_iter()
            .filter(|position| self.items[*position].done)
            .map(|position| self.items[position].to_json("completed"))
            .collect();
        let mut response = self.response(status, output);
        response["usage"] = self.usage_json();
        if let Some(reason) = reason {
            response["incomplete_details"] = json!({ "reason": reason });
        }
        let kind = format!("response.{status}");
        self.emit(&kind, json!({ "response": response }), out);
    }

    fn usage_json(&self) -> Value {
        let usage = &self.usage;
        let mut value = json!({
            "input_tokens": usage.input_tokens,
            "output_tokens": usage.output_tokens,
            "total_tokens": usage.input_tokens + usage.output_tokens,
        });
        if usage.cached_tokens > 0 {
            value["input_tokens_details"] = json!({ "cached_tokens": usage.cached_tokens });
        }
        value
    }

    /// Items the client knows, in `output_index` order.
    fn added_positions(&self) -> Vec<usize> {
        let mut positions: Vec<usize> = (0..self.items.len())
            .filter(|position| self.items[*position].output_index.is_some())
            .collect();
        positions.sort_by_key(|position| self.items[*position].output_index);
        positions
    }

    fn read_choice(&mut self, choice: &Value, out: &mut Vec<SseFrame>) {
        if let Some(text) = choice.pointer("/delta/content").and_then(Value::as_str)
            && !text.is_empty()
        {
            self.read_text(text, out);
        }
        let calls = choice
            .pointer("/delta/tool_calls")
            .and_then(Value::as_array);
        for delta in calls.into_iter().flatten() {
            self.read_tool_delta(&ToolDelta::read(delta), out);
        }
        if let Some(finish) = choice.get("finish_reason").and_then(Value::as_str) {
            self.finish = Some(finish.to_owned());
        }
    }

    fn read_text(&mut self, text: &str, out: &mut Vec<SseFrame>) {
        if self.items.last().is_none_or(|item| item.call.is_some()) {
            self.items.push(Item::default());
            self.add_item(self.items.len() - 1, out);
        }
        let position = self.items.len() - 1;
        self.append(position, text);
        self.emit_delta(position, text, out);
    }

    fn read_tool_delta(&mut self, delta: &ToolDelta, out: &mut Vec<SseFrame>) {
        let position = delta.find_call(&self.items).unwrap_or_else(|| {
            self.open_call(delta.index, out);
            self.items.len() - 1
        });
        let was_added = self.items[position].output_index.is_some();
        let mut named = false;
        if let Some(call) = self.items[position].call.as_mut() {
            delta.fill(call);
            named = !call.name.is_empty();
        }
        if let Some(arguments) = delta.arguments {
            self.append(position, arguments);
        }
        if was_added {
            if let Some(arguments) = delta.arguments {
                self.emit_delta(position, arguments, out);
            }
        } else if named {
            self.add_held_call(position, out);
        }
    }

    /// Adds a call together with the arguments that waited for its name.
    fn add_held_call(&mut self, position: usize, out: &mut Vec<SseFrame>) {
        self.add_item(position, out);
        let held = self.items[position].content.clone();
        if !held.is_empty() {
            self.emit_delta(position, &held, out);
        }
    }

    /// No name came for these calls, so they are sent with an empty one.
    fn add_nameless_calls(&mut self, out: &mut Vec<SseFrame>) {
        for position in 0..self.items.len() {
            if self.items[position].output_index.is_some() {
                continue;
            }
            if let Some(call) = &self.items[position].call {
                warn_nameless_tool(&self.request_id, call, position);
            }
            self.add_held_call(position, out);
        }
    }

    /// A new call ends the message before it.
    fn open_call(&mut self, index: Option<u64>, out: &mut Vec<SseFrame>) {
        if let Some(last) = self.items.len().checked_sub(1)
            && self.items[last].call.is_none()
            && !self.items[last].done
        {
            self.finish_item(last, out);
        }
        self.items.push(Item {
            call: Some(ToolCall {
                index,
                ..ToolCall::default()
            }),
            ..Item::default()
        });
    }

    fn append(&mut self, position: usize, part: &str) {
        self.items[position].content.push_str(part);
        self.held_bytes += part.len();
    }

    fn add_item(&mut self, position: usize, out: &mut Vec<SseFrame>) {
        let earlier_calls = self.items[..position]
            .iter()
            .filter(|item| item.call.is_some())
            .count();
        let output_index = self.next_output_index;
        self.next_output_index += 1;
        let item = &mut self.items[position];
        item.output_index = Some(output_index);
        if let Some(call) = &item.call {
            item.call_id = call
                .id
                .clone()
                .unwrap_or_else(|| format!("call_{earlier_calls}"));
        }
        let (added, id) = (item.to_json("in_progress"), item.id());
        let is_message = item.call.is_none();
        self.emit(
            "response.output_item.added",
            json!({ "output_index": output_index, "item": added }),
            out,
        );
        if is_message {
            self.emit(
                "response.content_part.added",
                json!({ "item_id": id, "output_index": output_index, "content_index": 0, "part": output_text("") }),
                out,
            );
        }
    }

    fn emit_delta(&mut self, position: usize, part: &str, out: &mut Vec<SseFrame>) {
        let item = &self.items[position];
        let mut data =
            json!({ "item_id": item.id(), "output_index": item.output_index, "delta": part });
        let kind = if item.call.is_some() {
            "response.function_call_arguments.delta"
        } else {
            data["content_index"] = json!(0);
            "response.output_text.delta"
        };
        self.emit(kind, data, out);
    }

    fn finish_item(&mut self, position: usize, out: &mut Vec<SseFrame>) {
        self.items[position].done = true;
        let item = &self.items[position];
        let (id, output_index) = (item.id(), item.output_index);
        let done = item.to_json("completed");
        if let Some(call) = &item.call {
            let data = json!({ "item_id": id, "output_index": output_index, "name": call.name, "arguments": item.content });
            self.emit("response.function_call_arguments.done", data, out);
        } else {
            let text = json!({ "item_id": id, "output_index": output_index, "content_index": 0, "text": item.content });
            let part = json!({ "item_id": id, "output_index": output_index, "content_index": 0, "part": output_text(&item.content) });
            self.emit("response.output_text.done", text, out);
            self.emit("response.content_part.done", part, out);
        }
        self.emit(
            "response.output_item.done",
            json!({ "output_index": output_index, "item": done }),
            out,
        );
    }
}
