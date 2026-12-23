//! Why a relayed stream failed, and how each client protocol is told.

use serde_json::json;

use crate::stream::SseFrame;

use super::{FormatLabel, StreamTranslatorState};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StreamFailure {
    IdleTimeout,
    UpstreamDisconnected,
    ResponseTooLarge,
    UpstreamError,
    InvalidStream,
}

impl StreamFailure {
    /// Status recorded in usage, logs and monitoring.
    pub(crate) fn status(self) -> i64 {
        match self {
            Self::IdleTimeout => 504,
            _ => 502,
        }
    }

    pub(crate) fn code(self) -> &'static str {
        match self {
            Self::IdleTimeout => "idle_timeout",
            Self::UpstreamDisconnected => "upstream_disconnected",
            Self::ResponseTooLarge => "response_too_large",
            Self::UpstreamError => "upstream_error",
            Self::InvalidStream => "invalid_stream",
        }
    }

    /// Generic on purpose: upstream text and URLs must not reach the client.
    fn message(self) -> &'static str {
        match self {
            Self::IdleTimeout => "upstream stopped sending data",
            Self::UpstreamDisconnected => "upstream closed the stream before it finished",
            Self::ResponseTooLarge => "upstream response is too large",
            Self::UpstreamError => "upstream reported an error",
            Self::InvalidStream => "upstream sent an invalid response",
        }
    }
}

/// The single error frame for `client`. OpenAI clients also need `[DONE]` after it.
pub(crate) fn error_frame(
    client: FormatLabel,
    failure: StreamFailure,
    state: &StreamTranslatorState,
) -> SseFrame {
    let (code, message) = (failure.code(), failure.message());
    let (event, data) = match client {
        FormatLabel::OpenAi => (
            None,
            json!({ "error": { "message": message, "type": "api_error", "code": code } }),
        ),
        FormatLabel::Claude => (
            Some("error"),
            json!({
                "type": "error",
                "error": { "type": "api_error", "message": message, "code": code }
            }),
        ),
        FormatLabel::OpenAiResponses => (
            Some("response.failed"),
            json!({
                "type": "response.failed",
                "response": {
                    "id": state.response_id.as_deref().unwrap_or("resp_stream"),
                    "object": "response",
                    "status": "failed",
                    "error": { "code": code, "message": message }
                }
            }),
        ),
    };
    SseFrame {
        event: event.map(str::to_owned),
        data: data.to_string(),
        id: None,
        retry: None,
    }
}
