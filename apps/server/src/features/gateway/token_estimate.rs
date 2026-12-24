use serde_json::Value;

/// Fixed estimate for one image, whatever its size (common provider ballpark).
const TOKENS_PER_IMAGE: usize = 1_000;

/// Estimated input tokens of a request body: raw body chars / 4, where the payload of each
/// image (base64 data or URL) is left out and replaced by a fixed `TOKENS_PER_IMAGE`.
/// A body with no image counts exactly as the raw body always did.
pub(super) fn estimate_input_tokens(bytes: &[u8], body: &Value) -> usize {
    let raw_chars = std::str::from_utf8(bytes)
        .map(|s| s.chars().count())
        .unwrap_or(bytes.len());
    let mut images = ImageTally::default();
    images.scan(body);
    raw_chars.saturating_sub(images.payload_chars).div_ceil(4) + images.count * TOKENS_PER_IMAGE
}

#[derive(Default)]
struct ImageTally {
    count: usize,
    payload_chars: usize,
}

impl ImageTally {
    fn scan(&mut self, value: &Value) {
        match value {
            Value::Array(items) => items.iter().for_each(|item| self.scan(item)),
            Value::Object(map) => {
                if let Some(payload) = image_payload(map) {
                    self.count += 1;
                    self.payload_chars += payload.chars().count();
                } else {
                    map.values().for_each(|item| self.scan(item));
                }
            }
            _ => {}
        }
    }
}

/// The data or URL string of an image block in any of the three input shapes, or `None`
/// when the object is not an image block.
fn image_payload(block: &serde_json::Map<String, Value>) -> Option<&str> {
    let source = match block.get("type")?.as_str()? {
        // Claude: `source` holds `data` (base64) or `url`.
        "image" => block.get("source")?,
        // Chat: `image_url` is `{url}`. Responses: `image_url` is the string itself.
        "image_url" | "input_image" => block.get("image_url")?,
        _ => return None,
    };
    match source {
        Value::String(url) => Some(url),
        Value::Object(inner) => inner
            .get("data")
            .or_else(|| inner.get("url"))
            .and_then(Value::as_str),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn estimate(body: &Value) -> usize {
        estimate_input_tokens(body.to_string().as_bytes(), body)
    }

    #[test]
    fn count_tokens_ignores_base64() {
        let small = json!({"messages": [{"role": "user", "content": [
            {"type": "text", "text": "hi"},
            {"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": "AAAA"}},
        ]}]});
        let big_data = "A".repeat(400_000);
        let big = json!({"messages": [{"role": "user", "content": [
            {"type": "text", "text": "hi"},
            {"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": big_data}},
        ]}]});
        assert_eq!(estimate(&small), estimate(&big));
        assert!(estimate(&big) >= TOKENS_PER_IMAGE);
        assert!(estimate(&big) < TOKENS_PER_IMAGE + 100);
    }

    #[test]
    fn count_tokens_adds_fixed_cost_per_image_in_every_shape() {
        let text_only = json!({"messages": [{"role": "user", "content": "hi"}]});
        let chat = json!({"messages": [{"role": "user", "content": [
            {"type": "image_url", "image_url": {"url": "data:image/png;base64,AAAA"}},
            {"type": "image_url", "image_url": {"url": "https://example.com/a.png"}},
        ]}]});
        let responses = json!({"input": [{"role": "user", "content": [
            {"type": "input_image", "image_url": "data:image/png;base64,AAAA"},
        ]}]});
        assert!(estimate(&chat) >= 2 * TOKENS_PER_IMAGE);
        assert!(estimate(&chat) < 2 * TOKENS_PER_IMAGE + 100);
        assert!(estimate(&responses) >= TOKENS_PER_IMAGE);
        assert!(estimate(&responses) < TOKENS_PER_IMAGE + 100);
        assert!(estimate(&text_only) < 100);
    }

    #[test]
    fn count_tokens_without_images_is_raw_chars_over_four() {
        let body = json!({"messages": [{"role": "user", "content": "hello world"}]});
        let raw = body.to_string();
        assert_eq!(estimate(&body), raw.chars().count().div_ceil(4));
    }
}
