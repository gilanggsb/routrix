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

// ---- OpenAI Chat -------------------------------------------------------------------------

struct OpenAiChat;

impl Adapter for OpenAiChat {
    fn slots(&self, frame: &Value) -> Vec<Slot> {
        let mut slots = Vec::new();
        let Some(choices) = frame.get("choices").and_then(Value::as_array) else {
            return slots;
        };
        for (pos, choice) in choices.iter().enumerate() {
            let group = number(choice, "index").unwrap_or(pos as u64);
            let delta = format!("/choices/{pos}/delta");
            for (field, lane) in [
                ("content", Lane::Text(0)),
                ("reasoning_content", Lane::Reasoning(0)),
                // Some OpenAI-compatible providers send `reasoning` instead, or next to it.
                ("reasoning", Lane::Reasoning(1)),
            ] {
                if is_string(choice, &format!("/delta/{field}")) {
                    slots.push(Slot {
                        key: ChannelKey { group, lane },
                        pointer: format!("{delta}/{field}"),
                        json_text: false,
                    });
                }
            }
            let calls = choice
                .pointer("/delta/tool_calls")
                .and_then(Value::as_array);
            for (k, call) in calls.into_iter().flatten().enumerate() {
                let j = number(call, "index").unwrap_or(k as u64);
                if is_string(call, "/function/name") {
                    slots.push(Slot {
                        key: ChannelKey {
                            group,
                            lane: Lane::ToolName(j),
                        },
                        pointer: format!("{delta}/tool_calls/{k}/function/name"),
                        json_text: false,
                    });
                }
                if is_string(call, "/function/arguments") {
                    slots.push(Slot {
                        key: ChannelKey {
                            group,
                            lane: Lane::ToolArgs(j),
                        },
                        pointer: format!("{delta}/tool_calls/{k}/function/arguments"),
                        json_text: true,
                    });
                }
            }
        }
        slots
    }

    fn ends(&self, frame: &Value) -> Vec<End> {
        let choices = frame.get("choices").and_then(Value::as_array);
        choices
            .into_iter()
            .flatten()
            .enumerate()
            .filter(|(_, choice)| choice.get("finish_reason").is_some_and(|f| !f.is_null()))
            .map(|(pos, choice)| End::Group(number(choice, "index").unwrap_or(pos as u64)))
            .collect()
    }

    fn strip_identity(&self, frame: &mut Value) {
        if let Some(object) = frame.as_object_mut() {
            object.remove("usage");
        }
        let Some(choices) = frame.get_mut("choices").and_then(Value::as_array_mut) else {
            return;
        };
        for choice in choices {
            if let Some(choice) = choice.as_object_mut() {
                choice.remove("finish_reason");
            }
            if let Some(delta) = choice.get_mut("delta").and_then(Value::as_object_mut) {
                delta.remove("role");
                let calls = delta.get_mut("tool_calls").and_then(Value::as_array_mut);
                for call in calls.into_iter().flatten() {
                    if let Some(call) = call.as_object_mut() {
                        call.remove("id");
                        call.remove("type");
                    }
                    // A name slot is emptied by the restorer when it is not the flushed one.
                    if let Some(function) = call.get_mut("function").and_then(Value::as_object_mut)
                        && function.get("name").and_then(Value::as_str) == Some("")
                    {
                        function.remove("name");
                    }
                }
            }
        }
    }
}

// ---- Anthropic ---------------------------------------------------------------------------

struct Anthropic;

/// `delta.type` -> (pointer of the string, lane, is JSON text).
const ANTHROPIC_DELTAS: &[(&str, &str, Lane, bool)] = &[
    ("text_delta", "/delta/text", Lane::Text(0), false),
    (
        "thinking_delta",
        "/delta/thinking",
        Lane::Reasoning(0),
        false,
    ),
    (
        "input_json_delta",
        "/delta/partial_json",
        Lane::ToolArgs(0),
        true,
    ),
];

impl Adapter for Anthropic {
    fn slots(&self, frame: &Value) -> Vec<Slot> {
        if frame.get("type").and_then(Value::as_str) != Some("content_block_delta") {
            return Vec::new();
        }
        let delta_type = frame.pointer("/delta/type").and_then(Value::as_str);
        ANTHROPIC_DELTAS
            .iter()
            .filter(|(name, pointer, _, _)| Some(*name) == delta_type && is_string(frame, pointer))
            .map(|(_, pointer, lane, json_text)| Slot {
                key: ChannelKey {
                    group: number(frame, "index").unwrap_or(0),
                    lane: *lane,
                },
                pointer: (*pointer).to_owned(),
                json_text: *json_text,
            })
            .collect()
    }

    fn ends(&self, frame: &Value) -> Vec<End> {
        match frame.get("type").and_then(Value::as_str) {
            Some("content_block_stop") => vec![End::Group(number(frame, "index").unwrap_or(0))],
            Some("message_delta" | "message_stop") => vec![End::All],
            _ => Vec::new(),
        }
    }

    fn is_final(&self, frame: &Value) -> bool {
        frame.get("type").and_then(Value::as_str) == Some("message_stop")
    }
}

// ---- OpenAI Responses --------------------------------------------------------------------

struct Responses;

/// Event type -> (lane, field holding the lane number, is JSON text). The delta string is
/// always at `/delta`.
const RESPONSES_DELTAS: &[(&str, fn(u64) -> Lane, &str, bool)] = &[
    (
        "response.output_text.delta",
        Lane::Text,
        "content_index",
        false,
    ),
    (
        "response.refusal.delta",
        Lane::Refusal,
        "content_index",
        false,
    ),
    (
        "response.reasoning_summary_text.delta",
        Lane::ReasoningSummary,
        "summary_index",
        false,
    ),
    (
        "response.reasoning_text.delta",
        Lane::Reasoning,
        "content_index",
        false,
    ),
    (
        "response.function_call_arguments.delta",
        Lane::ToolArgs,
        "",
        true,
    ),
];

/// Events that end the whole stream.
const RESPONSES_STREAM_ENDS: &[&str] = &[
    "response.completed",
    "response.incomplete",
    "response.failed",
];

impl Adapter for Responses {
    fn slots(&self, frame: &Value) -> Vec<Slot> {
        let kind = frame.get("type").and_then(Value::as_str);
        RESPONSES_DELTAS
            .iter()
            .filter(|(name, ..)| Some(*name) == kind && is_string(frame, "/delta"))
            .map(|(_, lane, lane_field, json_text)| Slot {
                key: ChannelKey {
                    group: number(frame, "output_index").unwrap_or(0),
                    lane: lane(number(frame, lane_field).unwrap_or(0)),
                },
                pointer: "/delta".to_owned(),
                json_text: *json_text,
            })
            .collect()
    }

    fn ends(&self, frame: &Value) -> Vec<End> {
        let Some(kind) = frame.get("type").and_then(Value::as_str) else {
            return Vec::new();
        };
        if RESPONSES_STREAM_ENDS.contains(&kind) {
            return vec![End::All];
        }
        if kind.ends_with(".done") {
            return vec![match number(frame, "output_index") {
                Some(group) => End::Group(group),
                None => End::All,
            }];
        }
        Vec::new()
    }

    fn is_final(&self, frame: &Value) -> bool {
        // `response.failed` and `response.incomplete` end the stream like `completed`.
        matches!(
            frame.get("type").and_then(Value::as_str),
            Some("response.completed" | "response.failed" | "response.incomplete")
        )
    }
}
