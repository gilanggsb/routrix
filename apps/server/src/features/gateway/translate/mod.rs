mod request_parse;
mod request_parse_helpers;
mod request_render;
mod response;
mod response_from_openai;
mod sse_from_claude;
mod sse_from_responses;
mod sse_from_upstream;
mod sse_to_client;
#[cfg(test)]
mod tests;
mod tool_schema_debug;
mod usage;

pub(super) use tool_schema_debug::SseToolArgsTraceAccumulator;
pub use usage::{extract_sse_usage_tokens, extract_usage_tokens, extract_usage_tokens_with_cached};

use serde_json::Value;

use crate::stream::{SseFrame, StreamError, aggregate_openai_sse_to_json};

use response::response_to_openai;
use response_from_openai::openai_to_response;
use sse_from_claude::claude_sse_to_openai;
use sse_from_responses::responses_sse_to_openai;
pub use sse_to_client::render_json_as_sse_frames;
use sse_to_client::{finish_frames_for, openai_sse_to_claude, openai_sse_to_responses};

pub(super) fn parse_request(
    from: FormatLabel,
    body: &Value,
) -> Result<NormalizedChatRequest, TranslationError> {
    request_parse::parse_request(from, body)
}

pub(crate) fn render_request(to: FormatLabel, req: &NormalizedChatRequest) -> Value {
    request_render::render_request(to, req)
}

pub(super) fn maybe_emit_request_trace(
    from: FormatLabel,
    to: FormatLabel,
    inbound: &Value,
    normalized: &NormalizedChatRequest,
    outbound: &Value,
) {
    tool_schema_debug::maybe_emit_request_trace(from, to, inbound, normalized, outbound);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormatLabel {
    OpenAi,
    Claude,
    OpenAiResponses,
}

impl FormatLabel {
    pub fn from_provider(provider: &str) -> Self {
        let lower = provider.trim().to_ascii_lowercase();
        if lower == "claude" || lower == "anthropic" || lower.starts_with("anthropic-compatible") {
            Self::Claude
        } else if lower == "openai-responses"
            || lower == "codex"
            || lower == "responses"
            || lower.starts_with("openai-responses")
        {
            Self::OpenAiResponses
        } else {
            Self::OpenAi
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TranslationError {
    InvalidPayload,
    UnsupportedFormat,
}

#[derive(Debug, Clone, PartialEq)]
pub struct NormalizedChatRequest {
    pub model: String,
    pub system: Option<String>,
    pub messages: Vec<NormalizedMessage>,
    pub tools: Vec<NormalizedTool>,
    pub stream: bool,
    pub temperature: Option<f64>,
    pub max_tokens: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NormalizedMessage {
    pub role: String,
    pub content: String,
    pub reasoning_content: Option<String>,
    pub tool_calls: Vec<NormalizedToolCall>,
    pub tool_call_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NormalizedToolCall {
    pub id: String,
    pub name: String,
    pub arguments: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct NormalizedTool {
    pub name: String,
    pub description: Option<String>,
    pub parameters: Value,
    pub strict: Option<bool>,
}

#[derive(Debug, Default)]
pub struct StreamTranslatorState {
    pub response_id: Option<String>,
    pub model: Option<String>,
    pub input_tokens: i64,
    pub cached_tokens: i64,
    pub started: bool,
    pub sent_done: bool,
    pub tool_ids_by_index: Vec<(usize, String, String)>,
    claude_blocks: sse_to_client::ClaudeBlocks,
    responses_items: sse_to_client::ResponsesItems,
}

impl StreamTranslatorState {
    /// A fresh state whose warn logs carry the gateway request id.
    pub fn for_request(request_id: &str) -> Self {
        Self {
            claude_blocks: sse_to_client::ClaudeBlocks::with_request_id(request_id),
            responses_items: sse_to_client::ResponsesItems::with_request_id(request_id),
            ..Self::default()
        }
    }
}

pub fn translate_request(
    from: FormatLabel,
    to: FormatLabel,
    body: &Value,
) -> Result<Value, TranslationError> {
    let normalized = parse_request(from, body)?;
    let rendered = render_request(to, &normalized);
    tool_schema_debug::maybe_emit_request_trace(from, to, body, &normalized, &rendered);
    Ok(rendered)
}

pub fn translate_response(
    from: FormatLabel,
    to: FormatLabel,
    body: &Value,
) -> Result<Value, TranslationError> {
    let openai = response_to_openai(from, body)?;
    let rendered = openai_to_response(to, &openai);
    tool_schema_debug::maybe_emit_response_trace(from, to, body, &rendered);
    Ok(rendered)
}

pub fn translate_sse_event(
    from: FormatLabel,
    to: FormatLabel,
    frame: &SseFrame,
    state: &mut StreamTranslatorState,
) -> Vec<SseFrame> {
    if from == to {
        return vec![frame.clone()];
    }
    if frame.is_done() {
        if state.sent_done {
            return Vec::new();
        }
        state.sent_done = true;
        return finish_frames_for(to, state);
    }

    let openai_frames = match from {
        FormatLabel::OpenAi => vec![frame.clone()],
        FormatLabel::Claude => claude_sse_to_openai(frame, state),
        FormatLabel::OpenAiResponses => responses_sse_to_openai(frame, state),
    };

    match to {
        FormatLabel::OpenAi => openai_frames,
        FormatLabel::Claude => openai_frames
            .iter()
            .flat_map(|oa| openai_sse_to_claude(oa, state))
            .collect(),
        FormatLabel::OpenAiResponses => openai_frames
            .iter()
            .flat_map(|oa| openai_sse_to_responses(oa, state))
            .collect(),
    }
}

pub fn aggregate_sse_to_client_json(
    provider_fmt: FormatLabel,
    client_fmt: FormatLabel,
    frames: &[SseFrame],
) -> Result<Value, StreamError> {
    let openai_json = if provider_fmt == FormatLabel::OpenAi {
        aggregate_openai_sse_to_json(frames)?
    } else {
        let mut state = StreamTranslatorState::default();
        let mut openai_frames = Vec::new();
        let mut trace =
            SseToolArgsTraceAccumulator::new_if_enabled(provider_fmt, FormatLabel::OpenAi);
        for frame in frames {
            if let Some(acc) = trace.as_mut() {
                acc.observe_before(frame);
            }
            let translated =
                translate_sse_event(provider_fmt, FormatLabel::OpenAi, frame, &mut state);
            if let Some(acc) = trace.as_mut() {
                for out_frame in &translated {
                    acc.observe_after(out_frame);
                }
            }
            openai_frames.extend(translated);
        }
        if let Some(acc) = trace {
            acc.finish_and_emit();
        }
        aggregate_openai_sse_to_json(&openai_frames)?
    };
    translate_response(FormatLabel::OpenAi, client_fmt, &openai_json)
        .map_err(|_| StreamError::InvalidJson)
}
