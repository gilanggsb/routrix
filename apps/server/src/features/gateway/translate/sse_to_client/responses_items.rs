use serde_json::{Value, json};

use crate::stream::SseFrame;

use super::{
    common::{ToolDelta, sse_event, warn_nameless_tool},
    responses_parts::{MessageItem, ToolItem},
};

/// The output items of the Responses message being written. The text message and each tool
/// call get an `output_index` in the order they first appear, and every item is announced
/// (`output_item.added`) before its deltas. Events that carry a whole item (`.done`,
/// `response.completed`) are built from what was collected here.
#[derive(Debug, Default)]
pub(in super::super) struct ResponsesItems {
    next_output_index: usize,
    message: Option<MessageItem>,
    tools: Vec<ToolItem>,
    /// Gateway request id, for log lines.
    request_id: String,
}

impl ResponsesItems {
    pub(in super::super) fn with_request_id(request_id: &str) -> Self {
        Self {
            request_id: request_id.to_owned(),
            ..Self::default()
        }
    }

    fn next_index(&mut self) -> usize {
        let index = self.next_output_index;
        self.next_output_index += 1;
        index
    }

    pub(super) fn push_text(&mut self, text: &str, out: &mut Vec<SseFrame>) {
        if self.message.is_none() {
            let message = MessageItem {
                output_index: self.next_index(),
                text: String::new(),
            };
            message.started(out);
            self.message = Some(message);
        }
        if let Some(message) = self.message.as_mut() {
            message.text.push_str(text);
            message.delta(text, out);
        }
    }

    /// A tool item is announced (`output_item.added`) once its name is known, so the client
    /// never sees a nameless item. Argument deltas that come earlier are kept and sent right
    /// after the announcement.
    pub(super) fn push_tool(&mut self, call: &ToolDelta, out: &mut Vec<SseFrame>) {
        let position = match self.tools.iter().position(|t| t.call_index == call.index) {
            Some(position) => position,
            None => {
                self.tools.push(ToolItem {
                    call_index: call.index,
                    output_index: 0,
                    call_id: call.call_id(),
                    name: String::new(),
                    arguments: String::new(),
                    announced: false,
                });
                self.tools.len() - 1
            }
        };
        let item = &mut self.tools[position];
        if item.name.is_empty() {
            item.name = call.name.unwrap_or("").to_owned();
        }
        item.arguments.push_str(call.arguments);
        if item.announced {
            if !call.arguments.is_empty() {
                Self::arguments_delta(&self.tools[position], call.arguments, out);
            }
        } else if !item.name.is_empty() {
            self.announce(position, out);
        }
    }

    /// Sends `output_item.added` and the arguments kept so far.
    fn announce(&mut self, position: usize, out: &mut Vec<SseFrame>) {
        let output_index = self.next_index();
        let item = &mut self.tools[position];
        item.announced = true;
        item.output_index = output_index;
        out.push(sse_event(
            "response.output_item.added",
            json!({
                "type": "response.output_item.added",
                "output_index": item.output_index,
                "item": item.item_with_arguments("in_progress", ""),
            }),
        ));
        if !item.arguments.is_empty() {
            Self::arguments_delta(&self.tools[position], &self.tools[position].arguments, out);
        }
    }

    fn arguments_delta(item: &ToolItem, delta: &str, out: &mut Vec<SseFrame>) {
        out.push(sse_event(
            "response.function_call_arguments.delta",
            json!({
                "type": "response.function_call_arguments.delta",
                "item_id": item.call_id,
                "output_index": item.output_index,
                "delta": delta,
            }),
        ));
    }

    /// At the end of the message: announces every tool item that still has no name, with an
    /// empty name and a warn, so no arguments are lost.
    fn announce_nameless(&mut self, out: &mut Vec<SseFrame>) {
        for position in 0..self.tools.len() {
            if !self.tools[position].announced {
                warn_nameless_tool(&self.request_id, self.tools[position].call_index);
                self.announce(position, out);
            }
        }
    }

    /// `.done` events of every item, in `output_index` order.
    pub(super) fn finish_items(&mut self, out: &mut Vec<SseFrame>) {
        self.announce_nameless(out);
        let mut done: Vec<(usize, Vec<SseFrame>)> = Vec::new();
        if let Some(message) = &self.message {
            let mut frames = Vec::new();
            message.finished(&mut frames);
            done.push((message.output_index, frames));
        }
        for item in &self.tools {
            done.push((
                item.output_index,
                vec![
                    sse_event(
                        "response.function_call_arguments.done",
                        json!({
                            "type": "response.function_call_arguments.done",
                            "item_id": item.call_id,
                            "output_index": item.output_index,
                            "arguments": item.arguments,
                        }),
                    ),
                    sse_event(
                        "response.output_item.done",
                        json!({
                            "type": "response.output_item.done",
                            "output_index": item.output_index,
                            "item": item.item("completed"),
                        }),
                    ),
                ],
            ));
        }
        done.sort_by_key(|(index, _)| *index);
        out.extend(done.into_iter().flat_map(|(_, frames)| frames));
    }

    /// The items for `response.completed.output`, in `output_index` order.
    pub(super) fn output(&self) -> Vec<Value> {
        let mut items: Vec<(usize, Value)> = self
            .tools
            .iter()
            .map(|t| (t.output_index, t.item("completed")))
            .collect();
        if let Some(message) = &self.message {
            items.push((message.output_index, message.completed_item()));
        }
        items.sort_by_key(|(index, _)| *index);
        items.into_iter().map(|(_, item)| item).collect()
    }
}
