use std::collections::HashMap;

use sqlx::Row;

use crate::shared::db_core::{ApiKeyUsage, Database, DbError};

pub(crate) async fn rebuild_api_key_usage(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
) -> Result<(), DbError> {
    sqlx::query("DELETE FROM apiKeyUsage")
        .execute(&mut **tx)
        .await?;
    sqlx::query(
        "INSERT INTO apiKeyUsage (apiKeyId, period, tokens) \
         SELECT apiKeyId, period, SUM(tokens) FROM (\
         SELECT apiKeyId, '*' AS period, promptTokens + completionTokens AS tokens \
         FROM usageHistory WHERE apiKeyId IS NOT NULL AND trim(apiKeyId) <> '' \
         UNION ALL \
         SELECT apiKeyId, date(timestamp), promptTokens + completionTokens \
         FROM usageHistory WHERE apiKeyId IS NOT NULL AND trim(apiKeyId) <> '' AND date(timestamp) IS NOT NULL \
         UNION ALL \
         SELECT apiKeyId, substr(date(timestamp), 1, 7), promptTokens + completionTokens \
         FROM usageHistory WHERE apiKeyId IS NOT NULL AND trim(apiKeyId) <> '' AND date(timestamp) IS NOT NULL\
         ) GROUP BY apiKeyId, period",
    )
    .execute(&mut **tx)
    .await?;
    Ok(())
}

pub(super) async fn add_key_usage(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    key: &str,
    timestamp: &str,
    prompt_tokens: i64,
    completion_tokens: i64,
) -> Result<(), DbError> {
    if prompt_tokens < 0 || completion_tokens < 0 {
        return Err(DbError::InvalidInput);
    }
    let day: Option<String> = sqlx::query_scalar("SELECT date(?)")
        .bind(timestamp)
        .fetch_one(&mut **tx)
        .await?;
    let day = day.ok_or(DbError::InvalidInput)?;
    let month = day.get(..7).ok_or(DbError::InvalidInput)?;
    let tokens = prompt_tokens
        .checked_add(completion_tokens)
        .ok_or(DbError::InvalidInput)?;
    for (period, amount) in [("*", tokens), (day.as_str(), tokens), (month, tokens)] {
        sqlx::query(
            "INSERT INTO apiKeyUsage (apiKeyId, period, tokens) VALUES (?, ?, ?) \
             ON CONFLICT(apiKeyId, period) DO UPDATE SET tokens = tokens + excluded.tokens",
        )
        .bind(key)
        .bind(period)
        .bind(amount)
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}

impl Database {
    pub async fn read_api_key_usage(&self, key: &str, day: &str) -> Result<ApiKeyUsage, DbError> {
        if key.trim().is_empty() || day.len() != 10 {
            return Err(DbError::InvalidInput);
        }
        let month = &day[..7];
        let rows = sqlx::query(
            "SELECT period, tokens FROM apiKeyUsage WHERE apiKeyId = ? AND period IN ('*', ?, ?)",
        )
        .bind(key)
        .bind(day)
        .bind(month)
        .fetch_all(&self.pool)
        .await?;
        let mut usage = ApiKeyUsage {
            daily_tokens: 0,
            monthly_tokens: 0,
            lifetime_tokens: 0,
        };
        for row in rows {
            apply_usage_period(
                &mut usage,
                &row.get::<String, _>("period"),
                row.get("tokens"),
                day,
                month,
            );
        }
        Ok(usage)
    }

    pub async fn read_all_api_key_usages(
        &self,
        day: &str,
    ) -> Result<HashMap<String, ApiKeyUsage>, DbError> {
        if day.len() != 10 {
            return Err(DbError::InvalidInput);
        }
        let month = &day[..7];
        let rows = sqlx::query(
            "SELECT apiKeyId, period, tokens FROM apiKeyUsage WHERE period IN ('*', ?, ?)",
        )
        .bind(day)
        .bind(month)
        .fetch_all(&self.pool)
        .await?;
        let mut out: HashMap<String, ApiKeyUsage> = HashMap::new();
        for row in rows {
            let key_id: String = row.get("apiKeyId");
            let entry = out.entry(key_id).or_insert(ApiKeyUsage {
                daily_tokens: 0,
                monthly_tokens: 0,
                lifetime_tokens: 0,
            });
            apply_usage_period(
                entry,
                &row.get::<String, _>("period"),
                row.get("tokens"),
                day,
                month,
            );
        }
        Ok(out)
    }
}

fn apply_usage_period(usage: &mut ApiKeyUsage, period: &str, tokens: i64, day: &str, month: &str) {
    match period {
        "*" => usage.lifetime_tokens = tokens,
        p if p == day => usage.daily_tokens = tokens,
        p if p == month => usage.monthly_tokens = tokens,
        _ => {}
    }
}
