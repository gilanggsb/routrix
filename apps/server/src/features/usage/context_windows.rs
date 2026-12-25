//! Context window sizes from the synced models.dev catalog, for monitoring only.

use std::collections::BTreeMap;

#[cfg(test)]
use serde_json::Value;

use crate::shared::db_core::{Database, DbError};

use super::{pricing::PRICING_CATALOG_KV_SCOPE, pricing_catalog::strip_vendor_prefix};

const CONTEXT_WINDOWS_KEY: &str = "context_windows";

/// Context windows of a catalog body; empty when it is not a JSON object.
#[cfg(test)]
pub(crate) fn parse_context_windows(raw: &[u8]) -> BTreeMap<String, u64> {
    super::catalog_parse::parse_catalog(raw)
        .map(|catalog| catalog.context_windows)
        .unwrap_or_default()
}

pub(super) fn bare_name(model: &str) -> String {
    strip_vendor_prefix(model).to_ascii_lowercase()
}

impl Database {
    pub(crate) async fn save_context_windows(
        &self,
        windows: &BTreeMap<String, u64>,
    ) -> Result<(), DbError> {
        let encoded = serde_json::to_string(windows).map_err(|_| DbError::InvalidInput)?;
        sqlx::query("INSERT OR REPLACE INTO kv (scope, key, value) VALUES (?, ?, ?)")
            .bind(PRICING_CATALOG_KV_SCOPE)
            .bind(CONTEXT_WINDOWS_KEY)
            .bind(encoded)
            .execute(&self.pool)
            .await?;
        self.enforce_sidecar_modes()?;
        Ok(())
    }

    pub(crate) async fn has_context_windows(&self) -> Result<bool, DbError> {
        Ok(
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM kv WHERE scope = ? AND key = ?)")
                .bind(PRICING_CATALOG_KV_SCOPE)
                .bind(CONTEXT_WINDOWS_KEY)
                .fetch_one(&self.pool)
                .await?,
        )
    }

    pub(crate) async fn model_context_window(&self, model: &str) -> Result<Option<u64>, DbError> {
        let window: Option<i64> = sqlx::query_scalar(
            "SELECT entry.value FROM kv, json_each(kv.value) AS entry \
             WHERE kv.scope = ? AND kv.key = ? AND entry.key = ?",
        )
        .bind(PRICING_CATALOG_KV_SCOPE)
        .bind(CONTEXT_WINDOWS_KEY)
        .bind(bare_name(model))
        .fetch_optional(&self.pool)
        .await?;
        Ok(window.and_then(|tokens| u64::try_from(tokens).ok()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn context_windows_use_the_most_common_size_per_bare_model() {
        let model = |context: Value| json!({"limit": {"context": context}});
        let raw = json!({
            "a": {"models": {"Vendor/Fast-1": model(json!(1_000_000)), "zero": model(json!(0))}},
            "b": {"models": {"fast-1": model(json!(1_000_000)), "text": model(json!("8k"))}},
            "c": {"models": {"fast-1": model(json!(128_000)), "no-limit": {}}},
            "d": {}
        });
        let windows = parse_context_windows(raw.to_string().as_bytes());
        assert_eq!(windows, BTreeMap::from([("fast-1".to_owned(), 1_000_000)]));
        assert!(parse_context_windows(b"not-json").is_empty());
    }
}
