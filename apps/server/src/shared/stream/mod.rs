//! Bounded UTF-8-safe SSE frame parser and OpenAI SSE response aggregator.

mod aggregate;
#[cfg(test)]
mod tests;

use std::time::Duration;

use crate::shared::outbound::{OutboundByteStream, OutboundError};

pub use aggregate::aggregate_openai_sse_to_json;

pub const DEFAULT_MAX_EVENT_BYTES: usize = 16 * 1024 * 1024;

/// Limits for gateway calls to upstream providers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StreamLimits {
    /// Time to wait for the upstream response headers.
    pub handshake_timeout: Duration,
    /// Longest silence between two upstream chunks.
    pub idle_timeout: Duration,
    /// Largest single SSE event.
    pub max_event_bytes: usize,
    /// Total size of a relayed stream; `None` is unlimited.
    pub max_total_bytes: Option<usize>,
    /// Longest a stream is held back, waiting for its first content, while
    /// another candidate remains.
    pub first_content_timeout: Duration,
}

impl Default for StreamLimits {
    fn default() -> Self {
        Self {
            handshake_timeout: Duration::from_secs(60),
            idle_timeout: Duration::from_secs(120),
            max_event_bytes: DEFAULT_MAX_EVENT_BYTES,
            max_total_bytes: None,
            first_content_timeout: Duration::from_secs(10),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamError {
    InvalidUtf8,
    InvalidJson,
    EventTooLarge,
    Transport(OutboundError),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SseFrame {
    pub event: Option<String>,
    pub data: String,
    pub id: Option<String>,
    pub retry: Option<u64>,
}

impl SseFrame {
    pub fn is_done(&self) -> bool {
        self.data.trim() == "[DONE]"
    }

    pub fn to_sse_bytes(&self) -> Vec<u8> {
        let mut out = String::new();
        if let Some(event) = &self.event {
            out.push_str("event: ");
            out.push_str(event);
            out.push('\n');
        }
        if let Some(id) = &self.id {
            out.push_str("id: ");
            out.push_str(id);
            out.push('\n');
        }
        if let Some(retry) = self.retry {
            out.push_str(&format!("retry: {retry}\n"));
        }
        for line in self.data.split('\n') {
            out.push_str("data: ");
            out.push_str(line);
            out.push('\n');
        }
        out.push('\n');
        out.into_bytes()
    }
}

/// One SSE comment line (`: text`) with the blank line after it. Clients ignore it. A
/// newline in `text` would end the comment early, so it is replaced by a space.
pub fn sse_comment_bytes(text: &str) -> Vec<u8> {
    let text = text.replace(['\r', '\n'], " ");
    format!(": {text}\n\n").into_bytes()
}

#[derive(Debug)]
pub struct SseLineParser {
    /// Cap on the bytes buffered for the event being parsed.
    max_event_bytes: usize,
    pending_utf8: Vec<u8>,
    line_buf: String,
    pending_cr: bool,
    cur_event: Option<String>,
    /// `data` lines, each followed by `\n`.
    cur_data: String,
    cur_id: Option<String>,
    cur_retry: Option<u64>,
}

impl Default for SseLineParser {
    fn default() -> Self {
        Self::new()
    }
}

impl SseLineParser {
    pub fn new() -> Self {
        Self::with_max_event_bytes(DEFAULT_MAX_EVENT_BYTES)
    }

    pub fn with_max_event_bytes(max_event_bytes: usize) -> Self {
        Self {
            max_event_bytes,
            pending_utf8: Vec::new(),
            line_buf: String::new(),
            pending_cr: false,
            cur_event: None,
            cur_data: String::new(),
            cur_id: None,
            cur_retry: None,
        }
    }

    pub fn feed(&mut self, chunk: &[u8]) -> Result<Vec<SseFrame>, StreamError> {
        self.pending_utf8.extend_from_slice(chunk);
        let decoded = self.drain_valid_utf8()?;
        let mut frames = Vec::new();
        for ch in decoded.chars() {
            if self.pending_cr {
                self.pending_cr = false;
                if ch == '\n' {
                    continue;
                }
            }
            if ch == '\r' || ch == '\n' {
                self.pending_cr = ch == '\r';
                let line = std::mem::take(&mut self.line_buf);
                self.process_line(&line, &mut frames);
            } else {
                self.line_buf.push(ch);
                self.check_event_size()?;
            }
        }
        // Only an incomplete UTF-8 sequence is left in `pending_utf8` here.
        self.check_event_size()?;
        Ok(frames)
    }

    fn check_event_size(&self) -> Result<(), StreamError> {
        let buffered = self.pending_utf8.len()
            + self.line_buf.len()
            + self.cur_data.len()
            + self.cur_event.as_ref().map_or(0, String::len)
            + self.cur_id.as_ref().map_or(0, String::len);
        if buffered > self.max_event_bytes {
            return Err(StreamError::EventTooLarge);
        }
        Ok(())
    }

    pub fn finish(&mut self) -> Result<Vec<SseFrame>, StreamError> {
        if !self.pending_utf8.is_empty() {
            return Err(StreamError::InvalidUtf8);
        }
        let mut frames = Vec::new();
        if !self.line_buf.is_empty() {
            let line = std::mem::take(&mut self.line_buf);
            self.process_line(&line, &mut frames);
        }
        self.flush_frame(&mut frames);
        Ok(frames)
    }

    fn drain_valid_utf8(&mut self) -> Result<String, StreamError> {
        match std::str::from_utf8(&self.pending_utf8) {
            Ok(valid) => {
                let out = valid.to_owned();
                self.pending_utf8.clear();
                Ok(out)
            }
            Err(err) => {
                if err.error_len().is_some() {
                    return Err(StreamError::InvalidUtf8);
                }
                let valid_up_to = err.valid_up_to();
                let valid = std::str::from_utf8(&self.pending_utf8[..valid_up_to])
                    .map_err(|_| StreamError::InvalidUtf8)?
                    .to_owned();
                self.pending_utf8.drain(..valid_up_to);
                Ok(valid)
            }
        }
    }

    fn process_line(&mut self, line: &str, frames: &mut Vec<SseFrame>) {
        if line.is_empty() {
            self.flush_frame(frames);
            return;
        }
        if line.starts_with(':') {
            return;
        }
        let (field, value) = match line.split_once(':') {
            Some((f, v)) => (f, v.strip_prefix(' ').unwrap_or(v)),
            None => (line, ""),
        };
        match field {
            "event" => self.cur_event = Some(value.to_owned()),
            "data" => {
                self.cur_data.push_str(value);
                self.cur_data.push('\n');
            }
            "id" if !value.contains('\0') => self.cur_id = Some(value.to_owned()),
            "retry" => {
                if let Ok(ms) = value.parse::<u64>() {
                    self.cur_retry = Some(ms);
                }
            }
            _ => {}
        }
    }

    fn flush_frame(&mut self, frames: &mut Vec<SseFrame>) {
        if self.cur_event.is_none()
            && self.cur_data.is_empty()
            && self.cur_id.is_none()
            && self.cur_retry.is_none()
        {
            return;
        }
        let mut data = std::mem::take(&mut self.cur_data);
        data.pop();
        frames.push(SseFrame {
            event: self.cur_event.take(),
            data,
            id: self.cur_id.take(),
            retry: self.cur_retry.take(),
        });
    }
}

pub async fn collect_sse_frames(
    mut stream: OutboundByteStream,
    max_event_bytes: usize,
) -> Result<Vec<SseFrame>, OutboundError> {
    let mut parser = SseLineParser::with_max_event_bytes(max_event_bytes);
    let mut frames = Vec::new();
    while let Some(item) = stream.rx.recv().await {
        let chunk = match item {
            Ok(chunk) => chunk,
            Err(error) => {
                stream.finish_cleanup().await;
                return Err(error);
            }
        };
        let parsed = match parser.feed(&chunk) {
            Ok(parsed) => parsed,
            Err(_) => {
                stream.finish_cleanup().await;
                return Err(OutboundError::HttpFailed);
            }
        };
        frames.extend(parsed);
    }
    let tail = match parser.finish() {
        Ok(tail) => tail,
        Err(_) => {
            stream.finish_cleanup().await;
            return Err(OutboundError::HttpFailed);
        }
    };
    frames.extend(tail);
    stream.finish_cleanup().await;
    Ok(frames)
}
