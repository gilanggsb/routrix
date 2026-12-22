use serde_json::{Value, json};

use crate::stream::SseFrame;

use super::{
    super::{FormatLabel, StreamTranslatorState},
    common::{delta_text, first_choice, sse_event, tool_deltas},
    render::finish_frames_for,
};

pub(in super::super) fn openai_sse_to_responses(
    oa: &SseFrame,
    state: &mut StreamTranslatorState,
) -> Vec<SseFrame> {
    if oa.is_done() {
        return finish_frames_for(FormatLabel::OpenAiResponses, state);
    }
    let Ok(val) = serde_json::from_str::<Value>(&oa.data) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    if !state.started {
        state.started = true;
        out.push(sse_event(
            "response.created",
            json!({
                "type": "response.created",
                "response": {
                    "id": val.get("id").and_then(Value::as_str).unwrap_or("resp_stream"),
                    "model": val.get("model").and_then(Value::as_str).unwrap_or(""),
                }
            }),
        ));
    }
    if let Some(choice) = first_choice(&val) {
        if let Some(text) = delta_text(choice) {
            state.responses_items.push_text(text, &mut out);
        }
        for call in tool_deltas(choice) {
            state.responses_items.push_tool(&call, &mut out);
        }
    }
    out
}
