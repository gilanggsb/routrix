//! Reads the privacy aggregate tables for the Findings API. Counts and safe prefixes
//! only: no table here holds a matched value.

use std::collections::HashMap;

use sqlx::Row;

use crate::shared::db_core::{Database, DbError};

/// Longest list of heuristic prefixes returned.
pub(super) const MAX_PREFIXES: i64 = 20;

pub(super) struct FindingRow {
    pub day: String,
    pub api_key_id: String,
    pub rule_id: String,
    pub category: String,
    pub action: String,
    pub count: i64,
}

pub(super) struct PrefixRow {
    pub prefix: String,
    pub count: i64,
    pub last_seen_at: String,
}

/// Rows with `from_day <= day <= to_day` (UTC `YYYY-MM-DD`).
pub(super) async fn finding_rows(
    db: &Database,
    from_day: &str,
    to_day: &str,
) -> Result<Vec<FindingRow>, DbError> {
    let rows = sqlx::query(
        "SELECT day, apiKeyId, ruleId, category, action, count FROM privacyFindingsDaily \
         WHERE day >= ? AND day <= ?",
    )
    .bind(from_day)
    .bind(to_day)
    .fetch_all(&db.pool)
    .await?;
    Ok(rows
        .iter()
        .map(|row| FindingRow {
            day: row.get("day"),
            api_key_id: row.get("apiKeyId"),
            rule_id: row.get("ruleId"),
            category: row.get("category"),
            action: row.get("action"),
            count: row.get("count"),
        })
        .collect())
}

/// Names of the API keys that still exist, by id.
pub(super) async fn key_names(db: &Database) -> Result<HashMap<String, String>, DbError> {
    let rows = sqlx::query("SELECT id, name FROM apiKeys")
        .fetch_all(&db.pool)
        .await?;
    Ok(rows
        .iter()
        .map(|row| (row.get("id"), row.get("name")))
        .collect())
}

/// Most frequent prefixes last seen on or after `from_day`.
pub(super) async fn top_prefixes(db: &Database, from_day: &str) -> Result<Vec<PrefixRow>, DbError> {
    let rows = sqlx::query(
        "SELECT prefix, count, lastSeenAt FROM privacyHeuristicPrefixes \
         WHERE date(lastSeenAt) >= ? ORDER BY count DESC, prefix ASC LIMIT ?",
    )
    .bind(from_day)
    .bind(MAX_PREFIXES)
    .fetch_all(&db.pool)
    .await?;
    Ok(rows
        .iter()
        .map(|row| PrefixRow {
            prefix: row.get("prefix"),
            count: row.get("count"),
            last_seen_at: row.get("lastSeenAt"),
        })
        .collect())
}
