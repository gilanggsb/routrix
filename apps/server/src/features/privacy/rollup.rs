//! Daily findings rollup, written in the same transaction as the usage row.
//! It stores counts and safe prefixes only, never values.

use serde_json::Value;
use sqlx::{Acquire, Sqlite, Transaction};

use crate::shared::db_core::DbError;

/// Findings of requests without an API key share this key, so the primary key stays
/// unique (SQLite treats NULLs as distinct).
const NO_KEY: &str = "";
const UPSERT_FINDING: &str = "INSERT INTO privacyFindingsDaily (day, apiKeyId, ruleId, category, action, count) VALUES (?, ?, ?, ?, ?, ?) ON CONFLICT(day, apiKeyId, ruleId, category, action) DO UPDATE SET count = count + excluded.count";
const UPSERT_NER_PARTIAL: &str = "INSERT INTO privacyNerPartialDaily (day, apiKeyId, count) VALUES (?, ?, 1) ON CONFLICT(day, apiKeyId) DO UPDATE SET count = count + 1";
const UPSERT_PREFIX: &str = "INSERT INTO privacyHeuristicPrefixes (prefix, count, lastSeenAt) VALUES (?, 1, ?) ON CONFLICT(prefix) DO UPDATE SET count = count + 1, lastSeenAt = excluded.lastSeenAt";

/// Records the `privacy` object of a request detail. A failure rolls back only the
/// rollup (savepoint) and is dropped, so it never fails the usage write.
pub(crate) async fn record_findings(
    tx: &mut Transaction<'_, Sqlite>,
    detail: &Value,
    api_key_id: Option<&str>,
    timestamp: &str,
) {
    let Some(privacy) = detail.get("privacy") else {
        return;
    };
    if !has_work(privacy) {
        return;
    }
    let Ok(mut savepoint) = tx.begin().await else {
        return;
    };
    if write(&mut savepoint, privacy, api_key_id, timestamp)
        .await
        .is_ok()
    {
        let _ = savepoint.commit().await;
    }
}

fn has_work(privacy: &Value) -> bool {
    let non_empty = |key: &str| {
        privacy.get(key).is_some_and(|v| {
            v.as_object().is_some_and(|o| !o.is_empty())
                || v.as_array().is_some_and(|a| !a.is_empty())
        })
    };
    non_empty("findings") || non_empty("heuristicPrefixes") || ner_partial(privacy)
}

fn ner_partial(privacy: &Value) -> bool {
    privacy.get("nerPartial").and_then(Value::as_bool) == Some(true)
}

async fn write(
    tx: &mut Transaction<'_, Sqlite>,
    privacy: &Value,
    api_key_id: Option<&str>,
    timestamp: &str,
) -> Result<(), DbError> {
    let day: Option<String> = sqlx::query_scalar("SELECT date(?)")
        .bind(timestamp)
        .fetch_one(&mut **tx)
        .await?;
    let day = day.ok_or(DbError::InvalidInput)?;
    let key = api_key_id
        .map(str::trim)
        .filter(|k| !k.is_empty())
        .unwrap_or(NO_KEY);
    if ner_partial(privacy) {
        sqlx::query(UPSERT_NER_PARTIAL)
            .bind(&day)
            .bind(key)
            .execute(&mut **tx)
            .await?;
    }
    if let Some(findings) = privacy.get("findings").and_then(Value::as_object) {
        for (name, count) in findings {
            let (Some((category, rule)), Some(count)) = (name.split_once(':'), count.as_i64())
            else {
                continue;
            };
            let action = privacy
                .pointer(&format!(
                    "/actions/{}",
                    name.replace('~', "~0").replace('/', "~1")
                ))
                .and_then(Value::as_str)
                .unwrap_or("log_only");
            sqlx::query(UPSERT_FINDING)
                .bind(&day)
                .bind(key)
                .bind(rule)
                .bind(category)
                .bind(action)
                .bind(count)
                .execute(&mut **tx)
                .await?;
        }
    }
    let prefixes = privacy.get("heuristicPrefixes").and_then(Value::as_array);
    for prefix in prefixes.into_iter().flatten().filter_map(Value::as_str) {
        sqlx::query(UPSERT_PREFIX)
            .bind(prefix)
            .bind(timestamp)
            .execute(&mut **tx)
            .await?;
    }
    Ok(())
}
