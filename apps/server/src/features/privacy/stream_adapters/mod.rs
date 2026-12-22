//! Per-format tables for the streaming restorer.
//!
//! The restorer itself knows nothing about OpenAI, Anthropic, or Responses. An adapter only
//! answers three questions about one parsed frame:
//! - `slots`: which strings are deltas of a channel, and where (JSON pointer)?
//! - `ends`: does this frame end a channel (or the whole stream)?
//! - `strip_identity`: when a frame is cloned to carry a flushed tail, which fields must not
//!   repeat (a tool call `id` or `name` would start a second call in some clients)?
//!
//! A frame with no slot is a full-text frame (`message_start`, `response.completed`, ...).

use serde_json::Value;

use crate::features::gateway::translate::FormatLabel;

mod anthropic;
mod openai_chat;
mod responses;

use anthropic::Anthropic;
use openai_chat::OpenAiChat;
use responses::Responses;

/// What a channel carries. The number tells apart parallel lanes of the same kind
/// (tool call `j`, content part `k`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Lane {
    Text(u64),
    Reasoning(u64),
    /// A second kind of reasoning text that may run next to `Reasoning` in the same group
    /// (Responses summary text next to reasoning text).
    ReasoningSummary(u64),
    Refusal(u64),
    ToolArgs(u64),
    /// The tool name (`function.name`). It is plain text, not JSON text.
    ToolName(u64),
}

/// One stream of deltas that is restored on its own: choice, block, or output item `group`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct ChannelKey {
    pub group: u64,
    pub lane: Lane,
}

/// A delta string inside one frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Slot {
    pub key: ChannelKey,
    /// JSON pointer of the string in the frame.
    pub pointer: String,
    /// The text is a piece of JSON text (tool arguments): inserted values are JSON-escaped.
    pub json_text: bool,
}

/// An end signal in a frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum End {
    /// Every channel of one group (choice, block, output item).
    Group(u64),
    /// The whole stream.
    All,
}

pub(super) trait Adapter: Send + Sync {
    fn slots(&self, frame: &Value) -> Vec<Slot>;
    fn ends(&self, frame: &Value) -> Vec<End>;
    fn strip_identity(&self, _frame: &mut Value) {}
    /// The last frame of the stream, apart from `[DONE]` (which has no JSON). The privacy
    /// comment goes right before it.
    fn is_final(&self, _frame: &Value) -> bool {
        false
    }
}

pub(super) fn adapter_for(format: FormatLabel) -> Box<dyn Adapter> {
    match format {
        FormatLabel::OpenAi => Box::new(OpenAiChat),
        FormatLabel::Claude => Box::new(Anthropic),
        FormatLabel::OpenAiResponses => Box::new(Responses),
    }
}

fn number(value: &Value, field: &str) -> Option<u64> {
    value.get(field).and_then(Value::as_u64)
}

fn is_string(value: &Value, pointer: &str) -> bool {
    value.pointer(pointer).is_some_and(Value::is_string)
}
