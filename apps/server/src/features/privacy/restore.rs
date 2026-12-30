//! Puts the original values back into a non-streaming client response.
//!
//! One walk over the JSON body. Every string is restored, so no response field is missed
//! (`content`, `text`, `thinking`, `refusal`, `output_text`, ...). Only the escaping differs:
//! - A string under a key in `JSON_TEXT_KEYS` holds JSON as text (tool call `arguments`).
//!   The value is JSON-escaped when inserted, so quotes and backslashes cannot break it.
//! - Everything under `input` is Anthropic `tool_use.input`: an object whose string leaves
//!   are plain values, so a leaf that happens to be named `arguments` is still plain text.
//! - Any other string gets the raw value.

use serde_json::Value;

use super::redact::RedactionMap;

/// Keys whose string value is JSON text: OpenAI Chat `function.arguments` and Responses
/// `function_call.arguments`.
const JSON_TEXT_KEYS: &[&str] = &["arguments"];

/// Key of the Anthropic `tool_use` object input.
const OBJECT_INPUT_KEY: &str = "input";

/// What the restore did to one response. It holds counts only, never values.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RestoreStats {
    /// Placeholders replaced by their original value.
    pub restored: u32,
    /// Placeholder-shaped text that is not in this request's map. Left as is.
    pub unresolved: u32,
    /// Lowercase or mixed-case look-alikes (`<rtx_email_1>`). Counted for information. They
    /// are restored too (and counted in `restored`) when the id is in this request's map.
    pub near_miss: u32,
    /// Tool arguments that would have become invalid JSON. That field keeps its placeholders.
    pub restore_invalid: u32,
}

impl RestoreStats {
    /// The `restore` object stored in the request detail.
    pub fn to_detail_json(self) -> Value {
        serde_json::json!({
            "restored": self.restored,
            "unresolved": self.unresolved,
            "nearMiss": self.near_miss,
            "restoreInvalid": self.restore_invalid,
        })
    }

    fn add(&mut self, restored: u32, unresolved: u32) {
        self.restored += restored;
        self.unresolved += unresolved;
    }
}

/// Restores every placeholder of `map` in a response in the client format. An empty map
/// leaves the body untouched.
pub fn restore_client_json(body: &mut Value, map: &RedactionMap) -> RestoreStats {
    let mut stats = RestoreStats::default();
    if !map.is_empty() {
        walk(body, Slot::Text, map, &mut stats);
    }
    stats
}

/// How a string found at this point of the walk is written back.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Slot {
    /// Plain text, or a leaf of `tool_use.input`: the raw value is inserted.
    Text,
    /// JSON text: the value is JSON-escaped when inserted.
    JsonText,
    /// Inside `tool_use.input`: every string is plain text, whatever its key.
    ToolInput,
}

fn walk(value: &mut Value, slot: Slot, map: &RedactionMap, stats: &mut RestoreStats) {
    match value {
        Value::String(text) => restore_string(text, slot, map, stats),
        Value::Array(items) => {
            for item in items {
                walk(item, child_slot(slot, None), map, stats);
            }
        }
        Value::Object(fields) => {
            for (key, item) in fields.iter_mut() {
                walk(item, child_slot(slot, Some(key)), map, stats);
            }
        }
        _ => {}
    }
}

fn child_slot(parent: Slot, key: Option<&str>) -> Slot {
    match (parent, key) {
        (Slot::ToolInput, _) => Slot::ToolInput,
        (_, Some(OBJECT_INPUT_KEY)) => Slot::ToolInput,
        (_, Some(key)) if JSON_TEXT_KEYS.contains(&key) => Slot::JsonText,
        _ => Slot::Text,
    }
}

fn restore_string(text: &mut String, slot: Slot, map: &RedactionMap, stats: &mut RestoreStats) {
    stats.near_miss += count_near_misses(text);
    if slot != Slot::JsonText {
        let restored = map.restore_text(text);
        stats.add(restored.restored, restored.unresolved);
        if restored.restored > 0 {
            *text = restored.text;
        }
        return;
    }
    let restored = map.restore_json_text(text);
    if restored.restored == 0 {
        stats.add(0, restored.unresolved);
        return;
    }
    // Arguments that were valid JSON must stay valid. If not, keep the placeholders.
    let was_valid = serde_json::from_str::<Value>(text).is_ok();
    if was_valid
        && (forced_invalid(&restored.text)
            || serde_json::from_str::<Value>(&restored.text).is_err())
    {
        stats.restore_invalid += 1;
        stats.add(0, restored.unresolved);
        return;
    }
    stats.add(restored.restored, restored.unresolved);
    *text = restored.text;
}

/// Test hook: escaped restore cannot break valid JSON, so a marker in the arguments forces
/// the invalid branch.
#[cfg(test)]
fn forced_invalid(text: &str) -> bool {
    text.contains("__force_restore_invalid__")
}

#[cfg(not(test))]
fn forced_invalid(_text: &str) -> bool {
    false
}

/// Counts `<rtx_email_1>` style text: it matches the placeholder shape without case, but is
/// not an exact placeholder. A real placeholder is all uppercase. Stats only.
pub(super) fn count_near_misses(text: &str) -> u32 {
    use std::sync::OnceLock;
    static RE: OnceLock<regex::Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        regex::Regex::new(r"(?i)<RTX_[A-Z]+_[0-9]+(?:_[0-9]{4})?>")
            .expect("static near miss pattern must compile")
    });
    let count = re
        .find_iter(text)
        .filter(|found| found.as_str().chars().any(|c| c.is_ascii_lowercase()))
        .count();
    u32::try_from(count).unwrap_or(u32::MAX)
}
