//! Schema v9: per-key privacy policy column and the privacy aggregate tables.
//! Every statement is idempotent, so it runs on each open.

use super::DbError;

const PRIVACY_AGGREGATE_STATEMENTS: &[&str] = &[
    "CREATE TABLE IF NOT EXISTS privacyFindingsDaily (day TEXT NOT NULL, apiKeyId TEXT NOT NULL, ruleId TEXT NOT NULL, category TEXT NOT NULL, action TEXT NOT NULL, count INTEGER NOT NULL DEFAULT 0 CHECK (typeof(count) = 'integer'), PRIMARY KEY (day, apiKeyId, ruleId, category, action))",
    "CREATE INDEX IF NOT EXISTS idx_privacy_findings_daily_day ON privacyFindingsDaily(day)",
    "CREATE TABLE IF NOT EXISTS privacyNerPartialDaily (day TEXT NOT NULL, apiKeyId TEXT NOT NULL, count INTEGER NOT NULL DEFAULT 0 CHECK (typeof(count) = 'integer'), PRIMARY KEY (day, apiKeyId))",
    "CREATE TABLE IF NOT EXISTS privacyHeuristicPrefixes (prefix TEXT PRIMARY KEY, count INTEGER NOT NULL DEFAULT 0 CHECK (typeof(count) = 'integer'), lastSeenAt TEXT NOT NULL)",
];

pub(super) async fn ensure_privacy_schema(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
) -> Result<(), DbError> {
    use sqlx::Row;
    let columns = sqlx::query("PRAGMA table_info(apiKeys)")
        .fetch_all(&mut **tx)
        .await?;
    if !columns
        .iter()
        .any(|row| row.get::<String, _>("name") == "privacyPolicy")
    {
        sqlx::query("ALTER TABLE apiKeys ADD COLUMN privacyPolicy TEXT")
            .execute(&mut **tx)
            .await?;
    }
    for &statement in PRIVACY_AGGREGATE_STATEMENTS {
        sqlx::query(statement).execute(&mut **tx).await?;
    }
    Ok(())
}
