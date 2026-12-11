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
}

#[derive(Clone, PartialEq, Eq)]
pub struct ExecutionCandidate {
    pub connection_id: String,
    pub provider: String,
    pub upstream_model: String,
    pub base_url: String,
    pub api_key: Option<String>,
    pub format: FormatLabel,
    pub proxy: Option<ProxyEndpointConfig>,
}

impl fmt::Debug for ExecutionCandidate {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ExecutionCandidate")
            .field("connection_id", &self.connection_id)
            .field("provider", &self.provider)
            .field("upstream_model", &self.upstream_model)
            .field("base_url", &self.base_url)
            .field("api_key", &REDACTED)
            .field("format", &self.format)
            .field("proxy", &self.proxy)
            .finish()
    }
}
