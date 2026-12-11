use std::collections::BTreeMap;

use serde_json::{Map, Value, json};
use sqlx::Row;

use crate::shared::db_core::{Database, DbError, PricingRate};

impl Database {
    pub async fn list_pricing(
        &self,
    ) -> Result<(BTreeMap<String, PricingRate>, BTreeMap<String, PricingRate>), DbError> {
        let rows = sqlx::query("SELECT key, value FROM kv WHERE scope = 'pricing' ORDER BY key")
            .fetch_all(&self.pool)
            .await?;
        let defaults = default_pricing_map();
        let mut overrides = BTreeMap::new();
        for row in rows {
            let key: String = row.get("key");
            let raw: String = row.get("value");
            if let Ok(rate) = parse_pricing_rate_json(&raw) {
                overrides.insert(key, rate);
            }
        }
        let mut effective = defaults;
        for (key, rate) in &overrides {
            effective.insert(key.clone(), *rate);
        }
        Ok((effective, overrides))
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
    ) -> Result<f64, DbError> {
        let (effective, _) = self.list_pricing().await?;
        let Some(rate) = resolve_pricing_rate(&effective, provider, model) else {
            return Ok(0.0);
        };
        let p = prompt_tokens.max(0) as f64;
        let c = completion_tokens.max(0) as f64;
        Ok(((p * rate.input) + (c * rate.output)) / 1_000_000.0)
    }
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
        let obj = value.as_object().ok_or(DbError::InvalidInput)?;
        let input = obj
            .get("input")
            .and_then(Value::as_f64)
            .filter(|v| v.is_finite() && *v >= 0.0)
            .ok_or(DbError::InvalidInput)?;
        let output = obj
            .get("output")
            .and_then(Value::as_f64)
            .filter(|v| v.is_finite() && *v >= 0.0)
            .ok_or(DbError::InvalidInput)?;
        let encoded = serde_json::to_string(&json!({ "input": input, "output": output }))
            .map_err(|_| DbError::InvalidInput)?;
        parsed.push((trimmed_key.to_owned(), Some(encoded)));
    }
    Ok(parsed)
}

const DEFAULT_PRICING_RATES: &[(&str, f64, f64)] = &[
    ("openai/gpt-4o", 2.50, 10.00),
    ("openai/gpt-4o-mini", 0.15, 0.60),
    ("openai/gpt-4.1", 2.00, 8.00),
    ("openai/gpt-4.1-mini", 0.40, 1.60),
    ("openai/o3-mini", 1.10, 4.40),
    ("claude/claude-sonnet-4-20250514", 3.00, 15.00),
    ("claude/claude-3-5-sonnet", 3.00, 15.00),
    ("claude/claude-3-5-haiku", 0.80, 4.00),
    ("claude/claude-opus-4", 15.00, 75.00),
];

fn default_pricing_map() -> BTreeMap<String, PricingRate> {
    DEFAULT_PRICING_RATES
        .iter()
        .map(|&(model, input, output)| (model.to_owned(), PricingRate { input, output }))
        .collect()
}

fn parse_pricing_rate_json(raw: &str) -> Result<PricingRate, DbError> {
    let val: Value = serde_json::from_str(raw).map_err(|_| DbError::UnsupportedVersion)?;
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
    Ok(PricingRate { input, output })
}

fn resolve_pricing_rate(
    rates: &BTreeMap<String, PricingRate>,
    provider: &str,
    model: &str,
) -> Option<PricingRate> {
    let model_trimmed = model.trim();
    if model_trimmed.is_empty() {
        return None;
    }
    let qualified = format!("{}/{model_trimmed}", provider.trim().to_ascii_lowercase());
    let model_lower = model_trimmed.to_ascii_lowercase();

    for candidate in [&qualified, &model_lower] {
        if let Some((_, rate)) = rates
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(candidate))
        {
            return Some(*rate);
        }
    }

    // Longest-prefix match supports dated model IDs (e.g. claude-3-5-sonnet-20241022)
    // without letting "gpt-4o" shadow "gpt-4o-mini".
    rates
        .iter()
        .filter(|(key, _)| {
            let key_lower = key.to_ascii_lowercase();
            qualified.starts_with(&key_lower) || model_lower.starts_with(&key_lower)
        })
        .max_by_key(|(key, _)| key.len())
        .map(|(_, rate)| *rate)
}
