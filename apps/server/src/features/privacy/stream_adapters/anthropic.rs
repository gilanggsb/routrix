//! Anthropic Messages stream frames.

use serde_json::Value;

use super::{Adapter, ChannelKey, End, Lane, Slot, is_string, number};

pub(super) struct Anthropic;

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
