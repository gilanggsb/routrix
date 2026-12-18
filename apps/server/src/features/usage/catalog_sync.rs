use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::shared::db_core::{Database, DbError, PricingRate};

use super::{
    pricing::{PRICING_CATALOG_KV_SCOPE, PRICING_CATALOG_RATES_KEY},
    pricing_catalog::strip_vendor_prefix,
};

pub(crate) const PRICING_CATALOG_META_KEY: &str = "meta";

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PricingCatalogMeta {
    pub etag: Option<String>,
    pub last_synced_at: Option<String>,
    pub model_count: usize,
    pub last_error: Option<String>,
}

/// Parses a `models.dev/api.json` payload into a slim `{key -> PricingRate}` map.
/// Invalid or negative entries are skipped; a non-object root returns an error.
pub(crate) fn parse_models_dev_catalog(
    raw: &[u8],
) -> Result<BTreeMap<String, PricingRate>, String> {
    let parsed: Value =
        serde_json::from_slice(raw).map_err(|_| "catalog response is not valid JSON".to_owned())?;
    let Some(root) = parsed.as_object() else {
        return Err("catalog root must be a JSON object".to_owned());
    };
    let mut rates = BTreeMap::new();
    for (provider_id, provider_val) in root {
        let Some(models) = provider_val.get("models").and_then(Value::as_object) else {
            continue;
        };
        let prov_lower = provider_id.trim().to_ascii_lowercase();
        if prov_lower.is_empty() {
            continue;
        }
        for (model_id, model_val) in models {
            let Some(rate) = parse_models_dev_cost(model_val.get("cost")) else {
                continue;
            };
            let model_lower = model_id.trim().to_ascii_lowercase();
            if model_lower.is_empty() {
                continue;
            }
            rates.insert(format!("{prov_lower}/{model_lower}"), rate);
            let base_lower = strip_vendor_prefix(&model_lower).to_owned();
            if !base_lower.is_empty() {
                rates.entry(base_lower).or_insert(rate);
            }
        }
    }
    Ok(rates)
}

fn parse_models_dev_cost(cost: Option<&Value>) -> Option<PricingRate> {
    let obj = cost?.as_object()?;
    let input = obj
        .get("input")
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite() && *v >= 0.0)?;
    let output = obj
        .get("output")
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite() && *v >= 0.0)?;
    let cached = obj
        .get("cache_read")
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite() && *v >= 0.0);
    Some(PricingRate {
        input,
        output,
        cached,
    })
}

fn encode_slim_rates(rates: &BTreeMap<String, PricingRate>) -> Result<String, DbError> {
    let mut map = Map::with_capacity(rates.len());
    for (key, rate) in rates {
        let mut obj = Map::new();
        obj.insert("input".to_owned(), json!(rate.input));
        obj.insert("output".to_owned(), json!(rate.output));
        if let Some(cached) = rate.cached {
            obj.insert("cached".to_owned(), json!(cached));
        }
        map.insert(key.clone(), Value::Object(obj));
    }
    serde_json::to_string(&Value::Object(map)).map_err(|_| DbError::InvalidInput)
}

impl Database {
    pub(crate) async fn save_pricing_catalog(
        &self,
        rates: &BTreeMap<String, PricingRate>,
        meta: &PricingCatalogMeta,
    ) -> Result<(), DbError> {
        let encoded_rates = encode_slim_rates(rates)?;
        let encoded_meta = serde_json::to_string(meta).map_err(|_| DbError::InvalidInput)?;
        let mut tx = self.pool.begin().await?;
        sqlx::query("INSERT OR REPLACE INTO kv (scope, key, value) VALUES (?, ?, ?)")
            .bind(PRICING_CATALOG_KV_SCOPE)
            .bind(PRICING_CATALOG_RATES_KEY)
            .bind(encoded_rates)
            .execute(&mut *tx)
            .await?;
        sqlx::query("INSERT OR REPLACE INTO kv (scope, key, value) VALUES (?, ?, ?)")
            .bind(PRICING_CATALOG_KV_SCOPE)
            .bind(PRICING_CATALOG_META_KEY)
            .bind(encoded_meta)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        self.enforce_sidecar_modes()?;
        Ok(())
    }

    pub(crate) async fn save_pricing_catalog_meta(
        &self,
        meta: &PricingCatalogMeta,
    ) -> Result<(), DbError> {
        let encoded_meta = serde_json::to_string(meta).map_err(|_| DbError::InvalidInput)?;
        sqlx::query("INSERT OR REPLACE INTO kv (scope, key, value) VALUES (?, ?, ?)")
            .bind(PRICING_CATALOG_KV_SCOPE)
            .bind(PRICING_CATALOG_META_KEY)
            .bind(encoded_meta)
            .execute(&self.pool)
            .await?;
        self.enforce_sidecar_modes()?;
        Ok(())
    }

    pub(crate) async fn load_pricing_catalog_meta(&self) -> Result<PricingCatalogMeta, DbError> {
        let raw: Option<String> =
            sqlx::query_scalar("SELECT value FROM kv WHERE scope = ? AND key = ?")
                .bind(PRICING_CATALOG_KV_SCOPE)
                .bind(PRICING_CATALOG_META_KEY)
                .fetch_optional(&self.pool)
                .await?;
        let Some(raw) = raw else {
            return Ok(PricingCatalogMeta::default());
        };
        Ok(serde_json::from_str(&raw).unwrap_or_default())
    }
}
