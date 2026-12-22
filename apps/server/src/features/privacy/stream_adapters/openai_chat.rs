//! OpenAI Chat Completions stream frames.

use serde_json::Value;

use super::{Adapter, ChannelKey, End, Lane, Slot, is_string, number};

pub(super) struct OpenAiChat;

impl Adapter for OpenAiChat {
    fn slots(&self, frame: &Value) -> Vec<Slot> {
        let mut slots = Vec::new();
        let Some(choices) = frame.get("choices").and_then(Value::as_array) else {
            return slots;
        };
        for (pos, choice) in choices.iter().enumerate() {
            let group = number(choice, "index").unwrap_or(pos as u64);
            let delta = format!("/choices/{pos}/delta");
            push_text_slots(&mut slots, choice, group, &delta);
            push_tool_call_slots(&mut slots, choice, group, &delta);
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

/// Content and reasoning delta slots of one choice.
fn push_text_slots(slots: &mut Vec<Slot>, choice: &Value, group: u64, delta: &str) {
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
}

/// Tool name and argument delta slots of one choice.
fn push_tool_call_slots(slots: &mut Vec<Slot>, choice: &Value, group: u64, delta: &str) {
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
