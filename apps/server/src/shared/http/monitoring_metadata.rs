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

    pub(super) fn as_str(&self) -> &str {
        self.0.as_deref().unwrap_or("anonymous")
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitoringRequest {
    #[serde(skip_serializing_if = "Option::is_none")]
    model: Option<&'static str>,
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

    pub fn with_model(mut self, requested_model: &str) -> Self {
        // Gateway input is not a trusted catalog entry, even after candidate resolution.
        self.model = known_model(requested_model).map(|(name, _)| name);
        self
    }

    /// The candidate's provider ID comes from the stored connection, not the request.
    /// Do not copy its URL, upstream model, or credentials.
    #[cfg(test)]
    pub fn with_resolved_provider(mut self, candidate: &ExecutionCandidate) -> Self {
        self.set_provider(candidate);
        self
    }

    pub(super) fn set_provider(&mut self, candidate: &ExecutionCandidate) -> Option<String> {
        let id = candidate.provider.as_str();
        self.provider = (!id.is_empty()
            && id.len() <= 64
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.')))
        .then(|| id.to_owned());
        self.provider.clone()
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
            .and_then(|product| {
                // Only recognizable products, never an arbitrary header token (which could be a secret).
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
            });
        Self {
            client_hint,
            request_header_bytes,
            request_body_bytes,
            received_at,
        }
    }
}

fn bounded_display_text(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty() && text.len() <= 64 && !text.chars().any(char::is_control))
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
        "gpt-3.5-turbo" => ("gpt-3.5-turbo", 16_385),
        "claude-3-opus" => ("claude-3-opus", 200_000),
        "claude-3-sonnet" => ("claude-3-sonnet", 200_000),
        _ => return None,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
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
    pub(super) stages: Vec<StageEvent>,
    pub(super) context_breakdown: Option<ContextBreakdown>,
    pub(super) agent_loop: Option<LoopSignal>,
    pub(super) ttft_ms: Option<u64>,
    pub(super) response_bytes: Option<u64>,
    pub(super) response_chunks: Option<u64>,
    pub(super) output_tokens: Option<u64>,
    #[serde(serialize_with = "serialize_rate")]
    pub(super) tokens_per_second: Option<(u64, std::time::Duration)>,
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
    Error,
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum FallbackReason {
    UpstreamStatus(u16),
    Transport,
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
}
