//! Image shapes for each provider format, and the helpers that move images a
//! target format cannot hold into a synthetic `user` message.

use serde_json::{Value, json};

use super::{ContentPart, ImagePart, ImageSource, NormalizedMessage};

pub(super) type ImageRenderer = fn(&ImagePart) -> Value;

const MOVED_PLACEHOLDER: &str = "[image moved to next user turn]";

pub(super) const ASSISTANT_MARKER: &str = "[image from assistant turn]";

fn image_uri(image: &ImagePart) -> String {
    match &image.source {
        ImageSource::Base64 { media_type, data } => format!("data:{media_type};base64,{data}"),
        ImageSource::Url(url) => url.clone(),
    }
}

pub(super) fn chat_image(image: &ImagePart) -> Value {
    let mut inner = json!({ "url": image_uri(image) });
    if let Some(detail) = &image.detail {
        inner["detail"] = Value::String(detail.clone());
    }
    json!({ "type": "image_url", "image_url": inner })
}

pub(super) fn responses_image(image: &ImagePart) -> Value {
    let mut item = json!({ "type": "input_image", "image_url": image_uri(image) });
    if let Some(detail) = &image.detail {
        item["detail"] = Value::String(detail.clone());
    }
    item
}

pub(super) fn claude_image(image: &ImagePart) -> Value {
    let source = match &image.source {
        ImageSource::Base64 { media_type, data } => {
            json!({ "type": "base64", "media_type": media_type, "data": data })
        }
        ImageSource::Url(url) => json!({ "type": "url", "url": url }),
    };
    json!({ "type": "image", "source": source })
}

/// Content for a message that may hold images: the plain text string when it
/// has none (byte for byte as before images existed), else a block array in
/// the original order.
pub(super) fn content_value(
    msg: &NormalizedMessage,
    text_type: &str,
    image: ImageRenderer,
) -> Value {
    if !msg.has_images() {
        return Value::String(msg.text());
    }
    let blocks = msg
        .content
        .iter()
        .map(|part| match part {
            ContentPart::Text(text) => json!({ "type": text_type, "text": text }),
            ContentPart::Image(img) => image(img),
        })
        .collect();
    Value::Array(blocks)
}

/// Assistant text once its images moved out. An image-only turn with no tool
/// calls gets a placeholder, since providers reject empty assistant text.
pub(super) fn assistant_text(msg: &NormalizedMessage) -> String {
    let text = msg.text();
    if text.is_empty() && msg.has_images() && msg.tool_calls.is_empty() {
        return MOVED_PLACEHOLDER.to_owned();
    }
    text
}

pub(super) fn tool_marker(msg: &NormalizedMessage) -> String {
    let id = msg.tool_call_id.as_deref().unwrap_or("call_0");
    format!("[image from tool call {id}]")
}

/// Appends `marker` as a text block, then every image of `msg`, to `out`.
pub(super) fn push_moved(
    out: &mut Vec<Value>,
    marker: &str,
    msg: &NormalizedMessage,
    text_type: &str,
    image: ImageRenderer,
) {
    out.push(json!({ "type": text_type, "text": marker }));
    for part in &msg.content {
        if let ContentPart::Image(img) = part {
            out.push(image(img));
        }
    }
}

/// The synthetic `user` message that carries moved images.
pub(super) fn moved_user_message(blocks: Vec<Value>) -> Value {
    json!({ "role": "user", "content": blocks })
}

/// Puts moved blocks at the start of an existing `user` message. Leading
/// `tool_result` blocks stay first, since Claude requires them right after the
/// `tool_use` turn.
pub(super) fn merge_into_claude_user(message: &mut Value, moved: Vec<Value>) {
    let mut blocks = match message["content"].take() {
        Value::Array(blocks) => blocks,
        Value::String(text) if text.is_empty() => Vec::new(),
        Value::String(text) => vec![json!({ "type": "text", "text": text })],
        _ => Vec::new(),
    };
    let at = blocks
        .iter()
        .take_while(|block| block["type"] == "tool_result")
        .count();
    blocks.splice(at..at, moved);
    message["content"] = Value::Array(blocks);
}
