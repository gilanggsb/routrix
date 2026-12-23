//! Project upstream usage and client-facing content without retaining either payload.

use serde_json::Value;

use super::translate::FormatLabel;

pub(super) fn output_tokens(format: FormatLabel, value: &Value) -> Option<u64> {
    let field = match format {
        FormatLabel::OpenAi => "completion_tokens",
        FormatLabel::Claude | FormatLabel::OpenAiResponses => "output_tokens",
    };
    let usage = value.get("usage").or_else(|| match format {
        FormatLabel::OpenAi => None,
        FormatLabel::Claude => value.pointer("/message/usage"),
        FormatLabel::OpenAiResponses => value.pointer("/response/usage"),
    })?;
    usage.get(field)?.as_u64()
}

pub(super) fn is_upstream_failure(
    format: FormatLabel,
    event: Option<&str>,
    value: Option<&Value>,
) -> bool {
    let kind = value
        .and_then(|json| json.get("type"))
        .and_then(Value::as_str);
    event == Some("error")
        || kind == Some("error")
        || value
            .and_then(|json| json.get("error"))
            .is_some_and(|error| !error.is_null())
        || (format == FormatLabel::OpenAiResponses
            && (event == Some("response.failed") || kind == Some("response.failed")))
}

pub(super) fn has_content(format: FormatLabel, event: Option<&str>, value: &Value) -> bool {
    let kind = event.or_else(|| value.get("type").and_then(Value::as_str));
    match format {
        FormatLabel::OpenAi => value
            .get("choices")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|choice| choice.get("delta"))
            .any(openai_delta),
        FormatLabel::Claude => match kind {
            Some("content_block_delta") => ["text", "thinking", "partial_json"]
                .iter()
                .any(|key| nonempty(value.get("delta").and_then(|delta| delta.get(key)))),
            Some("content_block_start") => ["text", "thinking"]
                .iter()
                .any(|key| nonempty(value.get("content_block").and_then(|block| block.get(key)))),
            _ => false,
        },
        FormatLabel::OpenAiResponses => {
            matches!(
                kind,
                Some(
                    "response.output_text.delta"
                        | "response.function_call_arguments.delta"
                        | "response.refusal.delta"
                        | "response.reasoning_summary_text.delta"
                )
            ) && nonempty(value.get("delta"))
        }
    }
}

fn openai_delta(delta: &Value) -> bool {
    ["content", "reasoning_content", "refusal"]
        .iter()
        .any(|key| nonempty(delta.get(key)))
        || nonempty(delta.pointer("/function_call/arguments"))
        || delta
            .get("tool_calls")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .any(|tool| nonempty(tool.pointer("/function/arguments")))
}

fn nonempty(value: Option<&Value>) -> bool {
    value
        .and_then(Value::as_str)
        .is_some_and(|text| !text.is_empty())
}
