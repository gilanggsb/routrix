use std::collections::BTreeMap;

use serde_json::{Map, Value, json};

use crate::outbound::{OutboundByteStream, OutboundError};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamError {
    InvalidUtf8,
    InvalidJson,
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

#[derive(Debug, Default)]
pub struct SseLineParser {
    pending_utf8: Vec<u8>,
    line_buf: String,
    pending_cr: bool,
    cur_event: Option<String>,
    cur_data: Vec<String>,
    cur_id: Option<String>,
    cur_retry: Option<u64>,
}

impl SseLineParser {
    pub fn new() -> Self {
        Self::default()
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
            if ch == '\r' {
                self.pending_cr = true;
                let line = std::mem::take(&mut self.line_buf);
                self.process_line(&line, &mut frames);
            } else if ch == '\n' {
                let line = std::mem::take(&mut self.line_buf);
                self.process_line(&line, &mut frames);
            } else {
                self.line_buf.push(ch);
            }
        }
        Ok(frames)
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
            "data" => self.cur_data.push(value.to_owned()),
            "id" => {
                if !value.contains('\0') {
                    self.cur_id = Some(value.to_owned());
                }
            }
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
        frames.push(SseFrame {
            event: self.cur_event.take(),
            data: self.cur_data.join("\n"),
            id: self.cur_id.take(),
            retry: self.cur_retry.take(),
        });
        self.cur_data.clear();
    }
}

pub async fn collect_sse_frames(
    mut stream: OutboundByteStream,
) -> Result<Vec<SseFrame>, OutboundError> {
    let mut parser = SseLineParser::new();
    let mut frames = Vec::new();
    while let Some(item) = stream.rx.recv().await {
        let chunk = item?;
        let parsed = parser.feed(&chunk).map_err(|_| OutboundError::HttpFailed)?;
        frames.extend(parsed);
    }
    let tail = parser.finish().map_err(|_| OutboundError::HttpFailed)?;
    frames.extend(tail);
    Ok(frames)
}

pub fn aggregate_openai_sse_to_json(frames: &[SseFrame]) -> Result<Value, StreamError> {
    let mut response_id: Option<String> = None;
    let mut model: Option<String> = None;
    let mut created: Option<u64> = None;
    let mut usage: Option<Value> = None;
    let mut choices: BTreeMap<usize, ChoiceAccumulator> = BTreeMap::new();
    let mut saw_chunk = false;

    for frame in frames {
        if frame.is_done() || frame.data.trim().is_empty() {
            continue;
        }
        let chunk: Value =
            serde_json::from_str(&frame.data).map_err(|_| StreamError::InvalidJson)?;
        saw_chunk = true;
        if response_id.is_none() {
            response_id = chunk.get("id").and_then(Value::as_str).map(str::to_owned);
        }
        if model.is_none() {
            model = chunk
                .get("model")
                .and_then(Value::as_str)
                .map(str::to_owned);
        }
        if created.is_none() {
            created = chunk.get("created").and_then(Value::as_u64);
        }
        if let Some(u) = chunk.get("usage").filter(|v| v.is_object()) {
            usage = Some(u.clone());
        }
        if let Some(arr) = chunk.get("choices").and_then(Value::as_array) {
            for item in arr {
                let index = item.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                let entry = choices.entry(index).or_default();
                if let Some(finish) = item.get("finish_reason").and_then(Value::as_str) {
                    entry.finish_reason = Some(finish.to_owned());
                }
                if let Some(delta) = item.get("delta").and_then(Value::as_object) {
                    entry.apply_delta(delta);
                }
            }
        }
    }

    if !saw_chunk {
        return Err(StreamError::InvalidJson);
    }

    let rendered_choices: Vec<Value> = choices
        .into_iter()
        .map(|(index, acc)| acc.into_json(index))
        .collect();

    let mut out = Map::new();
    out.insert(
        "id".to_owned(),
        Value::String(response_id.unwrap_or_else(|| "chatcmpl-stream".to_owned())),
    );
    out.insert(
        "object".to_owned(),
        Value::String("chat.completion".to_owned()),
    );
    if let Some(ts) = created {
        out.insert("created".to_owned(), json!(ts));
    }
    if let Some(m) = model {
        out.insert("model".to_owned(), Value::String(m));
    }
    out.insert("choices".to_owned(), Value::Array(rendered_choices));
    if let Some(u) = usage {
        out.insert("usage".to_owned(), u);
    }
    Ok(Value::Object(out))
}

#[derive(Default)]
struct ChoiceAccumulator {
    role: Option<String>,
    content: String,
    reasoning_content: String,
    finish_reason: Option<String>,
    tool_calls: BTreeMap<usize, ToolCallAccumulator>,
}

#[derive(Default)]
struct ToolCallAccumulator {
    id: Option<String>,
    kind: Option<String>,
    name: String,
    arguments: String,
}

impl ChoiceAccumulator {
    fn apply_delta(&mut self, delta: &Map<String, Value>) {
        if let Some(role) = delta.get("role").and_then(Value::as_str) {
            self.role = Some(role.to_owned());
        }
        if let Some(content) = delta.get("content").and_then(Value::as_str) {
            self.content.push_str(content);
        }
        if let Some(reasoning) = delta.get("reasoning_content").and_then(Value::as_str) {
            self.reasoning_content.push_str(reasoning);
        }
        if let Some(tools) = delta.get("tool_calls").and_then(Value::as_array) {
            for tool in tools {
                let idx = tool.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                let entry = self.tool_calls.entry(idx).or_default();
                if let Some(id) = tool.get("id").and_then(Value::as_str) {
                    entry.id = Some(id.to_owned());
                }
                if let Some(kind) = tool.get("type").and_then(Value::as_str) {
                    entry.kind = Some(kind.to_owned());
                }
                if let Some(func) = tool.get("function").and_then(Value::as_object) {
                    if let Some(name) = func.get("name").and_then(Value::as_str) {
                        entry.name.push_str(name);
                    }
                    if let Some(args) = func.get("arguments").and_then(Value::as_str) {
                        entry.arguments.push_str(args);
                    }
                }
            }
        }
    }

    fn into_json(self, index: usize) -> Value {
        let mut msg = Map::new();
        msg.insert(
            "role".to_owned(),
            Value::String(self.role.unwrap_or_else(|| "assistant".to_owned())),
        );
        msg.insert("content".to_owned(), Value::String(self.content));
        if !self.reasoning_content.is_empty() {
            msg.insert(
                "reasoning_content".to_owned(),
                Value::String(self.reasoning_content),
            );
        }
        if !self.tool_calls.is_empty() {
            let encoded_tools: Vec<Value> = self
                .tool_calls
                .into_iter()
                .map(|(tool_idx, tc)| {
                    json!({
                        "id": tc.id.unwrap_or_else(|| format!("call_{tool_idx}")),
                        "type": tc.kind.unwrap_or_else(|| "function".to_owned()),
                        "function": {
                            "name": tc.name,
                            "arguments": tc.arguments,
                        }
                    })
                })
                .collect();
            msg.insert("tool_calls".to_owned(), Value::Array(encoded_tools));
        }
        json!({
            "index": index,
            "message": Value::Object(msg),
            "finish_reason": self.finish_reason,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn sse_parser_handles_split_chunks_done_sentinel_and_forced_json_aggregation() {
        let mut parser = SseLineParser::new();
        // Multibyte UTF-8 '🚀' (F0 9F 9A 80) split across chunks and CRLF line endings.
        let part1 = b"event: message\r\ndata: {\"id\":\"chat-1\",\"model\":\"gpt-4o\",\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"content\":\"hi \xF0\x9F";
        let part2 = b"\x9A\x80\"}}]}\r\n\r\n";
        let part3 = b": keepalive comment\n\ndata: {\"id\":\"chat-1\",\"model\":\"gpt-4o\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"!\"},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":5,\"completion_tokens\":2,\"total_tokens\":7}}\n\ndata: [DONE]\n\n";

        let mut frames = parser.feed(part1).unwrap();
        assert!(frames.is_empty());
        frames.extend(parser.feed(part2).unwrap());
        assert_eq!(frames.len(), 1);
        assert_eq!(frames[0].event.as_deref(), Some("message"));

        let rest = parser.feed(part3).unwrap();
        frames.extend(rest);
        frames.extend(parser.finish().unwrap());

        assert_eq!(frames.len(), 3);
        assert!(frames[2].is_done());

        let aggregated = aggregate_openai_sse_to_json(&frames).unwrap();
        assert_eq!(aggregated["id"], "chat-1");
        assert_eq!(aggregated["model"], "gpt-4o");
        assert_eq!(aggregated["choices"][0]["message"]["role"], "assistant");
        assert_eq!(aggregated["choices"][0]["message"]["content"], "hi 🚀!");
        assert_eq!(aggregated["choices"][0]["finish_reason"], "stop");
        assert_eq!(aggregated["usage"]["total_tokens"], 7);
    }

    #[test]
    fn sse_parser_rejects_invalid_utf8_and_incomplete_trailing_sequence() {
        let mut bad = SseLineParser::new();
        assert_eq!(bad.feed(b"data: \xFF\n\n"), Err(StreamError::InvalidUtf8));

        let mut incomplete = SseLineParser::new();
        assert!(incomplete.feed(b"data: \xF0\x9F").unwrap().is_empty());
        assert_eq!(incomplete.finish(), Err(StreamError::InvalidUtf8));
    }
}
