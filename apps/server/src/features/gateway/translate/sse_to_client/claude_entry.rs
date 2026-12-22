use serde_json::{Value, json};

use crate::stream::SseFrame;

use super::{
    super::{FormatLabel, StreamTranslatorState},
    claude_blocks::ClaudeBlocks,
    common::{delta_text, first_choice, sse_event, tool_deltas},
    render::finish_frames_for,
};

pub(in super::super) fn openai_sse_to_claude(
    oa: &SseFrame,
    state: &mut StreamTranslatorState,
) -> Vec<SseFrame> {
    if oa.is_done() {
        return finish_frames_for(FormatLabel::Claude, state);
    }
    let Ok(val) = serde_json::from_str::<Value>(&oa.data) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    if !state.started {
        state.started = true;
        let id = val
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("msg_stream");
        let model = val.get("model").and_then(Value::as_str).unwrap_or("");
        out.push(sse_event(
            "message_start",
            json!({
                "type": "message_start",
                "message": { "id": id, "type": "message", "role": "assistant", "model": model }
            }),
        ));
    }
    if let Some(choice) = first_choice(&val) {
        append_openai_choice_to_claude(choice, &mut state.claude_blocks, &mut out);
    }
    out
}

pub(super) fn append_openai_choice_to_claude(
    choice: &Value,
    blocks: &mut ClaudeBlocks,
    out: &mut Vec<SseFrame>,
) {
    if let Some(text) = delta_text(choice) {
        blocks.push_text(text, out);
    }
    for call in tool_deltas(choice) {
        blocks.push_tool(&call, out);
    }
    if let Some(finish) = choice.get("finish_reason").and_then(Value::as_str) {
        blocks.finish(out);
        out.push(sse_event(
            "message_delta",
            json!({ "type": "message_delta", "delta": { "stop_reason": blocks.stop_reason(finish) } }),
        ));
    }
}
