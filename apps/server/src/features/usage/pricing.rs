use std::collections::BTreeMap;

use serde_json::{Map, Value, json};
use sqlx::Row;

use crate::shared::db_core::{Database, DbError, PricingRate};

use super::pricing_catalog::{
    ZERO_RATE, canonical_provider_alias, is_free_model, resolve_canonical_or_pattern_pricing,
    resolve_provider_pricing, strip_vendor_prefix,
};

pub(crate) const PRICING_CATALOG_KV_SCOPE: &str = "pricing_catalog";
pub(crate) const PRICING_CATALOG_RATES_KEY: &str = "rates";

impl Database {
    pub async fn list_pricing(
        &self,
    ) -> Result<(BTreeMap<String, PricingRate>, BTreeMap<String, PricingRate>), DbError> {
        let overrides = self.load_pricing_overrides().await?;
        let mut effective = default_pricing_map();
        for (key, rate) in &overrides {
            effective.insert(key.clone(), *rate);
        }
        Ok((effective, overrides))
    }

    pub(crate) async fn load_pricing_overrides(
        &self,
    ) -> Result<BTreeMap<String, PricingRate>, DbError> {
        let rows = sqlx::query("SELECT key, value FROM kv WHERE scope = 'pricing' ORDER BY key")
            .fetch_all(&self.pool)
            .await?;
        let mut overrides = BTreeMap::new();
        for row in rows {
            let key: String = row.get("key");
            let raw: String = row.get("value");
            if let Ok(rate) = parse_pricing_rate_json(&raw) {
                overrides.insert(key, rate);
            }
        }
        Ok(overrides)
    }

    pub(crate) async fn load_synced_pricing_catalog(
        &self,
    ) -> Result<BTreeMap<String, PricingRate>, DbError> {
        let raw: Option<String> =
            sqlx::query_scalar("SELECT value FROM kv WHERE scope = ? AND key = ?")
                .bind(PRICING_CATALOG_KV_SCOPE)
                .bind(PRICING_CATALOG_RATES_KEY)
                .fetch_optional(&self.pool)
                .await?;
        let Some(raw) = raw else {
            return Ok(BTreeMap::new());
        };
        let Ok(Value::Object(map)) = serde_json::from_str::<Value>(&raw) else {
            return Ok(BTreeMap::new());
        };
        let mut out = BTreeMap::new();
        for (key, value) in map {
            if let Ok(rate) = parse_pricing_rate_value(&value) {
                out.insert(key, rate);
            }
        }
        Ok(out)
    }

    pub async fn patch_pricing(&self, updates: &Map<String, Value>) -> Result<(), DbError> {
        if updates.is_empty() {
            return Err(DbError::InvalidInput);
        }
        let parsed = parse_pricing_updates(updates)?;
        let mut tx = self.pool.begin().await?;
        for (model_key, encoded) in parsed {
            match encoded {
                Some(val) => {
                    sqlx::query(
                        "INSERT OR REPLACE INTO kv (scope, key, value) VALUES ('pricing', ?, ?)",
                    )
                    .bind(model_key)
                    .bind(val)
                    .execute(&mut *tx)
                    .await?;
                }
                None => {
                    sqlx::query("DELETE FROM kv WHERE scope = 'pricing' AND key = ?")
                        .bind(model_key)
                        .execute(&mut *tx)
                        .await?;
                }
            }
        }
        tx.commit().await?;
        self.enforce_sidecar_modes()?;
        Ok(())
    }

    pub async fn delete_pricing(&self, model: Option<&str>) -> Result<usize, DbError> {
        let result = match model {
            Some(key) => {
                let trimmed = key.trim();
                if trimmed.is_empty() {
                    return Err(DbError::InvalidInput);
                }
                sqlx::query("DELETE FROM kv WHERE scope = 'pricing' AND key = ?")
                    .bind(trimmed)
                    .execute(&self.pool)
                    .await?
            }
            None => {
                sqlx::query("DELETE FROM kv WHERE scope = 'pricing'")
                    .execute(&self.pool)
                    .await?
            }
        };
        self.enforce_sidecar_modes()?;
        Ok(result.rows_affected() as usize)
    }

    pub async fn calculate_usage_cost(
        &self,
        provider: &str,
        model: &str,
        prompt_tokens: i64,
        completion_tokens: i64,
        cached_tokens: i64,
    ) -> Result<f64, DbError> {
        let overrides = self.load_pricing_overrides().await?;
        let synced = self.load_synced_pricing_catalog().await?;
        let Some(rate) = resolve_pricing_rate_with_catalog(&overrides, &synced, provider, model)
        else {
            return Ok(0.0);
        };
        Ok(compute_token_cost(
            rate,
            prompt_tokens,
            completion_tokens,
            cached_tokens,
        ))
    }
}

/// Computes USD cost from cache-inclusive `prompt_tokens`, `completion_tokens`, and `cached_tokens`.
pub(crate) fn compute_token_cost(
    rate: PricingRate,
    prompt_tokens: i64,
    completion_tokens: i64,
    cached_tokens: i64,
) -> f64 {
    let prompt = prompt_tokens.max(0);
    let cached = cached_tokens.max(0).min(prompt);
    let non_cached_input = prompt - cached;
    let completion = completion_tokens.max(0);
    let cached_rate = rate.cached.unwrap_or(rate.input);
    let total = (non_cached_input as f64) * rate.input
        + (cached as f64) * cached_rate
        + (completion as f64) * rate.output;
    total / 1_000_000.0
}

/// Resolves a model's rate using the 9router-parity fallback chain:
/// 1. User overrides (`kv` scope `pricing`)
/// 2. Provider-specific static overrides (`PROVIDER_PRICING`)
/// 3. Free model namespaces (`cline-free/` -> `$0`)
/// 4. Synced `models.dev` catalog (`kv` scope `pricing_catalog`)
/// 5. Canonical provider-agnostic `MODEL_PRICING` (with vendor-prefix stripping)
/// 6. Glob `PATTERN_PRICING`
pub(crate) fn resolve_pricing_rate_with_catalog(
    overrides: &BTreeMap<String, PricingRate>,
    synced_catalog: &BTreeMap<String, PricingRate>,
    provider: &str,
    model: &str,
) -> Option<PricingRate> {
    let model_trimmed = model.trim();
    if model_trimmed.is_empty() {
        return None;
    }
    if let Some(rate) = resolve_map_rate(overrides, provider, model_trimmed, true) {
        return Some(rate);
    }
    if let Some(rate) = resolve_provider_pricing(provider, model_trimmed) {
        return Some(rate);
    }
    if is_free_model(model_trimmed) {
        return Some(ZERO_RATE);
    }
    if let Some(rate) = resolve_synced_catalog_rate(synced_catalog, provider, model_trimmed) {
        return Some(rate);
    }
    resolve_canonical_or_pattern_pricing(model_trimmed)
}

fn resolve_synced_catalog_rate(
    synced: &BTreeMap<String, PricingRate>,
    provider: &str,
    model: &str,
) -> Option<PricingRate> {
    if synced.is_empty() {
        return None;
    }
    let prov_lower = provider.trim().to_ascii_lowercase();
    let model_lower = model.to_ascii_lowercase();
    let base_lower = strip_vendor_prefix(model).to_ascii_lowercase();
    if !prov_lower.is_empty() {
        let direct = format!("{prov_lower}/{model_lower}");
        if let Some(rate) = synced.get(&direct) {
            return Some(*rate);
        }
        if let Some(alias) = canonical_provider_alias(&prov_lower) {
            let aliased = format!("{alias}/{base_lower}");
            if let Some(rate) = synced.get(&aliased) {
                return Some(*rate);
            }
        }
    }
    synced
        .get(&model_lower)
        .or_else(|| synced.get(&base_lower))
        .copied()
}

fn resolve_map_rate(
    rates: &BTreeMap<String, PricingRate>,
    provider: &str,
    model: &str,
    allow_prefix: bool,
) -> Option<PricingRate> {
    if rates.is_empty() {
        return None;
    }
    let prov_lower = provider.trim().to_ascii_lowercase();
    let model_lower = model.to_ascii_lowercase();
    let base_lower = strip_vendor_prefix(model).to_ascii_lowercase();
    let qualified = format!("{prov_lower}/{model_lower}");

    for candidate in [&qualified, &model_lower, &base_lower] {
        if let Some((_, rate)) = rates
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(candidate))
        {
            return Some(*rate);
        }
    }

    if !allow_prefix {
        return None;
    }

    rates
        .iter()
        .filter(|(key, _)| {
            let key_lower = key.to_ascii_lowercase();
            qualified.starts_with(&key_lower)
                || model_lower.starts_with(&key_lower)
                || base_lower.starts_with(&key_lower)
        })
        .max_by_key(|(key, _)| key.len())
        .map(|(_, rate)| *rate)
}

fn parse_pricing_updates(
    updates: &Map<String, Value>,
) -> Result<Vec<(String, Option<String>)>, DbError> {
    let mut parsed = Vec::with_capacity(updates.len());
    for (model_key, value) in updates {
        let trimmed_key = model_key.trim();
        if trimmed_key.is_empty() {
            return Err(DbError::InvalidInput);
        }
        if value.is_null() {
            parsed.push((trimmed_key.to_owned(), None));
            continue;
        }
        let rate = parse_pricing_rate_value(value).map_err(|_| DbError::InvalidInput)?;
        let mut obj = Map::new();
        obj.insert("input".to_owned(), json!(rate.input));
        obj.insert("output".to_owned(), json!(rate.output));
        if let Some(cached) = rate.cached {
            obj.insert("cached".to_owned(), json!(cached));
        }
        let encoded =
            serde_json::to_string(&Value::Object(obj)).map_err(|_| DbError::InvalidInput)?;
        parsed.push((trimmed_key.to_owned(), Some(encoded)));
    }
    Ok(parsed)
}

const DEFAULT_PRICING_RATES: &[(&str, f64, f64, Option<f64>)] = &[
    ("openai/gpt-4o", 2.50, 10.00, Some(1.25)),
    ("openai/gpt-4o-mini", 0.15, 0.60, Some(0.075)),
    ("openai/gpt-4.1", 2.00, 8.00, Some(0.50)),
    ("openai/gpt-4.1-mini", 0.40, 1.60, Some(0.10)),
    ("openai/o3-mini", 1.10, 4.40, Some(0.55)),
    ("claude/claude-sonnet-4-20250514", 3.00, 15.00, Some(1.50)),
    ("claude/claude-3-5-sonnet", 3.00, 15.00, Some(1.50)),
    ("claude/claude-3-5-haiku", 0.80, 4.00, Some(0.08)),
    ("claude/claude-opus-4", 15.00, 75.00, Some(1.50)),
];

fn default_pricing_map() -> BTreeMap<String, PricingRate> {
    DEFAULT_PRICING_RATES
        .iter()
        .map(|&(model, input, output, cached)| {
            (
                model.to_owned(),
                PricingRate {
                    input,
                    output,
                    cached,
                },
            )
        })
        .collect()
}

pub(crate) fn parse_pricing_rate_value(val: &Value) -> Result<PricingRate, DbError> {
    let obj = val.as_object().ok_or(DbError::UnsupportedVersion)?;
    let input = obj
        .get("input")
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite() && *v >= 0.0)
        .ok_or(DbError::UnsupportedVersion)?;
    let output = obj
        .get("output")
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite() && *v >= 0.0)
        .ok_or(DbError::UnsupportedVersion)?;
    let cached = match obj.get("cached") {
        None | Some(Value::Null) => None,
        Some(v) => Some(
            v.as_f64()
                .filter(|n| n.is_finite() && *n >= 0.0)
                .ok_or(DbError::UnsupportedVersion)?,
        ),
    };
    Ok(PricingRate {
        input,
        output,
        cached,
    })
}

fn parse_pricing_rate_json(raw: &str) -> Result<PricingRate, DbError> {
    let val: Value = serde_json::from_str(raw).map_err(|_| DbError::UnsupportedVersion)?;
    parse_pricing_rate_value(&val)
}
