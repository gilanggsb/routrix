use super::{
    DEFAULT_KEY_CONCURRENT_LIMIT, DEFAULT_KEY_RPM_LIMIT, Database, DbError, SCHEMA_VERSION,
    helpers::gateway_key_hash,
};
use crate::shared::{
    keys::{ExternalKeyProvider, open_string},
    storage::seal_plaintext_proxy_passwords,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum MigrationFailpoint {
    None,
    BeforeCommit,
    LegacyCountMismatch,
}

pub(crate) const DELETE_ALL_TABLES: &[&str] = &[
    "DELETE FROM providerConnections",
    "DELETE FROM providerNodes",
    "DELETE FROM proxyPools",
    "DELETE FROM apiKeys",
    "DELETE FROM combos",
    "DELETE FROM usageHistory",
    "DELETE FROM usageDaily",
    "DELETE FROM apiKeyUsage",
    "DELETE FROM privacyFindingsDaily",
    "DELETE FROM privacyNerPartialDaily",
    "DELETE FROM privacyHeuristicPrefixes",
    "DELETE FROM requestDetails",
    "DELETE FROM settings",
];

/// (select, update) pairs for the tables whose `data` can hold a proxy password.
const PROXY_PASSWORD_TABLES: &[(&str, &str)] = &[
    (
        "SELECT id, data FROM providerConnections",
        "UPDATE providerConnections SET data = ? WHERE id = ?",
    ),
    (
        "SELECT id, data FROM providerNodes",
        "UPDATE providerNodes SET data = ? WHERE id = ?",
    ),
    (
        "SELECT id, data FROM proxyPools",
        "UPDATE proxyPools SET data = ? WHERE id = ?",
    ),
];

const SCHEMA_V3_STATEMENTS: &[&str] = &[
    "CREATE TABLE IF NOT EXISTS _meta (key TEXT PRIMARY KEY, value TEXT NOT NULL)",
    "CREATE TABLE IF NOT EXISTS settings (id INTEGER PRIMARY KEY CHECK (id = 1), data TEXT NOT NULL)",
    "CREATE TABLE IF NOT EXISTS providerConnections (id TEXT PRIMARY KEY, provider TEXT NOT NULL, authType TEXT NOT NULL, name TEXT NOT NULL, email TEXT, priority INTEGER NOT NULL DEFAULT 0, isActive INTEGER NOT NULL DEFAULT 1, data TEXT NOT NULL, createdAt TEXT NOT NULL, updatedAt TEXT NOT NULL)",
    "CREATE TABLE IF NOT EXISTS providerNodes (id TEXT PRIMARY KEY, type TEXT NOT NULL, name TEXT NOT NULL, data TEXT NOT NULL, createdAt TEXT NOT NULL, updatedAt TEXT NOT NULL)",
    "CREATE TABLE IF NOT EXISTS providerEnvVars (name TEXT PRIMARY KEY, value TEXT NOT NULL, createdAt TEXT NOT NULL, updatedAt TEXT NOT NULL)",
    "CREATE TABLE IF NOT EXISTS proxyPools (id TEXT PRIMARY KEY, isActive INTEGER NOT NULL DEFAULT 1, testStatus TEXT, data TEXT NOT NULL, createdAt TEXT NOT NULL, updatedAt TEXT NOT NULL)",
    "CREATE TABLE IF NOT EXISTS apiKeys (id TEXT PRIMARY KEY, key TEXT NOT NULL UNIQUE, name TEXT NOT NULL, machineId TEXT, isActive INTEGER NOT NULL DEFAULT 1, createdAt TEXT NOT NULL, accessRestricted INTEGER NOT NULL DEFAULT 0, accessAllow TEXT)",
    "CREATE TABLE IF NOT EXISTS combos (id TEXT PRIMARY KEY, name TEXT NOT NULL UNIQUE, kind TEXT NOT NULL DEFAULT 'fallback', models TEXT NOT NULL, createdAt TEXT NOT NULL, updatedAt TEXT NOT NULL)",
    "CREATE TABLE IF NOT EXISTS kv (scope TEXT NOT NULL, key TEXT NOT NULL, value TEXT NOT NULL, PRIMARY KEY (scope, key))",
    "CREATE TABLE IF NOT EXISTS usageHistory (id INTEGER PRIMARY KEY AUTOINCREMENT, timestamp TEXT NOT NULL, provider TEXT, model TEXT, connectionId TEXT, apiKeyId TEXT, endpoint TEXT, promptTokens INTEGER NOT NULL DEFAULT 0, completionTokens INTEGER NOT NULL DEFAULT 0, cachedTokens INTEGER NOT NULL DEFAULT 0, cost REAL NOT NULL DEFAULT 0.0, meta TEXT)",
    "CREATE TABLE IF NOT EXISTS usageDaily (dateKey TEXT PRIMARY KEY, data TEXT NOT NULL)",
    "CREATE TABLE IF NOT EXISTS apiKeyUsage (apiKeyId TEXT NOT NULL, period TEXT NOT NULL, tokens INTEGER NOT NULL CHECK (typeof(tokens) = 'integer'), PRIMARY KEY (apiKeyId, period))",
    "CREATE TABLE IF NOT EXISTS requestDetails (id TEXT PRIMARY KEY, timestamp TEXT NOT NULL, provider TEXT, model TEXT, connectionId TEXT, status INTEGER NOT NULL, data TEXT NOT NULL)",
    "CREATE INDEX IF NOT EXISTS idx_provider_connections_provider ON providerConnections(provider)",
    "CREATE INDEX IF NOT EXISTS idx_usage_history_timestamp ON usageHistory(timestamp)",
    "CREATE INDEX IF NOT EXISTS idx_api_key_usage_period ON apiKeyUsage(period)",
    "CREATE INDEX IF NOT EXISTS idx_request_details_timestamp ON requestDetails(timestamp)",
];

impl Database {
    pub async fn schema_version(&self) -> Result<i64, DbError> {
        let table_exists: Option<String> = sqlx::query_scalar(
            "SELECT name FROM sqlite_master WHERE type = 'table' AND name = '_meta'",
        )
        .fetch_optional(&self.pool)
        .await?;
        if table_exists.is_none() {
            return Ok(0);
        }
        let version: Option<String> =
            sqlx::query_scalar("SELECT value FROM _meta WHERE key = 'schema_version'")
                .fetch_optional(&self.pool)
                .await?;
        match version {
            Some(text) => text.parse::<i64>().map_err(|_| DbError::UnsupportedVersion),
            None => Ok(0),
        }
    }

    /// `key_provider` opens sealed gateway keys once so the v6 migration can
    /// backfill their SHA-256 `keyHash` and replace them with it (v7). The v8
    /// migration seals plaintext proxy passwords with its active key.
    pub async fn migrate(&self, key_provider: &dyn ExternalKeyProvider) -> Result<(), DbError> {
        self.migrate_inner(key_provider, MigrationFailpoint::None)
            .await
    }

    pub(crate) async fn migrate_inner(
        &self,
        key_provider: &dyn ExternalKeyProvider,
        failpoint: MigrationFailpoint,
    ) -> Result<(), DbError> {
        let current = self.schema_version().await?;
        if current > SCHEMA_VERSION {
            return Err(DbError::UnsupportedVersion);
        }
        if current > 0 && current < SCHEMA_VERSION {
            let backup_path = self
                .backups_dir
                .join(format!("pre-schema-v{current}.sqlite"));
            self.backup_live_to(&backup_path).await?;
        }

        let mut tx = self.pool.begin().await?;
        for &statement in SCHEMA_V3_STATEMENTS {
            sqlx::query(statement).execute(&mut *tx).await?;
        }
        ensure_api_key_limit_columns(&mut tx).await?;
        ensure_usage_history_cached_tokens(&mut tx).await?;
        ensure_api_key_hash_column(&mut tx).await?;
        if current < 4 {
            crate::features::usage::rebuild_api_key_usage(&mut tx).await?;
        }
        if current > 0 && current < 5 {
            sqlx::query(
                "UPDATE apiKeys SET rpmLimit = COALESCE(rpmLimit, ?), concurrentLimit = COALESCE(concurrentLimit, ?) WHERE rpmLimit IS NULL OR concurrentLimit IS NULL",
            )
            .bind(DEFAULT_KEY_RPM_LIMIT)
            .bind(DEFAULT_KEY_CONCURRENT_LIMIT)
            .execute(&mut *tx)
            .await?;
        }
        if current > 0 && current < 7 {
            backfill_api_key_hashes(&mut tx, key_provider).await?;
            // v7: drop sealed/plaintext gateway keys. `key` stays (NOT NULL
            // UNIQUE) but now holds the hash only.
            sqlx::query("UPDATE apiKeys SET key = keyHash WHERE key != keyHash")
                .execute(&mut *tx)
                .await?;
        }
        if current > 0 && current < 8 {
            seal_stored_proxy_passwords(&mut tx, key_provider).await?;
        }
        super::migrations_v9::ensure_privacy_schema(&mut tx).await?;
        ensure_probe_runs_schema(&mut tx).await?;
        sqlx::query("CREATE UNIQUE INDEX IF NOT EXISTS idx_api_keys_key_hash ON apiKeys(keyHash)")
            .execute(&mut *tx)
            .await?;
        sqlx::query("INSERT OR REPLACE INTO _meta (key, value) VALUES ('schema_version', ?)")
            .bind(SCHEMA_VERSION.to_string())
            .execute(&mut *tx)
            .await?;

        if failpoint == MigrationFailpoint::BeforeCommit {
            return Err(DbError::Io);
        }

        tx.commit().await?;
        self.enforce_sidecar_modes()?;
        Ok(())
    }
}

async fn ensure_api_key_limit_columns(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
) -> Result<(), DbError> {
    use sqlx::Row;
    let columns = sqlx::query("PRAGMA table_info(apiKeys)")
        .fetch_all(&mut **tx)
        .await?;
    for (col, statement) in [
        (
            "dailyTokenLimit",
            "ALTER TABLE apiKeys ADD COLUMN dailyTokenLimit INTEGER CHECK (dailyTokenLimit IS NULL OR (typeof(dailyTokenLimit) = 'integer' AND dailyTokenLimit BETWEEN 1 AND 9007199254740991))",
        ),
        (
            "monthlyTokenLimit",
            "ALTER TABLE apiKeys ADD COLUMN monthlyTokenLimit INTEGER CHECK (monthlyTokenLimit IS NULL OR (typeof(monthlyTokenLimit) = 'integer' AND monthlyTokenLimit BETWEEN 1 AND 9007199254740991))",
        ),
        (
            "lifetimeTokenLimit",
            "ALTER TABLE apiKeys ADD COLUMN lifetimeTokenLimit INTEGER CHECK (lifetimeTokenLimit IS NULL OR (typeof(lifetimeTokenLimit) = 'integer' AND lifetimeTokenLimit BETWEEN 1 AND 9007199254740991))",
        ),
        (
            "rpmLimit",
            "ALTER TABLE apiKeys ADD COLUMN rpmLimit INTEGER CHECK (rpmLimit IS NULL OR (typeof(rpmLimit) = 'integer' AND rpmLimit BETWEEN 1 AND 9007199254740991))",
        ),
        (
            "concurrentLimit",
            "ALTER TABLE apiKeys ADD COLUMN concurrentLimit INTEGER CHECK (concurrentLimit IS NULL OR (typeof(concurrentLimit) = 'integer' AND concurrentLimit BETWEEN 1 AND 9007199254740991))",
        ),
    ] {
        if !columns
            .iter()
            .any(|row| row.get::<String, _>("name") == col)
        {
            sqlx::query(statement).execute(&mut **tx).await?;
        }
    }
    Ok(())
}

async fn ensure_api_key_hash_column(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
) -> Result<(), DbError> {
    use sqlx::Row;
    let columns = sqlx::query("PRAGMA table_info(apiKeys)")
        .fetch_all(&mut **tx)
        .await?;
    if !columns
        .iter()
        .any(|row| row.get::<String, _>("name") == "keyHash")
    {
        sqlx::query("ALTER TABLE apiKeys ADD COLUMN keyHash TEXT")
            .execute(&mut **tx)
            .await?;
    }
    Ok(())
}

async fn backfill_api_key_hashes(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    key_provider: &dyn ExternalKeyProvider,
) -> Result<(), DbError> {
    use sqlx::Row;
    let rows = sqlx::query("SELECT id, key FROM apiKeys WHERE keyHash IS NULL")
        .fetch_all(&mut **tx)
        .await?;
    for row in rows {
        let id: String = row.get("id");
        let stored: String = row.get("key");
        let (plaintext, _) = open_string(key_provider, &stored, false)?;
        sqlx::query("UPDATE apiKeys SET keyHash = ? WHERE id = ?")
            .bind(gateway_key_hash(&plaintext))
            .bind(id)
            .execute(&mut **tx)
            .await?;
    }
    Ok(())
}

async fn seal_stored_proxy_passwords(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    key_provider: &dyn ExternalKeyProvider,
) -> Result<(), DbError> {
    use sqlx::Row;
    let active_key = key_provider.active_key()?;
    for &(select_sql, update_sql) in PROXY_PASSWORD_TABLES {
        let rows = sqlx::query(select_sql).fetch_all(&mut **tx).await?;
        for row in rows {
            let id: String = row.get("id");
            let raw_data: String = row.get("data");
            let mut data: serde_json::Value =
                serde_json::from_str(&raw_data).map_err(|_| DbError::UnsupportedVersion)?;
            if !seal_plaintext_proxy_passwords(&mut data, &active_key)? {
                continue;
            }
            let encoded = serde_json::to_string(&data).map_err(|_| DbError::InvalidInput)?;
            sqlx::query(update_sql)
                .bind(encoded)
                .bind(id)
                .execute(&mut **tx)
                .await?;
        }
    }
    Ok(())
}

async fn ensure_usage_history_cached_tokens(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
) -> Result<(), DbError> {
    use sqlx::Row;
    let columns = sqlx::query("PRAGMA table_info(usageHistory)")
        .fetch_all(&mut **tx)
        .await?;
    let has_cached = columns
        .iter()
        .any(|row| row.get::<String, _>("name") == "cachedTokens");
    if !has_cached {
        sqlx::query("ALTER TABLE usageHistory ADD COLUMN cachedTokens INTEGER NOT NULL DEFAULT 0")
            .execute(&mut **tx)
            .await?;
    }
    Ok(())
}

async fn ensure_probe_runs_schema(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
) -> Result<(), DbError> {
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS probeRuns (
            id TEXT PRIMARY KEY,
            createdAt TEXT NOT NULL,
            mode TEXT NOT NULL,
            target TEXT NOT NULL,
            protocol TEXT NOT NULL,
            claim TEXT NOT NULL,
            verdict TEXT NOT NULL,
            topModel TEXT,
            confidence REAL,
            rounds INTEGER NOT NULL,
            validSamples INTEGER NOT NULL,
            referenceVersion TEXT NOT NULL,
            roundsJson TEXT
        )",
    )
    .execute(&mut **tx)
    .await?;
    sqlx::query(
        "CREATE INDEX IF NOT EXISTS idx_probe_runs_created_at ON probeRuns(createdAt DESC)",
    )
    .execute(&mut **tx)
    .await?;
    Ok(())
}
