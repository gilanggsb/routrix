use serde_json::{Value, json};

use crate::stream::SseFrame;

use super::common::sse_event;

#[derive(Debug)]
pub(super) struct ToolItem {
    /// OpenAI `tool_calls[].index`.
    pub(super) call_index: usize,
    pub(super) output_index: usize,
    pub(super) call_id: String,
    pub(super) name: String,
    /// Everything received so far, also while the item is not announced.
    pub(super) arguments: String,
    /// `output_item.added` was sent. `output_index` is only set then.
    pub(super) announced: bool,
}

impl ToolItem {
    pub(super) fn item(&self, status: &str) -> Value {
        self.item_with_arguments(status, &self.arguments)
    }

    pub(super) fn item_with_arguments(&self, status: &str, arguments: &str) -> Value {
        json!({
            "type": "function_call",
            "id": self.call_id,
            "call_id": self.call_id,
            "name": self.name,
            "arguments": arguments,
            "status": status,
        })
    }
}

/// The assistant message item. It is the only message item and has one `output_text` part.
#[derive(Debug)]
pub(super) struct MessageItem {
    pub(super) output_index: usize,
    pub(super) text: String,
}

impl MessageItem {
    pub(super) const CONTENT_INDEX: usize = 0;

    fn id(&self) -> String {
        format!("msg_{}", self.output_index)
    }

    fn part(&self, text: &str) -> Value {
        json!({ "type": "output_text", "text": text, "annotations": [] })
    }

    pub(super) fn item(&self, status: &str, content: Vec<Value>) -> Value {
        json!({
            "type": "message",
            "id": self.id(),
            "role": "assistant",
            "status": status,
            "content": content,
        })
    }

    /// Where an event about the text belongs.
    fn position(&self, event: &str) -> Value {
        json!({
            "type": event,
            "item_id": self.id(),
            "output_index": self.output_index,
            "content_index": Self::CONTENT_INDEX,
        })
    }

    pub(super) fn started(&self, out: &mut Vec<SseFrame>) {
        out.push(sse_event(
            "response.output_item.added",
            json!({
                "type": "response.output_item.added",
                "output_index": self.output_index,
                "item": self.item("in_progress", Vec::new()),
            }),
        ));
        let mut added = self.position("response.content_part.added");
        added["part"] = self.part("");
        out.push(sse_event("response.content_part.added", added));
    }

    pub(super) fn delta(&self, text: &str, out: &mut Vec<SseFrame>) {
        let mut delta = self.position("response.output_text.delta");
        delta["delta"] = json!(text);
        out.push(sse_event("response.output_text.delta", delta));
    }

    /// `output_text.done`, `content_part.done` and `output_item.done`, all with the full text.
    pub(super) fn finished(&self, out: &mut Vec<SseFrame>) {
        let mut text_done = self.position("response.output_text.done");
        text_done["text"] = json!(self.text);
        out.push(sse_event("response.output_text.done", text_done));
        let mut part_done = self.position("response.content_part.done");
        part_done["part"] = self.part(&self.text);
        out.push(sse_event("response.content_part.done", part_done));
        out.push(sse_event(
            "response.output_item.done",
            json!({
                "type": "response.output_item.done",
                "output_index": self.output_index,
                "item": self.completed_item(),
            }),
        ));
    }

    pub(super) fn completed_item(&self) -> Value {
        self.item("completed", vec![self.part(&self.text)])
    }
}
