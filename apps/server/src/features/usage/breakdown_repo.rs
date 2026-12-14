use std::collections::{HashMap, HashSet};

use sqlx::Row;

use crate::shared::db_core::{
    Database, DbError, UsageBreakdown, UsageBreakdownDimension, UsageBreakdownItem,
    UsageModelProviderDetail,
};

use super::repo::extract_requested_model_from_meta;

struct GroupRow {
    id: Option<String>,
    requests: i64,
    prompt_tokens: i64,
    completion_tokens: i64,
    cached_tokens: i64,
    cost: f64,
    total_tokens: i64,
    last_used: Option<String>,
}

type LabelResolver = fn(&Option<String>, &HashMap<String, String>) -> (String, bool);

impl Database {
    pub(crate) async fn query_usage_breakdown(
        &self,
        bounds: Option<(&str, &str)>,
        limit: i64,
    ) -> Result<UsageBreakdown, DbError> {
        let groups = self.load_group_dimensions(bounds, limit).await?;
        let labels = self.load_dimension_labels(&groups).await?;
        let model_details = self.query_model_provider_details(bounds, &labels.0).await?;
        Ok(UsageBreakdown {
            providers: resolve_dimension(groups.0, limit, provider_label, &labels.0),
            models: resolve_dimension(groups.1, limit, model_label, &HashMap::new()),
            accounts: resolve_dimension(groups.2, limit, account_label, &labels.1),
            api_keys: resolve_dimension(groups.3, limit, api_key_label, &labels.2),
            model_details,
        })
    }

    async fn load_group_dimensions(
        &self,
        bounds: Option<(&str, &str)>,
        limit: i64,
    ) -> Result<(Vec<GroupRow>, Vec<GroupRow>, Vec<GroupRow>, Vec<GroupRow>), DbError> {
        let extra = limit.checked_add(1).ok_or(DbError::Internal)?;
        Ok((
            self.group_dimension("provider", bounds, extra).await?,
            self.group_dimension("model", bounds, extra).await?,
            self.group_dimension("connectionId", bounds, extra).await?,
            self.group_dimension("apiKeyId", bounds, extra).await?,
        ))
    }

    async fn load_dimension_labels(
        &self,
        groups: &(Vec<GroupRow>, Vec<GroupRow>, Vec<GroupRow>, Vec<GroupRow>),
    ) -> Result<
        (
            HashMap<String, String>,
            HashMap<String, String>,
            HashMap<String, String>,
        ),
        DbError,
    > {
        Ok((
            self.labels("providerNodes", &groups.0).await?,
            self.labels("providerConnections", &groups.2).await?,
            self.labels("apiKeys", &groups.3).await?,
        ))
    }

    async fn group_dimension(
        &self,
        column: &str,
        bounds: Option<(&str, &str)>,
        limit: i64,
    ) -> Result<Vec<GroupRow>, DbError> {
        let mut sql = sqlx::QueryBuilder::<sqlx::Sqlite>::new("SELECT ");
        sql.push(match column {
            "provider" => "provider",
            "model" => "model",
            "connectionId" => "connectionId",
            "apiKeyId" => "apiKeyId",
            _ => return Err(DbError::Internal),
        });
        sql.push(" AS dimension_id, COUNT(*) AS requests, SUM(promptTokens) AS prompt, SUM(completionTokens) AS completion, SUM(cachedTokens) AS cached, SUM(cost) AS cost, MAX(timestamp) AS last_used FROM usageHistory");
        if let Some((start, end)) = bounds {
            sql.push(" WHERE timestamp >= ")
                .push_bind(start)
                .push(" AND timestamp <= ")
                .push_bind(end);
        }
        sql.push(" GROUP BY dimension_id ORDER BY cost DESC, requests DESC, dimension_id IS NULL ASC, dimension_id ASC LIMIT ")
            .push_bind(limit);
        let rows = sql
            .build()
            .fetch_all(&self.pool)
            .await
            .map_err(|_| DbError::Internal)?;
        rows.into_iter().map(parse_group_row).collect()
    }

    async fn labels(
        &self,
        table: &str,
        groups: &[GroupRow],
    ) -> Result<HashMap<String, String>, DbError> {
        let ids = groups
            .iter()
            .filter_map(|row| row.id.clone())
            .collect::<HashSet<_>>();
        if ids.is_empty() {
            return Ok(HashMap::new());
        }
        let mut query = sqlx::QueryBuilder::<sqlx::Sqlite>::new("SELECT id, name FROM ");
        query.push(match table {
            "providerNodes" => "providerNodes",
            "providerConnections" => "providerConnections",
            "apiKeys" => "apiKeys",
            _ => return Err(DbError::Internal),
        });
        query.push(" WHERE id IN (");
        let mut separated = query.separated(",");
        for id in &ids {
            separated.push_bind(id);
        }
        separated.push_unseparated(")");
        let mut result = HashMap::new();
        for row in query
            .build()
            .fetch_all(&self.pool)
            .await
            .map_err(|_| DbError::Internal)?
        {
            let id: String = row.try_get("id").map_err(|_| DbError::Internal)?;
            let name: String = row.try_get("name").map_err(|_| DbError::Internal)?;
            result.insert(id.clone(), if name.is_empty() { id } else { name });
        }
        Ok(result)
    }

    async fn query_model_provider_details(
        &self,
        bounds: Option<(&str, &str)>,
        known_provider_labels: &HashMap<String, String>,
    ) -> Result<Vec<UsageModelProviderDetail>, DbError> {
        let mut sql = sqlx::QueryBuilder::<sqlx::Sqlite>::new(
            "SELECT model, provider, meta, COUNT(*) AS requests, SUM(promptTokens) AS prompt, SUM(completionTokens) AS completion, SUM(cachedTokens) AS cached, SUM(cost) AS cost, MAX(timestamp) AS last_used FROM usageHistory",
        );
        if let Some((start, end)) = bounds {
            sql.push(" WHERE timestamp >= ")
                .push_bind(start)
                .push(" AND timestamp <= ")
                .push_bind(end);
        }
        sql.push(" GROUP BY model, provider, meta ORDER BY cost DESC, requests DESC, model IS NULL ASC, model ASC LIMIT 200");
        let rows = sql
            .build()
            .fetch_all(&self.pool)
            .await
            .map_err(|_| DbError::Internal)?;

        let mut extra_ids = HashSet::new();
        for row in &rows {
            if let Ok(Some(pid)) = row.try_get::<Option<String>, _>("provider")
                && !known_provider_labels.contains_key(&pid)
            {
                extra_ids.insert(pid);
            }
        }
        let mut merged_labels = known_provider_labels.clone();
        if !extra_ids.is_empty() {
            let extra_groups: Vec<GroupRow> = extra_ids
                .into_iter()
                .map(|id| GroupRow {
                    id: Some(id),
                    requests: 0,
                    prompt_tokens: 0,
                    completion_tokens: 0,
                    cached_tokens: 0,
                    cost: 0.0,
                    total_tokens: 0,
                    last_used: None,
                })
                .collect();
            merged_labels.extend(self.labels("providerNodes", &extra_groups).await?);
        }

        let mut details = Vec::with_capacity(rows.len());
        for row in rows {
            let cost: f64 = row.try_get("cost").map_err(|_| DbError::Internal)?;
            if !cost.is_finite() {
                return Err(DbError::Internal);
            }
            let prompt_tokens: i64 = row.try_get("prompt").map_err(|_| DbError::Internal)?;
            let completion_tokens: i64 =
                row.try_get("completion").map_err(|_| DbError::Internal)?;
            let cached_tokens: i64 = row.try_get("cached").map_err(|_| DbError::Internal)?;
            let total_tokens = prompt_tokens
                .checked_add(completion_tokens)
                .ok_or(DbError::Internal)?;
            let model_opt: Option<String> = row.try_get("model").map_err(|_| DbError::Internal)?;
            let provider_id: Option<String> =
                row.try_get("provider").map_err(|_| DbError::Internal)?;
            let meta: Option<String> = row.try_get("meta").map_err(|_| DbError::Internal)?;
            let (prov_label, prov_missing) = provider_label(&provider_id, &merged_labels);
            details.push(UsageModelProviderDetail {
                model: model_opt.unwrap_or_else(|| "No model".to_owned()),
                provider_id,
                provider_label: prov_label,
                provider_missing: prov_missing,
                requested_model: extract_requested_model_from_meta(meta.as_deref()),
                requests: row.try_get("requests").map_err(|_| DbError::Internal)?,
                prompt_tokens,
                completion_tokens,
                cached_tokens,
                total_tokens,
                cost,
                last_used: row.try_get("last_used").map_err(|_| DbError::Internal)?,
            });
        }
        Ok(details)
    }
}

fn parse_group_row(row: sqlx::sqlite::SqliteRow) -> Result<GroupRow, DbError> {
    let cost: f64 = row.try_get("cost").map_err(|_| DbError::Internal)?;
    if !cost.is_finite() {
        return Err(DbError::Internal);
    }
    let prompt_tokens: i64 = row.try_get("prompt").map_err(|_| DbError::Internal)?;
    let completion_tokens: i64 = row.try_get("completion").map_err(|_| DbError::Internal)?;
    let cached_tokens: i64 = row.try_get("cached").map_err(|_| DbError::Internal)?;
    let total_tokens = prompt_tokens
        .checked_add(completion_tokens)
        .ok_or(DbError::Internal)?;
    Ok(GroupRow {
        id: row.try_get("dimension_id").map_err(|_| DbError::Internal)?,
        requests: row.try_get("requests").map_err(|_| DbError::Internal)?,
        prompt_tokens,
        completion_tokens,
        cached_tokens,
        cost,
        total_tokens,
        last_used: row.try_get("last_used").map_err(|_| DbError::Internal)?,
    })
}

fn provider_label(id: &Option<String>, labels: &HashMap<String, String>) -> (String, bool) {
    match id {
        Some(id) => labels
            .get(id)
            .map_or((id.clone(), true), |name| (name.clone(), false)),
        None => ("No provider".to_owned(), false),
    }
}

fn model_label(id: &Option<String>, _: &HashMap<String, String>) -> (String, bool) {
    id.clone()
        .map_or(("No model".to_owned(), false), |id| (id, false))
}

fn account_label(id: &Option<String>, labels: &HashMap<String, String>) -> (String, bool) {
    match id {
        Some(id) => labels
            .get(id)
            .map_or(("Deleted account".to_owned(), true), |name| {
                (name.clone(), false)
            }),
        None => ("No account".to_owned(), false),
    }
}

fn api_key_label(id: &Option<String>, labels: &HashMap<String, String>) -> (String, bool) {
    match id {
        Some(id) => labels
            .get(id)
            .map_or(("Deleted API key".to_owned(), true), |name| {
                (name.clone(), false)
            }),
        None => ("No API key".to_owned(), false),
    }
}

fn resolve_dimension(
    groups: Vec<GroupRow>,
    limit: i64,
    label: LabelResolver,
    labels: &HashMap<String, String>,
) -> UsageBreakdownDimension {
    let truncated = groups.len() as i64 > limit;
    let items = groups
        .into_iter()
        .take(limit as usize)
        .map(|row| {
            let (label, missing) = label(&row.id, labels);
            UsageBreakdownItem {
                id: row.id,
                label,
                missing,
                requests: row.requests,
                prompt_tokens: row.prompt_tokens,
                completion_tokens: row.completion_tokens,
                cached_tokens: row.cached_tokens,
                total_tokens: row.total_tokens,
                cost: row.cost,
                last_used: row.last_used,
            }
        })
        .collect();
    UsageBreakdownDimension { items, truncated }
}
