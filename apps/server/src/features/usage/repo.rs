use std::collections::BTreeSet;

use serde_json::{Map, Value, json};
use sqlx::Row;

use crate::shared::db_core::{
    Database, DbError, RequestDetailRecord, UsageDailyRecord, UsageHistoryRecord, UsageRecordInput,
    UsageSummary,
    helpers::{opt_str, req_str},
    sanitize_request_details_json,
};

use super::{
    key_usage::add_key_usage,
    pricing::{compute_token_cost, resolve_pricing_rate_with_catalog},
};

pub(crate) struct RequestDetailFilters {
    pub provider: Option<String>,
    pub model: Option<String>,
    pub status: Option<i64>,
    pub start: Option<String>,
    pub end: Option<String>,
}

pub(crate) struct RecentUsageFeedRow {
    pub timestamp: String,
    pub provider: Option<String>,
    pub model: Option<String>,
    pub requested_model: Option<String>,
    pub prompt_tokens: i64,
    pub completion_tokens: i64,
    pub cached_tokens: i64,
    pub status: i64,
}

pub(crate) fn extract_requested_model_from_meta(meta: Option<&str>) -> Option<String> {
    let raw = meta?;
    let parsed: Value = serde_json::from_str(raw).ok()?;
    parsed
        .get("requestedModel")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

impl Database {
    pub async fn record_usage_and_detail(&self, input: &UsageRecordInput) -> Result<(), DbError> {
        if input.timestamp.trim().is_empty()
            || input.date_key.trim().is_empty()
            || input.detail_id.trim().is_empty()
        {
            return Err(DbError::InvalidInput);
        }
        let mut sanitized_detail = input.detail_data.clone();
        sanitize_request_details_json(&mut sanitized_detail);
        let encoded_detail =
            serde_json::to_string(&sanitized_detail).map_err(|_| DbError::InvalidInput)?;

        let mut tx = self.pool.begin().await?;
        sqlx::query(
            "INSERT INTO usageHistory (timestamp, provider, model, connectionId, apiKeyId, endpoint, promptTokens, completionTokens, cachedTokens, cost, meta) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&input.timestamp)
        .bind(&input.provider)
        .bind(&input.model)
        .bind(&input.connection_id)
        .bind(&input.api_key_id)
        .bind(&input.endpoint)
        .bind(input.prompt_tokens)
        .bind(input.completion_tokens)
        .bind(input.cached_tokens)
        .bind(input.cost)
        .bind(&input.meta)
        .execute(&mut *tx)
        .await?;

        if let Some(key) = input
            .api_key_id
            .as_deref()
            .filter(|key| !key.trim().is_empty())
        {
            add_key_usage(
                &mut tx,
                key,
                &input.timestamp,
                input.prompt_tokens,
                input.completion_tokens,
            )
            .await?;
        }
        upsert_daily_usage_rollup(&mut tx, input).await?;
        crate::features::privacy::rollup::record_findings(
            &mut tx,
            &sanitized_detail,
            input.api_key_id.as_deref(),
            &input.timestamp,
        )
        .await;

        sqlx::query(
            "INSERT OR REPLACE INTO requestDetails (id, timestamp, provider, model, connectionId, status, data) VALUES (?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&input.detail_id)
        .bind(&input.timestamp)
        .bind(&input.provider)
        .bind(&input.model)
        .bind(&input.connection_id)
        .bind(input.status)
        .bind(encoded_detail)
        .execute(&mut *tx)
        .await?;

        tx.commit().await?;
        self.enforce_sidecar_modes()?;
        Ok(())
    }

    pub async fn query_usage_summary(&self) -> Result<UsageSummary, DbError> {
        let mut tx = self.pool.begin().await?;
        let agg = sqlx::query(
            "SELECT COUNT(*) AS cnt, COALESCE(SUM(promptTokens), 0) AS p_tok, COALESCE(SUM(completionTokens), 0) AS c_tok, COALESCE(SUM(cachedTokens), 0) AS cached_tok, COALESCE(SUM(cost), 0.0) AS t_cost FROM usageHistory",
        )
        .fetch_one(&mut *tx)
        .await?;
        let daily_rows =
            sqlx::query("SELECT dateKey, data FROM usageDaily ORDER BY dateKey DESC LIMIT 90")
                .fetch_all(&mut *tx)
                .await?;
        let mut daily = Vec::with_capacity(daily_rows.len());
        for row in daily_rows {
            let raw: String = row.get("data");
            let data: Value =
                serde_json::from_str(&raw).map_err(|_| DbError::UnsupportedVersion)?;
            daily.push(UsageDailyRecord {
                date_key: row.get("dateKey"),
                data,
            });
        }
        let hist_rows = sqlx::query(
            "SELECT id, timestamp, provider, model, connectionId, apiKeyId, endpoint, promptTokens, completionTokens, cachedTokens, cost, meta FROM usageHistory ORDER BY id DESC LIMIT 100",
        )
        .fetch_all(&mut *tx)
        .await?;
        let history = hist_rows.into_iter().map(usage_history_from_row).collect();
        tx.commit().await?;
        Ok(UsageSummary {
            total_requests: agg.get("cnt"),
            total_prompt_tokens: agg.get("p_tok"),
            total_completion_tokens: agg.get("c_tok"),
            total_cached_tokens: agg.get("cached_tok"),
            total_cost: agg.get("t_cost"),
            daily,
            history,
        })
    }

    pub(crate) async fn query_usage_period(
        &self,
        bounds: Option<(&str, &str)>,
    ) -> Result<UsageSummary, DbError> {
        let Some((start, end)) = bounds else {
            return self.query_usage_summary().await;
        };
        let mut tx = self.pool.begin().await?;
        let agg = sqlx::query("SELECT COUNT(*) AS cnt, COALESCE(SUM(promptTokens), 0) AS p_tok, COALESCE(SUM(completionTokens), 0) AS c_tok, COALESCE(SUM(cachedTokens), 0) AS cached_tok, COALESCE(SUM(cost), 0.0) AS t_cost FROM usageHistory WHERE timestamp >= ? AND timestamp <= ?")
            .bind(start).bind(end).fetch_one(&mut *tx).await?;
        let rows = sqlx::query("SELECT substr(timestamp, 1, 10) AS dateKey, COUNT(*) AS requests, COALESCE(SUM(promptTokens), 0) AS prompt, COALESCE(SUM(completionTokens), 0) AS completion, COALESCE(SUM(cachedTokens), 0) AS cached, COALESCE(SUM(cost), 0.0) AS cost FROM usageHistory WHERE timestamp >= ? AND timestamp <= ? GROUP BY substr(timestamp, 1, 10) ORDER BY dateKey DESC")
            .bind(start).bind(end).fetch_all(&mut *tx).await?;
        let daily = rows.into_iter().map(|row| {
            let prompt: i64 = row.get("prompt");
            let completion: i64 = row.get("completion");
            let cached: i64 = row.get("cached");
            UsageDailyRecord { date_key: row.get("dateKey"), data: json!({"requests": row.get::<i64, _>("requests"), "promptTokens": prompt, "completionTokens": completion, "cachedTokens": cached, "totalTokens": prompt.saturating_add(completion), "cost": row.get::<f64, _>("cost")}) }
        }).collect();
        let rows = sqlx::query("SELECT id, timestamp, provider, model, connectionId, apiKeyId, endpoint, promptTokens, completionTokens, cachedTokens, cost, meta FROM usageHistory WHERE timestamp >= ? AND timestamp <= ? ORDER BY id DESC LIMIT 100")
            .bind(start).bind(end).fetch_all(&mut *tx).await?;
        let history = rows.into_iter().map(usage_history_from_row).collect();
        tx.commit().await?;
        Ok(UsageSummary {
            total_requests: agg.get("cnt"),
            total_prompt_tokens: agg.get("p_tok"),
            total_completion_tokens: agg.get("c_tok"),
            total_cached_tokens: agg.get("cached_tok"),
            total_cost: agg.get("t_cost"),
            daily,
            history,
        })
    }

    pub(crate) async fn query_usage_history_page(
        &self,
        bounds: Option<(&str, &str)>,
        limit: i64,
        offset: i64,
    ) -> Result<(i64, Vec<UsageHistoryRecord>), DbError> {
        let mut tx = self.pool.begin().await?;
        let (start, end) = bounds.map_or((None, None), |(s, e)| (Some(s), Some(e)));
        let total: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM usageHistory WHERE (? IS NULL OR timestamp >= ?) AND (? IS NULL OR timestamp <= ?)")
            .bind(start).bind(start).bind(end).bind(end).fetch_one(&mut *tx).await?;
        let rows = sqlx::query("SELECT id, timestamp, provider, model, connectionId, apiKeyId, endpoint, promptTokens, completionTokens, cachedTokens, cost, meta FROM usageHistory WHERE (? IS NULL OR timestamp >= ?) AND (? IS NULL OR timestamp <= ?) ORDER BY id DESC LIMIT ? OFFSET ?")
            .bind(start).bind(start).bind(end).bind(end).bind(limit).bind(offset).fetch_all(&mut *tx).await?;
        tx.commit().await?;
        Ok((
            total,
            rows.into_iter().map(usage_history_from_row).collect(),
        ))
    }

    pub async fn list_request_details_sanitized(
        &self,
        limit: i64,
    ) -> Result<Vec<RequestDetailRecord>, DbError> {
        let bounded = limit.clamp(1, 500);
        let rows = sqlx::query(
            "SELECT id, timestamp, provider, model, connectionId, status, data FROM requestDetails ORDER BY timestamp DESC, id DESC LIMIT ?",
        )
        .bind(bounded)
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter().map(request_detail_from_row).collect()
    }

    pub(crate) async fn list_request_detail_options(
        &self,
    ) -> Result<(Vec<String>, Vec<String>), DbError> {
        let rows = sqlx::query(
            "SELECT DISTINCT provider, model FROM requestDetails WHERE (provider IS NOT NULL AND provider <> '') OR (model IS NOT NULL AND model <> '') ORDER BY provider ASC, model ASC",
        )
        .fetch_all(&self.pool)
        .await?;
        let mut providers = std::collections::BTreeSet::new();
        let mut models = std::collections::BTreeSet::new();
        for row in rows {
            let provider: Option<String> = row.try_get("provider")?;
            let model: Option<String> = row.try_get("model")?;
            if let Some(provider) = provider.filter(|value| !value.is_empty()) {
                providers.insert(provider);
            }
            if let Some(model) = model.filter(|value| !value.is_empty()) {
                models.insert(model);
            }
        }
        Ok((
            providers.into_iter().collect(),
            models.into_iter().collect(),
        ))
    }

    pub(crate) async fn list_request_detail_ids(&self) -> Result<Vec<String>, DbError> {
        Ok(sqlx::query_scalar("SELECT id FROM requestDetails")
            .fetch_all(&self.pool)
            .await?)
    }

    pub(crate) async fn get_request_detail_sanitized(
        &self,
        id: &str,
    ) -> Result<Option<RequestDetailRecord>, DbError> {
        let row = sqlx::query(
            "SELECT id, timestamp, provider, model, connectionId, status, data FROM requestDetails WHERE id = ?",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await?;
        row.map(request_detail_from_row).transpose()
    }

    pub(crate) async fn list_request_details_sanitized_page(
        &self,
        filters: &RequestDetailFilters,
        limit: i64,
        offset: i64,
    ) -> Result<(i64, Vec<RequestDetailRecord>), DbError> {
        let mut tx = self.pool.begin().await?;
        let total: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM requestDetails WHERE (? IS NULL OR provider = ?) AND (? IS NULL OR model = ?) AND (? IS NULL OR status = ?) AND (? IS NULL OR timestamp >= ?) AND (? IS NULL OR timestamp <= ?)",
        )
        .bind(filters.provider.as_deref())
        .bind(filters.provider.as_deref())
        .bind(filters.model.as_deref())
        .bind(filters.model.as_deref())
        .bind(filters.status)
        .bind(filters.status)
        .bind(filters.start.as_deref())
        .bind(filters.start.as_deref())
        .bind(filters.end.as_deref())
        .bind(filters.end.as_deref())
        .fetch_one(&mut *tx)
        .await?;
        let rows = sqlx::query(
            "SELECT id, timestamp, provider, model, connectionId, status, data FROM requestDetails WHERE (? IS NULL OR provider = ?) AND (? IS NULL OR model = ?) AND (? IS NULL OR status = ?) AND (? IS NULL OR timestamp >= ?) AND (? IS NULL OR timestamp <= ?) ORDER BY timestamp DESC, id DESC LIMIT ? OFFSET ?",
        )
        .bind(filters.provider.as_deref())
        .bind(filters.provider.as_deref())
        .bind(filters.model.as_deref())
        .bind(filters.model.as_deref())
        .bind(filters.status)
        .bind(filters.status)
        .bind(filters.start.as_deref())
        .bind(filters.start.as_deref())
        .bind(filters.end.as_deref())
        .bind(filters.end.as_deref())
        .bind(limit)
        .bind(offset)
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok((
            total,
            rows.into_iter()
                .map(request_detail_from_row)
                .collect::<Result<_, _>>()?,
        ))
    }

    pub(crate) async fn list_recent_usage_feed(
        &self,
        limit: i64,
    ) -> Result<Vec<RecentUsageFeedRow>, DbError> {
        let bounded = limit.clamp(1, 50);
        let rows = sqlx::query(
            "SELECT h.timestamp, h.provider, h.model, h.meta, h.promptTokens, h.completionTokens, h.cachedTokens, COALESCE((SELECT d.status FROM requestDetails d WHERE d.timestamp = h.timestamp AND d.provider IS h.provider AND d.model IS h.model ORDER BY d.rowid DESC LIMIT 1), 200) AS status FROM usageHistory h ORDER BY h.id DESC LIMIT ?",
        )
        .bind(bounded)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(|row| {
                let meta: Option<String> = row.get("meta");
                RecentUsageFeedRow {
                    timestamp: row.get("timestamp"),
                    provider: row.get("provider"),
                    model: row.get("model"),
                    requested_model: extract_requested_model_from_meta(meta.as_deref()),
                    prompt_tokens: row.get("promptTokens"),
                    completion_tokens: row.get("completionTokens"),
                    cached_tokens: row.get("cachedTokens"),
                    status: row.get("status"),
                }
            })
            .collect())
    }

    /// Recomputes `cost` for historical `usageHistory` rows saved with `cost = 0.0`
    /// and syncs affected `usageDaily` cost rollups. Idempotent: rows that already
    /// have `cost > 0` or still resolve to `0` are left untouched.
    pub async fn backfill_zero_usage_costs(&self) -> Result<usize, DbError> {
        let table = self.pricing_table().await?;
        let rows = sqlx::query(
            "SELECT id, substr(timestamp, 1, 10) AS dateKey, provider, model, promptTokens, completionTokens, cachedTokens FROM usageHistory WHERE cost = 0.0 AND (promptTokens > 0 OR completionTokens > 0)",
        )
        .fetch_all(&self.pool)
        .await?;
        let mut updates: Vec<(i64, String, f64)> = Vec::new();
        for row in rows {
            let id: i64 = row.get("id");
            let date_key: String = row.get("dateKey");
            let provider: Option<String> = row.get("provider");
            let model: Option<String> = row.get("model");
            let prompt: i64 = row.get("promptTokens");
            let completion: i64 = row.get("completionTokens");
            let cached: i64 = row.get("cachedTokens");
            let Some(rate) = resolve_pricing_rate_with_catalog(
                &table.overrides,
                &table.synced,
                provider.as_deref().unwrap_or(""),
                model.as_deref().unwrap_or(""),
            ) else {
                continue;
            };
            let cost = compute_token_cost(rate, prompt, completion, cached);
            if cost.is_finite() && cost > 0.0 {
                updates.push((id, date_key, cost));
            }
        }
        if updates.is_empty() {
            return Ok(0);
        }
        let mut affected_days = BTreeSet::new();
        let mut tx = self.pool.begin().await?;
        for (id, date_key, cost) in &updates {
            sqlx::query("UPDATE usageHistory SET cost = ? WHERE id = ? AND cost = 0.0")
                .bind(*cost)
                .bind(*id)
                .execute(&mut *tx)
                .await?;
            affected_days.insert(date_key.clone());
        }
        recompute_daily_cost_rollups(&mut tx, &affected_days).await?;
        tx.commit().await?;
        self.enforce_sidecar_modes()?;
        Ok(updates.len())
    }
}

async fn recompute_daily_cost_rollups(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    affected_days: &BTreeSet<String>,
) -> Result<(), DbError> {
    for date_key in affected_days {
        let Some(raw) =
            sqlx::query_scalar::<_, String>("SELECT data FROM usageDaily WHERE dateKey = ?")
                .bind(date_key)
                .fetch_optional(&mut **tx)
                .await?
        else {
            continue;
        };
        let Ok(Value::Object(mut daily_map)) = serde_json::from_str::<Value>(&raw) else {
            continue;
        };
        let total_cost: f64 = sqlx::query_scalar(
            "SELECT COALESCE(SUM(cost), 0.0) FROM usageHistory WHERE substr(timestamp, 1, 10) = ?",
        )
        .bind(date_key)
        .fetch_one(&mut **tx)
        .await?;
        daily_map.insert("cost".to_owned(), json!(total_cost));
        let encoded =
            serde_json::to_string(&Value::Object(daily_map)).map_err(|_| DbError::InvalidInput)?;
        sqlx::query("UPDATE usageDaily SET data = ? WHERE dateKey = ?")
            .bind(encoded)
            .bind(date_key)
            .execute(&mut **tx)
            .await?;
    }
    Ok(())
}

async fn upsert_daily_usage_rollup(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    input: &UsageRecordInput,
) -> Result<(), DbError> {
    let existing_daily: Option<String> =
        sqlx::query_scalar("SELECT data FROM usageDaily WHERE dateKey = ?")
            .bind(&input.date_key)
            .fetch_optional(&mut **tx)
            .await?;
    let mut daily_map = match existing_daily {
        Some(raw) => match serde_json::from_str::<Value>(&raw) {
            Ok(Value::Object(map)) => map,
            _ => return Err(DbError::UnsupportedVersion),
        },
        None => Map::new(),
    };
    let prev_req = daily_map
        .get("requests")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let prev_prompt = daily_map
        .get("promptTokens")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let prev_comp = daily_map
        .get("completionTokens")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let prev_cached = daily_map
        .get("cachedTokens")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let prev_cost = daily_map.get("cost").and_then(Value::as_f64).unwrap_or(0.0);

    let next_prompt = prev_prompt.saturating_add(input.prompt_tokens);
    let next_comp = prev_comp.saturating_add(input.completion_tokens);
    let next_cached = prev_cached.saturating_add(input.cached_tokens);
    daily_map.insert("requests".to_owned(), json!(prev_req.saturating_add(1)));
    daily_map.insert("promptTokens".to_owned(), json!(next_prompt));
    daily_map.insert("completionTokens".to_owned(), json!(next_comp));
    daily_map.insert("cachedTokens".to_owned(), json!(next_cached));
    daily_map.insert(
        "totalTokens".to_owned(),
        json!(next_prompt.saturating_add(next_comp)),
    );
    daily_map.insert("cost".to_owned(), json!(prev_cost + input.cost));

    let encoded_daily =
        serde_json::to_string(&Value::Object(daily_map)).map_err(|_| DbError::InvalidInput)?;
    sqlx::query("INSERT OR REPLACE INTO usageDaily (dateKey, data) VALUES (?, ?)")
        .bind(&input.date_key)
        .bind(encoded_daily)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

fn request_detail_from_row(row: sqlx::sqlite::SqliteRow) -> Result<RequestDetailRecord, DbError> {
    let raw_data: String = row.get("data");
    let mut data: Value =
        serde_json::from_str(&raw_data).map_err(|_| DbError::UnsupportedVersion)?;
    sanitize_request_details_json(&mut data);
    Ok(RequestDetailRecord {
        id: row.get("id"),
        timestamp: row.get("timestamp"),
        provider: row.get("provider"),
        model: row.get("model"),
        connection_id: row.get("connectionId"),
        status: row.get("status"),
        data,
    })
}

fn usage_history_from_row(row: sqlx::sqlite::SqliteRow) -> UsageHistoryRecord {
    UsageHistoryRecord {
        id: row.get("id"),
        timestamp: row.get("timestamp"),
        provider: row.get("provider"),
        model: row.get("model"),
        connection_id: row.get("connectionId"),
        api_key_id: row.get("apiKeyId"),
        endpoint: row.get("endpoint"),
        prompt_tokens: row.get("promptTokens"),
        completion_tokens: row.get("completionTokens"),
        cached_tokens: row.get("cachedTokens"),
        cost: row.get("cost"),
        meta: row.get("meta"),
    }
}

pub(crate) async fn insert_usage_history_row(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    item: &Value,
) -> Result<(), DbError> {
    let obj = item.as_object().ok_or(DbError::InvalidInput)?;
    sqlx::query(
        "INSERT INTO usageHistory (timestamp, provider, model, connectionId, apiKeyId, endpoint, promptTokens, completionTokens, cachedTokens, cost, meta) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(req_str(obj, "timestamp")?)
    .bind(opt_str(obj, "provider")?)
    .bind(opt_str(obj, "model")?)
    .bind(opt_str(obj, "connectionId")?)
    .bind(opt_str(obj, "apiKeyId")?)
    .bind(opt_str(obj, "endpoint")?)
    .bind(obj.get("promptTokens").and_then(Value::as_i64).unwrap_or(0).max(0))
    .bind(obj.get("completionTokens").and_then(Value::as_i64).unwrap_or(0).max(0))
    .bind(obj.get("cachedTokens").and_then(Value::as_i64).unwrap_or(0).max(0))
    .bind(obj.get("cost").and_then(Value::as_f64).unwrap_or(0.0))
    .bind(opt_str(obj, "meta")?)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

pub(crate) async fn insert_usage_daily_row(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    item: &Value,
) -> Result<(), DbError> {
    let obj = item.as_object().ok_or(DbError::InvalidInput)?;
    let data = serde_json::to_string(obj.get("data").ok_or(DbError::InvalidInput)?)
        .map_err(|_| DbError::InvalidInput)?;
    sqlx::query("INSERT INTO usageDaily (dateKey, data) VALUES (?, ?)")
        .bind(req_str(obj, "dateKey")?)
        .bind(data)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

pub(crate) async fn insert_request_detail_row(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    item: &Value,
) -> Result<(), DbError> {
    let obj = item.as_object().ok_or(DbError::InvalidInput)?;
    let mut data_val = obj.get("data").cloned().ok_or(DbError::InvalidInput)?;
    sanitize_request_details_json(&mut data_val);
    let data = serde_json::to_string(&data_val).map_err(|_| DbError::InvalidInput)?;
    sqlx::query(
        "INSERT INTO requestDetails (id, timestamp, provider, model, connectionId, status, data) VALUES (?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(req_str(obj, "id")?)
    .bind(req_str(obj, "timestamp")?)
    .bind(opt_str(obj, "provider")?)
    .bind(opt_str(obj, "model")?)
    .bind(opt_str(obj, "connectionId")?)
    .bind(obj.get("status").and_then(Value::as_i64).ok_or(DbError::InvalidInput)?)
    .bind(data)
    .execute(&mut **tx)
    .await?;
    Ok(())
}
