//! OpenAI Responses stream frames.

use serde_json::Value;

use super::{Adapter, ChannelKey, End, Lane, Slot, is_string, number};

pub(super) struct Responses;

/// Event type -> (lane, field holding the lane number, is JSON text). The delta string is
/// always at `/delta`.
type DeltaSpec = (&'static str, fn(u64) -> Lane, &'static str, bool);

const RESPONSES_DELTAS: &[DeltaSpec] = &[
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
