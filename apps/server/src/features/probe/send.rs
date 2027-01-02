use std::{fmt, time::Duration};

use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode};
use bytes::Bytes;
use http_body_util::BodyExt;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{
    features::gateway::{handlers::dispatch_v1_in_process, translate::FormatLabel},
    routes,
    shared::{
        http::ProductionState,
        outbound::{OutboundClient, OutboundError, OutboundRequest},
        security::{REDACTED, validate_url_literal},
    },
};

use super::reference::ProbeChallenge;

pub const SAMPLE_TIMEOUT: Duration = Duration::from_secs(120);
pub const MAX_SAMPLE_DETAIL_TEXT_BYTES: usize = 32 * 1024;
/// A streamed reply is re-parsed on every chunk, so it needs a limit. A full reply is
/// about 2 KB.
const MAX_SAMPLE_REPLY_BYTES: usize = 64 * 1024;
const MODELS_FETCH_TIMEOUT: Duration = Duration::from_secs(20);
const MAX_MODELS_BYTES: usize = 4 * 1024 * 1024;
const MAX_JSON_RESPONSE_BYTES: usize = 2 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Protocol {
    #[default]
    ChatCompletions,
    Responses,
    Messages,
}

impl Protocol {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ChatCompletions => "chat_completions",
            Self::Responses => "responses",
            Self::Messages => "messages",
        }
    }

    fn to_lmfpd(self) -> lmfpd::Api {
        match self {
            Self::ChatCompletions => lmfpd::Api::ChatCompletions,
            Self::Responses => lmfpd::Api::Responses,
            Self::Messages => lmfpd::Api::Messages,
        }
    }

    fn to_gateway_format(self) -> FormatLabel {
        match self {
            Self::ChatCompletions => FormatLabel::OpenAi,
            Self::Responses => FormatLabel::OpenAiResponses,
            Self::Messages => FormatLabel::Claude,
        }
    }

    fn gateway_endpoint(self) -> &'static str {
        match self {
            Self::ChatCompletions => routes::V1_CHAT_COMPLETIONS,
            Self::Responses => routes::V1_RESPONSES,
            Self::Messages => routes::V1_MESSAGES,
        }
    }
}

#[derive(Clone)]
pub enum ProbeTarget {
    Provider {
        provider_id: String,
        prefix: String,
        model: String,
    },
    Model {
        model: String,
    },
    Custom {
        base_url: String,
        api_key: String,
        model: String,
    },
}

impl fmt::Debug for ProbeTarget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Provider {
                provider_id,
                prefix,
                model,
            } => f
                .debug_struct("Provider")
                .field("provider_id", provider_id)
                .field("prefix", prefix)
                .field("model", model)
                .finish(),
            Self::Model { model } => f.debug_struct("Model").field("model", model).finish(),
            Self::Custom {
                base_url, model, ..
            } => f
                .debug_struct("Custom")
                .field("base_url", base_url)
                .field("api_key", &REDACTED)
                .field("model", model)
                .finish(),
        }
    }
}

impl ProbeTarget {
    pub fn mode_str(&self) -> &'static str {
        match self {
            Self::Provider { .. } => "provider",
            Self::Model { .. } => "model",
            Self::Custom { .. } => "custom",
        }
    }

    /// Target string safe for storage in history (never contains API key or custom path).
    pub fn safe_target_label(&self) -> String {
        match self {
            Self::Provider { prefix, model, .. } => format!("{prefix}/{model}"),
            Self::Model { model } => model.clone(),
            Self::Custom {
                base_url, model, ..
            } => {
                let host = url::Url::parse(base_url)
                    .ok()
                    .and_then(|u| u.host_str().map(str::to_owned))
                    .unwrap_or_else(|| "custom".to_owned());
                format!("{host} ({model})")
            }
        }
    }

    pub fn gateway_model_name(&self) -> Option<String> {
        match self {
            Self::Provider { prefix, model, .. } => Some(format!("{prefix}/{model}")),
            Self::Model { model } => Some(model.clone()),
            Self::Custom { .. } => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomModelItem {
    pub id: String,
    pub owned_by: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SendError {
    InvalidTarget(String),
    SsrfBlocked,
    Unauthorized,
    NotFound,
    UpstreamHttp(u16, String),
    Transport(String),
    Timeout,
    Refused,
    InvalidResponse(String),
}

impl fmt::Display for SendError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidTarget(msg) => write!(f, "invalid target: {msg}"),
            Self::SsrfBlocked => write!(f, "target URL blocked by SSRF policy"),
            Self::Unauthorized => write!(f, "upstream rejected credentials (401/403)"),
            Self::NotFound => write!(f, "upstream endpoint not found (404)"),
            Self::UpstreamHttp(code, msg) => write!(f, "upstream returned HTTP {code}: {msg}"),
            Self::Transport(msg) => write!(f, "upstream request failed: {msg}"),
            Self::Timeout => write!(f, "sample timed out after 120s"),
            Self::Refused => write!(f, "model refused the probe prompt"),
            Self::InvalidResponse(msg) => write!(f, "invalid upstream response: {msg}"),
        }
    }
}

impl std::error::Error for SendError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SampleState {
    Queued,
    Waiting,
    Streaming,
    Complete,
    Failed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SampleProgress {
    pub index: usize,
    pub state: SampleState,
    pub parsed_count: u64,
    pub expected_count: u64,
    pub error: Option<String>,
}

#[derive(Debug, Clone)]
pub struct SampleDetailUpdate {
    pub text: String,
    pub text_truncated: bool,
    pub first_reply_ms: Option<u64>,
    pub elapsed_ms: u64,
}

pub(crate) fn truncate_utf8_bytes(s: &str, max_bytes: usize) -> (&str, bool) {
    if s.len() <= max_bytes {
        return (s, false);
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    (&s[..end], true)
}

#[derive(Debug, Clone)]
pub struct SampleOutcome {
    pub index: usize,
    pub state: SampleState,
    pub text: String,
    pub parsed_count: u64,
    pub expected_count: u64,
    pub error: Option<String>,
}

/// Fetches available models from `<base_url>/models` via `OutboundClient` (SSRF-checked,
/// key kept in memory only).
pub async fn fetch_custom_models(
    outbound: &OutboundClient,
    base_url: &str,
    api_key: &str,
) -> Result<Vec<CustomModelItem>, SendError> {
    let trimmed_url = base_url.trim();
    let trimmed_key = api_key.trim();
    if trimmed_url.is_empty() || trimmed_key.is_empty() {
        return Err(SendError::InvalidTarget(
            "base URL and API key are required".to_owned(),
        ));
    }
    validate_url_literal(trimmed_url).map_err(|_| SendError::SsrfBlocked)?;

    let models_url = build_models_url(trimmed_url)?;
    let req = OutboundRequest::get(&models_url)
        .with_timeout(MODELS_FETCH_TIMEOUT)
        .with_max_response_bytes(MAX_MODELS_BYTES)
        .with_custom_headers(vec![
            ("authorization".to_owned(), format!("Bearer {trimmed_key}")),
            ("accept".to_owned(), "application/json".to_owned()),
        ]);

    let resp = outbound.execute(req).await.map_err(map_outbound_send_err)?;
    match resp.status.as_u16() {
        200..=299 => {}
        401 | 403 => return Err(SendError::Unauthorized),
        404 => return Err(SendError::NotFound),
        code => {
            return Err(SendError::UpstreamHttp(
                code,
                format!("failed to fetch {models_url}"),
            ));
        }
    }

    let json: Value = serde_json::from_slice(&resp.body)
        .map_err(|e| SendError::InvalidResponse(format!("invalid JSON from /models: {e}")))?;
    let arr = json
        .get("data")
        .and_then(Value::as_array)
        .or_else(|| json.as_array())
        .ok_or_else(|| {
            SendError::InvalidResponse("missing model list array in /models response".to_owned())
        })?;

    let mut models = Vec::with_capacity(arr.len());
    for item in arr {
        if let Some(id) = item
            .get("id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let owned_by = item
                .get("owned_by")
                .and_then(Value::as_str)
                .map(str::to_owned);
            models.push(CustomModelItem {
                id: id.to_owned(),
                owned_by,
            });
        }
    }
    models.sort_by(|a, b| a.id.cmp(&b.id));
    models.dedup_by(|a, b| a.id == b.id);
    if models.is_empty() {
        return Err(SendError::InvalidResponse(
            "upstream /models returned no models".to_owned(),
        ));
    }
    Ok(models)
}

fn build_models_url(base_url: &str) -> Result<String, SendError> {
    let mut url = url::Url::parse(base_url.trim())
        .map_err(|e| SendError::InvalidTarget(format!("invalid base URL: {e}")))?;
    let path = url.path().trim_end_matches('/').to_owned();
    if path.ends_with("/models") {
        url.set_path(&path);
    } else if path.is_empty() {
        url.set_path("/v1/models");
    } else {
        url.set_path(&format!("{path}/models"));
    }
    Ok(url.into())
}

fn map_outbound_send_err(err: OutboundError) -> SendError {
    match err {
        OutboundError::UnsafeUrl => SendError::SsrfBlocked,
        OutboundError::Timeout => SendError::Timeout,
        other => SendError::Transport(other.to_string()),
    }
}

pub(crate) async fn send_probe_sample(
    state: &ProductionState,
    outbound: &OutboundClient,
    target: &ProbeTarget,
    protocol: Protocol,
    gateway_key: Option<&str>,
    index: usize,
    challenge: &ProbeChallenge,
    on_progress: impl Fn(SampleProgress, SampleDetailUpdate) + Send + Sync,
) -> SampleOutcome {
    let started_at = tokio::time::Instant::now();
    on_progress(
        SampleProgress {
            index,
            state: SampleState::Waiting,
            parsed_count: 0,
            expected_count: challenge.expected_count,
            error: None,
        },
        SampleDetailUpdate {
            text: String::new(),
            text_truncated: false,
            first_reply_ms: None,
            elapsed_ms: 0,
        },
    );

    let fut = send_probe_sample_inner(
        state,
        outbound,
        target,
        protocol,
        gateway_key,
        index,
        challenge,
        started_at,
        &on_progress,
    );

    match tokio::time::timeout(SAMPLE_TIMEOUT, fut).await {
        Ok(Ok(outcome)) => outcome,
        Ok(Err(err)) => {
            let msg = err.to_string();
            let elapsed_ms = started_at.elapsed().as_millis() as u64;
            on_progress(
                SampleProgress {
                    index,
                    state: SampleState::Failed,
                    parsed_count: 0,
                    expected_count: challenge.expected_count,
                    error: Some(msg.clone()),
                },
                SampleDetailUpdate {
                    text: String::new(),
                    text_truncated: false,
                    first_reply_ms: None,
                    elapsed_ms,
                },
            );
            SampleOutcome {
                index,
                state: SampleState::Failed,
                text: String::new(),
                parsed_count: 0,
                expected_count: challenge.expected_count,
                error: Some(msg),
            }
        }
        Err(_) => {
            let msg = SendError::Timeout.to_string();
            let elapsed_ms = started_at.elapsed().as_millis() as u64;
            on_progress(
                SampleProgress {
                    index,
                    state: SampleState::Failed,
                    parsed_count: 0,
                    expected_count: challenge.expected_count,
                    error: Some(msg.clone()),
                },
                SampleDetailUpdate {
                    text: String::new(),
                    text_truncated: false,
                    first_reply_ms: None,
                    elapsed_ms,
                },
            );
            SampleOutcome {
                index,
                state: SampleState::Failed,
                text: String::new(),
                parsed_count: 0,
                expected_count: challenge.expected_count,
                error: Some(msg),
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn send_probe_sample_inner(
    state: &ProductionState,
    outbound: &OutboundClient,
    target: &ProbeTarget,
    protocol: Protocol,
    gateway_key: Option<&str>,
    index: usize,
    challenge: &ProbeChallenge,
    started_at: tokio::time::Instant,
    on_progress: &(dyn Fn(SampleProgress, SampleDetailUpdate) + Send + Sync),
) -> Result<SampleOutcome, SendError> {
    let (base_url, api_key, model) = match target {
        ProbeTarget::Provider { prefix, model, .. } => (
            "https://routrix.local/v1".to_owned(),
            gateway_key
                .ok_or_else(|| SendError::InvalidTarget("missing temp probe key".to_owned()))?
                .to_owned(),
            format!("{prefix}/{model}"),
        ),
        ProbeTarget::Model { model } => (
            "https://routrix.local/v1".to_owned(),
            gateway_key
                .ok_or_else(|| SendError::InvalidTarget("missing temp probe key".to_owned()))?
                .to_owned(),
            model.clone(),
        ),
        ProbeTarget::Custom {
            base_url,
            api_key,
            model,
        } => {
            validate_url_literal(base_url.trim()).map_err(|_| SendError::SsrfBlocked)?;
            (base_url.clone(), api_key.clone(), model.clone())
        }
    };

    let mut cfg = lmfpd::DetectConfig::new(base_url, api_key, model);
    cfg.api = protocol.to_lmfpd();
    cfg.stream = true;
    cfg.timeout = SAMPLE_TIMEOUT.as_secs_f64();

    let built = lmfpd::build_request(&cfg, &challenge.prompt)
        .map_err(|e| SendError::InvalidTarget(e.to_string()))?;

    let mut collector = SampleCollector::new(
        index,
        challenge.expected_count,
        protocol,
        started_at,
        on_progress,
    );

    match target {
        ProbeTarget::Provider { .. } | ProbeTarget::Model { .. } => {
            let mut headers = HeaderMap::new();
            for (k, v) in &built.headers {
                if let (Ok(name), Ok(val)) = (
                    HeaderName::from_bytes(k.as_bytes()),
                    HeaderValue::from_str(v),
                ) {
                    headers.insert(name, val);
                }
            }
            let resp = dispatch_v1_in_process(
                state,
                &headers,
                protocol.to_gateway_format(),
                built.body,
                protocol.gateway_endpoint(),
            )
            .await;

            let status = resp.status();
            let is_sse = resp
                .headers()
                .get("content-type")
                .and_then(|v| v.to_str().ok())
                .is_some_and(|ct| ct.contains("text/event-stream"));

            if !status.is_success() {
                let bytes = collect_limited_body(resp.into_body(), MAX_JSON_RESPONSE_BYTES)
                    .await
                    .unwrap_or_default();
                return Err(http_status_error(status, &bytes));
            }

            if is_sse {
                let mut body = resp.into_body();
                while let Some(frame) = body.frame().await {
                    let frame = frame.map_err(|e| SendError::Transport(e.to_string()))?;
                    if let Ok(chunk) = frame.into_data()
                        && collector.push_sse_chunk(&chunk)?
                    {
                        break;
                    }
                }
                collector.finish_sse()?;
            } else {
                let bytes = collect_limited_body(resp.into_body(), MAX_JSON_RESPONSE_BYTES).await?;
                collector.parse_json_body(&bytes)?;
            }
        }
        ProbeTarget::Custom { .. } => {
            let body_bytes = serde_json::to_vec(&built.body)
                .map_err(|e| SendError::InvalidTarget(e.to_string()))?;
            let headers_vec: Vec<(String, String)> = built.headers.into_iter().collect();
            let req = OutboundRequest::post(&built.url, body_bytes)
                .with_timeout(SAMPLE_TIMEOUT)
                .with_custom_headers(headers_vec);

            let mut stream = outbound
                .execute_stream(req, Some(SAMPLE_TIMEOUT))
                .await
                .map_err(map_outbound_send_err)?;

            let status = stream.status;
            let is_sse = stream
                .headers
                .get("content-type")
                .and_then(|v| v.to_str().ok())
                .is_some_and(|ct| ct.contains("text/event-stream"));

            if !status.is_success() {
                let mut buf = Vec::new();
                while let Some(chunk) = stream.rx.recv().await {
                    if let Ok(b) = chunk {
                        buf.extend_from_slice(&b);
                        if buf.len() >= 8192 {
                            break;
                        }
                    }
                }
                return Err(http_status_error(status, &buf));
            }

            if is_sse {
                while let Some(chunk) = stream.rx.recv().await {
                    let bytes = chunk.map_err(map_outbound_send_err)?;
                    if collector.push_sse_chunk(&bytes)? {
                        break;
                    }
                }
                collector.finish_sse()?;
            } else {
                let mut buf = Vec::new();
                while let Some(chunk) = stream.rx.recv().await {
                    let bytes = chunk.map_err(map_outbound_send_err)?;
                    if buf.len() + bytes.len() > MAX_JSON_RESPONSE_BYTES {
                        return Err(SendError::InvalidResponse("response too large".to_owned()));
                    }
                    buf.extend_from_slice(&bytes);
                }
                collector.parse_json_body(&buf)?;
            }
        }
    }

    Ok(collector.into_outcome())
}

async fn collect_limited_body(
    mut body: axum::body::Body,
    limit: usize,
) -> Result<Vec<u8>, SendError> {
    let mut out = Vec::new();
    while let Some(frame) = body.frame().await {
        let frame = frame.map_err(|e| SendError::Transport(e.to_string()))?;
        if let Ok(chunk) = frame.into_data() {
            if out.len() + chunk.len() > limit {
                return Err(SendError::InvalidResponse("response too large".to_owned()));
            }
            out.extend_from_slice(&chunk);
        }
    }
    Ok(out)
}

fn http_status_error(status: StatusCode, body: &[u8]) -> SendError {
    match status.as_u16() {
        401 | 403 => SendError::Unauthorized,
        404 => SendError::NotFound,
        code => {
            let detail = serde_json::from_slice::<Value>(body)
                .ok()
                .and_then(|v| {
                    v.get("error")
                        .and_then(|e| e.get("message").or(Some(e)))
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                })
                .unwrap_or_else(|| status.canonical_reason().unwrap_or("error").to_owned());
            SendError::UpstreamHttp(code, detail)
        }
    }
}

struct SampleCollector<'a> {
    index: usize,
    expected_count: u64,
    protocol: Protocol,
    started_at: tokio::time::Instant,
    first_reply_ms: Option<u64>,
    /// Set when the reply hit `MAX_SAMPLE_REPLY_BYTES`.
    reply_full: bool,
    on_progress: &'a (dyn Fn(SampleProgress, SampleDetailUpdate) + Send + Sync),
    sse_buf: String,
    raw_text: String,
    parsed_count: u64,
    terminal: bool,
    finish_reason: String,
}

impl<'a> SampleCollector<'a> {
    fn new(
        index: usize,
        expected_count: u64,
        protocol: Protocol,
        started_at: tokio::time::Instant,
        on_progress: &'a (dyn Fn(SampleProgress, SampleDetailUpdate) + Send + Sync),
    ) -> Self {
        Self {
            index,
            expected_count,
            protocol,
            started_at,
            first_reply_ms: None,
            reply_full: false,
            on_progress,
            sse_buf: String::new(),
            raw_text: String::new(),
            parsed_count: 0,
            terminal: false,
            finish_reason: String::new(),
        }
    }

    /// Returns true once reading can stop: the answer holds enough numbers, or it is full.
    /// The analysis reads only the first `expected_count` numbers, and some providers keep
    /// the stream open long after that.
    fn push_sse_chunk(&mut self, chunk: &Bytes) -> Result<bool, SendError> {
        let s = String::from_utf8_lossy(chunk);
        self.sse_buf.push_str(&s);
        while let Some(pos) = find_sse_separator(&self.sse_buf) {
            let (frame, rest) = self.sse_buf.split_at(pos.0);
            let frame = frame.to_owned();
            let remaining = rest[pos.1..].to_owned();
            self.sse_buf = remaining;
            self.process_sse_frame(&frame)?;
            if self.reply_full || self.parsed_count >= self.expected_count {
                // Half a frame may be left; `finish_sse` must not parse it.
                self.sse_buf.clear();
                return Ok(true);
            }
        }
        if self.sse_buf.len() > MAX_JSON_RESPONSE_BYTES {
            return Err(SendError::InvalidResponse("response too large".to_owned()));
        }
        Ok(false)
    }

    fn finish_sse(&mut self) -> Result<(), SendError> {
        if !self.sse_buf.trim().is_empty() {
            let frame = std::mem::take(&mut self.sse_buf);
            self.process_sse_frame(&frame)?;
        }
        if self.finish_reason == "refusal" || self.finish_reason == "content_filter" {
            return Err(SendError::Refused);
        }
        self.update_count(true);
        if self.raw_text.trim().is_empty() {
            return Err(SendError::InvalidResponse(
                "empty stream response".to_owned(),
            ));
        }
        Ok(())
    }

    fn process_sse_frame(&mut self, frame: &str) -> Result<(), SendError> {
        let payload = frame
            .split("\r\n")
            .flat_map(|line| line.split(['\r', '\n']))
            .filter_map(|line| line.strip_prefix("data:"))
            .map(|line| line.strip_prefix(' ').unwrap_or(line))
            .collect::<Vec<_>>()
            .join("\n");
        if payload.is_empty() {
            return Ok(());
        }
        if payload.trim() == "[DONE]" {
            self.terminal = true;
            return Ok(());
        }
        let data: Value = serde_json::from_str(&payload)
            .map_err(|_| SendError::InvalidResponse("invalid JSON in SSE frame".to_owned()))?;
        if let Some(err) = extract_upstream_error(&data) {
            return Err(SendError::UpstreamHttp(502, err));
        }

        match self.protocol {
            Protocol::ChatCompletions => {
                if let Some(choice) = data.get("choices").and_then(|c| c.get(0)) {
                    let delta = choice.get("delta").unwrap_or(&Value::Null);
                    if delta
                        .get("refusal")
                        .and_then(Value::as_str)
                        .is_some_and(|s| !s.is_empty())
                    {
                        return Err(SendError::Refused);
                    }
                    if let Some(fr) = choice.get("finish_reason").and_then(Value::as_str) {
                        self.finish_reason = fr.to_owned();
                    }
                    if let Some(content) = delta.get("content").and_then(Value::as_str) {
                        self.append_text(content);
                    }
                }
            }
            Protocol::Messages => {
                let kind = data.get("type").and_then(Value::as_str).unwrap_or("");
                if kind == "content_block_start"
                    && data
                        .get("content_block")
                        .and_then(|b| b.get("type"))
                        .and_then(Value::as_str)
                        == Some("text")
                    && let Some(t) = data
                        .get("content_block")
                        .and_then(|b| b.get("text"))
                        .and_then(Value::as_str)
                {
                    self.append_text(t);
                }
                if kind == "content_block_delta"
                    && data
                        .get("delta")
                        .and_then(|d| d.get("type"))
                        .and_then(Value::as_str)
                        == Some("text_delta")
                    && let Some(t) = data
                        .get("delta")
                        .and_then(|d| d.get("text"))
                        .and_then(Value::as_str)
                {
                    self.append_text(t);
                }
                if kind == "message_delta"
                    && let Some(stop) = data
                        .get("delta")
                        .and_then(|d| d.get("stop_reason"))
                        .and_then(Value::as_str)
                {
                    self.finish_reason = stop.to_owned();
                }
                if kind == "message_stop" {
                    self.terminal = true;
                }
            }
            Protocol::Responses => {
                let kind = data.get("type").and_then(Value::as_str).unwrap_or("");
                if kind == "response.output_text.delta"
                    && let Some(delta) = data.get("delta").and_then(Value::as_str)
                {
                    self.append_text(delta);
                }
                if kind == "response.refusal.delta" {
                    return Err(SendError::Refused);
                }
                if kind == "response.completed" || kind == "response.incomplete" {
                    self.terminal = true;
                    if let Some(status) = data
                        .get("response")
                        .and_then(|r| r.get("status"))
                        .and_then(Value::as_str)
                    {
                        self.finish_reason = status.to_owned();
                    }
                    if self.raw_text.is_empty()
                        && let Some(output) = data
                            .get("response")
                            .and_then(|r| r.get("output"))
                            .and_then(Value::as_array)
                    {
                        let text = extract_responses_output_text(output);
                        if !text.is_empty() {
                            self.append_text(&text);
                        }
                    }
                }
            }
        }
        Ok(())
    }

    fn parse_json_body(&mut self, bytes: &[u8]) -> Result<(), SendError> {
        let data: Value = serde_json::from_slice(bytes)
            .map_err(|e| SendError::InvalidResponse(format!("invalid JSON body: {e}")))?;
        if let Some(err) = extract_upstream_error(&data) {
            return Err(SendError::UpstreamHttp(502, err));
        }

        let text = match self.protocol {
            Protocol::ChatCompletions => {
                let msg = data
                    .get("choices")
                    .and_then(|c| c.get(0))
                    .and_then(|c| c.get("message"))
                    .unwrap_or(&Value::Null);
                if msg
                    .get("refusal")
                    .and_then(Value::as_str)
                    .is_some_and(|s| !s.is_empty())
                {
                    return Err(SendError::Refused);
                }
                msg.get("content")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned()
            }
            Protocol::Messages => data
                .get("content")
                .and_then(Value::as_array)
                .map(|blocks| {
                    blocks
                        .iter()
                        .filter(|b| b.get("type").and_then(Value::as_str) == Some("text"))
                        .filter_map(|b| b.get("text").and_then(Value::as_str))
                        .collect::<String>()
                })
                .unwrap_or_default(),
            Protocol::Responses => data
                .get("output")
                .and_then(Value::as_array)
                .map(|items| extract_responses_output_text(items))
                .unwrap_or_default(),
        };

        if text.trim().is_empty() {
            return Err(SendError::InvalidResponse(
                "empty model response".to_owned(),
            ));
        }
        if self.first_reply_ms.is_none() {
            self.first_reply_ms = Some(self.started_at.elapsed().as_millis() as u64);
        }
        self.raw_text = text;
        self.update_count(true);
        Ok(())
    }

    fn append_text(&mut self, part: &str) {
        if self.reply_full {
            return;
        }
        if !part.is_empty() && self.first_reply_ms.is_none() {
            self.first_reply_ms = Some(self.started_at.elapsed().as_millis() as u64);
        }
        let room = MAX_SAMPLE_REPLY_BYTES.saturating_sub(self.raw_text.len());
        let (kept, cut) = truncate_utf8_bytes(part, room);
        self.raw_text.push_str(kept);
        if cut {
            // The cut may split a number, and a shorter number is a wrong value.
            let end = self
                .raw_text
                .trim_end_matches(|c: char| c.is_ascii_digit())
                .len();
            self.raw_text.truncate(end);
            self.reply_full = true;
        }
        self.update_count(false);
    }

    fn update_count(&mut self, final_chunk: bool) {
        let slice = if final_chunk {
            self.raw_text.as_str()
        } else {
            self.raw_text.trim_end_matches(|c: char| c.is_ascii_digit())
        };
        let parsed = lmfpd::parse_numbers(slice).len() as u64;
        self.parsed_count = parsed.min(self.expected_count);
        let (detail_text, text_truncated) =
            truncate_utf8_bytes(&self.raw_text, MAX_SAMPLE_DETAIL_TEXT_BYTES);
        (self.on_progress)(
            SampleProgress {
                index: self.index,
                state: if final_chunk {
                    SampleState::Complete
                } else {
                    SampleState::Streaming
                },
                parsed_count: self.parsed_count,
                expected_count: self.expected_count,
                error: None,
            },
            SampleDetailUpdate {
                text: detail_text.to_owned(),
                text_truncated,
                first_reply_ms: self.first_reply_ms,
                elapsed_ms: self.started_at.elapsed().as_millis() as u64,
            },
        );
    }

    fn into_outcome(self) -> SampleOutcome {
        SampleOutcome {
            index: self.index,
            state: SampleState::Complete,
            text: self.raw_text,
            parsed_count: self.parsed_count,
            expected_count: self.expected_count,
            error: None,
        }
    }
}

fn find_sse_separator(buf: &str) -> Option<(usize, usize)> {
    let lf = buf.find("\n\n").map(|i| (i, 2));
    let crlf = buf.find("\r\n\r\n").map(|i| (i, 4));
    match (lf, crlf) {
        (Some(a), Some(b)) => Some(if a.0 <= b.0 { a } else { b }),
        (Some(a), None) | (None, Some(a)) => Some(a),
        (None, None) => None,
    }
}

fn extract_upstream_error(data: &Value) -> Option<String> {
    let err = data.get("error").filter(|v| !v.is_null());
    let is_err_type = data.get("type").and_then(Value::as_str) == Some("error");
    if err.is_none() && !is_err_type {
        return None;
    }
    let msg = err
        .and_then(|e| e.get("message").or(Some(e)))
        .and_then(Value::as_str)
        .or_else(|| data.get("message").and_then(Value::as_str))
        .unwrap_or("upstream error");
    Some(msg.to_owned())
}

fn extract_responses_output_text(output: &[Value]) -> String {
    let mut out = String::new();
    for item in output {
        if item.get("type").and_then(Value::as_str) != Some("message") {
            continue;
        }
        if let Some(parts) = item.get("content").and_then(Value::as_array) {
            for part in parts {
                if part.get("type").and_then(Value::as_str) == Some("output_text")
                    && let Some(t) = part.get("text").and_then(Value::as_str)
                {
                    out.push_str(t);
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(delta: &str) -> Bytes {
        Bytes::from(format!("data: {{\"choices\":[{{\"delta\":{delta}}}]}}\n\n"))
    }

    #[test]
    fn stream_stops_only_when_the_numbers_are_enough() {
        let mut collector = SampleCollector::new(
            0,
            5,
            Protocol::ChatCompletions,
            tokio::time::Instant::now(),
            &|_, _| {},
        );

        let short = frame(r#"{"content":"1, 2, 3, 4, "}"#);
        assert!(!collector.push_sse_chunk(&short).unwrap());
        // The last number has no separator yet, so it may still grow.
        let growing = frame(r#"{"content":"5"}"#);
        assert!(!collector.push_sse_chunk(&growing).unwrap());
        let done = frame(r#"{"content":", "}"#);
        assert!(collector.push_sse_chunk(&done).unwrap());
    }

    #[test]
    fn endless_prose_reply_stops_at_the_cap() {
        let mut collector = SampleCollector::new(
            0,
            300,
            Protocol::ChatCompletions,
            tokio::time::Instant::now(),
            &|_, _| {},
        );

        let prose = frame(&format!(r#"{{"content":"{}"}}"#, "item 12, ".repeat(1000)));
        let stopped = (0..20).any(|_| collector.push_sse_chunk(&prose).unwrap());

        assert!(stopped, "the stream was still open after 180 KB");
        collector.finish_sse().unwrap();
        assert!(collector.into_outcome().text.len() <= MAX_SAMPLE_REPLY_BYTES);
    }

    #[test]
    fn the_cap_does_not_leave_half_a_number() {
        let mut collector = SampleCollector::new(
            0,
            300,
            Protocol::ChatCompletions,
            tokio::time::Instant::now(),
            &|_, _| {},
        );

        // The cap falls after the "35" of "355".
        let text = format!("{} 355", "x".repeat(MAX_SAMPLE_REPLY_BYTES - 3));
        let big = frame(&format!(r#"{{"content":"{text}"}}"#));
        assert!(collector.push_sse_chunk(&big).unwrap());

        collector.finish_sse().unwrap();
        assert!(collector.into_outcome().text.ends_with("x "));
    }

    #[test]
    fn a_frame_that_never_ends_is_rejected() {
        let mut collector = SampleCollector::new(
            0,
            300,
            Protocol::ChatCompletions,
            tokio::time::Instant::now(),
            &|_, _| {},
        );

        let piece = Bytes::from("x".repeat(1024 * 1024));
        assert!(!collector.push_sse_chunk(&piece).unwrap());
        assert!(!collector.push_sse_chunk(&piece).unwrap());
        assert!(matches!(
            collector.push_sse_chunk(&piece),
            Err(SendError::InvalidResponse(_))
        ));
    }

    #[test]
    fn refusal_before_enough_numbers_still_fails() {
        let mut collector = SampleCollector::new(
            0,
            5,
            Protocol::ChatCompletions,
            tokio::time::Instant::now(),
            &|_, _| {},
        );

        let refusal = frame(r#"{"refusal":"no"}"#);
        assert_eq!(collector.push_sse_chunk(&refusal), Err(SendError::Refused));
    }

    #[test]
    fn detail_text_caps_at_32kb_on_char_boundary_while_counting_all_numbers() {
        use std::sync::{Arc, Mutex};

        // 4-byte emoji placed so it straddles the 32 KB boundary.
        let prefix = "a".repeat(MAX_SAMPLE_DETAIL_TEXT_BYTES - 2);
        let multi = "😀"; // 4 bytes
        let combined = format!("{prefix}{multi} tail");
        let (cut, truncated) = truncate_utf8_bytes(&combined, MAX_SAMPLE_DETAIL_TEXT_BYTES);
        assert!(truncated);
        assert_eq!(cut.len(), MAX_SAMPLE_DETAIL_TEXT_BYTES - 2);
        assert!(std::str::from_utf8(cut.as_bytes()).is_ok());

        // Collector keeps full raw_text for number parsing even past 32 KB.
        let last_detail: Arc<Mutex<Option<SampleDetailUpdate>>> = Arc::new(Mutex::new(None));
        let last_detail_cb = Arc::clone(&last_detail);
        let on_progress = move |_, detail| {
            *last_detail_cb.lock().unwrap() = Some(detail);
        };
        let mut collector = SampleCollector::new(
            0,
            3,
            Protocol::ChatCompletions,
            tokio::time::Instant::now(),
            &on_progress,
        );

        let big_pad = "x".repeat(MAX_SAMPLE_DETAIL_TEXT_BYTES + 100);
        let c1 = frame(&format!(r#"{{"content":"{big_pad}"}}"#));
        assert!(!collector.push_sse_chunk(&c1).unwrap());
        let c2 = frame(r#"{"content":" 10, 20, 30, "}"#);
        assert!(collector.push_sse_chunk(&c2).unwrap());
        collector.finish_sse().unwrap();

        let detail = last_detail.lock().unwrap().clone().unwrap();
        assert!(detail.text_truncated);
        assert_eq!(detail.text.len(), MAX_SAMPLE_DETAIL_TEXT_BYTES);
        assert!(detail.first_reply_ms.is_some());

        let outcome = collector.into_outcome();
        assert_eq!(outcome.parsed_count, 3);
        assert!(outcome.text.len() > MAX_SAMPLE_DETAIL_TEXT_BYTES);
    }
}
