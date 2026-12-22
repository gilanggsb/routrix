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
use crate::translate::{NormalizedChatRequest, NormalizedMessage};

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
                content: (*value).into(),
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
    let mut policy = PrivacyPolicy::default();
    policy.mode = Mode::Redact;
    policy.categories.clear();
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

// ---- hold buffer -------------------------------------------------------------------------

fn push(buffer: &mut HoldBuffer, map: &RedactionMap, delta: &str) -> String {
    buffer.push(delta, map, false, &mut RestoreStats::default())
}

#[test]
fn hold_buffer_releases_text_that_cannot_be_a_placeholder() {
    let map = test_map();
    let mut buffer = HoldBuffer::default();
    same(
        push(&mut buffer, &map, "plain text"),
        "plain text".into(),
        "plain",
    );
    same(
        push(&mut buffer, &map, "a < b"),
        "a < b".into(),
        "lone angle bracket",
    );
    same(
        push(&mut buffer, &map, "<b>bold</b>"),
        "<b>bold</b>".into(),
        "html tag",
    );
    same(
        push(&mut buffer, &map, "<RTX x"),
        "<RTX x".into(),
        "space ends the candidate",
    );
    assert!(buffer.is_empty(), "nothing may stay held");
}

#[test]
fn hold_buffer_holds_only_the_possible_placeholder_tail() {
    let map = test_map();
    let mut buffer = HoldBuffer::default();
    same(
        push(&mut buffer, &map, "hi <RTX_EM"),
        "hi ".into(),
        "tail held",
    );
    same(
        push(&mut buffer, &map, "AIL_1> bye"),
        format!("{EMAIL} bye"),
        "completed",
    );
    assert!(buffer.is_empty(), "nothing may stay held");
    // `<` is held, then a second `<` shows the first one was not a placeholder.
    same(
        push(&mut buffer, &map, "<"),
        String::new(),
        "single bracket held",
    );
    same(
        push(&mut buffer, &map, "<RTX_"),
        "<".into(),
        "first bracket released",
    );
    same(
        buffer.take_held(),
        "<RTX_".into(),
        "second candidate still held",
    );
}

#[test]
fn tail_released_at_limit() {
    let map = test_map();
    let at_limit = format!("<RTX_{}", "A".repeat(MAX_HELD_BYTES - 5));
    assert_eq!(at_limit.len(), MAX_HELD_BYTES);
    let mut buffer = HoldBuffer::default();
    same(
        push(&mut buffer, &map, &at_limit),
        String::new(),
        "limit is still held",
    );
    // One more byte: past the limit, everything is released as is.
    same(
        push(&mut buffer, &map, "A"),
        format!("{at_limit}A"),
        "released past limit",
    );
    assert!(buffer.is_empty(), "nothing may stay held");

    // Same through the restorer: the client gets the long text, and no frame is lost.
    let mut restorer = restorer(FormatLabel::OpenAi);
    let out = run(
        &mut restorer,
        vec![
            delta(FormatLabel::OpenAi, Kind::Text, 0, &at_limit),
            delta(FormatLabel::OpenAi, Kind::Text, 0, "A"),
            stream_end(FormatLabel::OpenAi),
        ],
    );
    same(
        only_channel(FormatLabel::OpenAi, &out),
        format!("{at_limit}A"),
        "long tail released",
    );
}

#[test]
fn lowercase_lookalike_split_is_counted_as_near_miss_and_not_restored() {
    for format in FORMATS {
        let mut restorer = restorer(format);
        let out = run(
            &mut restorer,
            vec![
                delta(format, Kind::Text, 0, "x <rtx_em"),
                delta(format, Kind::Text, 0, "ail_1> y"),
                stream_end(format),
            ],
        );
        same(
            only_channel(format, &out),
            "x <rtx_email_1> y".into(),
            "text unchanged",
        );
        same(restorer.stats(), stats_of(0, 0, 1), "one near miss");
    }
}

#[test]
fn unknown_placeholder_is_left_and_counted_unresolved() {
    for format in FORMATS {
        let mut restorer = restorer(format);
        let out = run(
            &mut restorer,
            vec![
                delta(format, Kind::Text, 0, "a <RTX_EMAIL_"),
                delta(format, Kind::Text, 0, "7> b"),
                stream_end(format),
            ],
        );
        same(
            only_channel(format, &out),
            "a <RTX_EMAIL_7> b".into(),
            "left as is",
        );
        same(restorer.stats(), stats_of(0, 1, 0), "one unresolved");
    }
}

// ---- split at every position -------------------------------------------------------------

/// Text with every kind of placeholder, multibyte text, emoji, and stray brackets.
fn mixed_text() -> String {
    format!("日本 see {EMAIL_PH} é and {CARD_PH}🙂 <b> {SECRET_PH}ü <")
}

#[test]
fn split_at_every_byte_position() {
    let map = test_map();
    let text = mixed_text();
    for format in FORMATS {
        for kind in KINDS {
            let want = expected(&map, kind, &text);
            for cut in boundaries(&text) {
                let (head, tail) = text.split_at(cut);
                let mut restorer = restorer(format);
                let out = run(
                    &mut restorer,
                    vec![
                        delta(format, kind, 0, head),
                        delta(format, kind, 0, tail),
                        group_end(format, 0),
                        stream_end(format),
                    ],
                );
                assert!(
                    only_channel(format, &out) == want,
                    "{format:?} {kind:?} cut {cut}"
                );
                assert_no_text_after_end(format, &out);
                same(restorer.stats(), stats_of(3, 0, 0), "stats");
            }
        }
    }
}

#[test]
fn split_in_three_at_every_position() {
    let map = test_map();
    let text = format!("<RTX_CARD_1_4321> {EMAIL_PH}");
    let points = boundaries(&text);
    for format in FORMATS {
        let want = expected(&map, Kind::Text, &text);
        for (n, &first) in points.iter().enumerate() {
            for &second in &points[n..] {
                let mut restorer = restorer(format);
                let out = run(
                    &mut restorer,
                    vec![
                        delta(format, Kind::Text, 0, &text[..first]),
                        delta(format, Kind::Text, 0, &text[first..second]),
                        delta(format, Kind::Text, 0, &text[second..]),
                        group_end(format, 0),
                    ],
                );
                assert!(
                    only_channel(format, &out) == want,
                    "{format:?} cuts {first},{second}"
                );
            }
        }
    }
}

#[test]
fn one_character_per_delta() {
    let map = test_map();
    let text = mixed_text();
    for format in FORMATS {
        for kind in KINDS {
            let mut frames: Vec<SseFrame> = text
                .chars()
                .map(|c| delta(format, kind, 0, &c.to_string()))
                .collect();
            frames.push(stream_end(format));
            let mut restorer = restorer(format);
            let out = run(&mut restorer, frames);
            assert!(
                only_channel(format, &out) == expected(&map, kind, &text),
                "{format:?} {kind:?}"
            );
            same(restorer.stats(), stats_of(3, 0, 0), "stats");
        }
    }
}

#[test]
fn text_is_real_time_when_nothing_looks_like_a_placeholder() {
    for format in FORMATS {
        let mut restorer = restorer(format);
        let out = restorer.on_frame(delta(format, Kind::Text, 0, "hello there"));
        same(out.len(), 1, "one frame out per frame in");
        same(only_channel(format, &out), "hello there".into(), "sent now");
    }
}

#[test]
fn text_before_a_held_tail_is_sent_without_waiting() {
    for format in FORMATS {
        let mut restorer = restorer(format);
        let out = restorer.on_frame(delta(format, Kind::Text, 0, "hello <RTX_EM"));
        same(
            only_channel(format, &out),
            "hello ".into(),
            "head sent, tail held",
        );
    }
}

// ---- channels ----------------------------------------------------------------------------

#[test]
fn two_channels_interleaved() {
    let map = test_map();
    // OpenAI: content and reasoning of one choice, and a second choice.
    // Claude: three blocks. Responses: text, reasoning, and a tool of three output items.
    let plan: [(Kind, u64, &str, &str); 3] = [
        (Kind::Text, 0, "a <RTX_EM", "AIL_1> b"),
        (Kind::Reasoning, 0, "c <RTX_CARD_1", "_4321> d"),
        (Kind::Tool, 1, "{\"k\":\"<RTX_SECR", "ET_1>\"}"),
    ];
    for format in FORMATS {
        let groups: Vec<u64> = match format {
            // OpenAI keeps text and reasoning in the same choice.
            FormatLabel::OpenAi => vec![0, 0, 1],
            _ => vec![0, 1, 2],
        };
        let mut frames = Vec::new();
        for (i, (kind, _, first, _)) in plan.iter().enumerate() {
            frames.push(delta(format, *kind, groups[i], first));
        }
        for (i, (kind, _, _, second)) in plan.iter().enumerate() {
            frames.push(delta(format, *kind, groups[i], second));
        }
        frames.push(stream_end(format));
        let mut restorer = restorer(format);
        let out = run(&mut restorer, frames);
        let channels = channels_of(format, &out);
        same(channels.len(), 3, "three channels");
        for (i, (kind, _, first, second)) in plan.iter().enumerate() {
            let lane = lane_of(format, *kind);
            let got = channels.get(&ChannelKey {
                group: groups[i],
                lane,
            });
            let want = expected(&map, *kind, &format!("{first}{second}"));
            assert!(got == Some(&want), "{format:?} channel {i}");
        }
        same(restorer.stats(), stats_of(3, 0, 0), "stats");
    }
}

#[test]
fn end_of_one_group_does_not_flush_another_group() {
    for format in [
        FormatLabel::Claude,
        FormatLabel::OpenAiResponses,
        FormatLabel::OpenAi,
    ] {
        let mut restorer = restorer(format);
        let mut out = restorer.on_frame(delta(format, Kind::Text, 0, "x <RTX_EM"));
        out.extend(restorer.on_frame(delta(format, Kind::Text, 1, "y <RTX_CA")));
        // Group 0 ends: its tail goes out, the tail of group 1 stays held.
        out.extend(restorer.on_frame(group_end(format, 0)));
        let channels = channels_of(format, &out);
        let first = ChannelKey {
            group: 0,
            lane: Lane::Text(0),
        };
        let second = ChannelKey {
            group: 1,
            lane: Lane::Text(0),
        };
        assert!(
            channels.get(&first).map(String::as_str) == Some("x <RTX_EM"),
            "group 0 flushed"
        );
        assert!(
            channels.get(&second).map(String::as_str) == Some("y "),
            "group 1 still held"
        );
        let tail = restorer.finish();
        same(
            only_channel(format, &tail),
            "<RTX_CA".into(),
            "group 1 released by finish",
        );
    }
}

#[test]
fn channel_can_start_again_after_its_end() {
    for format in FORMATS {
        let mut restorer = restorer(format);
        let out = run(
            &mut restorer,
            vec![
                delta(format, Kind::Text, 0, "one <RTX_EMAIL"),
                group_end(format, 0),
                delta(format, Kind::Text, 0, "_1> two"),
            ],
        );
        // The first tail was released at the end, so the placeholder was cut: no restore.
        same(
            only_channel(format, &out),
            "one <RTX_EMAIL_1> two".into(),
            "text kept as is",
        );
        same(restorer.stats().restored, 0, "nothing restored");
    }
}

// ---- end signals and cross-format gaps ---------------------------------------------------

#[test]
fn flush_before_each_end_signal() {
    for format in FORMATS {
        for kind in KINDS {
            let mut restorer = restorer(format);
            let mut out = restorer.on_frame(delta(format, kind, 0, "t <RTX_EM"));
            let end = group_end(format, 0);
            out.extend(restorer.on_frame(end.clone()));
            assert!(out.last() == Some(&end), "end frame last and unchanged");
            same(
                only_channel(format, &out),
                "t <RTX_EM".into(),
                "tail flushed",
            );
            assert_no_text_after_end(format, &out);
        }
    }
}

#[test]
fn flush_on_cross_format_gaps() {
    let gaps: [(FormatLabel, SseFrame, &str); 5] = [
        // OpenAI -> Claude output has no content_block_stop: message_delta ends it.
        (
            FormatLabel::Claude,
            sse(
                Some("message_delta"),
                json!({ "type": "message_delta", "usage": { "output_tokens": 3 } }),
            ),
            "message_delta",
        ),
        (
            FormatLabel::Claude,
            stream_end(FormatLabel::Claude),
            "message_stop",
        ),
        // OpenAI -> Responses output has no .done events: response.completed ends it.
        (
            FormatLabel::OpenAiResponses,
            stream_end(FormatLabel::OpenAiResponses),
            "completed",
        ),
        (
            FormatLabel::OpenAi,
            stream_end(FormatLabel::OpenAi),
            "[DONE]",
        ),
        (
            FormatLabel::OpenAi,
            group_end(FormatLabel::OpenAi, 0),
            "finish_reason",
        ),
    ];
    for (format, end, label) in gaps {
        for kind in KINDS {
            let mut restorer = restorer(format);
            let mut out = restorer.on_frame(delta(format, kind, 0, "t <RTX_EM"));
            out.extend(restorer.on_frame(end.clone()));
            assert!(out.last() == Some(&end), "{label}: end frame last");
            assert!(
                only_channel(format, &out) == "t <RTX_EM",
                "{label} {kind:?}: tail flushed"
            );
            assert_no_text_after_end(format, &out);
        }
    }
}

#[test]
fn flush_when_the_stream_just_stops() {
    for format in FORMATS {
        let mut restorer = restorer(format);
        let mut out = restorer.on_frame(delta(format, Kind::Text, 0, "t <RTX_EM"));
        same(
            only_channel(format, &out),
            "t ".into(),
            "tail held before finish",
        );
        out.extend(restorer.finish());
        same(
            only_channel(format, &out),
            "t <RTX_EM".into(),
            "finish releases it",
        );
        same(restorer.finish().len(), 0, "second finish has nothing");
    }
}

#[test]
fn lone_bracket_at_the_very_end_is_released_by_finish() {
    for format in FORMATS {
        let mut restorer = restorer(format);
        let out = run(&mut restorer, vec![delta(format, Kind::Text, 0, "a <")]);
        same(only_channel(format, &out), "a <".into(), "bracket kept");
    }
}

#[test]
fn tail_frame_does_not_repeat_tool_identity() {
    let first = sse(
        None,
        json!({ "id": "c1", "model": "m", "usage": { "total_tokens": 9 }, "choices": [{
            "index": 0,
            "delta": { "role": "assistant", "tool_calls": [{
                "index": 0, "id": "call_1", "type": "function",
                "function": { "name": "lookup", "arguments": "{\"a\":\"<RTX_EM" }
            }] } }] }),
    );
    let mut restorer = restorer(FormatLabel::OpenAi);
    let out = run(&mut restorer, vec![first, stream_end(FormatLabel::OpenAi)]);
    let tail = &out[out.len() - 2];
    assert!(tail.data.contains("<RTX_EM"), "tail present");
    for repeated in ["call_1", "lookup", "assistant", "usage", "finish_reason"] {
        assert!(
            !tail.data.contains(repeated),
            "tail frame repeats {repeated}"
        );
    }
    assert!(tail.data.contains("\"model\":\"m\""), "envelope kept");
}

#[test]
fn tail_frame_keeps_the_sse_event_name() {
    let mut restorer = restorer(FormatLabel::Claude);
    let out = run(
        &mut restorer,
        vec![delta(FormatLabel::Claude, Kind::Text, 0, "<RTX_")],
    );
    same(
        out[1].event.as_deref(),
        Some("content_block_delta"),
        "event kept",
    );
}

#[test]
fn ending_frame_with_text_takes_the_tail_in_the_same_frame() {
    // The last OpenAI chunk carries both text and finish_reason.
    let last = sse(
        None,
        json!({ "choices": [{ "index": 0, "delta": { "content": "x <" }, "finish_reason": "stop" }],
                "usage": { "total_tokens": 5 } }),
    );
    let mut restorer = restorer(FormatLabel::OpenAi);
    let out = restorer.on_frame(last);
    same(out.len(), 1, "one frame");
    let json = parse(&out[0]).expect("json");
    same(
        json.pointer("/choices/0/delta/content"),
        Some(&json!("x <")),
        "text and tail",
    );
    same(
        json.pointer("/choices/0/finish_reason"),
        Some(&json!("stop")),
        "finish kept",
    );
    same(
        json.pointer("/usage/total_tokens"),
        Some(&json!(5)),
        "usage kept",
    );
}

#[test]
fn frame_that_only_held_text_is_still_sent_with_its_other_fields() {
    let format = FormatLabel::OpenAi;
    let mut restorer = restorer(format);
    let held = sse(
        None,
        json!({ "choices": [{ "index": 0, "delta": { "content": "<RTX_" } }],
                "usage": { "total_tokens": 4 } }),
    );
    let out = restorer.on_frame(held);
    same(out.len(), 1, "frame still sent");
    let json = parse(&out[0]).expect("json");
    same(
        json.pointer("/choices/0/delta/content"),
        Some(&json!("")),
        "delta emptied",
    );
    same(
        json.pointer("/usage/total_tokens"),
        Some(&json!(4)),
        "usage kept",
    );
}

#[test]
fn usage_only_frame_and_finish_pass_through_with_held_text() {
    let format = FormatLabel::OpenAi;
    let mut restorer = restorer(format);
    let mut out = restorer.on_frame(delta(format, Kind::Text, 0, "a <RTX_EMAIL_1"));
    let finish = group_end(format, 0);
    let usage = sse(
        None,
        json!({ "choices": [], "usage": { "total_tokens": 7 } }),
    );
    out.extend(restorer.on_frame(finish.clone()));
    out.extend(restorer.on_frame(usage.clone()));
    out.extend(restorer.on_frame(stream_end(format)));
    assert!(out.contains(&finish), "finish frame unchanged");
    assert!(out.contains(&usage), "usage frame unchanged");
    same(
        only_channel(format, &out),
        "a <RTX_EMAIL_1".into(),
        "cut placeholder kept",
    );
}

// ---- escaping ----------------------------------------------------------------------------

#[test]
fn escape_in_partial_json() {
    // The nasty value has a quote, a backslash, and a newline. Whatever the chunking, the
    // arguments the client joins must stay valid JSON and hold the exact value.
    let args = format!("{{\"k\":\"pre {SECRET_PH} post\",\"e\":\"{EMAIL_PH}\"}}");
    for format in FORMATS {
        for cut in boundaries(&args) {
            let (head, tail) = args.split_at(cut);
            let mut restorer = restorer(format);
            let out = run(
                &mut restorer,
                vec![
                    delta(format, Kind::Tool, 0, head),
                    delta(format, Kind::Tool, 0, tail),
                    stream_end(format),
                ],
            );
            let joined = only_channel(format, &out);
            let parsed: Value = serde_json::from_str(&joined).expect("valid JSON arguments");
            assert!(
                parsed["k"] == format!("pre {NASTY} post") && parsed["e"] == EMAIL,
                "{format:?} cut {cut}: values"
            );
        }
    }
}

#[test]
fn text_lanes_get_the_raw_value_not_the_escaped_one() {
    for format in FORMATS {
        let mut restorer = restorer(format);
        let out = run(
            &mut restorer,
            vec![delta(format, Kind::Text, 0, SECRET_PH), stream_end(format)],
        );
        same(only_channel(format, &out), NASTY.to_owned(), "raw value");
    }
}

// ---- full-text frames --------------------------------------------------------------------

#[test]
fn full_text_events_are_restored() {
    let mut restorer = restorer(FormatLabel::Claude);
    let start = sse(
        Some("message_start"),
        json!({ "type": "message_start",
                "message": { "content": [{ "type": "text", "text": format!("hi {EMAIL_PH}") }] } }),
    );
    let out = restorer.on_frame(start);
    let json = parse(&out[0]).expect("json");
    same(
        json.pointer("/message/content/0/text"),
        Some(&json!(format!("hi {EMAIL}"))),
        "message_start restored",
    );

    let mut restorer = self::restorer(FormatLabel::OpenAiResponses);
    let args = format!("{{\"k\":\"{SECRET_PH}\"}}");
    let item_done = sse(
        Some("response.output_item.done"),
        json!({ "type": "response.output_item.done", "output_index": 0,
                "item": { "type": "function_call", "arguments": args } }),
    );
    let text_done = sse(
        Some("response.output_text.done"),
        json!({ "type": "response.output_text.done", "output_index": 1, "text": format!("a {CARD_PH}") }),
    );
    let out: Vec<SseFrame> = [item_done, text_done]
        .into_iter()
        .flat_map(|f| restorer.on_frame(f))
        .collect();
    let item = parse(&out[0]).expect("json");
    let arguments = item
        .pointer("/item/arguments")
        .and_then(Value::as_str)
        .expect("arguments");
    let parsed: Value = serde_json::from_str(arguments).expect("arguments stay valid JSON");
    assert!(
        parsed["k"] == NASTY,
        "tool arguments restored with escaping"
    );
    let text = parse(&out[1]).expect("json");
    same(
        text.pointer("/text"),
        Some(&json!(format!("a {CARD}"))),
        "text done restored",
    );
}

#[test]
fn completed_response_after_deltas_is_not_counted_twice() {
    let format = FormatLabel::OpenAiResponses;
    let mut restorer = restorer(format);
    let completed = sse(
        Some("response.completed"),
        json!({ "type": "response.completed", "response": { "output": [{ "type": "message",
            "content": [{ "type": "output_text", "text": format!("see {EMAIL_PH}") }] }] } }),
    );
    let out = run(
        &mut restorer,
        vec![
            delta(format, Kind::Text, 0, "see <RTX_EMA"),
            delta(format, Kind::Text, 0, "IL_1>"),
            completed,
        ],
    );
    let last = parse(out.last().expect("frames")).expect("json");
    same(
        last.pointer("/response/output/0/content/0/text"),
        Some(&json!(format!("see {EMAIL}"))),
        "full response restored",
    );
    same(
        restorer.stats().restored,
        1,
        "one placeholder, counted once",
    );
}

#[test]
fn full_text_only_stream_is_counted() {
    // Cross-format output may carry text only in the full-text event.
    let format = FormatLabel::OpenAiResponses;
    let mut restorer = restorer(format);
    let completed = sse(
        Some("response.completed"),
        json!({ "type": "response.completed", "response": { "output_text": format!("{EMAIL_PH} {EMAIL_PH}") } }),
    );
    let _ = run(&mut restorer, vec![completed]);
    same(
        restorer.stats(),
        stats_of(2, 0, 0),
        "counted from the full-text event",
    );
}

#[test]
fn plain_reasoning_field_is_restored_next_to_content() {
    let chunk = |content: &str, reasoning: &str| {
        sse(
            None,
            json!({ "choices": [{ "index": 0,
                "delta": { "content": content, "reasoning": reasoning } }] }),
        )
    };
    let mut restorer = restorer(FormatLabel::OpenAi);
    let out = run(
        &mut restorer,
        vec![
            chunk("a <RTX_EMA", "r <RTX_CARD_1"),
            chunk("IL_1> b", "_4321> s"),
            stream_end(FormatLabel::OpenAi),
        ],
    );
    let mut content = String::new();
    let mut reasoning = String::new();
    for json in out.iter().filter_map(parse) {
        content.push_str(
            json.pointer("/choices/0/delta/content")
                .and_then(Value::as_str)
                .unwrap_or(""),
        );
        reasoning.push_str(
            json.pointer("/choices/0/delta/reasoning")
                .and_then(Value::as_str)
                .unwrap_or(""),
        );
    }
    same(content, format!("a {EMAIL} b"), "content restored");
    same(reasoning, format!("r {CARD} s"), "reasoning restored");
    same(restorer.stats(), stats_of(2, 0, 0), "both counted");
}

#[test]
fn tool_name_split_over_deltas_is_restored() {
    let name_chunk = |name: &str| {
        sse(
            None,
            json!({ "choices": [{ "index": 0, "delta": { "tool_calls": [{
                "index": 0, "function": { "name": name } }] } }] }),
        )
    };
    let mut restorer = restorer(FormatLabel::OpenAi);
    let out = run(
        &mut restorer,
        vec![
            name_chunk("get_<RTX_EMA"),
            name_chunk("IL_1>_now"),
            name_chunk("tail_<RTX_"),
            group_end(FormatLabel::OpenAi, 0),
        ],
    );
    let names: String = out
        .iter()
        .filter_map(parse)
        .filter_map(|json| {
            json.pointer("/choices/0/delta/tool_calls/0/function/name")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .collect();
    same(
        names,
        format!("get_{EMAIL}_nowtail_<RTX_"),
        "name restored, tail flushed",
    );
    same(restorer.stats(), stats_of(1, 0, 0), "name counted");
}

#[test]
fn responses_done_and_completed_frames_do_not_inflate_counts() {
    let format = FormatLabel::OpenAiResponses;
    let mut restorer = restorer(format);
    let text = format!("{EMAIL_PH} and {CARD_PH}");
    let args = format!("{{\"k\":\"{SECRET_PH}\"}}");
    let item_done = sse(
        Some("response.output_item.done"),
        json!({ "type": "response.output_item.done", "output_index": 1,
                "item": { "type": "function_call", "arguments": args } }),
    );
    let text_done = sse(
        Some("response.output_text.done"),
        json!({ "type": "response.output_text.done", "output_index": 0, "text": text }),
    );
    let part_done = sse(
        Some("response.content_part.done"),
        json!({ "type": "response.content_part.done", "output_index": 0,
                "part": { "type": "output_text", "text": text } }),
    );
    let args_done = sse(
        Some("response.function_call_arguments.done"),
        json!({ "type": "response.function_call_arguments.done", "output_index": 1,
                "arguments": args }),
    );
    let completed = sse(
        Some("response.completed"),
        json!({ "type": "response.completed", "response": { "output": [
            { "type": "message", "content": [{ "type": "output_text", "text": text }] },
            { "type": "function_call", "arguments": args }] } }),
    );
    let out = run(
        &mut restorer,
        vec![
            delta(format, Kind::Text, 0, "<RTX_EMAIL_1> and <RTX_CA"),
            delta(format, Kind::Text, 0, "RD_1_4321>"),
            delta(format, Kind::Tool, 1, &args),
            text_done,
            part_done,
            args_done,
            item_done,
            completed,
        ],
    );
    let last = parse(out.last().expect("frames")).expect("json");
    same(
        last.pointer("/response/output/0/content/0/text"),
        Some(&json!(format!("{EMAIL} and {CARD}"))),
        "payload still restored",
    );
    same(
        restorer.stats(),
        stats_of(3, 0, 0),
        "each value counted once",
    );
}

// ---- pass-through ------------------------------------------------------------------------

#[test]
fn frames_without_placeholders_are_forwarded_byte_for_byte() {
    for format in FORMATS {
        let mut frames: Vec<SseFrame> = KINDS
            .iter()
            .map(|kind| delta(format, *kind, 0, "no placeholder here"))
            .collect();
        // Odd spacing and key order must survive: the frame is not re-serialized.
        frames.push(SseFrame {
            event: Some("ping".into()),
            data: "{ \"type\" :  \"ping\",\"z\":1,   \"a\":2 }".into(),
            id: Some("7".into()),
            retry: Some(100),
        });
        frames.push(group_end(format, 0));
        frames.push(stream_end(format));
        let mut restorer = restorer(format);
        let out = run(&mut restorer, frames.clone());
        assert!(out == frames, "{format:?}: frames changed");
        same(restorer.stats(), RestoreStats::default(), "no stats");
    }
}

#[test]
fn empty_map_forwards_everything() {
    let mut restorer = StreamRestorer::new(Arc::new(RedactionMap::default()), FormatLabel::OpenAi);
    let frames = vec![
        delta(FormatLabel::OpenAi, Kind::Text, 0, "<RTX_EMAIL_1> <RTX_"),
        stream_end(FormatLabel::OpenAi),
    ];
    let out = run(&mut restorer, frames.clone());
    assert!(out == frames, "frames must not change");
}

#[test]
fn frame_that_fails_to_parse_is_forwarded_and_counted() {
    let format = FormatLabel::OpenAi;
    let mut restorer = restorer(format);
    let mut out = restorer.on_frame(delta(format, Kind::Text, 0, "a <RTX_EM"));
    let broken = SseFrame {
        event: None,
        data: "{not json <RTX_EMAIL_1>".into(),
        id: None,
        retry: None,
    };
    let keepalive = SseFrame {
        event: None,
        data: String::new(),
        id: None,
        retry: None,
    };
    assert!(
        restorer.on_frame(broken.clone()) == vec![broken],
        "forwarded unchanged"
    );
    assert!(
        restorer.on_frame(keepalive.clone()) == vec![keepalive],
        "empty data forwarded"
    );
    same(
        restorer.unparsed_frames(),
        1,
        "only the broken frame is counted",
    );
    // The held tail is not lost, and later text still restores.
    out.extend(restorer.on_frame(delta(format, Kind::Text, 0, "AIL_1> b")));
    out.extend(restorer.finish());
    same(
        only_channel(format, &out),
        format!("a {EMAIL} b"),
        "stream goes on",
    );
}

#[test]
fn non_object_json_frame_is_forwarded() {
    for data in ["null", "[1,2]", "\"text\"", "42"] {
        let frame = SseFrame {
            event: None,
            data: data.into(),
            id: None,
            retry: None,
        };
        for format in FORMATS {
            let mut restorer = restorer(format);
            assert!(
                restorer.on_frame(frame.clone()) == vec![frame.clone()],
                "{data}"
            );
        }
    }
}

#[test]
fn delta_with_unexpected_shape_is_forwarded() {
    let odd = [
        json!({ "choices": "nope" }),
        json!({ "choices": [{ "delta": { "content": 5 } }] }),
        json!({ "type": "content_block_delta", "index": 0, "delta": { "type": "signature_delta", "signature": "abc" } }),
        json!({ "type": "response.output_text.delta", "output_index": 0, "delta": null }),
    ];
    for value in odd {
        for format in FORMATS {
            let frame = sse(None, value.clone());
            let mut restorer = restorer(format);
            assert!(
                restorer.on_frame(frame.clone()) == vec![frame],
                "unexpected shape changed"
            );
        }
    }
}

#[test]
fn multiple_choices_in_one_frame() {
    let format = FormatLabel::OpenAi;
    let frame = |a: &str, b: &str| {
        sse(
            None,
            json!({ "choices": [
                { "index": 0, "delta": { "content": a } },
                { "index": 1, "delta": { "content": b } } ] }),
        )
    };
    let mut restorer = restorer(format);
    let out = run(
        &mut restorer,
        vec![
            frame("x <RTX_EMA", "y <RTX_CARD"),
            frame("IL_1>", "_1_4321>"),
            stream_end(format),
        ],
    );
    let channels = channels_of(format, &out);
    let first = ChannelKey {
        group: 0,
        lane: Lane::Text(0),
    };
    let second = ChannelKey {
        group: 1,
        lane: Lane::Text(0),
    };
    assert!(
        channels.get(&first) == Some(&format!("x {EMAIL}")),
        "choice 0"
    );
    assert!(
        channels.get(&second) == Some(&format!("y {CARD}")),
        "choice 1"
    );
}

#[test]
fn parallel_tool_calls_are_separate_channels() {
    let format = FormatLabel::OpenAi;
    let frame = |j: u64, args: &str| {
        sse(
            None,
            json!({ "choices": [{ "index": 0, "delta": { "tool_calls": [
                { "index": j, "function": { "arguments": args } }] } }] }),
        )
    };
    let mut restorer = restorer(format);
    let out = run(
        &mut restorer,
        vec![
            frame(0, "{\"a\":\"<RTX_EM"),
            frame(1, "{\"b\":\"<RTX_SECR"),
            frame(0, "AIL_1>\"}"),
            frame(1, "ET_1>\"}"),
            stream_end(format),
        ],
    );
    let channels = channels_of(format, &out);
    let first = ChannelKey {
        group: 0,
        lane: Lane::ToolArgs(0),
    };
    let second = ChannelKey {
        group: 0,
        lane: Lane::ToolArgs(1),
    };
    let a: Value = serde_json::from_str(&channels[&first]).expect("valid JSON");
    let b: Value = serde_json::from_str(&channels[&second]).expect("valid JSON");
    assert!(
        a["a"] == EMAIL && b["b"] == NASTY,
        "each call restored on its own"
    );
}

// ---- escaped placeholders in JSON text ---------------------------------------------------

/// Tool arguments as a Go-style provider writes them: `<` and `>` as `\u003c` and `\u003e`
/// (either hex case, and mixed with the plain character).
const ESCAPED_ARGS: &str = r#"{"k":"pre \u003cRTX_SECRET_1\u003e post","e":"\u003cRTX_EMAIL_1>","c":"<RTX_CARD_1_4321\u003E"}"#;

fn assert_escaped_args_restored(joined: &str, label: &str) {
    let Ok(parsed) = serde_json::from_str::<Value>(joined) else {
        panic!("{label}: arguments are not valid JSON");
    };
    assert!(
        parsed["k"] == format!("pre {NASTY} post") && parsed["e"] == EMAIL && parsed["c"] == CARD,
        "{label}: values"
    );
}

#[test]
fn escaped_placeholder_split_at_every_byte_position() {
    for format in FORMATS {
        for cut in boundaries(ESCAPED_ARGS) {
            let (head, tail) = ESCAPED_ARGS.split_at(cut);
            let mut restorer = restorer(format);
            let out = run(
                &mut restorer,
                vec![
                    delta(format, Kind::Tool, 0, head),
                    delta(format, Kind::Tool, 0, tail),
                    group_end(format, 0),
                    stream_end(format),
                ],
            );
            assert_escaped_args_restored(
                &only_channel(format, &out),
                &format!("{format:?} cut {cut}"),
            );
            assert_no_text_after_end(format, &out);
            same(restorer.stats(), stats_of(3, 0, 0), "stats");
        }
    }
}

#[test]
fn escaped_placeholder_split_in_three_and_one_byte_at_a_time() {
    let short = r"x \u003cRTX_CARD_1_4321\u003e y";
    let points = boundaries(short);
    for format in FORMATS {
        let want = test_map().restore_json_text(short).text;
        for (n, &first) in points.iter().enumerate() {
            for &second in &points[n..] {
                let mut restorer = restorer(format);
                let out = run(
                    &mut restorer,
                    vec![
                        delta(format, Kind::Tool, 0, &short[..first]),
                        delta(format, Kind::Tool, 0, &short[first..second]),
                        delta(format, Kind::Tool, 0, &short[second..]),
                        stream_end(format),
                    ],
                );
                assert!(
                    only_channel(format, &out) == want,
                    "{format:?} cuts {first},{second}"
                );
            }
        }
        let frames: Vec<SseFrame> = ESCAPED_ARGS
            .chars()
            .map(|c| delta(format, Kind::Tool, 0, &c.to_string()))
            .chain([stream_end(format)])
            .collect();
        let mut restorer = restorer(format);
        let out = run(&mut restorer, frames);
        assert_escaped_args_restored(&only_channel(format, &out), "one char per delta");
    }
}

#[test]
fn escaped_backslash_before_u003c_stays_literal_whatever_the_chunking() {
    // `\\u003c` is an escaped backslash and the text `u003c`: not a `<`.
    let literal = format!(r#"{{"k":"\\u003cRTX_EMAIL_1\u003e"}}"#);
    for format in FORMATS {
        for cut in boundaries(&literal) {
            let (head, tail) = literal.split_at(cut);
            let mut restorer = restorer(format);
            let out = run(
                &mut restorer,
                vec![
                    delta(format, Kind::Tool, 0, head),
                    delta(format, Kind::Tool, 0, tail),
                    stream_end(format),
                ],
            );
            assert!(
                only_channel(format, &out) == literal,
                "{format:?} cut {cut}: changed"
            );
            same(
                restorer.stats(),
                stats_of(0, 0, 0),
                "nothing restored or unresolved",
            );
        }
    }
}

#[test]
fn three_backslashes_are_an_escaped_backslash_then_an_escape() {
    // `\\\u003c` is one escaped backslash, then the escape for `<`: a real placeholder.
    let args = format!(r#"{{"k":"\\\u003cRTX_EMAIL_1\u003e"}}"#);
    for format in FORMATS {
        for cut in boundaries(&args) {
            let (head, tail) = args.split_at(cut);
            let mut restorer = restorer(format);
            let out = run(
                &mut restorer,
                vec![
                    delta(format, Kind::Tool, 0, head),
                    delta(format, Kind::Tool, 0, tail),
                    stream_end(format),
                ],
            );
            let parsed: Value =
                serde_json::from_str(&only_channel(format, &out)).expect("valid JSON");
            assert!(
                parsed["k"] == format!("\\{EMAIL}"),
                "{format:?} cut {cut}: value"
            );
        }
    }
}

/// Tool arguments with `run` backslashes before `u003cRTX_EMAIL_1\u003e`. An odd run ends
/// with the escape for `<`, so the placeholder is real. An even run is escaped backslashes
/// and a literal `u003c`: nothing to restore.
fn long_run_args(run: usize) -> String {
    format!(r#"{}u003cRTX_EMAIL_1\u003e"#, "\\".repeat(run))
}

#[test]
fn backslash_run_longer_than_window_keeps_parity() {
    let map = test_map();
    // Runs just under, at, and over the window, odd and even.
    for backslashes in [
        MAX_HELD_BYTES - 1,
        MAX_HELD_BYTES,
        MAX_HELD_BYTES + 1,
        MAX_HELD_BYTES + 2,
        2 * MAX_HELD_BYTES + 1,
        2 * MAX_HELD_BYTES + 2,
    ] {
        let args = long_run_args(backslashes);
        let want = map.restore_json_text(&args);
        // Odd run: the placeholder is restored. Even run: it is not. The test must see both.
        same(
            want.restored,
            (backslashes % 2) as u32,
            "parity of the plain restore",
        );
        for format in FORMATS {
            // Cut in two at every byte.
            for cut in boundaries(&args) {
                let (head, tail) = args.split_at(cut);
                let mut restorer = restorer(format);
                let out = run(
                    &mut restorer,
                    vec![
                        delta(format, Kind::Tool, 0, head),
                        delta(format, Kind::Tool, 0, tail),
                        stream_end(format),
                    ],
                );
                assert!(
                    only_channel(format, &out) == want.text,
                    "{format:?} run {backslashes} cut {cut}: text differs"
                );
                same(restorer.stats().restored, want.restored, "restored count");
            }
            // One byte per delta.
            let mut frames: Vec<SseFrame> = args
                .chars()
                .map(|ch| delta(format, Kind::Tool, 0, &ch.to_string()))
                .collect();
            frames.push(stream_end(format));
            let mut restorer = restorer(format);
            let out = run(&mut restorer, frames);
            assert!(
                only_channel(format, &out) == want.text,
                "{format:?} run {backslashes} byte by byte: text differs"
            );
        }
    }
}

#[test]
fn long_backslash_run_with_partial_escape_at_the_end_is_held() {
    // 45 backslashes (odd) then `u00` is cut: the last backslash must stay held.
    let map = test_map();
    let mut stats = RestoreStats::default();
    let mut buffer = HoldBuffer::default();
    let released = buffer.push(&"\\".repeat(45), &map, true, &mut stats);
    same(released.len(), 44, "all but the last backslash released");
    same(buffer.take_held(), "\\".to_owned(), "last backslash held");
    // An even run of the same length holds nothing.
    let released = buffer.push(&"\\".repeat(44), &map, true, &mut stats);
    same(released.len(), 44, "even run released whole");
    same(buffer.is_empty(), true, "nothing held");
}

#[test]
fn responses_failed_and_incomplete_are_final() {
    let restorer = restorer(FormatLabel::OpenAiResponses);
    for kind in ["response.failed", "response.incomplete"] {
        let frame = sse(Some(kind), json!({ "type": kind, "response": {} }));
        assert!(restorer.is_final_frame(&frame), "{kind}");
    }
    let created = sse(
        Some("response.created"),
        json!({ "type": "response.created", "response": {} }),
    );
    assert!(!restorer.is_final_frame(&created));
}

#[test]
fn only_the_final_frame_is_final() {
    for format in FORMATS {
        let restorer = restorer(format);
        assert!(restorer.is_final_frame(&stream_end(format)), "{format:?}");
        assert!(
            !restorer.is_final_frame(&group_end(format, 0)),
            "{format:?}"
        );
        let text = delta(format, Kind::Text, 0, "hi");
        assert!(!restorer.is_final_frame(&text), "{format:?}");
    }
    // Anthropic's `message_delta` also closes the channels but is not the last frame.
    let claude = restorer(FormatLabel::Claude);
    let message_delta = sse(
        Some("message_delta"),
        json!({ "type": "message_delta", "delta": {}, "usage": {} }),
    );
    assert!(!claude.is_final_frame(&message_delta));
}

#[test]
fn privacy_comment_has_the_final_counts() {
    for format in FORMATS {
        let mut restorer = restorer(format);
        // Before anything is restored, the counts are zero.
        same(
            restorer.privacy_comment(),
            Some("x-routrix-privacy redacted=3;restored=0;unresolved=0".to_owned()),
            "start",
        );
        run(
            &mut restorer,
            vec![
                delta(
                    format,
                    Kind::Text,
                    0,
                    &format!("a {EMAIL_PH} b <RTX_EMAIL_9>"),
                ),
                stream_end(format),
            ],
        );
        same(
            restorer.privacy_comment(),
            Some("x-routrix-privacy redacted=3;restored=1;unresolved=1".to_owned()),
            "after the stream",
        );
    }
}

#[test]
fn no_privacy_comment_for_an_empty_map() {
    for format in FORMATS {
        let restorer = StreamRestorer::new(Arc::new(RedactionMap::default()), format);
        same(restorer.privacy_comment(), None, "empty map");
    }
}

#[test]
fn trailing_backslashes_are_held_in_json_text_only() {
    let map = test_map();
    let mut stats = RestoreStats::default();
    let mut buffer = HoldBuffer::default();
    // A lone backslash may start `\u003c`: held. After `u003c...` the placeholder is whole.
    same(
        buffer.push("a\\", &map, true, &mut stats),
        "a".into(),
        "backslash held",
    );
    same(
        buffer.push(r"u003cRTX_EMAIL_1\u00", &map, true, &mut stats),
        String::new(),
        "unfinished placeholder held",
    );
    same(
        buffer.push("3e!", &map, true, &mut stats),
        format!("{EMAIL}!"),
        "closing completed",
    );
    same(stats.restored, 1, "one restored");
    // An unfinished escape that turns out to be something else is released.
    same(
        buffer.push(r"\u00", &map, true, &mut stats),
        String::new(),
        "held",
    );
    same(
        buffer.push("41", &map, true, &mut stats),
        r"\u0041".into(),
        "not a placeholder",
    );
    // In plain text a backslash is just text.
    same(
        push(&mut buffer, &map, "a\\"),
        "a\\".into(),
        "plain text lane",
    );
    same(
        push(&mut buffer, &map, r"\u003cRTX_EMAIL_1\u003e"),
        r"\u003cRTX_EMAIL_1\u003e".into(),
        "not decoded",
    );
}

// ---- lanes do not share a buffer ---------------------------------------------------------

#[test]
fn content_reasoning_and_tool_calls_of_one_choice_have_separate_buffers() {
    let format = FormatLabel::OpenAi;
    let frame = |delta: Value| sse(None, json!({ "choices": [{ "index": 0, "delta": delta }] }));
    let tool = |j: u64, args: &str| json!({ "tool_calls": [{ "index": j, "function": { "arguments": args } }] });
    let mut restorer = restorer(format);
    let out = run(
        &mut restorer,
        vec![
            // Each lane starts a placeholder; no lane may complete another one's.
            frame(json!({ "content": "see <RTX_EM", "reasoning_content": "think <RTX_CARD_1" })),
            frame(tool(0, "{\"a\":\"<RTX_SECR")),
            frame(tool(1, "{\"b\":\"<RTX_EM")),
            frame(
                json!({ "content": "AIL_1> ok", "tool_calls": [{ "index": 0, "function": { "arguments": "ET_1>\"}" } }] }),
            ),
            frame(json!({ "reasoning_content": "_4321> done" })),
            frame(tool(1, "AIL_1>\"}")),
            stream_end(format),
        ],
    );
    let channels = channels_of(format, &out);
    let get = |lane| {
        channels
            .get(&ChannelKey { group: 0, lane })
            .cloned()
            .unwrap_or_default()
    };
    same(get(Lane::Text(0)), format!("see {EMAIL} ok"), "content");
    same(
        get(Lane::Reasoning(0)),
        format!("think {CARD} done"),
        "reasoning",
    );
    let a: Value = serde_json::from_str(&get(Lane::ToolArgs(0))).expect("tool 0 JSON");
    let b: Value = serde_json::from_str(&get(Lane::ToolArgs(1))).expect("tool 1 JSON");
    assert!(a["a"] == NASTY && b["b"] == EMAIL, "tool values");
    same(restorer.stats(), stats_of(4, 0, 0), "stats");
}

#[test]
fn parallel_tool_calls_interleaved_with_a_cut_at_every_position() {
    let format = FormatLabel::OpenAi;
    let call = |j: u64, args: &str| {
        sse(
            None,
            json!({ "choices": [{ "index": 0, "delta": { "tool_calls": [
                { "index": j, "function": { "arguments": args } }] } }] }),
        )
    };
    let first = format!(r#"{{"a":"{SECRET_PH}","n":1}}"#);
    let second = format!(r#"{{"b":"{EMAIL_PH}","c":"{CARD_PH}"}}"#);
    for cut_first in boundaries(&first) {
        for cut_second in boundaries(&second) {
            let mut restorer = restorer(format);
            let out = run(
                &mut restorer,
                vec![
                    call(0, &first[..cut_first]),
                    call(1, &second[..cut_second]),
                    call(0, &first[cut_first..]),
                    call(1, &second[cut_second..]),
                    stream_end(format),
                ],
            );
            let channels = channels_of(format, &out);
            let get = |j| {
                channels
                    .get(&ChannelKey {
                        group: 0,
                        lane: Lane::ToolArgs(j),
                    })
                    .cloned()
                    .unwrap_or_default()
            };
            let a: Value = serde_json::from_str(&get(0)).expect("tool 0 JSON");
            let b: Value = serde_json::from_str(&get(1)).expect("tool 1 JSON");
            assert!(
                a["a"] == NASTY && b["b"] == EMAIL && b["c"] == CARD,
                "cuts {cut_first},{cut_second}"
            );
        }
    }
}

#[test]
fn anthropic_blocks_have_separate_buffers() {
    let format = FormatLabel::Claude;
    let mut restorer = restorer(format);
    let out = run(
        &mut restorer,
        vec![
            delta(format, Kind::Reasoning, 0, "r <RTX_EM"),
            delta(format, Kind::Text, 1, "t <RTX_CARD_1"),
            delta(format, Kind::Tool, 2, "{\"k\":\"<RTX_SECR"),
            delta(format, Kind::Text, 1, "_4321> t"),
            delta(format, Kind::Tool, 2, "ET_1>\"}"),
            delta(format, Kind::Reasoning, 0, "AIL_1> r"),
            stream_end(format),
        ],
    );
    let channels = channels_of(format, &out);
    let get = |group, lane| {
        channels
            .get(&ChannelKey { group, lane })
            .cloned()
            .unwrap_or_default()
    };
    same(
        get(0, Lane::Reasoning(0)),
        format!("r {EMAIL} r"),
        "thinking block",
    );
    same(get(1, Lane::Text(0)), format!("t {CARD} t"), "text block");
    let args: Value = serde_json::from_str(&get(2, Lane::ToolArgs(0))).expect("tool JSON");
    assert!(args["k"] == NASTY, "tool block");
}

#[test]
fn responses_lanes_of_one_output_have_separate_buffers() {
    let format = FormatLabel::OpenAiResponses;
    let event = |kind: &str, extra: Value, text: &str| {
        let mut value = json!({ "type": kind, "output_index": 0, "delta": text });
        value
            .as_object_mut()
            .expect("object")
            .extend(extra.as_object().expect("object").clone());
        sse(Some(kind), value)
    };
    let mut restorer = restorer(format);
    let out = run(
        &mut restorer,
        vec![
            event(
                "response.reasoning_summary_text.delta",
                json!({ "summary_index": 0 }),
                "s <RTX_EM",
            ),
            event(
                "response.reasoning_text.delta",
                json!({ "content_index": 0 }),
                "r <RTX_CARD_1",
            ),
            event(
                "response.output_text.delta",
                json!({ "content_index": 0 }),
                "t <RTX_SECR",
            ),
            event(
                "response.refusal.delta",
                json!({ "content_index": 0 }),
                "f <RTX_EMAIL",
            ),
            event(
                "response.reasoning_summary_text.delta",
                json!({ "summary_index": 0 }),
                "AIL_1>",
            ),
            event(
                "response.reasoning_text.delta",
                json!({ "content_index": 0 }),
                "_4321>",
            ),
            event(
                "response.output_text.delta",
                json!({ "content_index": 0 }),
                "ET_1>",
            ),
            event(
                "response.refusal.delta",
                json!({ "content_index": 0 }),
                "_1>",
            ),
            stream_end(format),
        ],
    );
    let channels = channels_of(format, &out);
    let get = |lane| {
        channels
            .get(&ChannelKey { group: 0, lane })
            .cloned()
            .unwrap_or_default()
    };
    same(
        get(Lane::ReasoningSummary(0)),
        format!("s {EMAIL}"),
        "summary",
    );
    same(
        get(Lane::Reasoning(0)),
        format!("r {CARD}"),
        "reasoning text",
    );
    same(get(Lane::Text(0)), format!("t {NASTY}"), "output text");
    same(get(Lane::Refusal(0)), format!("f {EMAIL}"), "refusal");
}

// ---- property test -----------------------------------------------------------------------

const PIECES: &[&str] = &[
    "<RTX_EMAIL_1>",
    "<RTX_SECRET_1>",
    "<RTX_CARD_1_4321>",
    "<RTX_EMAIL_9>",
    "<rtx_email_1>",
    "<RTX_",
    "<RTX_EMAIL",
    "<",
    ">",
    "_",
    "é",
    "日本",
    "🙂",
    "abc ",
    "\"",
    "\\",
    "\n",
];

fn text_strategy() -> impl Strategy<Value = String> {
    proptest::collection::vec(proptest::sample::select(PIECES), 0..14).prop_map(|p| p.concat())
}

proptest! {
    #[test]
    fn proptest_random_chunking_equals_non_streaming_restore(
        text in text_strategy(),
        cuts in proptest::collection::vec(any::<usize>(), 0..8),
        format_index in 0usize..3,
        kind_index in 0usize..3,
    ) {
        let format = FORMATS[format_index];
        let kind = KINDS[kind_index];
        let map = test_map();

        let mut points: Vec<usize> = cuts.iter().map(|cut| {
            let mut at = cut % (text.len() + 1);
            while !text.is_char_boundary(at) { at -= 1; }
            at
        }).collect();
        points.push(0);
        points.push(text.len());
        points.sort_unstable();
        points.dedup();

        let mut frames: Vec<SseFrame> = points.windows(2)
            .map(|w| delta(format, kind, 0, &text[w[0]..w[1]]))
            .collect();
        frames.push(stream_end(format));
        let mut restorer = StreamRestorer::new(Arc::new(test_map()), format);
        let out = run(&mut restorer, frames);

        prop_assert!(only_channel(format, &out) == expected(&map, kind, &text), "text differs");
        assert_no_text_after_end(format, &out);

        // The counts match what the non-streaming restore says about the whole text.
        let whole = match kind {
            Kind::Tool => map.restore_json_text(&text),
            _ => map.restore_text(&text),
        };
        let want = stats_of(whole.restored, whole.unresolved, count_near_misses(&text));
        prop_assert!(restorer.stats() == want, "stats differ");

        // And the non-streaming JSON restore of the same text gives the same text.
        if !matches!(kind, Kind::Tool) {
            let mut body = json!({ "content": text });
            restore_client_json(&mut body, &map);
            prop_assert!(body["content"] == whole.text, "non-streaming text differs");
        }
    }
}
