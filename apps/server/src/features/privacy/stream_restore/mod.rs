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
use super::restore::{RestoreStats, restore_client_json};
use super::stream_adapters::{Adapter, ChannelKey, End, Slot, adapter_for};
use crate::features::gateway::translate::FormatLabel;
use crate::shared::stream::SseFrame;

mod hold;

#[cfg(not(test))]
use hold::HoldBuffer;
#[cfg(test)]
pub(super) use hold::{HoldBuffer, MAX_HELD_BYTES};

/// State of one channel.
struct Channel {
    buffer: HoldBuffer,
    /// The text is JSON text (tool arguments): values are inserted JSON-escaped.
    json_text: bool,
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
            json_text: slot.json_text,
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
            let text =
                channel
                    .buffer
                    .take_held(&self.map, channel.json_text, &mut self.delta_stats);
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
