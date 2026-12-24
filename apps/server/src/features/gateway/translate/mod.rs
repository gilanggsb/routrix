mod error_frames;
mod request_parse;
mod request_parse_helpers;
mod request_render;
mod request_render_image;
mod response;
mod response_from_openai;
mod responses_item;
mod sse_from_claude;
mod sse_from_responses;
mod sse_from_upstream;
mod sse_to_claude;
mod sse_to_client;
mod sse_to_common;
mod sse_to_responses;
#[cfg(test)]
mod tests;
mod tool_schema_debug;
mod usage;

pub(super) use error_frames::{StreamFailure, error_frame};
pub(super) use sse_from_upstream::done_frame;
pub(super) use tool_schema_debug::SseToolArgsTraceAccumulator;
pub use usage::{extract_sse_usage_tokens, extract_usage_tokens, extract_usage_tokens_with_cached};

use serde_json::Value;

use crate::stream::{SseFrame, StreamError, aggregate_openai_sse_to_json};

use response::response_to_openai;
use response_from_openai::openai_to_response;
use sse_from_claude::claude_sse_to_openai;
use sse_from_responses::responses_sse_to_openai;
use sse_to_claude::ClaudeStream;
use sse_to_client::finish_frames_for;
pub use sse_to_client::render_json_as_sse_frames;
use sse_to_responses::ResponsesStream;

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
    pub content: Vec<ContentPart>,
    pub reasoning_content: Option<String>,
    pub tool_calls: Vec<NormalizedToolCall>,
    pub tool_call_id: Option<String>,
}

impl NormalizedMessage {
    /// The text parts joined in order; images contribute nothing.
    pub fn text(&self) -> String {
        self.content
            .iter()
            .filter_map(|part| match part {
                ContentPart::Text(text) => Some(text.as_str()),
                ContentPart::Image(_) => None,
            })
            .collect()
    }

    pub fn has_images(&self) -> bool {
        self.content
            .iter()
            .any(|part| matches!(part, ContentPart::Image(_)))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ContentPart {
    Text(String),
    Image(ImagePart),
}

impl ContentPart {
    /// A single text part, or no parts at all for empty text.
    pub fn from_text(text: String) -> Vec<ContentPart> {
        if text.is_empty() {
            Vec::new()
        } else {
            vec![ContentPart::Text(text)]
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImagePart {
    pub source: ImageSource,
    pub detail: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImageSource {
    Base64 { media_type: String, data: String },
    Url(String),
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
    pub sent_done: bool,
    pub tool_calls: Vec<UpstreamToolCall>,
    claude: ClaudeStream,
    responses: ResponsesStream,
}

impl StreamTranslatorState {
    /// A fresh state whose warn logs carry the gateway request id.
    pub fn for_request(request_id: &str) -> Self {
        Self {
            claude: ClaudeStream::for_request(request_id),
            responses: ResponsesStream::for_request(request_id),
            ..Self::default()
        }
    }

    /// The `[DONE]` an upstream left out when it ended after its finish reason.
    pub(super) fn missing_done_frame(&self) -> Option<SseFrame> {
        (self.claude.awaits_end() || self.responses.awaits_end()).then(done_frame)
    }

    /// The stream had to hold back more than it may.
    pub(super) fn exceeded(&self) -> bool {
        self.claude.exceeded || self.responses.exceeded
    }

    #[cfg(test)]
    pub(super) fn limit_held_bytes(&mut self, limit: usize) {
        self.claude.held_limit = Some(limit);
        self.responses.held_limit = Some(limit);
    }

    /// A later failure frame must name the response the client was told about.
    fn keep_response_id(&mut self) {
        if let Some(id) = self.responses.response_id() {
            self.response_id = Some(id.to_owned());
        }
    }
}

/// A tool call read from a non-Chat upstream. Its position in
/// `StreamTranslatorState::tool_calls` is the Chat `index`.
#[derive(Debug, Default)]
pub struct UpstreamToolCall {
    pub upstream_index: usize,
    pub arguments_sent: usize,
    /// Claude `input` from the block start, held until no delta replaces it.
    pub start_input: Option<String>,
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
        let out = finish_frames_for(to, state);
        state.keep_response_id();
        return out;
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
            .flat_map(|oa| state.claude.write(oa))
            .collect(),
        FormatLabel::OpenAiResponses => {
            let out = openai_frames
                .iter()
                .flat_map(|oa| state.responses.write(oa))
                .collect();
            state.keep_response_id();
            out
        }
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
