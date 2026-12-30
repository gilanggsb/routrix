use serde_json::Value;

use super::FormatLabel;

pub fn extract_sse_usage_tokens(format: FormatLabel, frame_json: &Value) -> (i64, i64, i64) {
    let usage_holder = match format {
        FormatLabel::Claude if frame_json.get("usage").is_none() => frame_json.get("message"),
        FormatLabel::OpenAiResponses if frame_json.get("usage").is_none() => {
            frame_json.get("response")
        }
        _ => Some(frame_json),
    };
    usage_holder.map_or((0, 0, 0), |v| extract_usage_tokens_with_cached(format, v))
}

pub fn extract_usage_tokens(format: FormatLabel, response_json: &Value) -> (i64, i64) {
    let (prompt, completion, _) = extract_usage_tokens_with_cached(format, response_json);
    (prompt, completion)
}

pub fn extract_usage_tokens_with_cached(
    format: FormatLabel,
    response_json: &Value,
) -> (i64, i64, i64) {
    let Some(usage) = response_json.get("usage").and_then(Value::as_object) else {
        return (0, 0, 0);
    };
    let (input_key, output_key, cached) = match format {
        FormatLabel::OpenAi => (
            "prompt_tokens",
            "completion_tokens",
            nested_count(usage, "prompt_tokens_details", "cached_tokens"),
        ),
        FormatLabel::Claude => (
            "input_tokens",
            "output_tokens",
            count(usage, "cache_read_input_tokens"),
        ),
        FormatLabel::OpenAiResponses => (
            "input_tokens",
            "output_tokens",
            nested_count(usage, "input_tokens_details", "cached_tokens"),
        ),
    };
    (count(usage, input_key), count(usage, output_key), cached)
}

/// A token count under `key`, 0 when missing, not an integer, or negative.
fn count(usage: &serde_json::Map<String, Value>, key: &str) -> i64 {
    usage.get(key).and_then(Value::as_i64).unwrap_or(0).max(0)
}

/// A token count under `usage[parent][key]`, with the same fallback as `count`.
fn nested_count(usage: &serde_json::Map<String, Value>, parent: &str, key: &str) -> i64 {
    usage
        .get(parent)
        .and_then(|d| d.get(key))
        .and_then(Value::as_i64)
        .unwrap_or(0)
        .max(0)
}
