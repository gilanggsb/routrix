use serde_json::{Map, Value, json};

use crate::stream::SseFrame;

use super::StreamTranslatorState;

pub(super) fn emit_done_once(state: &mut StreamTranslatorState) -> Vec<SseFrame> {
    if state.sent_done {
        Vec::new()
    } else {
        state.sent_done = true;
        vec![done_frame()]
    }
}

pub(super) fn openai_chunk_frame(
    id: &str,
    model: &str,
    delta: Value,
    finish_reason: Option<&str>,
    usage: Option<Value>,
) -> SseFrame {
    let mut obj = Map::new();
    obj.insert("id".to_owned(), Value::String(id.to_owned()));
    obj.insert(
        "object".to_owned(),
        Value::String("chat.completion.chunk".to_owned()),
    );
    if !model.is_empty() {
        obj.insert("model".to_owned(), Value::String(model.to_owned()));
    }
    obj.insert(
        "choices".to_owned(),
        json!([{ "index": 0, "delta": delta, "finish_reason": finish_reason }]),
    );
    if let Some(u) = usage {
        obj.insert("usage".to_owned(), u);
    }
    SseFrame {
        event: None,
        data: Value::Object(obj).to_string(),
        id: None,
        retry: None,
    }
}

pub(in super::super) fn done_frame() -> SseFrame {
    SseFrame {
        event: None,
        data: "[DONE]".to_owned(),
        id: None,
        retry: None,
    }
}
