//! Durable SQLite + SQLx persistence, Schema v2 migrations, legacy JSON
//! import, at-rest secret encryption, and fsync-consistent live backup/restore.

pub use crate::features::providers::{OUTBOUND_URL_KEYS, collect_outbound_url_strings};
pub use crate::shared::db_core::{
    ApiKeyAccessRecord, ApiKeyInput, ApiKeyUsage, ComboInput, ComboRecord, Database, DbError,
    EXPORT_FORMAT_V1, ExecutionCandidate, PricingRate, ProviderConnectionInput,
    ProviderConnectionRecord, ProviderNodeInput, ProviderNodeRecord, ProxyEndpointConfig,
    ProxyPoolInput, ProxyPoolRecord, RequestDetailRecord, SCHEMA_VERSION, UsageDailyRecord,
    UsageHistoryRecord, UsageRecordInput, UsageSummary, default_provider_base_url,
    sanitize_request_details_json,
};

#[cfg(test)]
#[path = "db_tests/mod.rs"]
mod tests;
