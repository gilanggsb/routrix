use std::fmt;

use serde_json::Value;

use crate::{shared::security::REDACTED, translate::FormatLabel};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComboInput {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub models: Value,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComboRecord {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub models: Value,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Clone, PartialEq, Eq)]
pub struct ProxyEndpointConfig {
    pub url: String,
    pub username: Option<String>,
    pub password: Option<String>,
}

impl fmt::Debug for ProxyEndpointConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ProxyEndpointConfig")
            .field("url", &self.url)
            .field("username", &self.username)
            .field("password", &self.password.as_ref().map(|_| REDACTED))
            .finish()
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PricingRate {
    pub input: f64,
    pub output: f64,
    pub cached: Option<f64>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct ExecutionCandidate {
    pub connection_id: String,
    pub provider: String,
    /// User-set display name of the linked provider node, when present.
    pub provider_name: Option<String>,
    pub upstream_model: String,
    pub base_url: String,
    pub api_key: Option<String>,
    pub format: FormatLabel,
    pub proxy: Option<ProxyEndpointConfig>,
    /// The connection's `data.headers`, references unresolved.
    pub headers: serde_json::Value,
}

impl ExecutionCandidate {
    /// Node display name for console logs: the trimmed name, else the 8-char short id.
    pub fn provider_display_name(&self) -> String {
        match self.provider_name.as_deref().map(str::trim) {
            Some(name) if !name.is_empty() => name.to_owned(),
            _ => short_provider_id(&self.provider),
        }
    }

    /// Human-friendly provider label for console messages:
    /// `Node Name [first 8 chars of the UUID in the id]`, or the plain id without a name.
    pub fn provider_label(&self) -> String {
        match self.provider_name.as_deref().map(str::trim) {
            Some(name) if !name.is_empty() => {
                let short = short_provider_id(&self.provider);
                format!("{name} [{short}]")
            }
            _ => self.provider.clone(),
        }
    }
}

/// First 8 chars of the UUID inside a provider id such as
/// `openai-compatible-chat-<uuid>`; falls back to the first 8 chars of the id.
fn short_provider_id(id: &str) -> String {
    let is_uuid = |s: &str| {
        let parts: Vec<&str> = s.split('-').collect();
        s.len() == 36
            && parts.len() == 5
            && parts
                .iter()
                .zip([8, 4, 4, 4, 12])
                .all(|(p, n)| p.len() == n && p.chars().all(|c| c.is_ascii_hexdigit()))
    };
    let uuid = id
        .char_indices()
        .filter(|(i, c)| *i == 0 || *c == '-')
        .map(|(i, _)| {
            if i == 0 && !id.starts_with('-') {
                0
            } else {
                i + 1
            }
        })
        .find_map(|start| id.get(start..).filter(|rest| is_uuid(rest)));
    uuid.unwrap_or(id).chars().take(8).collect()
}

impl fmt::Debug for ExecutionCandidate {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ExecutionCandidate")
            .field("connection_id", &self.connection_id)
            .field("provider", &self.provider)
            .field("provider_name", &self.provider_name)
            .field("upstream_model", &self.upstream_model)
            .field("base_url", &self.base_url)
            .field("api_key", &REDACTED)
            .field("format", &self.format)
            .field("proxy", &self.proxy)
            .finish()
    }
}
