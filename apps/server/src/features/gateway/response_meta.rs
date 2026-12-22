//! The `response` object of a request detail: metadata only, never body text or headers.

use std::time::Instant;

use serde_json::{Value, json};

use super::executor_io::elapsed_ms;

/// Builds `data.response`. `tokens` is (prompt, completion, cached); all zero means the
/// upstream sent no usage, so it is stored as null.
pub(super) fn response_detail(
    status: u16,
    stream: bool,
    finish_reason: Option<&str>,
    tokens: (i64, i64, i64),
    started: Instant,
    first_byte_ms: Option<u64>,
) -> Value {
    let (prompt, completion, cached) = tokens;
    let usage = (tokens != (0, 0, 0))
        .then(|| json!({ "prompt": prompt, "completion": completion, "cached": cached }));
    json!({
        "status": status,
        "stream": stream,
        "finishReason": finish_reason,
        "usage": usage,
        "latencyMs": elapsed_ms(started),
        "firstByteMs": first_byte_ms,
    })
}

/// Reads the finish reason from a client-format body or stream frame: OpenAI
/// `finish_reason`, Claude `stop_reason`, Responses incomplete reason or `status`.
/// Returns None when the value has none (for example a mid-stream chunk).
pub(super) fn finish_reason(value: &Value) -> Option<String> {
    let pick = |path: &str| {
        value
            .pointer(path)
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty() && !matches!(*s, "in_progress" | "queued"))
            .map(str::to_owned)
    };
    [
        "/choices/0/finish_reason",
        "/stop_reason",
        "/delta/stop_reason",
        "/incomplete_details/reason",
        "/response/incomplete_details/reason",
        "/status",
        "/response/status",
    ]
    .into_iter()
    .find_map(pick)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_each_format_and_skips_unfinished_chunks() {
        let f = |v: Value| finish_reason(&v);
        assert_eq!(
            f(json!({"choices":[{"finish_reason":"stop"}]})).as_deref(),
            Some("stop")
        );
        assert_eq!(f(json!({"choices":[{"finish_reason":null}]})), None);
        assert_eq!(
            f(json!({"stop_reason":"end_turn"})).as_deref(),
            Some("end_turn")
        );
        assert_eq!(
            f(json!({"delta":{"stop_reason":"max_tokens"}})).as_deref(),
            Some("max_tokens")
        );
        assert_eq!(
            f(json!({"response":{"status":"incomplete","incomplete_details":{"reason":"max_output_tokens"}}}))
                .as_deref(),
            Some("max_output_tokens")
        );
        assert_eq!(
            f(json!({"status":"completed"})).as_deref(),
            Some("completed")
        );
        assert_eq!(f(json!({"response":{"status":"in_progress"}})), None);
    }

    #[test]
    fn usage_is_null_when_all_zero() {
        let none = response_detail(200, false, None, (0, 0, 0), Instant::now(), None);
        assert!(none["usage"].is_null() && none["finishReason"].is_null());
        let some = response_detail(200, true, Some("stop"), (3, 7, 1), Instant::now(), Some(5));
        assert_eq!(some["usage"]["completion"], 7);
        assert_eq!(some["firstByteMs"], 5);
    }
}
