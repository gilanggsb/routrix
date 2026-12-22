//! Puts the original values back into a streaming client response, in real time.
//!
//! A placeholder can arrive split over several deltas (`<RTX_EM` + `AIL_1>`). So each channel
//! (see `stream_adapters`) has a `HoldBuffer`:
//! - Text is released as soon as it cannot become a placeholder any more.
//! - Only a tail that may still become a placeholder is held back (at most
//!   `MAX_HELD_BYTES`). Past that limit it is released as is.
//! - A held tail is flushed before the frame that ends its channel, so the client never gets
//!   an end signal before the last text. `finish` flushes whatever is left.
//!
//! Frames with no delta slot (`message_start`, `response.completed`, ...) carry full text
//! and are restored like a non-streaming body. Frames that fail to parse are forwarded
//! unchanged and counted.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::Value;

use super::redact::RedactionMap;
use super::restore::{RestoreStats, count_near_misses, restore_client_json};
use super::stream_adapters::{Adapter, ChannelKey, End, Slot, adapter_for};
use crate::features::gateway::translate::FormatLabel;
use crate::shared::stream::SseFrame;

/// The longest tail kept back. A real placeholder (`<RTX_CARD_12_4321>`) is about 20 bytes.
pub(super) const MAX_HELD_BYTES: usize = 40;

/// What follows the opening `<` of a placeholder.
const PLACEHOLDER_NAME: &[u8] = b"RTX_";

/// Hold-back buffer of one channel. It is format-agnostic: it only sees text.
#[derive(Debug, Default)]
pub(super) struct HoldBuffer {
    held: String,
}

impl HoldBuffer {
    pub(super) fn is_empty(&self) -> bool {
        self.held.is_empty()
    }

    /// Adds a delta and returns the text that is safe to send now, restored.
    /// `json_text` inserts JSON-escaped values (tool arguments).
    pub(super) fn push(
        &mut self,
        delta: &str,
        map: &RedactionMap,
        json_text: bool,
        stats: &mut RestoreStats,
    ) -> String {
        let mut text = std::mem::take(&mut self.held);
        text.push_str(delta);
        let tail_start = held_tail_start(&text, json_text);
        self.held = text.split_off(tail_start);
        restore(&text, map, json_text, stats)
    }

    /// Releases the held tail as is. It is not a whole placeholder, so there is nothing to
    /// restore.
    pub(super) fn take_held(&mut self) -> String {
        std::mem::take(&mut self.held)
    }
}

fn restore(text: &str, map: &RedactionMap, json_text: bool, stats: &mut RestoreStats) -> String {
    stats.near_miss += count_near_misses(text);
    let restored = if json_text {
        map.restore_json_text(text)
    } else {
        map.restore_text(text)
    };
    stats.restored += restored.restored;
    stats.unresolved += restored.unresolved;
    restored.text
}

/// Byte index where the held tail starts, or `text.len()` when nothing must be held.
///
/// A tail starts at a `<`, or in JSON text at a `\` that may start a `\u003c` escape. The
/// earliest start that is still a possible placeholder wins. A start further back than
/// `MAX_HELD_BYTES` is never held.
fn held_tail_start(text: &str, json_text: bool) -> usize {
    let bytes = text.as_bytes();
    let window_start = bytes.len().saturating_sub(MAX_HELD_BYTES);
    for start in window_start..bytes.len() {
        let is_start = match bytes[start] {
            b'<' => true,
            b'\\' => json_text && backslash_may_start_escape(bytes, start, window_start),
            _ => false,
        };
        if is_start && may_become_placeholder(&bytes[start..], json_text) {
            return start;
        }
    }
    bytes.len()
}

/// True when the backslash at `at` may be the start of a held tail in JSON text.
///
/// The parity of a backslash run decides whether the `u003c` after it is an escape. Two cases:
/// - The run starts inside the window: the held tail starts at the first backslash, so the
///   whole run is held and its parity is seen whole.
/// - The run starts before the window (longer than `MAX_HELD_BYTES`): it cannot be held whole.
///   Only its last backslash is held, and only when the run is odd (that backslash then
///   starts an escape). The released part is then always an even count, which is plain
///   escaped backslashes. So the held tail always has the right parity, and no state has to
///   be kept across pushes.
fn backslash_may_start_escape(bytes: &[u8], at: usize, window_start: usize) -> bool {
    if at == 0 || bytes[at - 1] != b'\\' {
        return true;
    }
    let run_start = bytes[..at]
        .iter()
        .rposition(|byte| *byte != b'\\')
        .map_or(0, |pos| pos + 1);
    let is_last_of_run = bytes.get(at + 1) != Some(&b'\\');
    let run_len = at - run_start + 1;
    run_start < window_start && is_last_of_run && run_len % 2 == 1
}

/// What `take_marker` found at the start of some bytes.
enum Marker<'a> {
    /// The whole marker, and the bytes after it.
    Full(&'a [u8]),
    /// The input ends inside the marker: more bytes may complete it.
    Partial,
    /// Not the marker.
    No,
}

/// Matches one character of a placeholder at the start of `input`: `plain` itself, or in
/// JSON text its escape `\u003<hex_last>` (hex digit in either case). The escape needs an
/// odd run of backslashes: with an even run the `u` is plain text after an escaped backslash.
fn take_marker(input: &[u8], plain: u8, hex_last: u8, json_text: bool) -> Marker<'_> {
    const ESCAPE_BODY: &[u8] = b"u003";
    match input.first() {
        None => Marker::Partial,
        Some(byte) if *byte == plain => Marker::Full(&input[1..]),
        Some(b'\\') if json_text => {
            let run = input.iter().take_while(|byte| **byte == b'\\').count();
            let rest = &input[run..];
            if rest.is_empty() {
                return Marker::Partial;
            }
            let mut wanted = ESCAPE_BODY.to_vec();
            wanted.push(hex_last);
            let compared = rest.len().min(wanted.len());
            if run % 2 == 0 || !rest[..compared].eq_ignore_ascii_case(&wanted[..compared]) {
                Marker::No
            } else if rest.len() < wanted.len() {
                Marker::Partial
            } else {
                Marker::Full(&rest[wanted.len()..])
            }
        }
        Some(_) => Marker::No,
    }
}

/// True when `tail` (starting with `<` or, in JSON text, `\u003c`) is the start of
/// `<RTX_<TYPE>_<n>[_dddd]>` and the closing `>` is not there yet. Case does not matter:
/// look-alikes are held too, so a split `<rtx_email_1>` is still counted as a near miss.
fn may_become_placeholder(tail: &[u8], json_text: bool) -> bool {
    if tail.len() > MAX_HELD_BYTES {
        return false;
    }
    let after_open = match take_marker(tail, b'<', b'c', json_text) {
        Marker::Full(rest) => rest,
        Marker::Partial => return true,
        Marker::No => return false,
    };
    let name = PLACEHOLDER_NAME;
    if after_open.len() <= name.len() {
        // Still inside `RTX_`.
        return name[..after_open.len()].eq_ignore_ascii_case(after_open);
    }
    if !after_open[..name.len()].eq_ignore_ascii_case(name) {
        return false;
    }
    let body = &after_open[name.len()..];
    let body_len = body
        .iter()
        .take_while(|byte| byte.is_ascii_alphanumeric() || **byte == b'_')
        .count();
    // The rest must be the start of the closing `>`. A whole closing means the placeholder
    // is complete, so it is not a tail.
    let closing = &body[body_len..];
    closing.is_empty() || matches!(take_marker(closing, b'>', b'e', json_text), Marker::Partial)
}

/// State of one channel.
struct Channel {
    buffer: HoldBuffer,
    /// A frame of this channel, kept only while text is held. It is the model for the frame
    /// that carries the tail if no frame of the channel comes before the end.
    template: Option<Template>,
}

struct Template {
    frame: Value,
    event: Option<String>,
}

/// A tail released by an end signal.
struct Flushed {
    key: ChannelKey,
    text: String,
    template: Option<Template>,
}

/// Restores the placeholders of one request in the stream of one response.
pub struct StreamRestorer {
    map: Arc<RedactionMap>,
    adapter: Box<dyn Adapter>,
    channels: BTreeMap<ChannelKey, Channel>,
    /// Counts from delta channels.
    delta_stats: RestoreStats,
    /// Counts from full-text frames, as the largest single frame per field. Full-text frames
    /// (`.done` events, `response.completed`) repeat what the deltas and each other said, so
    /// they are never added up: a frame that only repeats content adds nothing, and the
    /// final frame that holds the whole output sets the bar. `stats` takes the larger of this
    /// and the delta counts per field.
    full_stats: RestoreStats,
    unparsed: u32,
}

impl StreamRestorer {
    pub fn new(map: Arc<RedactionMap>, format: FormatLabel) -> Self {
        Self {
            map,
            adapter: adapter_for(format),
            channels: BTreeMap::new(),
            delta_stats: RestoreStats::default(),
            full_stats: RestoreStats::default(),
            unparsed: 0,
        }
    }

    /// Frames to send for one frame from upstream, in order. Frames that need no change are
    /// returned byte for byte.
    pub fn on_frame(&mut self, frame: SseFrame) -> Vec<SseFrame> {
        if self.map.is_empty() {
            return vec![frame];
        }
        if frame.is_done() {
            let mut out = self.flush_all();
            out.push(frame);
            return out;
        }
        let Ok(mut json) = serde_json::from_str::<Value>(&frame.data) else {
            if !frame.data.trim().is_empty() {
                self.unparsed += 1;
            }
            return vec![frame];
        };

        let slots = self.adapter.slots(&json);
        let ends = self.adapter.ends(&json);
        let mut changed = false;
        for slot in &slots {
            changed |= self.restore_slot(&mut json, slot, frame.event.as_deref());
        }
        if slots.is_empty() {
            changed |= self.restore_full_text(&mut json);
        }

        let mut out = Vec::new();
        for flushed in self.take_flushed(&ends) {
            match slots.iter().find(|slot| slot.key == flushed.key) {
                // The ending frame has text for this channel: the tail goes right after it.
                Some(slot) => {
                    if let Some(Value::String(text)) = json.pointer_mut(&slot.pointer) {
                        text.push_str(&flushed.text);
                        changed = true;
                    }
                }
                None => out.extend(self.tail_frame(flushed)),
            }
        }
        out.push(if changed {
            SseFrame {
                data: json.to_string(),
                ..frame
            }
        } else {
            frame
        });
        out
    }

    /// Call when the upstream stream ends: releases every held tail.
    pub fn finish(&mut self) -> Vec<SseFrame> {
        self.flush_all()
    }

    /// Counts for the response header and the request detail.
    pub fn stats(&self) -> RestoreStats {
        let (delta, full) = (self.delta_stats, self.full_stats);
        RestoreStats {
            restored: delta.restored.max(full.restored),
            unresolved: delta.unresolved.max(full.unresolved),
            near_miss: delta.near_miss.max(full.near_miss),
            restore_invalid: delta.restore_invalid.max(full.restore_invalid),
        }
    }

    /// True for the frame that ends the stream: `[DONE]` (OpenAI), `message_stop`
    /// (Anthropic), `response.completed`, `response.failed` or `response.incomplete`
    /// (Responses). Ask before `on_frame`.
    pub fn is_final_frame(&self, frame: &SseFrame) -> bool {
        if frame.is_done() {
            return true;
        }
        serde_json::from_str::<Value>(&frame.data).is_ok_and(|json| self.adapter.is_final(&json))
    }

    /// The text of the SSE comment line (`: <text>`) that goes before the final frame, with
    /// the final counts. `None` when the request had nothing redacted. Ask after `on_frame`
    /// of the final frame, so the counts include it. SSE clients ignore comment lines.
    pub fn privacy_comment(&self) -> Option<String> {
        if self.map.is_empty() {
            return None;
        }
        let stats = self.stats();
        Some(format!(
            "x-routrix-privacy redacted={};restored={};unresolved={}",
            self.map.redacted_count(),
            stats.restored,
            stats.unresolved
        ))
    }

    /// Frames forwarded unchanged because they were not JSON.
    pub fn unparsed_frames(&self) -> u32 {
        self.unparsed
    }

    /// Restores one delta slot in place. Returns true when the frame changed.
    fn restore_slot(&mut self, json: &mut Value, slot: &Slot, event: Option<&str>) -> bool {
        let Some(Value::String(text)) = json.pointer_mut(&slot.pointer) else {
            return false;
        };
        let channel = self.channels.entry(slot.key).or_insert_with(|| Channel {
            buffer: HoldBuffer::default(),
            template: None,
        });
        let out = channel
            .buffer
            .push(text, &self.map, slot.json_text, &mut self.delta_stats);
        let changed = out != *text;
        *text = out;
        channel.template = None;
        if !channel.buffer.is_empty() {
            channel.template = Some(Template {
                frame: json.clone(),
                event: event.map(str::to_owned),
            });
        }
        changed
    }

    fn restore_full_text(&mut self, json: &mut Value) -> bool {
        let stats = restore_client_json(json, &self.map);
        let largest = &mut self.full_stats;
        largest.restored = largest.restored.max(stats.restored);
        largest.unresolved = largest.unresolved.max(stats.unresolved);
        largest.near_miss = largest.near_miss.max(stats.near_miss);
        largest.restore_invalid = largest.restore_invalid.max(stats.restore_invalid);
        stats.restored > 0
    }

    /// Removes the channels the end signals close and returns their tails, in channel order.
    /// Channels with nothing held are removed without a result.
    fn take_flushed(&mut self, ends: &[End]) -> Vec<Flushed> {
        let closed: Vec<ChannelKey> = self
            .channels
            .keys()
            .filter(|key| {
                ends.iter().any(|end| match end {
                    End::All => true,
                    End::Group(group) => *group == key.group,
                })
            })
            .copied()
            .collect();
        let mut flushed = Vec::new();
        for key in closed {
            let Some(mut channel) = self.channels.remove(&key) else {
                continue;
            };
            let text = channel.buffer.take_held();
            if !text.is_empty() {
                flushed.push(Flushed {
                    key,
                    text,
                    template: channel.template,
                });
            }
        }
        flushed
    }

    fn flush_all(&mut self) -> Vec<SseFrame> {
        self.take_flushed(&[End::All])
            .into_iter()
            .filter_map(|flushed| self.tail_frame(flushed))
            .collect()
    }

    /// A frame that carries a released tail: a copy of the last frame of the channel with
    /// only this channel's text set.
    fn tail_frame(&self, flushed: Flushed) -> Option<SseFrame> {
        let Template { mut frame, event } = flushed.template?;
        for slot in self.adapter.slots(&frame) {
            if let Some(Value::String(text)) = frame.pointer_mut(&slot.pointer) {
                *text = if slot.key == flushed.key {
                    flushed.text.clone()
                } else {
                    String::new()
                };
            }
        }
        // Identity goes after the slots are set: an emptied tool name is dropped with it.
        self.adapter.strip_identity(&mut frame);
        Some(SseFrame {
            event,
            data: frame.to_string(),
            id: None,
            retry: None,
        })
    }
}
