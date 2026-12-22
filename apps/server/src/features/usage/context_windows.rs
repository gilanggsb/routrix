//! Context window sizes from the synced models.dev catalog, for monitoring only.

use std::collections::BTreeMap;

use serde_json::Value;

use crate::shared::db_core::{Database, DbError};

use super::{pricing::PRICING_CATALOG_KV_SCOPE, pricing_catalog::strip_vendor_prefix};

const CONTEXT_WINDOWS_KEY: &str = "context_windows";

/// Maps a bare model name to its context window. Resellers sometimes list a
/// smaller cap for the same model, so the most common value wins.
pub(crate) fn parse_context_windows(raw: &[u8]) -> BTreeMap<String, u64> {
    let Ok(Value::Object(root)) = serde_json::from_slice(raw) else {
        return BTreeMap::new();
    };
    let models = root
        .values()
        .filter_map(|provider| provider.get("models")?.as_object())
        .flatten();
    let mut votes: BTreeMap<String, BTreeMap<u64, usize>> = BTreeMap::new();
    for (id, model) in models {
        let name = bare_name(id);
        let window = model.pointer("/limit/context").and_then(Value::as_u64);
        if let Some(window) = window.filter(|&tokens| tokens > 0 && !name.is_empty()) {
            *votes.entry(name).or_default().entry(window).or_default() += 1;
        }
    }
    votes
        .into_iter()
        .filter_map(|(name, sizes)| {
            let (window, _) = sizes.into_iter().max_by_key(|&(_, count)| count)?;
            Some((name, window))
        })
        .collect()
}

fn bare_name(model: &str) -> String {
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
