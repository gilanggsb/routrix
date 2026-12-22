use std::time::Instant;

use axum::http::{HeaderMap, StatusCode, header::USER_AGENT};
use serde::Serialize;

use super::{monitoring::ContextBreakdown, monitoring_loop::LoopSignal};

use crate::db::{ApiKeyAccessRecord, ExecutionCandidate};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ApiKeyLabel(Option<String>);

impl ApiKeyLabel {
    /// Only take a display name from the authenticated key record, never from a header.
    pub fn from_authenticated_key(key: Option<&ApiKeyAccessRecord>) -> Self {
        Self(key.and_then(|key| bounded_display_text(&key.name)))
    }

    pub(super) fn from_saved(name: Option<&str>) -> Self {
        Self(name.and_then(bounded_display_text))
    }

    pub(super) fn as_str(&self) -> &str {
        self.0.as_deref().unwrap_or("anonymous")
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitoringRequest {
    #[serde(skip_serializing_if = "Option::is_none")]
    model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    provider: Option<String>,
    #[serde(serialize_with = "serialize_label")]
    api_key_label: ApiKeyLabel,
    #[serde(flatten, skip_serializing_if = "Option::is_none")]
    ingress: Option<IngressMetadata>,
}

impl MonitoringRequest {
    pub fn new(api_key_label: ApiKeyLabel) -> Self {
        Self {
            api_key_label,
            ..Self::default()
        }
    }

    pub fn with_ingress(mut self, ingress: IngressMetadata) -> Self {
        self.ingress = Some(ingress);
        self
    }

    pub(super) fn received_at(&self) -> Option<Instant> {
        self.ingress.as_ref().map(|ingress| ingress.received_at)
    }

    /// Rebuild the names kept by a checkpoint. Unsafe text is dropped.
    pub(super) fn from_saved_names(
        model: Option<&str>,
        provider: Option<&str>,
        api_key_label: Option<&str>,
    ) -> Self {
        Self {
            api_key_label: ApiKeyLabel::from_saved(api_key_label),
            model: model.and_then(safe_model_display_name),
            provider: provider.and_then(bounded_display_text),
            ..Self::default()
        }
    }

    pub(super) fn with_saved_ingress(
        mut self,
        client: Option<&str>,
        (header_bytes, body_bytes): (usize, usize),
    ) -> Self {
        self.ingress = Some(IngressMetadata {
            client_hint: client.and_then(known_client),
            request_header_bytes: header_bytes,
            request_body_bytes: body_bytes,
            received_at: Instant::now(),
        });
        self
    }

    /// Header and body bytes of the client request.
    pub(super) fn request_sizes(&self) -> Option<(usize, usize)> {
        self.ingress
            .as_ref()
            .map(|ingress| (ingress.request_header_bytes, ingress.request_body_bytes))
    }

    pub(super) fn client(&self) -> Option<&'static str> {
        self.ingress.as_ref()?.client_hint
    }

    pub(super) fn api_key_label(&self) -> Option<&str> {
        self.api_key_label.0.as_deref()
    }

    pub(super) fn model(&self) -> Option<&str> {
        self.model.as_deref()
    }

    pub(super) fn provider(&self) -> Option<&str> {
        self.provider.as_deref()
    }

    pub(super) fn model_bucket_key(&self) -> &str {
        self.model.as_deref().unwrap_or("other")
    }

    pub fn with_model(mut self, requested_model: &str) -> Self {
        // Gateway input is not a trusted catalog entry before candidate resolution.
        self.model = known_model(requested_model).map(|(name, _)| name.to_owned());
        self
    }

    /// The candidate's provider display name and upstream model come from the
    /// stored DB connection, never from arbitrary request headers or credentials.
    #[cfg(test)]
    pub fn with_resolved_provider(mut self, candidate: &ExecutionCandidate) -> Self {
        self.set_provider(candidate);
        self
    }

    pub(super) fn set_provider(&mut self, candidate: &ExecutionCandidate) -> Option<String> {
        let display = candidate.provider_display_name();
        self.provider = bounded_display_text(&display);
        self.provider.clone()
    }

    pub(super) fn set_resolved_model(&mut self, candidate: &ExecutionCandidate) {
        if let Some(model) = safe_model_display_name(&candidate.upstream_model) {
            self.model = Some(model);
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IngressMetadata {
    client_hint: Option<&'static str>,
    request_header_bytes: usize,
    request_body_bytes: usize,
    #[serde(skip)]
    received_at: Instant,
}

impl IngressMetadata {
    pub fn from_headers(
        headers: &HeaderMap,
        request_body_bytes: usize,
        received_at: Instant,
    ) -> Self {
        // Count parsed field names and values, not connection framing or HPACK bytes.
        let request_header_bytes = headers
            .iter()
            .map(|(name, value)| name.as_str().len() + value.as_bytes().len())
            .sum();
        let client_hint = headers
            .get(USER_AGENT)
            .and_then(|v| v.to_str().ok())
            .and_then(|ua| ua.split_ascii_whitespace().next())
            .map(|token| token.split('/').next().unwrap_or_default())
            .and_then(known_client);
        Self {
            client_hint,
            request_header_bytes,
            request_body_bytes,
            received_at,
        }
    }
}

/// Only recognizable products, never an arbitrary header token (which could be a secret).
fn known_client(product: &str) -> Option<&'static str> {
    [
        "Mozilla",
        "curl",
        "Wget",
        "OpenAI",
        "Anthropic",
        "python-requests",
        "python-httpx",
        "PostmanRuntime",
        "node",
        "undici",
        "Claude-Code",
        "Codex",
    ]
    .into_iter()
    .find(|name| name.eq_ignore_ascii_case(product))
}

pub(super) fn bounded_display_text(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty() && text.len() <= 64 && !text.chars().any(char::is_control))
        .then(|| text.to_owned())
}

pub(super) fn safe_model_display_name(text: &str) -> Option<String> {
    let text = text.trim();
    let lower = text.to_ascii_lowercase();
    (!text.is_empty()
        && text.len() <= 96
        && !text.chars().any(|c| c.is_control() || c.is_whitespace())
        && !lower.starts_with("sk-")
        && !lower.starts_with("bearer"))
    .then(|| text.to_owned())
}

fn serialize_label<S: serde::Serializer>(
    label: &ApiKeyLabel,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(label.as_str())
}

pub(super) fn known_model(model: &str) -> Option<(&'static str, u64)> {
    // Return the allowlisted constant, never caller-provided text.
    Some(match model {
        "gpt-4" => ("gpt-4", 128_000),
        "gpt-4-turbo" => ("gpt-4-turbo", 128_000),
        "gpt-4o" => ("gpt-4o", 128_000),
        "gpt-4o-mini" => ("gpt-4o-mini", 128_000),
        "gpt-4.1" => ("gpt-4.1", 1_000_000),
        "gpt-4.1-mini" => ("gpt-4.1-mini", 1_000_000),
        "o1" => ("o1", 200_000),
        "o3" => ("o3", 200_000),
        "o3-mini" => ("o3-mini", 200_000),
        "o4-mini" => ("o4-mini", 200_000),
        "gpt-3.5-turbo" => ("gpt-3.5-turbo", 16_385),
        "claude-3-opus" => ("claude-3-opus", 200_000),
        "claude-3-sonnet" => ("claude-3-sonnet", 200_000),
        "claude-3-haiku" => ("claude-3-haiku", 200_000),
        "claude-3-5-sonnet" => ("claude-3-5-sonnet", 200_000),
        "claude-3-5-haiku" => ("claude-3-5-haiku", 200_000),
        "claude-3-7-sonnet" => ("claude-3-7-sonnet", 200_000),
        "claude-sonnet-4" => ("claude-sonnet-4", 200_000),
        "claude-opus-4" => ("claude-opus-4", 200_000),
        "gemini-1.5-pro" => ("gemini-1.5-pro", 2_000_000),
        "gemini-1.5-flash" => ("gemini-1.5-flash", 1_000_000),
        "gemini-2.0-flash" => ("gemini-2.0-flash", 1_000_000),
        "gemini-2.5-flash" => ("gemini-2.5-flash", 1_000_000),
        "gemini-2.5-pro" => ("gemini-2.5-pro", 1_000_000),
        _ => return None,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RequestOutcome {
    Completed,
    Error,
    Cancelled,
}

/// Store only typed projections. ID, status and stage are assigned by the collector.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RequestSnapshot {
    pub(super) id: u64,
    #[serde(rename = "startedAtMs")]
    pub(super) started_at_ms: u64,
    #[serde(skip)]
    pub(super) completed_at_ms: Option<u64>,
    #[serde(skip)]
    pub(super) stream_bucket_key: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(super) restored: bool,
    #[serde(flatten)]
    pub(super) metadata: MonitoringRequest,
    #[serde(flatten)]
    pub(super) lifecycle: RequestLifecycle,
    #[serde(flatten)]
    pub(super) telemetry: RequestTelemetry,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct RequestTelemetry {
    pub(super) stages: Vec<StageEntry>,
    pub(super) context_breakdown: Option<ContextBreakdown>,
    pub(super) agent_loop: Option<LoopSignal>,
    pub(super) ttft_ms: Option<u64>,
    pub(super) response_bytes: Option<u64>,
    pub(super) response_chunks: Option<u64>,
    pub(super) output_tokens: Option<u64>,
    #[serde(serialize_with = "serialize_rate")]
    pub(super) tokens_per_second: Option<(u64, std::time::Duration)>,
    /// Reported on the terminal stage, and only when the request ends in an error.
    #[serde(skip)]
    pub(super) failure: FailureDetail,
}

/// Status and a fixed reason code. Never upstream text or URLs.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub(super) struct FailureDetail {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) status: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) reason: Option<&'static str>,
}

impl FailureDetail {
    /// Drop whatever is not an HTTP status or a known reason code.
    pub(super) fn new(status: Option<u16>, reason: Option<&str>) -> Self {
        Self {
            status: status.filter(|&code| StatusCode::from_u16(code).is_ok()),
            reason: reason.and_then(known_failure_reason),
        }
    }
}

/// Mirrors the gateway's stream failure codes.
fn known_failure_reason(reason: &str) -> Option<&'static str> {
    [
        "idle_timeout",
        "upstream_disconnected",
        "response_too_large",
        "upstream_error",
        "invalid_stream",
    ]
    .into_iter()
    .find(|&known| known == reason)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct StageEntry {
    #[serde(flatten)]
    pub(super) event: StageEvent,
    pub(super) elapsed_ms: u64,
    pub(super) delta_ms: u64,
}

impl StageEntry {
    pub(super) fn new(event: StageEvent, elapsed_ms: u64, prev_elapsed_ms: u64) -> Self {
        Self {
            event,
            elapsed_ms,
            delta_ms: elapsed_ms.saturating_sub(prev_elapsed_ms),
        }
    }
}

fn serialize_rate<S: serde::Serializer>(
    rate: &Option<(u64, std::time::Duration)>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    rate.map(|(tokens, elapsed)| tokens as f64 / elapsed.as_secs_f64())
        .serialize(serializer)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "stage", rename_all = "snake_case")]
pub(super) enum StageEvent {
    Received,
    Routing,
    Attempt {
        #[serde(skip_serializing_if = "Option::is_none")]
        provider: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        warning: Option<FallbackReason>,
    },
    Fallback {
        reason: FallbackReason,
    },
    FirstToken,
    Streaming,
    Completed,
    Error(FailureDetail),
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum FallbackReason {
    UpstreamStatus(u16),
    Transport,
}

impl FallbackReason {
    pub(super) fn valid(self) -> bool {
        match self {
            Self::UpstreamStatus(code) => StatusCode::from_u16(code).is_ok(),
            Self::Transport => true,
        }
    }
}

impl From<Option<StatusCode>> for FallbackReason {
    fn from(status: Option<StatusCode>) -> Self {
        status.map_or(Self::Transport, |status| {
            Self::UpstreamStatus(status.as_u16())
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub(super) enum RequestLifecycle {
    Active {
        stage: ActiveStage,
        status: ActiveStatus,
    },
    Finished {
        stage: RequestOutcome,
        status: RequestOutcome,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum ActiveStage {
    Received,
    Routing,
    Attempt,
    Fallback,
    Streaming,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum ActiveStatus {
    Active,
}

impl RequestLifecycle {
    pub(super) fn active() -> Self {
        Self::at(ActiveStage::Received)
    }

    pub(super) fn at(stage: ActiveStage) -> Self {
        Self::Active {
            stage,
            status: ActiveStatus::Active,
        }
    }

    pub(super) fn finished(outcome: RequestOutcome) -> Self {
        Self::Finished {
            stage: outcome,
            status: outcome,
        }
    }

    pub(super) fn outcome(&self) -> Option<RequestOutcome> {
        match self {
            Self::Active { .. } => None,
            Self::Finished { status, .. } => Some(*status),
        }
    }
}
