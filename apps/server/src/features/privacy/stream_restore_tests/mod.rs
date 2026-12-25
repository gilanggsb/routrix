//! Tests of the streaming restorer. Values are fake, but assertion messages never print
//! them: every check carries a short label instead.

use std::collections::BTreeMap;
use std::sync::Arc;

use proptest::prelude::*;
use serde_json::{Value, json};

use super::policy::{Mode, PrivacyPolicy};
use super::redact::{RedactionMap, redact_request};
use super::restore::{RestoreStats, count_near_misses, restore_client_json};
use super::stream_adapters::{ChannelKey, Lane, adapter_for};
use super::stream_restore::{HoldBuffer, MAX_HELD_BYTES, StreamRestorer};
use super::{Category, FieldPath, Finding};
use crate::features::gateway::translate::FormatLabel;
use crate::shared::stream::SseFrame;
use crate::translate::{ContentPart, NormalizedChatRequest, NormalizedMessage};

const EMAIL: &str = "ann@corp.co.id";
/// A value with a quote, a backslash, and a newline: the worst case for JSON text.
const NASTY: &str = "a\"b\\c\nd@corp.co.id";
const CARD: &str = "4111111111114321";

const EMAIL_PH: &str = "<RTX_EMAIL_1>";
const SECRET_PH: &str = "<RTX_SECRET_1>";
const CARD_PH: &str = "<RTX_CARD_1_4321>";

const FORMATS: [FormatLabel; 3] = [
    FormatLabel::OpenAi,
    FormatLabel::Claude,
    FormatLabel::OpenAiResponses,
];

#[derive(Clone, Copy, Debug)]
enum Kind {
    Text,
    Reasoning,
    Tool,
}

const KINDS: [Kind; 3] = [Kind::Text, Kind::Reasoning, Kind::Tool];

// ---- helpers -----------------------------------------------------------------------------

/// A map with `<RTX_EMAIL_1>`, `<RTX_SECRET_1>` (the nasty value), `<RTX_CARD_1_4321>`.
fn test_map() -> RedactionMap {
    let values = [
        (Category::Email, EMAIL),
        (Category::Credential, NASTY),
        (Category::Card, CARD),
    ];
    let mut req = NormalizedChatRequest {
        model: "m".into(),
        system: None,
        messages: values
            .iter()
            .map(|(_, value)| NormalizedMessage {
                role: "user".into(),
                content: ContentPart::from_text((*value).into()),
                reasoning_content: None,
                tool_calls: Vec::new(),
                tool_call_id: None,
            })
            .collect(),
        tools: Vec::new(),
        stream: true,
        temperature: None,
        max_tokens: None,
    };
    let findings: Vec<Finding> = values
        .iter()
        .enumerate()
        .map(|(i, (category, value))| Finding {
            category: *category,
            rule_id: "test".into(),
            field: FieldPath::new().key("messages").index(i).key("content"),
            range: 0..value.len(),
        })
        .collect();
    let policy = PrivacyPolicy {
        mode: Mode::Redact,
        categories: Default::default(),
        ..Default::default()
    };
    let map = redact_request(&mut req, &findings, &policy);
    assert_eq!(map.redacted_count(), 3, "test map must hold 3 values");
    map
}

fn same<T: PartialEq>(left: T, right: T, label: &str) {
    assert!(left == right, "{label}");
}

fn restorer(format: FormatLabel) -> StreamRestorer {
    StreamRestorer::new(Arc::new(test_map()), format)
}

fn sse(event: Option<&str>, value: Value) -> SseFrame {
    SseFrame {
        event: event.map(str::to_owned),
        data: value.to_string(),
        id: None,
        retry: None,
    }
}

fn delta(format: FormatLabel, kind: Kind, group: u64, text: &str) -> SseFrame {
    match format {
        FormatLabel::OpenAi => {
            let delta = match kind {
                Kind::Text => json!({ "content": text }),
                Kind::Reasoning => json!({ "reasoning_content": text }),
                Kind::Tool => {
                    json!({ "tool_calls": [{ "index": 0, "function": { "arguments": text } }] })
                }
            };
            sse(
                None,
                json!({ "id": "c1", "object": "chat.completion.chunk", "model": "m",
                        "choices": [{ "index": group, "delta": delta }] }),
            )
        }
        FormatLabel::Claude => {
            let delta = match kind {
                Kind::Text => json!({ "type": "text_delta", "text": text }),
                Kind::Reasoning => json!({ "type": "thinking_delta", "thinking": text }),
                Kind::Tool => json!({ "type": "input_json_delta", "partial_json": text }),
            };
            sse(
                Some("content_block_delta"),
                json!({ "type": "content_block_delta", "index": group, "delta": delta }),
            )
        }
        FormatLabel::OpenAiResponses => {
            let (kind_name, lane_field) = match kind {
                Kind::Text => ("response.output_text.delta", "content_index"),
                Kind::Reasoning => ("response.reasoning_summary_text.delta", "summary_index"),
                Kind::Tool => ("response.function_call_arguments.delta", "unused"),
            };
            sse(
                Some(kind_name),
                json!({ "type": kind_name, "item_id": "i1", "output_index": group,
                        lane_field: 0, "delta": text }),
            )
        }
    }
}

/// The frame that ends one group (choice, block, output item).
fn group_end(format: FormatLabel, group: u64) -> SseFrame {
    match format {
        FormatLabel::OpenAi => sse(
            None,
            json!({ "id": "c1", "choices": [{ "index": group, "delta": {}, "finish_reason": "stop" }] }),
        ),
        FormatLabel::Claude => sse(
            Some("content_block_stop"),
            json!({ "type": "content_block_stop", "index": group }),
        ),
        FormatLabel::OpenAiResponses => sse(
            Some("response.output_text.done"),
            json!({ "type": "response.output_text.done", "output_index": group, "text": "" }),
        ),
    }
}

/// The frame that ends the whole stream.
fn stream_end(format: FormatLabel) -> SseFrame {
    match format {
        FormatLabel::OpenAi => SseFrame {
            event: None,
            data: "[DONE]".into(),
            id: None,
            retry: None,
        },
        FormatLabel::Claude => sse(Some("message_stop"), json!({ "type": "message_stop" })),
        FormatLabel::OpenAiResponses => sse(
            Some("response.completed"),
            json!({ "type": "response.completed", "response": { "output": [] } }),
        ),
    }
}

/// Feeds the frames, then `finish`. Returns what the client would get.
fn run(restorer: &mut StreamRestorer, frames: Vec<SseFrame>) -> Vec<SseFrame> {
    let mut out: Vec<SseFrame> = frames
        .into_iter()
        .flat_map(|frame| restorer.on_frame(frame))
        .collect();
    out.extend(restorer.finish());
    out
}

fn parse(frame: &SseFrame) -> Option<Value> {
    serde_json::from_str(&frame.data).ok()
}

/// Delta text the client got, per channel.
fn channels_of(format: FormatLabel, frames: &[SseFrame]) -> BTreeMap<ChannelKey, String> {
    let adapter = adapter_for(format);
    let mut out: BTreeMap<ChannelKey, String> = BTreeMap::new();
    for json in frames.iter().filter_map(parse) {
        for slot in adapter.slots(&json) {
            if let Some(text) = json.pointer(&slot.pointer).and_then(Value::as_str) {
                out.entry(slot.key).or_default().push_str(text);
            }
        }
    }
    out
}

/// All delta text, in order, for a stream with one channel.
fn only_channel(format: FormatLabel, frames: &[SseFrame]) -> String {
    let channels = channels_of(format, frames);
    assert!(channels.len() <= 1, "expected one channel");
    channels.into_values().next().unwrap_or_default()
}

/// No frame that carries text may come after a frame that ends a channel.
fn assert_no_text_after_end(format: FormatLabel, frames: &[SseFrame]) {
    let adapter = adapter_for(format);
    let mut ended = false;
    for frame in frames {
        if frame.is_done() {
            ended = true;
            continue;
        }
        let Some(json) = parse(frame) else { continue };
        let has_text = adapter.slots(&json).iter().any(|slot| {
            json.pointer(&slot.pointer)
                .and_then(Value::as_str)
                .is_some_and(|text| !text.is_empty())
        });
        assert!(!(ended && has_text), "text sent after an end frame");
        ended |= !adapter.ends(&json).is_empty();
    }
}

fn expected(map: &RedactionMap, kind: Kind, text: &str) -> String {
    match kind {
        Kind::Tool => map.restore_json_text(text).text,
        _ => map.restore_text(text).text,
    }
}

/// The lane a delta of `kind` lands in for this format (see `delta`).
fn lane_of(format: FormatLabel, kind: Kind) -> Lane {
    match (format, kind) {
        (_, Kind::Text) => Lane::Text(0),
        (FormatLabel::OpenAiResponses, Kind::Reasoning) => Lane::ReasoningSummary(0),
        (_, Kind::Reasoning) => Lane::Reasoning(0),
        (_, Kind::Tool) => Lane::ToolArgs(0),
    }
}

/// Char boundaries of `text`, including 0 and the end.
fn boundaries(text: &str) -> Vec<usize> {
    (0..=text.len())
        .filter(|i| text.is_char_boundary(*i))
        .collect()
}

fn stats_of(restored: u32, unresolved: u32, near_miss: u32) -> RestoreStats {
    RestoreStats {
        restored,
        unresolved,
        near_miss,
        restore_invalid: 0,
    }
}

fn push(buffer: &mut HoldBuffer, map: &RedactionMap, delta: &str) -> String {
    buffer.push(delta, map, false, &mut RestoreStats::default())
}

mod channel_tests;
mod end_signal_tests;
mod escape_boundary_tests;
mod escape_tests;
mod final_frame_tests;
mod full_text_tests;
mod hold_split_tests;
mod lanes_prop_tests;
mod loose_escape_tests;
mod loose_tests;
mod passthrough_tests;
