//! One output item of a Responses stream and its JSON shape.

use serde_json::{Value, json};

use super::sse_to_common::{StreamItem, ToolCall};

#[derive(Debug, Default)]
pub(super) struct Item {
    /// `None` is a message.
    pub(super) call: Option<ToolCall>,
    /// The whole text or arguments, for the closing events.
    pub(super) content: String,
    /// Set once `output_item.added` was sent.
    pub(super) output_index: Option<usize>,
    /// The `call_id` sent to the client, which a late upstream id must not change.
    pub(super) call_id: String,
    pub(super) done: bool,
}

impl StreamItem for Item {
    fn tool_call(&self) -> Option<&ToolCall> {
        self.call.as_ref()
    }
}

impl Item {
    /// Gateway item id.
    pub(super) fn id(&self) -> String {
        let prefix = if self.call.is_some() { "fc" } else { "msg" };
        format!("{prefix}_{}", self.output_index.unwrap_or_default())
    }

    pub(super) fn to_json(&self, status: &str) -> Value {
        if let Some(call) = &self.call {
            // Arguments go out as deltas, so the added item has none.
            let arguments = if status == "completed" {
                self.content.as_str()
            } else {
                ""
            };
            return json!({ "type": "function_call", "id": self.id(), "call_id": self.call_id, "name": call.name, "arguments": arguments, "status": status });
        }
        let content = if status == "completed" {
            vec![output_text(&self.content)]
        } else {
            Vec::new()
        };
        json!({ "type": "message", "id": self.id(), "status": status, "role": "assistant", "content": content })
    }
}

pub(super) fn output_text(text: &str) -> Value {
    json!({ "type": "output_text", "text": text, "annotations": [] })
}
