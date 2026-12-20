use serde::Serialize;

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
}

impl MonitoringRequest {
    pub fn new(api_key_label: ApiKeyLabel) -> Self {
        Self {
            api_key_label,
            ..Self::default()
        }
    }

    pub fn with_model(mut self, requested_model: &str) -> Self {
        // Gateway input is not a trusted catalog entry, even after candidate resolution.
        self.model = known_model(requested_model).map(|(name, _)| name);
        self
    }

    /// The candidate's provider ID comes from the stored connection, not the request.
    /// Do not copy its URL, upstream model, or credentials.
    pub fn with_resolved_provider(mut self, candidate: &ExecutionCandidate) -> Self {
        let id = candidate.provider.as_str();
        self.provider = (!id.is_empty()
            && id.len() <= 64
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.')))
        .then(|| id.to_owned());
        self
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
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum ActiveStatus {
    Active,
}

impl RequestLifecycle {
    pub(super) fn active() -> Self {
        Self::Active {
            stage: ActiveStage::Received,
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
