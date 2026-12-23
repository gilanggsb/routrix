//! Which frames end a stream.

use serde_json::Value;

use crate::stream::SseFrame;

use super::super::translate::FormatLabel;

fn event_kind<'a>(frame: &'a SseFrame, value: &'a Value) -> Option<&'a str> {
    frame
        .event
        .as_deref()
        .or_else(|| value.get("type").and_then(Value::as_str))
}

/// Whether `frame` ends a stream for a client of `format`.
pub(super) fn is_client_terminal(format: FormatLabel, frame: &SseFrame) -> bool {
    if frame.is_done() {
        return true;
    }
    if format == FormatLabel::OpenAi {
        return false;
    }
    let Ok(value) = serde_json::from_str::<Value>(&frame.data) else {
        return false;
    };
    match format {
        FormatLabel::Claude => event_kind(frame, &value) == Some("message_stop"),
        _ => matches!(
            event_kind(frame, &value),
            Some("response.completed" | "response.incomplete")
        ),
    }
}

/// Whether the upstream marked its answer as finished. OpenAI upstreams may
/// send `finish_reason` without `[DONE]`.
pub(in super::super) fn is_upstream_terminal(format: FormatLabel, frame: &SseFrame) -> bool {
    if format != FormatLabel::OpenAi {
        return is_client_terminal(format, frame);
    }
    frame.is_done()
        || serde_json::from_str::<Value>(&frame.data)
            .ok()
            .as_ref()
            .and_then(|value| value.get("choices")?.as_array())
            .is_some_and(|choices| {
                choices
                    .iter()
                    .any(|choice| choice.get("finish_reason").is_some_and(Value::is_string))
            })
}
