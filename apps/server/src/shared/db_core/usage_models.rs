use std::fmt;

use serde_json::Value;

use crate::shared::security::REDACTED;

#[derive(Clone, PartialEq)]
pub struct UsageRecordInput {
    pub timestamp: String,
    pub date_key: String,
    pub provider: Option<String>,
    pub model: Option<String>,
    pub connection_id: Option<String>,
    pub api_key_id: Option<String>,
    pub endpoint: Option<String>,
    pub prompt_tokens: i64,
    pub completion_tokens: i64,
    pub cached_tokens: i64,
    pub cost: f64,
    pub meta: Option<String>,
    pub detail_id: String,
    pub status: i64,
    pub detail_data: Value,
}

impl fmt::Debug for UsageRecordInput {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("UsageRecordInput")
            .field("timestamp", &self.timestamp)
            .field("date_key", &self.date_key)
            .field("provider", &self.provider)
            .field("model", &self.model)
            .field("detail_data", &REDACTED)
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct UsageDailyRecord {
    pub date_key: String,
    pub data: Value,
}

#[derive(Debug, Clone, PartialEq)]
pub struct UsageHistoryRecord {
    pub id: i64,
    pub timestamp: String,
    pub provider: Option<String>,
    pub model: Option<String>,
    pub connection_id: Option<String>,
    pub api_key_id: Option<String>,
    pub endpoint: Option<String>,
    pub prompt_tokens: i64,
    pub completion_tokens: i64,
    pub cached_tokens: i64,
    pub cost: f64,
    pub meta: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ApiKeyUsage {
    pub daily_tokens: i64,
    pub monthly_tokens: i64,
    pub lifetime_tokens: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct UsageSummary {
    pub total_requests: i64,
    pub total_prompt_tokens: i64,
    pub total_completion_tokens: i64,
    pub total_cached_tokens: i64,
    pub total_cost: f64,
    pub daily: Vec<UsageDailyRecord>,
    pub history: Vec<UsageHistoryRecord>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct UsageBreakdownItem {
    pub id: Option<String>,
    pub label: String,
    pub missing: bool,
    pub requests: i64,
    pub prompt_tokens: i64,
    pub completion_tokens: i64,
    pub cached_tokens: i64,
    pub total_tokens: i64,
    pub cost: f64,
    pub last_used: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct UsageModelProviderDetail {
    pub model: String,
    pub provider_id: Option<String>,
    pub provider_label: String,
    pub provider_missing: bool,
    pub requested_model: Option<String>,
    pub requests: i64,
    pub prompt_tokens: i64,
    pub completion_tokens: i64,
    pub cached_tokens: i64,
    pub total_tokens: i64,
    pub cost: f64,
    pub last_used: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct UsageBreakdownDimension {
    pub items: Vec<UsageBreakdownItem>,
    pub truncated: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct UsageBreakdown {
    pub providers: UsageBreakdownDimension,
    pub models: UsageBreakdownDimension,
    pub accounts: UsageBreakdownDimension,
    pub api_keys: UsageBreakdownDimension,
    pub model_details: Vec<UsageModelProviderDetail>,
}
