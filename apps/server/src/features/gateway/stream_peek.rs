//! Holds an upstream stream back until it shows whether it will answer, so the
//! client can still be served by the next candidate.

use std::collections::VecDeque;

use axum::http::{HeaderMap, header::CONTENT_TYPE};
use bytes::Bytes;
use serde_json::Value;
use tokio::time::{Instant, timeout_at};

use crate::{
    outbound::{OutboundByteStream, OutboundError},
    stream::{SseFrame, SseLineParser, StreamError, StreamLimits},
};

use super::{
    monitoring::{has_content, is_upstream_failure},
    streaming::{is_upstream_terminal, read_json_body},
    translate::{FormatLabel, StreamFailure},
};

/// Upstream items read while holding the stream, for the relay to send first.
#[derive(Debug, Default)]
pub(super) struct Replay {
    items: VecDeque<Result<Bytes, OutboundError>>,
    first_byte_at: Option<std::time::Instant>,
}

impl Replay {
    fn push_back(&mut self, item: Result<Bytes, OutboundError>) {
        if item.is_ok() {
            self.first_byte_at
                .get_or_insert_with(std::time::Instant::now);
        }
        self.items.push_back(item);
    }

    pub(super) fn pop_front(&mut self) -> Option<Result<Bytes, OutboundError>> {
        self.items.pop_front()
    }

    /// Milliseconds from `started` to the first upstream byte that was held.
    pub(super) fn first_byte_ms(&self, started: std::time::Instant) -> Option<u64> {
        let waited = self.first_byte_at?.saturating_duration_since(started);
        Some(u64::try_from(waited.as_millis()).unwrap_or(u64::MAX))
    }
}

const REPORTED_ERROR: &str = "upstream reported an error in a successful response";
const UNREADABLE: &str = "upstream stream could not be read";
const NO_CONTENT: &str = "upstream stream ended before any content";

pub(super) fn is_event_stream(headers: &HeaderMap) -> bool {
    headers
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.to_ascii_lowercase().contains("text/event-stream"))
}

/// Reads `stream` until its first content or its normal finish. `Ok` means relay
/// it, also when the time or size limit is reached first. `Err` says why this
/// upstream gives no answer; nothing has reached the client then.
pub(super) async fn peek_stream(
    stream: &mut OutboundByteStream,
    upstream_format: FormatLabel,
    client_format: FormatLabel,
    limits: StreamLimits,
) -> Result<Replay, &'static str> {
    let deadline = Instant::now() + limits.first_content_timeout;
    let is_sse = is_event_stream(&stream.headers);
    let mut parser = SseLineParser::with_max_event_bytes(limits.max_event_bytes);
    let mut replay = Replay::default();
    let mut json_body = Vec::new();
    let mut read = 0usize;
    loop {
        let Ok(next) = timeout_at(deadline, stream.rx.recv()).await else {
            return Ok(replay);
        };
        let Some(item) = next else {
            break;
        };
        let chunk = match &item {
            Ok(chunk) => chunk.clone(),
            // The total size limit is the relay's to report.
            Err(OutboundError::ResponseTooLarge) => {
                replay.push_back(item);
                return Ok(replay);
            }
            Err(_) => return Err(NO_CONTENT),
        };
        replay.push_back(item);
        read = read.saturating_add(chunk.len());
        if is_sse {
            match parser.feed(&chunk) {
                Ok(frames) => {
                    if let Some(verdict) = judge(upstream_format, &frames) {
                        return verdict.map(|()| replay);
                    }
                }
                Err(StreamError::EventTooLarge) => return Ok(replay),
                Err(_) => return Err(UNREADABLE),
            }
        } else {
            json_body.extend_from_slice(&chunk);
        }
        if read > limits.max_event_bytes {
            return Ok(replay);
        }
    }
    if is_sse {
        let tail = parser.finish().map_err(|_| UNREADABLE)?;
        return judge(upstream_format, &tail)
            .unwrap_or(Err(NO_CONTENT))
            .map(|()| replay);
    }
    match read_json_body(upstream_format, client_format, &json_body) {
        Ok(_) => Ok(replay),
        Err(StreamFailure::UpstreamError) => Err(REPORTED_ERROR),
        Err(_) => Err(UNREADABLE),
    }
}

/// What the first decisive frame says, in upstream order: `Ok` for content or a
/// finished answer, `Err` for an error.
fn judge(format: FormatLabel, frames: &[SseFrame]) -> Option<Result<(), &'static str>> {
    frames.iter().find_map(|frame| {
        let value = serde_json::from_str::<Value>(&frame.data).ok();
        let event = frame.event.as_deref();
        if is_upstream_failure(format, event, value.as_ref()) {
            return Some(Err(REPORTED_ERROR));
        }
        let answered = value
            .as_ref()
            .is_some_and(|value| has_content(format, event, value))
            || is_upstream_terminal(format, frame);
        answered.then_some(Ok(()))
    })
}

#[cfg(test)]
mod tests {
    use axum::http::{HeaderValue, StatusCode};
    use tokio::sync::mpsc;

    use super::*;

    const ALL: [FormatLabel; 3] = [
        FormatLabel::OpenAi,
        FormatLabel::Claude,
        FormatLabel::OpenAiResponses,
    ];

    /// An error event, a content event and a finishing event of `format`.
    fn events(format: FormatLabel) -> [&'static str; 3] {
        match format {
            FormatLabel::OpenAi => [
                "data: {\"error\":{\"message\":\"x\"}}\n\n",
                "data: {\"choices\":[{\"delta\":{\"reasoning_content\":\"hm\"}}]}\n\n",
                "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n",
            ],
            FormatLabel::Claude => [
                "event: error\ndata: {\"type\":\"error\",\"error\":{\"message\":\"x\"}}\n\n",
                "event: content_block_delta\ndata: {\"delta\":{\"partial_json\":\"{\"}}\n\n",
                "event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n",
            ],
            FormatLabel::OpenAiResponses => [
                "event: response.failed\ndata: {\"type\":\"response.failed\"}\n\n",
                "event: response.function_call_arguments.delta\ndata: {\"delta\":\"{\"}\n\n",
                "event: response.completed\ndata: {\"type\":\"response.completed\"}\n\n",
            ],
        }
    }

    /// Peeks a closed stream holding `items`.
    async fn peek(
        format: FormatLabel,
        items: Vec<Result<Bytes, OutboundError>>,
    ) -> Result<Replay, &'static str> {
        let (tx, rx) = mpsc::channel(64);
        for item in items {
            tx.send(item).await.unwrap();
        }
        drop(tx);
        let mut headers = HeaderMap::new();
        headers.insert(CONTENT_TYPE, HeaderValue::from_static("text/event-stream"));
        let mut stream = OutboundByteStream {
            status: StatusCode::OK,
            headers,
            final_url: String::new(),
            rx,
            cleanup: None,
            cleanup_owner: None,
        };
        peek_stream(&mut stream, format, format, StreamLimits::default()).await
    }

    /// `text` in pieces of 5 bytes.
    fn pieces(text: &str) -> Vec<Result<Bytes, OutboundError>> {
        text.as_bytes()
            .chunks(5)
            .map(|piece| Ok(Bytes::copy_from_slice(piece)))
            .collect()
    }

    #[tokio::test]
    async fn every_upstream_format_is_judged_by_its_first_decisive_event() {
        for format in ALL {
            let [error, content, finish] = events(format);
            for (text, expected) in [
                (error.to_owned(), Some(REPORTED_ERROR)),
                (format!("{error}{content}"), Some(REPORTED_ERROR)),
                (": ping\n\n".to_owned(), Some(NO_CONTENT)),
                (content.to_owned(), None),
                (format!("{content}{error}"), None),
                (finish.to_owned(), None),
                // No blank line before the upstream closed.
                (error.trim_end().to_owned(), Some(REPORTED_ERROR)),
                (content.trim_end().to_owned(), None),
            ] {
                let result = peek(format, pieces(&text)).await;
                assert_eq!(result.err(), expected, "{format:?}: {text}");
            }
        }
    }

    #[tokio::test]
    async fn replay_holds_exactly_what_was_read() {
        let [_, content, _] = events(FormatLabel::OpenAi);
        let items = pieces(content);
        let mut sent = items.clone();
        sent.extend(pieces("data: unread\n\n"));
        let replay = peek(FormatLabel::OpenAi, sent).await.unwrap();
        assert_eq!(Vec::from(replay.items), items);
    }

    #[tokio::test]
    async fn transport_errors_before_content() {
        for (error, moves_on) in [
            (OutboundError::HttpFailed, true),
            (OutboundError::Timeout, true),
            (OutboundError::ResponseTooLarge, false),
        ] {
            let result = peek(FormatLabel::OpenAi, vec![Err(error.clone())]).await;
            match result {
                Ok(replay) => assert_eq!(Vec::from(replay.items), [Err(error)]),
                Err(_) => assert!(moves_on, "{error:?}"),
            }
        }
    }
}
