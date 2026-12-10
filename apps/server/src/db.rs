//! Durable SQLite + SQLx persistence, Schema v2 migrations, legacy JSON
//! import, at-rest secret encryption, and fsync-consistent live backup/restore.

use std::{
    fmt, fs,
    io::Read,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

use serde_json::{Map, Value, json};
use sqlx::{
    Row, SqlitePool,
    sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous},
};

use crate::{
    keys::{ExternalKeyProvider, KeyError, KeyMaterial, open_string, seal_string},
    security::{
        SecurityError, create_new_private_file, create_private_dir, open_private_file_readonly,
        set_file_mode, validate_private_path, validate_url_literal, verify_existing_private_file,
    },
    storage::{
        BackupFailpoint, StorageError, commit_staged_file, open_sensitive_json_fields,
        project_settings_json, redact_sensitive_json_fields, seal_sensitive_json_fields,
        write_backup,
    },
};

pub const SCHEMA_VERSION: i64 = 2;
pub const EXPORT_FORMAT_V1: &str = "routrix-encrypted-export-v1";
const MAX_LEGACY_JSON_BYTES: u64 = 16 * 1024 * 1024;
const MAX_IMPORT_ROWS: usize = 50_000;
static NEXT_STAGING_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DbError {
    InvalidInput,
    Permission,
    UnsupportedVersion,
    Key(KeyError),
    Storage(StorageError),
    Sqlx,
    Io,
}

impl fmt::Display for DbError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::InvalidInput => "invalid database input",
            Self::Permission => "database permission or symlink check failed",
            Self::UnsupportedVersion => "unsupported database schema or export version",
            Self::Key(error) => return error.fmt(formatter),
            Self::Storage(error) => return error.fmt(formatter),
            Self::Sqlx => "database query or transaction failed",
            Self::Io => "database filesystem operation failed",
        })
    }
}

impl std::error::Error for DbError {}

impl From<SecurityError> for DbError {
    fn from(error: SecurityError) -> Self {
        match error {
            SecurityError::Io => Self::Permission,
            SecurityError::InvalidKey
            | SecurityError::AuthenticationFailed
            | SecurityError::InvalidInput
            | SecurityError::InvalidToken
            | SecurityError::UnsafeUrl => Self::InvalidInput,
        }
    }
}

impl From<KeyError> for DbError {
    fn from(error: KeyError) -> Self {
        Self::Key(error)
    }
}

impl From<StorageError> for DbError {
    fn from(error: StorageError) -> Self {
        Self::Storage(error)
    }
}

impl From<sqlx::Error> for DbError {
    fn from(_error: sqlx::Error) -> Self {
        Self::Sqlx
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderConnectionInput {
    pub id: String,
    pub provider: String,
    pub auth_type: String,
    pub name: String,
    pub email: Option<String>,
    pub priority: i64,
    pub is_active: bool,
    pub data: Value,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Clone, PartialEq, Eq)]
pub struct ProviderConnectionRecord {
    pub id: String,
    pub provider: String,
    pub auth_type: String,
    pub name: String,
    pub email: Option<String>,
    pub priority: i64,
    pub is_active: bool,
    pub data: Value,
    pub created_at: String,
    pub updated_at: String,
}

impl fmt::Debug for ProviderConnectionRecord {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ProviderConnectionRecord")
            .field("id", &self.id)
            .field("provider", &self.provider)
            .field("name", &self.name)
            .field("data", &"[REDACTED]")
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderNodeInput {
    pub id: String,
    pub node_type: String,
    pub name: String,
    pub data: Value,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Clone, PartialEq, Eq)]
pub struct ProviderNodeRecord {
    pub id: String,
    pub node_type: String,
    pub name: String,
    pub data: Value,
    pub created_at: String,
    pub updated_at: String,
}

impl fmt::Debug for ProviderNodeRecord {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ProviderNodeRecord")
            .field("id", &self.id)
            .field("node_type", &self.node_type)
            .field("name", &self.name)
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProxyPoolInput {
    pub id: String,
    pub is_active: bool,
    pub test_status: Option<String>,
    pub data: Value,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Clone)]
pub struct Database {
    data_dir: PathBuf,
    db_path: PathBuf,
    backups_dir: PathBuf,
    pool: SqlitePool,
}

impl fmt::Debug for Database {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Database")
            .field("data_dir", &self.data_dir)
            .finish()
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum MigrationFailpoint {
    None,
    BeforeCommit,
    LegacyCountMismatch,
}

impl Database {
    pub async fn open(data_dir: &Path) -> Result<Self, DbError> {
        validate_private_path(data_dir)?;
        create_private_dir(data_dir)?;
        let db_dir = data_dir.join("db");
        let backups_dir = data_dir.join("backups");
        create_private_dir(&db_dir)?;
        create_private_dir(&backups_dir)?;

        let db_path = db_dir.join("data.sqlite");
        let wal_path = sidecar_path(&db_path, "-wal");
        let shm_path = sidecar_path(&db_path, "-shm");

        let db_exists = verify_existing_private_file(&db_path)?;
        let _ = verify_existing_private_file(&wal_path)?;
        let _ = verify_existing_private_file(&shm_path)?;

        if !db_exists {
            create_new_private_file(&db_path, &[])?;
        }

        let options = SqliteConnectOptions::new()
            .filename(&db_path)
            .create_if_missing(false)
            .journal_mode(SqliteJournalMode::Wal)
            .synchronous(SqliteSynchronous::Normal)
            .foreign_keys(true)
            .busy_timeout(Duration::from_secs(5));
        let pool = SqlitePoolOptions::new()
            .max_connections(4)
            .connect_with(options)
            .await?;

        let db = Self {
            data_dir: data_dir.to_path_buf(),
            db_path,
            backups_dir,
            pool,
        };
        db.enforce_sidecar_modes()?;
        Ok(db)
    }

    pub fn db_path(&self) -> &Path {
        &self.db_path
    }

    pub fn backups_dir(&self) -> &Path {
        &self.backups_dir
    }

    pub async fn close(&self) {
        self.pool.close().await;
    }

    fn enforce_sidecar_modes(&self) -> Result<(), DbError> {
        for suffix in ["-wal", "-shm"] {
            let sidecar = sidecar_path(&self.db_path, suffix);
            validate_private_path(&sidecar)?;
            match fs::symlink_metadata(&sidecar) {
                Ok(metadata) => {
                    if metadata.file_type().is_symlink() || !metadata.is_file() {
                        return Err(DbError::Permission);
                    }
                    #[cfg(unix)]
                    {
                        use std::os::unix::fs::OpenOptionsExt;
                        let file = fs::OpenOptions::new()
                            .read(true)
                            .write(true)
                            .custom_flags(libc::O_NOFOLLOW)
                            .open(&sidecar)
                            .map_err(|_| DbError::Permission)?;
                        set_file_mode(&file).map_err(|_| DbError::Permission)?;
                    }
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(_) => return Err(DbError::Permission),
            }
        }
        Ok(())
    }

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

    pub async fn migrate(&self) -> Result<(), DbError> {
        self.migrate_inner(MigrationFailpoint::None).await
    }

    async fn migrate_inner(&self, failpoint: MigrationFailpoint) -> Result<(), DbError> {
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
        for &statement in SCHEMA_V2_STATEMENTS {
            sqlx::query(statement).execute(&mut *tx).await?;
        }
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

    pub async fn import_legacy_json_if_needed(
        &self,
        key_provider: &dyn ExternalKeyProvider,
    ) -> Result<bool, DbError> {
        self.import_legacy_json_inner(key_provider, MigrationFailpoint::None)
            .await
    }

    async fn import_legacy_json_inner(
        &self,
        key_provider: &dyn ExternalKeyProvider,
        failpoint: MigrationFailpoint,
    ) -> Result<bool, DbError> {
        let marker_path = self.data_dir.join("db/.migrated-from-json");
        if verify_existing_private_file(&marker_path)? {
            return Ok(false);
        }

        let legacy_files = [
            "db.json",
            "usage.json",
            "disabledModels.json",
            "request-details.json",
        ];
        let mut present = Vec::new();
        for name in legacy_files {
            let path = self.data_dir.join(name);
            validate_private_path(&path)?;
            match fs::symlink_metadata(&path) {
                Ok(meta) => {
                    if meta.file_type().is_symlink() || !meta.is_file() {
                        return Err(DbError::Permission);
                    }
                    if meta.len() > MAX_LEGACY_JSON_BYTES {
                        return Err(DbError::InvalidInput);
                    }
                    present.push((name, path));
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(_) => return Err(DbError::Io),
            }
        }
        if present.is_empty() {
            return Ok(false);
        }

        // Refuse legacy import if the target DB already holds live rows without a marker.
        for table in ["providerConnections", "apiKeys", "settings"] {
            if table_row_count(&self.pool, table).await? > 0 {
                return Err(DbError::InvalidInput);
            }
        }

        let active_key = key_provider.active_key()?;
        let mut parsed_docs = Map::new();
        let mut raw_backups: Vec<(&'static str, Vec<u8>)> = Vec::with_capacity(present.len());
        for (name, path) in present {
            let bytes = read_bounded_private_source(&path, MAX_LEGACY_JSON_BYTES)?;
            let doc: Value = serde_json::from_slice(&bytes).map_err(|_| DbError::InvalidInput)?;
            if name == "db.json" {
                let sanitized = sanitize_legacy_db_backup(&doc, key_provider, &active_key)?;
                let encoded = serde_json::to_vec(&sanitized).map_err(|_| DbError::InvalidInput)?;
                raw_backups.push((name, encoded));
            } else {
                raw_backups.push((name, bytes));
            }
            parsed_docs.insert(name.to_owned(), doc);
        }

        let mut tx = self.pool.begin().await?;
        let mut expected_counts: Vec<(&'static str, i64)> = Vec::new();

        if let Some(Value::Object(db_doc)) = parsed_docs.get("db.json") {
            if let Some(settings) = db_doc.get("settings") {
                if !settings.is_object() {
                    return Err(DbError::InvalidInput);
                }
                let encoded = serde_json::to_string(settings).map_err(|_| DbError::InvalidInput)?;
                sqlx::query("INSERT INTO settings (id, data) VALUES (1, ?)")
                    .bind(encoded)
                    .execute(&mut *tx)
                    .await?;
                expected_counts.push(("settings", 1));
            }
            if let Some(connections) = db_doc.get("providerConnections") {
                let items = connections.as_array().ok_or(DbError::InvalidInput)?;
                for item in items {
                    insert_legacy_connection(&mut tx, item, key_provider, &active_key).await?;
                }
                expected_counts.push(("providerConnections", items.len() as i64));
            }
            if let Some(nodes) = db_doc.get("providerNodes") {
                let items = nodes.as_array().ok_or(DbError::InvalidInput)?;
                for item in items {
                    insert_provider_node_row(&mut tx, item).await?;
                }
                expected_counts.push(("providerNodes", items.len() as i64));
            }
            if let Some(pools) = db_doc.get("proxyPools") {
                let items = pools.as_array().ok_or(DbError::InvalidInput)?;
                for item in items {
                    insert_proxy_pool_row(&mut tx, item).await?;
                }
                expected_counts.push(("proxyPools", items.len() as i64));
            }
            if let Some(keys) = db_doc.get("apiKeys") {
                let items = keys.as_array().ok_or(DbError::InvalidInput)?;
                for item in items {
                    insert_legacy_api_key(&mut tx, item, key_provider, &active_key).await?;
                }
                expected_counts.push(("apiKeys", items.len() as i64));
            }
            if let Some(combos) = db_doc.get("combos") {
                let items = combos.as_array().ok_or(DbError::InvalidInput)?;
                for item in items {
                    insert_combo_row(&mut tx, item).await?;
                }
                expected_counts.push(("combos", items.len() as i64));
            }
        }

        if let Some(disabled) = parsed_docs.get("disabledModels.json") {
            let encoded = serde_json::to_string(disabled).map_err(|_| DbError::InvalidInput)?;
            sqlx::query("INSERT OR REPLACE INTO kv (scope, key, value) VALUES ('legacy', 'disabledModels', ?)")
                .bind(encoded)
                .execute(&mut *tx)
                .await?;
        }

        if let Some(Value::Object(usage_doc)) = parsed_docs.get("usage.json") {
            if let Some(history) = usage_doc.get("usageHistory") {
                let items = history.as_array().ok_or(DbError::InvalidInput)?;
                for item in items {
                    insert_usage_history_row(&mut tx, item).await?;
                }
                expected_counts.push(("usageHistory", items.len() as i64));
            }
            if let Some(daily) = usage_doc.get("usageDaily") {
                let items = daily.as_array().ok_or(DbError::InvalidInput)?;
                for item in items {
                    insert_usage_daily_row(&mut tx, item).await?;
                }
                expected_counts.push(("usageDaily", items.len() as i64));
            }
        }

        if let Some(details) = parsed_docs.get("request-details.json") {
            let items = details.as_array().ok_or(DbError::InvalidInput)?;
            for item in items {
                insert_request_detail_row(&mut tx, item).await?;
            }
            expected_counts.push(("requestDetails", items.len() as i64));
        }

        if failpoint == MigrationFailpoint::LegacyCountMismatch {
            expected_counts.push(("apiKeys", -1));
        }

        for (table, expected) in expected_counts {
            let actual = table_row_count(&mut *tx, table).await?;
            if actual != expected {
                return Err(DbError::InvalidInput);
            }
        }

        tx.commit().await?;
        for (name, bytes) in raw_backups {
            let backup_dest = self.backups_dir.join(format!("legacy-{name}"));
            write_backup(&backup_dest, &bytes)?;
        }
        create_new_private_file(&marker_path, b"v2\n")?;
        self.enforce_sidecar_modes()?;
        Ok(true)
    }

    pub async fn get_settings_projected(&self) -> Result<Value, DbError> {
        let raw: Option<String> = sqlx::query_scalar("SELECT data FROM settings WHERE id = 1")
            .fetch_optional(&self.pool)
            .await?;
        Ok(project_settings_json(raw.as_deref())?)
    }

    pub async fn patch_settings(&self, patch: &Map<String, Value>) -> Result<Value, DbError> {
        if patch.contains_key("mitmSudoEncrypted")
            || patch.contains_key("mitmSudoConfigured")
            || patch.contains_key("password")
            || patch.contains_key("oidcClientSecret")
        {
            return Err(DbError::InvalidInput);
        }
        let mut tx = self.pool.begin().await?;
        let raw: Option<String> = sqlx::query_scalar("SELECT data FROM settings WHERE id = 1")
            .fetch_optional(&mut *tx)
            .await?;
        let mut current = match raw {
            Some(text) if !text.trim().is_empty() => match serde_json::from_str::<Value>(&text) {
                Ok(Value::Object(map)) => map,
                _ => return Err(DbError::UnsupportedVersion),
            },
            _ => Map::new(),
        };
        for (key, value) in patch {
            current.insert(key.clone(), value.clone());
        }
        let encoded =
            serde_json::to_string(&Value::Object(current)).map_err(|_| DbError::InvalidInput)?;
        sqlx::query("INSERT OR REPLACE INTO settings (id, data) VALUES (1, ?)")
            .bind(&encoded)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        self.enforce_sidecar_modes()?;
        Ok(project_settings_json(Some(&encoded))?)
    }

    pub async fn set_mitm_sudo_encrypted_for_test(&self, ciphertext: &str) -> Result<(), DbError> {
        let mut tx = self.pool.begin().await?;
        let raw: Option<String> = sqlx::query_scalar("SELECT data FROM settings WHERE id = 1")
            .fetch_optional(&mut *tx)
            .await?;
        let mut current = match raw {
            Some(text) if !text.trim().is_empty() => match serde_json::from_str::<Value>(&text) {
                Ok(Value::Object(map)) => map,
                _ => return Err(DbError::UnsupportedVersion),
            },
            _ => Map::new(),
        };
        current.insert(
            "mitmSudoEncrypted".to_owned(),
            Value::String(ciphertext.to_owned()),
        );
        let encoded =
            serde_json::to_string(&Value::Object(current)).map_err(|_| DbError::InvalidInput)?;
        sqlx::query("INSERT OR REPLACE INTO settings (id, data) VALUES (1, ?)")
            .bind(encoded)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }

    pub async fn get_alias(&self, alias: &str) -> Result<Option<String>, DbError> {
        if alias.trim().is_empty() {
            return Err(DbError::InvalidInput);
        }
        let value: Option<String> =
            sqlx::query_scalar("SELECT value FROM kv WHERE scope = 'model_aliases' AND key = ?")
                .bind(alias)
                .fetch_optional(&self.pool)
                .await?;
        Ok(value)
    }

    pub async fn set_alias(&self, alias: &str, model: &str) -> Result<(), DbError> {
        if alias.trim().is_empty() || model.trim().is_empty() {
            return Err(DbError::InvalidInput);
        }
        sqlx::query("INSERT OR REPLACE INTO kv (scope, key, value) VALUES ('model_aliases', ?, ?)")
            .bind(alias)
            .bind(model)
            .execute(&self.pool)
            .await?;
        self.enforce_sidecar_modes()?;
        Ok(())
    }

    pub async fn upsert_provider_connection(
        &self,
        key_provider: &dyn ExternalKeyProvider,
        input: &ProviderConnectionInput,
    ) -> Result<(), DbError> {
        if input.id.trim().is_empty() || input.provider.trim().is_empty() {
            return Err(DbError::InvalidInput);
        }
        let active_key = key_provider.active_key()?;
        let mut data = input.data.clone();
        if !data.is_object() {
            return Err(DbError::InvalidInput);
        }
        validate_outbound_urls_in_json(&data, false)?;
        seal_sensitive_json_fields(&mut data, &active_key)?;
        let encoded_data = serde_json::to_string(&data).map_err(|_| DbError::InvalidInput)?;
        sqlx::query(
            "INSERT OR REPLACE INTO providerConnections (id, provider, authType, name, email, priority, isActive, data, createdAt, updatedAt) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&input.id)
        .bind(&input.provider)
        .bind(&input.auth_type)
        .bind(&input.name)
        .bind(&input.email)
        .bind(input.priority)
        .bind(if input.is_active { 1i64 } else { 0i64 })
        .bind(encoded_data)
        .bind(&input.created_at)
        .bind(&input.updated_at)
        .execute(&self.pool)
        .await?;
        self.enforce_sidecar_modes()?;
        Ok(())
    }

    pub async fn get_provider_connection_decrypted(
        &self,
        key_provider: &dyn ExternalKeyProvider,
        id: &str,
        allow_legacy_plaintext: bool,
    ) -> Result<Option<ProviderConnectionRecord>, DbError> {
        let row = sqlx::query(
            "SELECT id, provider, authType, name, email, priority, isActive, data, createdAt, updatedAt FROM providerConnections WHERE id = ?",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await?;
        let Some(row) = row else {
            return Ok(None);
        };
        let raw_data: String = row.get("data");
        let mut data: Value =
            serde_json::from_str(&raw_data).map_err(|_| DbError::UnsupportedVersion)?;
        let _ = open_sensitive_json_fields(&mut data, key_provider, allow_legacy_plaintext)?;
        Ok(Some(ProviderConnectionRecord {
            id: row.get("id"),
            provider: row.get("provider"),
            auth_type: row.get("authType"),
            name: row.get("name"),
            email: row.get("email"),
            priority: row.get("priority"),
            is_active: row.get::<i64, _>("isActive") != 0,
            data,
            created_at: row.get("createdAt"),
            updated_at: row.get("updatedAt"),
        }))
    }

    pub async fn upsert_provider_node(&self, input: &ProviderNodeInput) -> Result<(), DbError> {
        if input.id.trim().is_empty()
            || input.node_type.trim().is_empty()
            || input.name.trim().is_empty()
            || !input.data.is_object()
        {
            return Err(DbError::InvalidInput);
        }
        validate_outbound_urls_in_json(&input.data, true)?;
        let encoded_data = serde_json::to_string(&input.data).map_err(|_| DbError::InvalidInput)?;
        sqlx::query(
            "INSERT OR REPLACE INTO providerNodes (id, type, name, data, createdAt, updatedAt) VALUES (?, ?, ?, ?, ?, ?)",
        )
        .bind(&input.id)
        .bind(&input.node_type)
        .bind(&input.name)
        .bind(encoded_data)
        .bind(&input.created_at)
        .bind(&input.updated_at)
        .execute(&self.pool)
        .await?;
        self.enforce_sidecar_modes()?;
        Ok(())
    }

    pub async fn list_provider_nodes(&self) -> Result<Vec<ProviderNodeRecord>, DbError> {
        let rows = sqlx::query(
            "SELECT id, type, name, data, createdAt, updatedAt FROM providerNodes ORDER BY createdAt, id",
        )
        .fetch_all(&self.pool)
        .await?;
        let mut records = Vec::with_capacity(rows.len());
        for row in rows {
            let raw_data: String = row.get("data");
            let data: Value =
                serde_json::from_str(&raw_data).map_err(|_| DbError::UnsupportedVersion)?;
            records.push(ProviderNodeRecord {
                id: row.get("id"),
                node_type: row.get("type"),
                name: row.get("name"),
                data,
                created_at: row.get("createdAt"),
                updated_at: row.get("updatedAt"),
            });
        }
        Ok(records)
    }

    pub async fn get_provider_node(&self, id: &str) -> Result<Option<ProviderNodeRecord>, DbError> {
        if id.trim().is_empty() {
            return Err(DbError::InvalidInput);
        }
        let row = sqlx::query(
            "SELECT id, type, name, data, createdAt, updatedAt FROM providerNodes WHERE id = ?",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await?;
        let Some(row) = row else {
            return Ok(None);
        };
        let raw_data: String = row.get("data");
        let data: Value =
            serde_json::from_str(&raw_data).map_err(|_| DbError::UnsupportedVersion)?;
        Ok(Some(ProviderNodeRecord {
            id: row.get("id"),
            node_type: row.get("type"),
            name: row.get("name"),
            data,
            created_at: row.get("createdAt"),
            updated_at: row.get("updatedAt"),
        }))
    }

    pub async fn upsert_proxy_pool(&self, input: &ProxyPoolInput) -> Result<(), DbError> {
        if input.id.trim().is_empty() || !input.data.is_object() {
            return Err(DbError::InvalidInput);
        }
        validate_outbound_urls_in_json(&input.data, false)?;
        let encoded_data = serde_json::to_string(&input.data).map_err(|_| DbError::InvalidInput)?;
        sqlx::query(
            "INSERT OR REPLACE INTO proxyPools (id, isActive, testStatus, data, createdAt, updatedAt) VALUES (?, ?, ?, ?, ?, ?)",
        )
        .bind(&input.id)
        .bind(if input.is_active { 1i64 } else { 0i64 })
        .bind(&input.test_status)
        .bind(encoded_data)
        .bind(&input.created_at)
        .bind(&input.updated_at)
        .execute(&self.pool)
        .await?;
        self.enforce_sidecar_modes()?;
        Ok(())
    }

    #[cfg(test)]
    pub(crate) async fn insert_raw_provider_node_for_test(
        &self,
        id: &str,
        node_type: &str,
        name: &str,
        data: &Value,
    ) -> Result<(), DbError> {
        let encoded = serde_json::to_string(data).map_err(|_| DbError::InvalidInput)?;
        sqlx::query(
            "INSERT OR REPLACE INTO providerNodes (id, type, name, data, createdAt, updatedAt) VALUES (?, ?, ?, ?, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
        )
        .bind(id)
        .bind(node_type)
        .bind(name)
        .bind(encoded)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn insert_api_key(
        &self,
        key_provider: &dyn ExternalKeyProvider,
        id: &str,
        plaintext_key: &str,
        name: &str,
        created_at: &str,
    ) -> Result<(), DbError> {
        if id.trim().is_empty() || plaintext_key.is_empty() || name.trim().is_empty() {
            return Err(DbError::InvalidInput);
        }
        let active_key = key_provider.active_key()?;
        let sealed = seal_string(&active_key, plaintext_key)?;
        sqlx::query(
            "INSERT OR REPLACE INTO apiKeys (id, key, name, machineId, isActive, createdAt, accessRestricted, accessAllow) VALUES (?, ?, ?, NULL, 1, ?, 0, NULL)",
        )
        .bind(id)
        .bind(sealed)
        .bind(name)
        .bind(created_at)
        .execute(&self.pool)
        .await?;
        self.enforce_sidecar_modes()?;
        Ok(())
    }

    pub async fn get_api_key_decrypted(
        &self,
        key_provider: &dyn ExternalKeyProvider,
        id: &str,
        allow_legacy_plaintext: bool,
    ) -> Result<Option<String>, DbError> {
        let stored: Option<String> = sqlx::query_scalar("SELECT key FROM apiKeys WHERE id = ?")
            .bind(id)
            .fetch_optional(&self.pool)
            .await?;
        let Some(stored) = stored else {
            return Ok(None);
        };
        let (plaintext, _) = open_string(key_provider, &stored, allow_legacy_plaintext)?;
        Ok(Some(plaintext))
    }

    pub async fn rotate_encryption_key(
        &self,
        key_provider: &dyn ExternalKeyProvider,
        target_version: u32,
        allow_legacy_plaintext: bool,
    ) -> Result<usize, DbError> {
        let target_key = key_provider.key_for_version(target_version)?;
        let mut tx = self.pool.begin().await?;
        let mut rotated = 0usize;

        let api_rows = sqlx::query("SELECT id, key FROM apiKeys")
            .fetch_all(&mut *tx)
            .await?;
        for row in api_rows {
            let id: String = row.get("id");
            let stored: String = row.get("key");
            let (plaintext, _) = open_string(key_provider, &stored, allow_legacy_plaintext)?;
            let reencrypted = seal_string(&target_key, &plaintext)?;
            sqlx::query("UPDATE apiKeys SET key = ? WHERE id = ?")
                .bind(reencrypted)
                .bind(id)
                .execute(&mut *tx)
                .await?;
            rotated += 1;
        }

        let conn_rows = sqlx::query("SELECT id, data FROM providerConnections")
            .fetch_all(&mut *tx)
            .await?;
        for row in conn_rows {
            let id: String = row.get("id");
            let raw_data: String = row.get("data");
            let mut parsed: Value =
                serde_json::from_str(&raw_data).map_err(|_| DbError::UnsupportedVersion)?;
            let _ = open_sensitive_json_fields(&mut parsed, key_provider, allow_legacy_plaintext)?;
            seal_sensitive_json_fields(&mut parsed, &target_key)?;
            let encoded = serde_json::to_string(&parsed).map_err(|_| DbError::InvalidInput)?;
            sqlx::query("UPDATE providerConnections SET data = ? WHERE id = ?")
                .bind(encoded)
                .bind(id)
                .execute(&mut *tx)
                .await?;
            rotated += 1;
        }

        tx.commit().await?;
        self.enforce_sidecar_modes()?;
        Ok(rotated)
    }

    pub async fn export_database(
        &self,
        key_provider: &dyn ExternalKeyProvider,
    ) -> Result<Value, DbError> {
        let active_key = key_provider.active_key()?;
        let mut tx = self.pool.begin().await?;

        let settings = self.get_settings_projected_tx(&mut tx).await?;
        let mut connections = Vec::new();
        for row in sqlx::query(
            "SELECT id, provider, authType, name, email, priority, isActive, data, createdAt, updatedAt FROM providerConnections ORDER BY id",
        )
        .fetch_all(&mut *tx)
        .await?
        {
            let raw_data: String = row.get("data");
            let mut data: Value =
                serde_json::from_str(&raw_data).map_err(|_| DbError::UnsupportedVersion)?;
            // Seal any legacy plaintext secrets before export so plaintext never leaves DB.
            let _ = open_sensitive_json_fields(&mut data, key_provider, true)?;
            seal_sensitive_json_fields(&mut data, &active_key)?;
            connections.push(json!({
                "id": row.get::<String, _>("id"),
                "provider": row.get::<String, _>("provider"),
                "authType": row.get::<String, _>("authType"),
                "name": row.get::<String, _>("name"),
                "email": row.get::<Option<String>, _>("email"),
                "priority": row.get::<i64, _>("priority"),
                "isActive": row.get::<i64, _>("isActive") != 0,
                "data": data,
                "createdAt": row.get::<String, _>("createdAt"),
                "updatedAt": row.get::<String, _>("updatedAt"),
            }));
        }

        let mut api_keys = Vec::new();
        for row in sqlx::query(
            "SELECT id, key, name, machineId, isActive, createdAt, accessRestricted, accessAllow FROM apiKeys ORDER BY id",
        )
        .fetch_all(&mut *tx)
        .await?
        {
            let stored: String = row.get("key");
            let (plaintext, _) = open_string(key_provider, &stored, true)?;
            let sealed = seal_string(&active_key, &plaintext)?;
            api_keys.push(json!({
                "id": row.get::<String, _>("id"),
                "key": sealed,
                "name": row.get::<String, _>("name"),
                "machineId": row.get::<Option<String>, _>("machineId"),
                "isActive": row.get::<i64, _>("isActive") != 0,
                "createdAt": row.get::<String, _>("createdAt"),
                "accessRestricted": row.get::<i64, _>("accessRestricted") != 0,
                "accessAllow": row.get::<Option<String>, _>("accessAllow"),
            }));
        }

        let provider_nodes = fetch_json_rows(
            &mut tx,
            "SELECT id, type, name, data, createdAt, updatedAt FROM providerNodes ORDER BY id",
            |row| {
                let data_str: String = row.get("data");
                let data: Value =
                    serde_json::from_str(&data_str).map_err(|_| DbError::UnsupportedVersion)?;
                Ok(json!({
                    "id": row.get::<String, _>("id"),
                    "type": row.get::<String, _>("type"),
                    "name": row.get::<String, _>("name"),
                    "data": data,
                    "createdAt": row.get::<String, _>("createdAt"),
                    "updatedAt": row.get::<String, _>("updatedAt"),
                }))
            },
        )
        .await?;

        let proxy_pools = fetch_json_rows(
            &mut tx,
            "SELECT id, isActive, testStatus, data, createdAt, updatedAt FROM proxyPools ORDER BY id",
            |row| {
                let data_str: String = row.get("data");
                let data: Value =
                    serde_json::from_str(&data_str).map_err(|_| DbError::UnsupportedVersion)?;
                Ok(json!({
                    "id": row.get::<String, _>("id"),
                    "isActive": row.get::<i64, _>("isActive") != 0,
                    "testStatus": row.get::<Option<String>, _>("testStatus"),
                    "data": data,
                    "createdAt": row.get::<String, _>("createdAt"),
                    "updatedAt": row.get::<String, _>("updatedAt"),
                }))
            },
        )
        .await?;

        let combos = fetch_json_rows(
            &mut tx,
            "SELECT id, name, kind, models, createdAt, updatedAt FROM combos ORDER BY id",
            |row| {
                let models_str: String = row.get("models");
                let models: Value =
                    serde_json::from_str(&models_str).map_err(|_| DbError::UnsupportedVersion)?;
                Ok(json!({
                    "id": row.get::<String, _>("id"),
                    "name": row.get::<String, _>("name"),
                    "kind": row.get::<String, _>("kind"),
                    "models": models,
                    "createdAt": row.get::<String, _>("createdAt"),
                    "updatedAt": row.get::<String, _>("updatedAt"),
                }))
            },
        )
        .await?;

        let kv = fetch_json_rows(
            &mut tx,
            "SELECT scope, key, value FROM kv ORDER BY scope, key",
            |row| {
                Ok(json!({
                    "scope": row.get::<String, _>("scope"),
                    "key": row.get::<String, _>("key"),
                    "value": row.get::<String, _>("value"),
                }))
            },
        )
        .await?;

        let usage_history = fetch_json_rows(
            &mut tx,
            "SELECT id, timestamp, provider, model, connectionId, apiKeyId, endpoint, promptTokens, completionTokens, cost, meta FROM usageHistory ORDER BY id",
            |row| {
                Ok(json!({
                    "id": row.get::<i64, _>("id"),
                    "timestamp": row.get::<String, _>("timestamp"),
                    "provider": row.get::<Option<String>, _>("provider"),
                    "model": row.get::<Option<String>, _>("model"),
                    "connectionId": row.get::<Option<String>, _>("connectionId"),
                    "apiKeyId": row.get::<Option<String>, _>("apiKeyId"),
                    "endpoint": row.get::<Option<String>, _>("endpoint"),
                    "promptTokens": row.get::<i64, _>("promptTokens"),
                    "completionTokens": row.get::<i64, _>("completionTokens"),
                    "cost": row.get::<f64, _>("cost"),
                    "meta": row.get::<Option<String>, _>("meta"),
                }))
            },
        )
        .await?;

        let usage_daily = fetch_json_rows(
            &mut tx,
            "SELECT dateKey, data FROM usageDaily ORDER BY dateKey",
            |row| {
                let data_str: String = row.get("data");
                let data: Value =
                    serde_json::from_str(&data_str).map_err(|_| DbError::UnsupportedVersion)?;
                Ok(json!({
                    "dateKey": row.get::<String, _>("dateKey"),
                    "data": data,
                }))
            },
        )
        .await?;

        let request_details = fetch_json_rows(
            &mut tx,
            "SELECT id, timestamp, provider, model, connectionId, status, data FROM requestDetails ORDER BY id",
            |row| {
                let data_str: String = row.get("data");
                let data: Value =
                    serde_json::from_str(&data_str).map_err(|_| DbError::UnsupportedVersion)?;
                Ok(json!({
                    "id": row.get::<String, _>("id"),
                    "timestamp": row.get::<String, _>("timestamp"),
                    "provider": row.get::<Option<String>, _>("provider"),
                    "model": row.get::<Option<String>, _>("model"),
                    "connectionId": row.get::<Option<String>, _>("connectionId"),
                    "status": row.get::<i64, _>("status"),
                    "data": data,
                }))
            },
        )
        .await?;

        tx.commit().await?;

        Ok(json!({
            "format": EXPORT_FORMAT_V1,
            "schemaVersion": SCHEMA_VERSION,
            "settings": settings,
            "providerConnections": connections,
            "providerNodes": provider_nodes,
            "proxyPools": proxy_pools,
            "apiKeys": api_keys,
            "combos": combos,
            "kv": kv,
            "usageHistory": usage_history,
            "usageDaily": usage_daily,
            "requestDetails": request_details,
        }))
    }

    async fn get_settings_projected_tx(
        &self,
        tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    ) -> Result<Value, DbError> {
        let raw: Option<String> = sqlx::query_scalar("SELECT data FROM settings WHERE id = 1")
            .fetch_optional(&mut **tx)
            .await?;
        Ok(project_settings_json(raw.as_deref())?)
    }

    pub async fn import_database(
        &self,
        key_provider: &dyn ExternalKeyProvider,
        payload: &Value,
    ) -> Result<(), DbError> {
        let object = payload.as_object().ok_or(DbError::InvalidInput)?;
        if object.get("format").and_then(Value::as_str) != Some(EXPORT_FORMAT_V1)
            || object.get("schemaVersion").and_then(Value::as_i64) != Some(SCHEMA_VERSION)
        {
            return Err(DbError::UnsupportedVersion);
        }

        let settings_in = object
            .get("settings")
            .and_then(Value::as_object)
            .ok_or(DbError::InvalidInput)?;
        let connections = require_array(object, "providerConnections")?;
        let provider_nodes = require_array(object, "providerNodes")?;
        let proxy_pools = require_array(object, "proxyPools")?;
        let api_keys = require_array(object, "apiKeys")?;
        let combos = require_array(object, "combos")?;
        let kv = require_array(object, "kv")?;
        let usage_history = require_array(object, "usageHistory")?;
        let usage_daily = require_array(object, "usageDaily")?;
        let request_details = require_array(object, "requestDetails")?;

        // Validate and authenticate EVERY encrypted secret before touching live DB state.
        let active_key = key_provider.active_key()?;
        let mut validated_connections = Vec::with_capacity(connections.len());
        for item in connections {
            let conn = item.as_object().ok_or(DbError::InvalidInput)?;
            let mut data = conn.get("data").cloned().ok_or(DbError::InvalidInput)?;
            if !data.is_object() {
                return Err(DbError::InvalidInput);
            }
            validate_outbound_urls_in_json(&data, false)?;
            let _ = open_sensitive_json_fields(&mut data, key_provider, false)?;
            seal_sensitive_json_fields(&mut data, &active_key)?;
            validated_connections.push((conn, data));
        }

        for item in provider_nodes {
            let obj = item.as_object().ok_or(DbError::InvalidInput)?;
            let data = obj.get("data").ok_or(DbError::InvalidInput)?;
            validate_outbound_urls_in_json(data, true)?;
        }
        for item in proxy_pools {
            let obj = item.as_object().ok_or(DbError::InvalidInput)?;
            let data = obj.get("data").ok_or(DbError::InvalidInput)?;
            validate_outbound_urls_in_json(data, false)?;
        }

        let mut validated_api_keys = Vec::with_capacity(api_keys.len());
        for item in api_keys {
            let row = item.as_object().ok_or(DbError::InvalidInput)?;
            let stored_key = row
                .get("key")
                .and_then(Value::as_str)
                .ok_or(DbError::InvalidInput)?;
            let (plaintext, _) = open_string(key_provider, stored_key, false)?;
            let resealed = seal_string(&active_key, &plaintext)?;
            validated_api_keys.push((row, resealed));
        }

        let mut tx = self.pool.begin().await?;

        // Preserve target DB's local mitmSudoEncrypted state (T0.6).
        let existing_raw_settings: Option<String> =
            sqlx::query_scalar("SELECT data FROM settings WHERE id = 1")
                .fetch_optional(&mut *tx)
                .await?;
        let existing_mitm = existing_raw_settings
            .as_deref()
            .and_then(|raw| serde_json::from_str::<Value>(raw).ok())
            .and_then(|val| {
                val.as_object()
                    .and_then(|obj| obj.get("mitmSudoEncrypted").cloned())
            });

        for &statement in DELETE_ALL_TABLES {
            sqlx::query(statement).execute(&mut *tx).await?;
        }

        let mut new_settings = settings_in.clone();
        new_settings.remove("mitmSudoConfigured");
        new_settings.remove("mitmSudoEncrypted");
        if let Some(mitm_value) = existing_mitm {
            new_settings.insert("mitmSudoEncrypted".to_owned(), mitm_value);
        }
        let encoded_settings = serde_json::to_string(&Value::Object(new_settings))
            .map_err(|_| DbError::InvalidInput)?;
        sqlx::query("INSERT INTO settings (id, data) VALUES (1, ?)")
            .bind(encoded_settings)
            .execute(&mut *tx)
            .await?;

        for (conn, sealed_data) in validated_connections {
            let encoded = serde_json::to_string(&sealed_data).map_err(|_| DbError::InvalidInput)?;
            sqlx::query(
                "INSERT INTO providerConnections (id, provider, authType, name, email, priority, isActive, data, createdAt, updatedAt) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            )
            .bind(req_str(conn, "id")?)
            .bind(req_str(conn, "provider")?)
            .bind(req_str(conn, "authType")?)
            .bind(req_str(conn, "name")?)
            .bind(opt_str(conn, "email")?)
            .bind(conn.get("priority").and_then(Value::as_i64).unwrap_or(0))
            .bind(bool_int(conn, "isActive", true))
            .bind(encoded)
            .bind(req_str(conn, "createdAt")?)
            .bind(req_str(conn, "updatedAt")?)
            .execute(&mut *tx)
            .await?;
        }

        for item in provider_nodes {
            insert_provider_node_row(&mut tx, item).await?;
        }
        for item in proxy_pools {
            insert_proxy_pool_row(&mut tx, item).await?;
        }
        for (row, sealed_key) in validated_api_keys {
            sqlx::query(
                "INSERT INTO apiKeys (id, key, name, machineId, isActive, createdAt, accessRestricted, accessAllow) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
            )
            .bind(req_str(row, "id")?)
            .bind(sealed_key)
            .bind(req_str(row, "name")?)
            .bind(opt_str(row, "machineId")?)
            .bind(bool_int(row, "isActive", true))
            .bind(req_str(row, "createdAt")?)
            .bind(bool_int(row, "accessRestricted", false))
            .bind(opt_str(row, "accessAllow")?)
            .execute(&mut *tx)
            .await?;
        }
        for item in combos {
            insert_combo_row(&mut tx, item).await?;
        }
        for item in kv {
            let obj = item.as_object().ok_or(DbError::InvalidInput)?;
            sqlx::query("INSERT INTO kv (scope, key, value) VALUES (?, ?, ?)")
                .bind(req_str(obj, "scope")?)
                .bind(req_str(obj, "key")?)
                .bind(req_str(obj, "value")?)
                .execute(&mut *tx)
                .await?;
        }
        for item in usage_history {
            insert_usage_history_row(&mut tx, item).await?;
        }
        for item in usage_daily {
            insert_usage_daily_row(&mut tx, item).await?;
        }
        for item in request_details {
            insert_request_detail_row(&mut tx, item).await?;
        }

        tx.commit().await?;
        self.enforce_sidecar_modes()?;
        Ok(())
    }

    pub async fn backup_live_to(&self, destination: &Path) -> Result<(), DbError> {
        self.backup_live_inner(destination, BackupFailpoint::None)
            .await
    }

    async fn backup_live_inner(
        &self,
        destination: &Path,
        failpoint: BackupFailpoint,
    ) -> Result<(), DbError> {
        validate_private_path(destination)?;
        let parent = destination.parent().ok_or(DbError::InvalidInput)?;
        create_private_dir(parent)?;

        let staging_id = NEXT_STAGING_ID.fetch_add(1, Ordering::Relaxed);
        let base = destination
            .file_name()
            .map(|name| name.to_string_lossy())
            .unwrap_or_default();
        let staging_dir = destination.with_file_name(format!(".{base}.routrix-stage-{staging_id}"));
        create_private_dir(&staging_dir)?;
        let staged_file = staging_dir.join("snapshot.sqlite");

        let result = async {
            let target_str = staged_file.to_str().ok_or(DbError::InvalidInput)?;
            sqlx::query("VACUUM INTO ?")
                .bind(target_str)
                .execute(&self.pool)
                .await?;
            commit_staged_file(&staged_file, destination, failpoint).map_err(DbError::from)
        }
        .await;

        let _ = fs::remove_dir_all(&staging_dir);
        result
    }

    pub async fn restore_live_from(
        &self,
        source: &Path,
        key_provider: &dyn ExternalKeyProvider,
    ) -> Result<(), DbError> {
        let _file = open_private_file_readonly(source)?;
        let _ = verify_existing_private_file(&sidecar_path(source, "-wal"))?;
        let _ = verify_existing_private_file(&sidecar_path(source, "-shm"))?;
        let options = SqliteConnectOptions::new()
            .filename(source)
            .read_only(true)
            .busy_timeout(Duration::from_secs(5));
        let snapshot_pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(options)
            .await?;

        let snapshot_db = Self {
            data_dir: self.data_dir.clone(),
            db_path: source.to_path_buf(),
            backups_dir: self.backups_dir.clone(),
            pool: snapshot_pool,
        };
        let exported = async {
            if snapshot_db.schema_version().await? != SCHEMA_VERSION {
                return Err(DbError::UnsupportedVersion);
            }
            snapshot_db.export_database(key_provider).await
        }
        .await;
        snapshot_db.close().await;

        let payload = exported?;
        self.import_database(key_provider, &payload).await
    }
}

fn sidecar_path(db_path: &Path, suffix: &str) -> PathBuf {
    let mut os = db_path.as_os_str().to_os_string();
    os.push(suffix);
    PathBuf::from(os)
}

fn require_array<'a>(object: &'a Map<String, Value>, key: &str) -> Result<&'a Vec<Value>, DbError> {
    let arr = object
        .get(key)
        .and_then(Value::as_array)
        .ok_or(DbError::InvalidInput)?;
    if arr.len() > MAX_IMPORT_ROWS {
        return Err(DbError::InvalidInput);
    }
    Ok(arr)
}

fn req_str<'a>(obj: &'a Map<String, Value>, key: &str) -> Result<&'a str, DbError> {
    obj.get(key)
        .and_then(Value::as_str)
        .ok_or(DbError::InvalidInput)
}

fn opt_str(obj: &Map<String, Value>, key: &str) -> Result<Option<String>, DbError> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        _ => Err(DbError::InvalidInput),
    }
}

fn bool_int(obj: &Map<String, Value>, key: &str, default: bool) -> i64 {
    let value = match obj.get(key) {
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_i64().unwrap_or(0) != 0,
        _ => default,
    };
    if value { 1 } else { 0 }
}

async fn table_row_count<'e, E: sqlx::SqliteExecutor<'e>>(
    executor: E,
    table: &str,
) -> Result<i64, DbError> {
    let sql = match table {
        "settings" => "SELECT COUNT(*) FROM settings",
        "providerConnections" => "SELECT COUNT(*) FROM providerConnections",
        "providerNodes" => "SELECT COUNT(*) FROM providerNodes",
        "proxyPools" => "SELECT COUNT(*) FROM proxyPools",
        "apiKeys" => "SELECT COUNT(*) FROM apiKeys",
        "combos" => "SELECT COUNT(*) FROM combos",
        "kv" => "SELECT COUNT(*) FROM kv",
        "usageHistory" => "SELECT COUNT(*) FROM usageHistory",
        "usageDaily" => "SELECT COUNT(*) FROM usageDaily",
        "requestDetails" => "SELECT COUNT(*) FROM requestDetails",
        _ => return Err(DbError::InvalidInput),
    };
    Ok(sqlx::query_scalar(sql).fetch_one(executor).await?)
}

async fn fetch_json_rows<F>(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    sql: &'static str,
    map_row: F,
) -> Result<Vec<Value>, DbError>
where
    F: Fn(&sqlx::sqlite::SqliteRow) -> Result<Value, DbError>,
{
    let rows = sqlx::query(sql).fetch_all(&mut **tx).await?;
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        out.push(map_row(&row)?);
    }
    Ok(out)
}

fn read_bounded_private_source(path: &Path, max_bytes: u64) -> Result<Vec<u8>, DbError> {
    validate_private_path(path)?;
    #[cfg(unix)]
    let file = {
        use std::os::unix::fs::OpenOptionsExt;
        fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW)
            .open(path)
            .map_err(|_| DbError::Io)?
    };
    #[cfg(not(unix))]
    let file = fs::OpenOptions::new()
        .read(true)
        .open(path)
        .map_err(|_| DbError::Io)?;
    let meta = file.metadata().map_err(|_| DbError::Io)?;
    if !meta.is_file() || meta.len() > max_bytes {
        return Err(DbError::InvalidInput);
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    file.take(max_bytes + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| DbError::Io)?;
    if bytes.len() as u64 > max_bytes {
        return Err(DbError::InvalidInput);
    }
    Ok(bytes)
}

fn sanitize_legacy_db_backup(
    doc: &Value,
    key_provider: &dyn ExternalKeyProvider,
    active_key: &KeyMaterial,
) -> Result<Value, DbError> {
    let mut sanitized = doc.clone();
    let Some(obj) = sanitized.as_object_mut() else {
        return Err(DbError::InvalidInput);
    };
    if let Some(settings) = obj.get_mut("settings") {
        let encoded = serde_json::to_string(settings).map_err(|_| DbError::InvalidInput)?;
        *settings = project_settings_json(Some(&encoded))?;
    }
    if let Some(Value::Array(connections)) = obj.get_mut("providerConnections") {
        for item in connections {
            if let Some(conn) = item.as_object_mut()
                && let Some(data) = conn.get_mut("data")
            {
                let _ = open_sensitive_json_fields(data, key_provider, true)?;
                seal_sensitive_json_fields(data, active_key)?;
            } else {
                redact_sensitive_json_fields(item);
            }
        }
    }
    if let Some(Value::Array(keys)) = obj.get_mut("apiKeys") {
        for item in keys {
            if let Some(row) = item.as_object_mut()
                && let Some(Value::String(raw_key)) = row.get_mut("key")
            {
                let (plaintext, _) = open_string(key_provider, raw_key, true)?;
                *raw_key = seal_string(active_key, &plaintext)?;
            }
        }
    }
    Ok(sanitized)
}

async fn insert_legacy_connection(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    item: &Value,
    key_provider: &dyn ExternalKeyProvider,
    active_key: &KeyMaterial,
) -> Result<(), DbError> {
    let obj = item.as_object().ok_or(DbError::InvalidInput)?;
    let mut data = obj
        .get("data")
        .cloned()
        .unwrap_or_else(|| Value::Object(obj.clone()));
    if !data.is_object() {
        return Err(DbError::InvalidInput);
    }
    let _ = open_sensitive_json_fields(&mut data, key_provider, true)?;
    seal_sensitive_json_fields(&mut data, active_key)?;
    let encoded_data = serde_json::to_string(&data).map_err(|_| DbError::InvalidInput)?;
    sqlx::query(
        "INSERT INTO providerConnections (id, provider, authType, name, email, priority, isActive, data, createdAt, updatedAt) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(req_str(obj, "id")?)
    .bind(req_str(obj, "provider")?)
    .bind(obj.get("authType").and_then(Value::as_str).unwrap_or("oauth"))
    .bind(obj.get("name").and_then(Value::as_str).unwrap_or("default"))
    .bind(opt_str(obj, "email")?)
    .bind(obj.get("priority").and_then(Value::as_i64).unwrap_or(0))
    .bind(bool_int(obj, "isActive", true))
    .bind(encoded_data)
    .bind(obj.get("createdAt").and_then(Value::as_str).unwrap_or("1970-01-01T00:00:00Z"))
    .bind(obj.get("updatedAt").and_then(Value::as_str).unwrap_or("1970-01-01T00:00:00Z"))
    .execute(&mut **tx)
    .await?;
    Ok(())
}

async fn insert_legacy_api_key(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    item: &Value,
    key_provider: &dyn ExternalKeyProvider,
    active_key: &KeyMaterial,
) -> Result<(), DbError> {
    let obj = item.as_object().ok_or(DbError::InvalidInput)?;
    let raw_key = req_str(obj, "key")?;
    let (plaintext, _) = open_string(key_provider, raw_key, true)?;
    let sealed_key = seal_string(active_key, &plaintext)?;
    sqlx::query(
        "INSERT INTO apiKeys (id, key, name, machineId, isActive, createdAt, accessRestricted, accessAllow) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(req_str(obj, "id")?)
    .bind(sealed_key)
    .bind(req_str(obj, "name")?)
    .bind(opt_str(obj, "machineId")?)
    .bind(bool_int(obj, "isActive", true))
    .bind(obj.get("createdAt").and_then(Value::as_str).unwrap_or("1970-01-01T00:00:00Z"))
    .bind(bool_int(obj, "accessRestricted", false))
    .bind(opt_str(obj, "accessAllow")?)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

async fn insert_provider_node_row(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    item: &Value,
) -> Result<(), DbError> {
    let obj = item.as_object().ok_or(DbError::InvalidInput)?;
    let data_val = obj.get("data").ok_or(DbError::InvalidInput)?;
    validate_outbound_urls_in_json(data_val, true)?;
    let data = serde_json::to_string(data_val).map_err(|_| DbError::InvalidInput)?;
    sqlx::query(
        "INSERT INTO providerNodes (id, type, name, data, createdAt, updatedAt) VALUES (?, ?, ?, ?, ?, ?)",
    )
    .bind(req_str(obj, "id")?)
    .bind(req_str(obj, "type")?)
    .bind(req_str(obj, "name")?)
    .bind(data)
    .bind(obj.get("createdAt").and_then(Value::as_str).unwrap_or("1970-01-01T00:00:00Z"))
    .bind(obj.get("updatedAt").and_then(Value::as_str).unwrap_or("1970-01-01T00:00:00Z"))
    .execute(&mut **tx)
    .await?;
    Ok(())
}

async fn insert_proxy_pool_row(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    item: &Value,
) -> Result<(), DbError> {
    let obj = item.as_object().ok_or(DbError::InvalidInput)?;
    let data_val = obj.get("data").ok_or(DbError::InvalidInput)?;
    validate_outbound_urls_in_json(data_val, false)?;
    let data = serde_json::to_string(data_val).map_err(|_| DbError::InvalidInput)?;
    sqlx::query(
        "INSERT INTO proxyPools (id, isActive, testStatus, data, createdAt, updatedAt) VALUES (?, ?, ?, ?, ?, ?)",
    )
    .bind(req_str(obj, "id")?)
    .bind(bool_int(obj, "isActive", true))
    .bind(opt_str(obj, "testStatus")?)
    .bind(data)
    .bind(obj.get("createdAt").and_then(Value::as_str).unwrap_or("1970-01-01T00:00:00Z"))
    .bind(obj.get("updatedAt").and_then(Value::as_str).unwrap_or("1970-01-01T00:00:00Z"))
    .execute(&mut **tx)
    .await?;
    Ok(())
}

const OUTBOUND_URL_KEYS: &[&str] = &[
    "baseUrl",
    "base_url",
    "proxyUrl",
    "proxy_url",
    "apiBase",
    "api_base",
    "url",
];

fn validate_outbound_urls_in_json(value: &Value, require_base_url: bool) -> Result<(), DbError> {
    let obj = value.as_object().ok_or(DbError::InvalidInput)?;
    if require_base_url {
        let base_url = obj
            .get("baseUrl")
            .and_then(Value::as_str)
            .ok_or(DbError::InvalidInput)?;
        validate_url_literal(base_url)?;
    }
    validate_outbound_urls_recursive(value)
}

fn validate_outbound_urls_recursive(value: &Value) -> Result<(), DbError> {
    match value {
        Value::Object(map) => {
            for (key, item) in map {
                if OUTBOUND_URL_KEYS.contains(&key.as_str()) {
                    match item {
                        Value::Null => {}
                        Value::String(raw) => {
                            validate_url_literal(raw)?;
                        }
                        _ => return Err(DbError::InvalidInput),
                    }
                } else {
                    validate_outbound_urls_recursive(item)?;
                }
            }
            Ok(())
        }
        Value::Array(items) => {
            for item in items {
                validate_outbound_urls_recursive(item)?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

async fn insert_combo_row(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    item: &Value,
) -> Result<(), DbError> {
    let obj = item.as_object().ok_or(DbError::InvalidInput)?;
    let models = serde_json::to_string(obj.get("models").ok_or(DbError::InvalidInput)?)
        .map_err(|_| DbError::InvalidInput)?;
    sqlx::query(
        "INSERT INTO combos (id, name, kind, models, createdAt, updatedAt) VALUES (?, ?, ?, ?, ?, ?)",
    )
    .bind(req_str(obj, "id")?)
    .bind(req_str(obj, "name")?)
    .bind(obj.get("kind").and_then(Value::as_str).unwrap_or("fallback"))
    .bind(models)
    .bind(obj.get("createdAt").and_then(Value::as_str).unwrap_or("1970-01-01T00:00:00Z"))
    .bind(obj.get("updatedAt").and_then(Value::as_str).unwrap_or("1970-01-01T00:00:00Z"))
    .execute(&mut **tx)
    .await?;
    Ok(())
}

async fn insert_usage_history_row(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    item: &Value,
) -> Result<(), DbError> {
    let obj = item.as_object().ok_or(DbError::InvalidInput)?;
    sqlx::query(
        "INSERT INTO usageHistory (timestamp, provider, model, connectionId, apiKeyId, endpoint, promptTokens, completionTokens, cost, meta) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(req_str(obj, "timestamp")?)
    .bind(opt_str(obj, "provider")?)
    .bind(opt_str(obj, "model")?)
    .bind(opt_str(obj, "connectionId")?)
    .bind(opt_str(obj, "apiKeyId")?)
    .bind(opt_str(obj, "endpoint")?)
    .bind(obj.get("promptTokens").and_then(Value::as_i64).unwrap_or(0))
    .bind(obj.get("completionTokens").and_then(Value::as_i64).unwrap_or(0))
    .bind(obj.get("cost").and_then(Value::as_f64).unwrap_or(0.0))
    .bind(opt_str(obj, "meta")?)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

async fn insert_usage_daily_row(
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

async fn insert_request_detail_row(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    item: &Value,
) -> Result<(), DbError> {
    let obj = item.as_object().ok_or(DbError::InvalidInput)?;
    let data = serde_json::to_string(obj.get("data").ok_or(DbError::InvalidInput)?)
        .map_err(|_| DbError::InvalidInput)?;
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

const DELETE_ALL_TABLES: &[&str] = &[
    "DELETE FROM providerConnections",
    "DELETE FROM providerNodes",
    "DELETE FROM proxyPools",
    "DELETE FROM apiKeys",
    "DELETE FROM combos",
    "DELETE FROM kv",
    "DELETE FROM usageHistory",
    "DELETE FROM usageDaily",
    "DELETE FROM requestDetails",
    "DELETE FROM settings",
];

const SCHEMA_V2_STATEMENTS: &[&str] = &[
    "CREATE TABLE IF NOT EXISTS _meta (key TEXT PRIMARY KEY, value TEXT NOT NULL)",
    "CREATE TABLE IF NOT EXISTS settings (id INTEGER PRIMARY KEY CHECK (id = 1), data TEXT NOT NULL)",
    "CREATE TABLE IF NOT EXISTS providerConnections (id TEXT PRIMARY KEY, provider TEXT NOT NULL, authType TEXT NOT NULL, name TEXT NOT NULL, email TEXT, priority INTEGER NOT NULL DEFAULT 0, isActive INTEGER NOT NULL DEFAULT 1, data TEXT NOT NULL, createdAt TEXT NOT NULL, updatedAt TEXT NOT NULL)",
    "CREATE TABLE IF NOT EXISTS providerNodes (id TEXT PRIMARY KEY, type TEXT NOT NULL, name TEXT NOT NULL, data TEXT NOT NULL, createdAt TEXT NOT NULL, updatedAt TEXT NOT NULL)",
    "CREATE TABLE IF NOT EXISTS proxyPools (id TEXT PRIMARY KEY, isActive INTEGER NOT NULL DEFAULT 1, testStatus TEXT, data TEXT NOT NULL, createdAt TEXT NOT NULL, updatedAt TEXT NOT NULL)",
    "CREATE TABLE IF NOT EXISTS apiKeys (id TEXT PRIMARY KEY, key TEXT NOT NULL UNIQUE, name TEXT NOT NULL, machineId TEXT, isActive INTEGER NOT NULL DEFAULT 1, createdAt TEXT NOT NULL, accessRestricted INTEGER NOT NULL DEFAULT 0, accessAllow TEXT)",
    "CREATE TABLE IF NOT EXISTS combos (id TEXT PRIMARY KEY, name TEXT NOT NULL UNIQUE, kind TEXT NOT NULL DEFAULT 'fallback', models TEXT NOT NULL, createdAt TEXT NOT NULL, updatedAt TEXT NOT NULL)",
    "CREATE TABLE IF NOT EXISTS kv (scope TEXT NOT NULL, key TEXT NOT NULL, value TEXT NOT NULL, PRIMARY KEY (scope, key))",
    "CREATE TABLE IF NOT EXISTS usageHistory (id INTEGER PRIMARY KEY AUTOINCREMENT, timestamp TEXT NOT NULL, provider TEXT, model TEXT, connectionId TEXT, apiKeyId TEXT, endpoint TEXT, promptTokens INTEGER NOT NULL DEFAULT 0, completionTokens INTEGER NOT NULL DEFAULT 0, cost REAL NOT NULL DEFAULT 0.0, meta TEXT)",
    "CREATE TABLE IF NOT EXISTS usageDaily (dateKey TEXT PRIMARY KEY, data TEXT NOT NULL)",
    "CREATE TABLE IF NOT EXISTS requestDetails (id TEXT PRIMARY KEY, timestamp TEXT NOT NULL, provider TEXT, model TEXT, connectionId TEXT, status INTEGER NOT NULL, data TEXT NOT NULL)",
    "CREATE INDEX IF NOT EXISTS idx_provider_connections_provider ON providerConnections(provider)",
    "CREATE INDEX IF NOT EXISTS idx_usage_history_timestamp ON usageHistory(timestamp)",
    "CREATE INDEX IF NOT EXISTS idx_request_details_timestamp ON requestDetails(timestamp)",
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::InMemoryKeyProvider;

    fn unique_dir(name: &str) -> PathBuf {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let dir = fs::canonicalize(std::env::temp_dir())
            .unwrap()
            .join(format!(
                "routrix-db-{name}-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[tokio::test]
    async fn fresh_open_migrate_creates_restrictive_modes_and_v2_tables() {
        let root = unique_dir("fresh");
        let db = Database::open(&root).await.unwrap();
        db.migrate().await.unwrap();
        assert_eq!(db.schema_version().await.unwrap(), SCHEMA_VERSION);

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(&root).unwrap().permissions().mode() & 0o777,
                0o700
            );
            assert_eq!(
                fs::metadata(root.join("db")).unwrap().permissions().mode() & 0o777,
                0o700
            );
            assert_eq!(
                fs::metadata(db.db_path()).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }

        let tables: Vec<String> = sqlx::query_scalar(
            "SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' ORDER BY name",
        )
        .fetch_all(&db.pool)
        .await
        .unwrap();
        assert_eq!(
            tables,
            vec![
                "_meta",
                "apiKeys",
                "combos",
                "kv",
                "providerConnections",
                "providerNodes",
                "proxyPools",
                "requestDetails",
                "settings",
                "usageDaily",
                "usageHistory",
            ]
        );
        db.close().await;
        let _ = fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn migration_rolls_back_and_creates_pre_schema_backup_from_v1() {
        let root = unique_dir("v1-upgrade");
        let db = Database::open(&root).await.unwrap();
        sqlx::query("CREATE TABLE _meta (key TEXT PRIMARY KEY, value TEXT NOT NULL)")
            .execute(&db.pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO _meta (key, value) VALUES ('schema_version', '1')")
            .execute(&db.pool)
            .await
            .unwrap();

        assert!(
            db.migrate_inner(MigrationFailpoint::BeforeCommit)
                .await
                .is_err()
        );
        assert_eq!(db.schema_version().await.unwrap(), 1);
        assert!(root.join("backups/pre-schema-v1.sqlite").exists());

        db.migrate().await.unwrap();
        assert_eq!(db.schema_version().await.unwrap(), 2);
        db.close().await;
        let _ = fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn unsupported_future_schema_fails_closed() {
        let root = unique_dir("future-schema");
        let db = Database::open(&root).await.unwrap();
        sqlx::query("CREATE TABLE _meta (key TEXT PRIMARY KEY, value TEXT NOT NULL)")
            .execute(&db.pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO _meta (key, value) VALUES ('schema_version', '99')")
            .execute(&db.pool)
            .await
            .unwrap();
        assert_eq!(db.migrate().await.unwrap_err(), DbError::UnsupportedVersion);
        db.close().await;
        let _ = fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn legacy_json_import_is_atomic_encrypted_and_idempotent() {
        let root = unique_dir("legacy-import");
        create_private_dir(&root).unwrap();
        let legacy_db = json!({
            "settings": {
                "theme": "dark",
                "mitmSudoEncrypted": "legacy-iv:tag:ct",
                "password": "legacy-settings-password",
                "oidcClientSecret": "legacy-oidc-secret"
            },
            "providerConnections": [{
                "id": "conn-1",
                "provider": "openai",
                "authType": "apikey",
                "name": "primary",
                "data": {
                    "apiKey": "synthetic-provider-key",
                    "nested": {"refreshToken": "synthetic-refresh-token"},
                    "token": {"accessToken": "nested-under-sensitive-key"},
                    "region": "us"
                }
            }],
            "apiKeys": [{
                "id": "key-1",
                "key": "synthetic-issued-api-key",
                "name": "cli"
            }]
        });
        create_new_private_file(
            &root.join("db.json"),
            serde_json::to_vec(&legacy_db).unwrap().as_slice(),
        )
        .unwrap();

        let keys = InMemoryKeyProvider::single(1, [5u8; 32]).unwrap();
        let db = Database::open(&root).await.unwrap();
        db.migrate().await.unwrap();

        // Count mismatch rolls back completely without writing marker or legacy backup.
        assert!(
            db.import_legacy_json_inner(&keys, MigrationFailpoint::LegacyCountMismatch)
                .await
                .is_err()
        );
        assert!(!root.join("db/.migrated-from-json").exists());
        assert!(!root.join("backups/legacy-db.json").exists());
        let count_after_fail: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM providerConnections")
            .fetch_one(&db.pool)
            .await
            .unwrap();
        assert_eq!(count_after_fail, 0);

        assert!(db.import_legacy_json_if_needed(&keys).await.unwrap());
        assert!(root.join("db/.migrated-from-json").exists());
        assert!(root.join("backups/legacy-db.json").exists());
        let backup_text = fs::read_to_string(root.join("backups/legacy-db.json")).unwrap();
        assert!(!backup_text.contains("synthetic-issued-api-key"));
        assert!(!backup_text.contains("synthetic-provider-key"));
        assert!(!backup_text.contains("synthetic-refresh-token"));
        assert!(!backup_text.contains("nested-under-sensitive-key"));
        assert!(!backup_text.contains("legacy-iv:tag:ct"));
        assert!(!backup_text.contains("legacy-settings-password"));
        assert!(!backup_text.contains("legacy-oidc-secret"));
        let projected_settings = db.get_settings_projected().await.unwrap();
        assert_eq!(projected_settings["mitmSudoConfigured"], true);
        assert!(projected_settings.get("password").is_none());
        assert!(projected_settings.get("oidcClientSecret").is_none());
        // Second call is a no-op.
        assert!(!db.import_legacy_json_if_needed(&keys).await.unwrap());

        let raw_api_key: String = sqlx::query_scalar("SELECT key FROM apiKeys WHERE id = 'key-1'")
            .fetch_one(&db.pool)
            .await
            .unwrap();
        assert!(raw_api_key.starts_with("rtxe:v1:"));
        assert!(!raw_api_key.contains("synthetic-issued-api-key"));
        assert_eq!(
            db.get_api_key_decrypted(&keys, "key-1", false)
                .await
                .unwrap()
                .as_deref(),
            Some("synthetic-issued-api-key")
        );

        let conn = db
            .get_provider_connection_decrypted(&keys, "conn-1", false)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(conn.data["apiKey"], "synthetic-provider-key");
        assert_eq!(
            conn.data["nested"]["refreshToken"],
            "synthetic-refresh-token"
        );
        assert_eq!(conn.data["region"], "us");

        db.close().await;
        let _ = fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn encryption_rotation_export_import_and_mitm_projection() {
        let root = unique_dir("rotation-export");
        let mut keys = InMemoryKeyProvider::single(1, [1u8; 32]).unwrap();
        let db = Database::open(&root).await.unwrap();
        db.migrate().await.unwrap();

        db.set_mitm_sudo_encrypted_for_test("iv:tag:secret")
            .await
            .unwrap();
        db.patch_settings(&serde_json::from_value(json!({"logLevel": "info"})).unwrap())
            .await
            .unwrap();
        let projected = db.get_settings_projected().await.unwrap();
        assert_eq!(projected["mitmSudoConfigured"], true);
        assert!(projected.get("mitmSudoEncrypted").is_none());

        db.insert_api_key(
            &keys,
            "k1",
            "issued-key-1",
            "default",
            "2026-12-09T00:00:00Z",
        )
        .await
        .unwrap();
        db.upsert_provider_connection(
            &keys,
            &ProviderConnectionInput {
                id: "c1".to_owned(),
                provider: "claude".to_owned(),
                auth_type: "oauth".to_owned(),
                name: "acct".to_owned(),
                email: None,
                priority: 1,
                is_active: true,
                data: json!({"accessToken": "tok-access", "nested": {"idToken": "tok-id"}}),
                created_at: "2026-12-09T00:00:00Z".to_owned(),
                updated_at: "2026-12-09T00:00:00Z".to_owned(),
            },
        )
        .await
        .unwrap();

        // Key rotation from v1 -> v2.
        keys.add_version(2, [2u8; 32], true).unwrap();
        assert_eq!(db.rotate_encryption_key(&keys, 2, false).await.unwrap(), 2);
        let raw_k1: String = sqlx::query_scalar("SELECT key FROM apiKeys WHERE id = 'k1'")
            .fetch_one(&db.pool)
            .await
            .unwrap();
        assert!(raw_k1.starts_with("rtxe:v1:00000002:"));
        assert_eq!(
            db.get_api_key_decrypted(&keys, "k1", false)
                .await
                .unwrap()
                .as_deref(),
            Some("issued-key-1")
        );

        // Wrong key fails closed.
        let wrong_keys = InMemoryKeyProvider::single(2, [99u8; 32]).unwrap();
        assert!(
            db.get_api_key_decrypted(&wrong_keys, "k1", false)
                .await
                .is_err()
        );

        // Export omits mitmSudoEncrypted & plaintext secrets.
        let exported = db.export_database(&keys).await.unwrap();
        let serialized = serde_json::to_string(&exported).unwrap();
        assert!(!serialized.contains("issued-key-1"));
        assert!(!serialized.contains("tok-access"));
        assert!(!serialized.contains("tok-id"));
        assert!(!serialized.contains("mitmSudoEncrypted"));
        assert!(!serialized.contains("iv:tag:secret"));
        assert_eq!(exported["settings"]["mitmSudoConfigured"], true);

        // Import with wrong key fails atomically and preserves target state.
        assert!(db.import_database(&wrong_keys, &exported).await.is_err());
        assert_eq!(
            db.get_api_key_decrypted(&keys, "k1", false)
                .await
                .unwrap()
                .as_deref(),
            Some("issued-key-1")
        );

        // Import into fresh target leaves mitmSudoConfigured false.
        let fresh_root = unique_dir("rotation-fresh");
        let fresh_db = Database::open(&fresh_root).await.unwrap();
        fresh_db.migrate().await.unwrap();
        fresh_db.import_database(&keys, &exported).await.unwrap();
        assert_eq!(
            fresh_db.get_settings_projected().await.unwrap()["mitmSudoConfigured"],
            false
        );
        assert_eq!(
            fresh_db
                .get_api_key_decrypted(&keys, "k1", false)
                .await
                .unwrap()
                .as_deref(),
            Some("issued-key-1")
        );

        // Live backup & restore + DurabilityUncertain check.
        let live_backup = root.join("backups/live.sqlite");
        db.backup_live_to(&live_backup).await.unwrap();
        assert_eq!(
            db.backup_live_inner(&live_backup, BackupFailpoint::ParentSync)
                .await
                .unwrap_err(),
            DbError::Storage(StorageError::DurabilityUncertain)
        );
        let restored_root = unique_dir("restored");
        let restored_db = Database::open(&restored_root).await.unwrap();
        restored_db.migrate().await.unwrap();
        restored_db
            .restore_live_from(&live_backup, &keys)
            .await
            .unwrap();
        assert_eq!(
            restored_db
                .get_provider_connection_decrypted(&keys, "c1", false)
                .await
                .unwrap()
                .unwrap()
                .data["nested"]["idToken"],
            "tok-id"
        );

        db.close().await;
        fresh_db.close().await;
        restored_db.close().await;
        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_dir_all(&fresh_root);
        let _ = fs::remove_dir_all(&restored_root);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn loose_existing_db_file_and_loose_restore_source_fail_closed() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let root = unique_dir("loose-db");
        create_private_dir(&root).unwrap();
        create_private_dir(&root.join("db")).unwrap();
        let db_file = root.join("db/data.sqlite");
        fs::write(&db_file, b"").unwrap();
        fs::set_permissions(&db_file, fs::Permissions::from_mode(0o644)).unwrap();
        assert_eq!(
            Database::open(&root).await.unwrap_err(),
            DbError::Permission
        );

        let clean_root = unique_dir("loose-restore");
        let db = Database::open(&clean_root).await.unwrap();
        db.migrate().await.unwrap();
        let keys = InMemoryKeyProvider::single(1, [4u8; 32]).unwrap();
        let backup = clean_root.join("backups/snapshot.sqlite");
        db.backup_live_to(&backup).await.unwrap();
        let symlink_backup = clean_root.join("backups/link.sqlite");
        symlink(&backup, &symlink_backup).unwrap();
        assert_eq!(
            db.restore_live_from(&symlink_backup, &keys)
                .await
                .unwrap_err(),
            DbError::Permission
        );
        fs::set_permissions(&backup, fs::Permissions::from_mode(0o644)).unwrap();
        assert_eq!(
            db.restore_live_from(&backup, &keys).await.unwrap_err(),
            DbError::Permission
        );
        db.close().await;
        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_dir_all(&clean_root);
    }

    #[tokio::test]
    async fn rtxe_prefixed_plaintext_secrets_and_spoofed_legacy_ciphertext_are_safe() {
        let root = unique_dir("rtxe-prefix-safety");
        let keys = InMemoryKeyProvider::single(1, [12u8; 32]).unwrap();
        let db = Database::open(&root).await.unwrap();
        db.migrate().await.unwrap();

        db.upsert_provider_connection(
            &keys,
            &ProviderConnectionInput {
                id: "c-prefix".to_owned(),
                provider: "openai".to_owned(),
                auth_type: "apikey".to_owned(),
                name: "prefixed".to_owned(),
                email: None,
                priority: 1,
                is_active: true,
                data: json!({
                    "apiKey": "rtxe:literal-user-secret",
                    "token": {"accessToken": "nested-secret"}
                }),
                created_at: "2026-12-09T00:00:00Z".to_owned(),
                updated_at: "2026-12-09T00:00:00Z".to_owned(),
            },
        )
        .await
        .unwrap();

        let raw_data: String =
            sqlx::query_scalar("SELECT data FROM providerConnections WHERE id = 'c-prefix'")
                .fetch_one(&db.pool)
                .await
                .unwrap();
        assert!(!raw_data.contains("rtxe:literal-user-secret"));
        assert!(!raw_data.contains("nested-secret"));

        let conn = db
            .get_provider_connection_decrypted(&keys, "c-prefix", false)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(conn.data["apiKey"], "rtxe:literal-user-secret");
        assert_eq!(conn.data["token"]["accessToken"], "nested-secret");

        let exported = db.export_database(&keys).await.unwrap();
        let export_str = serde_json::to_string(&exported).unwrap();
        assert!(!export_str.contains("rtxe:literal-user-secret"));
        assert!(!export_str.contains("nested-secret"));
        db.import_database(&keys, &exported).await.unwrap();
        let after_import = db
            .get_provider_connection_decrypted(&keys, "c-prefix", false)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(after_import.data["apiKey"], "rtxe:literal-user-secret");

        // Spoofed/unauthenticated rtxe: ciphertext in legacy db.json must fail closed.
        let spoof_root = unique_dir("rtxe-spoof-legacy");
        create_private_dir(&spoof_root).unwrap();
        let spoof_legacy = json!({
            "apiKeys": [{"id": "bad", "key": "rtxe:v1:00000001:deadbeef", "name": "bad"}]
        });
        create_new_private_file(
            &spoof_root.join("db.json"),
            serde_json::to_vec(&spoof_legacy).unwrap().as_slice(),
        )
        .unwrap();
        let spoof_db = Database::open(&spoof_root).await.unwrap();
        spoof_db.migrate().await.unwrap();
        assert!(spoof_db.import_legacy_json_if_needed(&keys).await.is_err());

        db.close().await;
        spoof_db.close().await;
        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_dir_all(&spoof_root);
    }

    #[tokio::test]
    async fn save_boundaries_reject_unsafe_urls_in_nodes_pools_and_connections() {
        let root = unique_dir("ssrf-save-boundaries");
        let keys = InMemoryKeyProvider::single(1, [21u8; 32]).unwrap();
        let db = Database::open(&root).await.unwrap();
        db.migrate().await.unwrap();

        for bad_url in [
            "http://127.0.0.1/v1",
            "http://localhost/v1",
            "http://localhost./v1",
            "http://169.254.169.254/latest/meta-data/",
            "http://[::1]/v1",
            "https://user:pass@93.184.216.34/v1",
            "file:///etc/passwd",
        ] {
            let err_node = db
                .upsert_provider_node(&ProviderNodeInput {
                    id: "node-bad".to_owned(),
                    node_type: "openai-compatible".to_owned(),
                    name: "Bad Node".to_owned(),
                    data: json!({ "baseUrl": bad_url }),
                    created_at: "2026-12-09T00:00:00Z".to_owned(),
                    updated_at: "2026-12-09T00:00:00Z".to_owned(),
                })
                .await
                .unwrap_err();
            assert_eq!(err_node, DbError::InvalidInput, "node accepted {bad_url}");

            let err_pool = db
                .upsert_proxy_pool(&ProxyPoolInput {
                    id: "pool-bad".to_owned(),
                    is_active: true,
                    test_status: None,
                    data: json!({ "proxyUrl": bad_url }),
                    created_at: "2026-12-09T00:00:00Z".to_owned(),
                    updated_at: "2026-12-09T00:00:00Z".to_owned(),
                })
                .await
                .unwrap_err();
            assert_eq!(err_pool, DbError::InvalidInput, "pool accepted {bad_url}");

            let err_conn = db
                .upsert_provider_connection(
                    &keys,
                    &ProviderConnectionInput {
                        id: "conn-bad".to_owned(),
                        provider: "openai-compatible".to_owned(),
                        auth_type: "apikey".to_owned(),
                        name: "bad".to_owned(),
                        email: None,
                        priority: 1,
                        is_active: true,
                        data: json!({ "baseUrl": bad_url, "apiKey": "secret" }),
                        created_at: "2026-12-09T00:00:00Z".to_owned(),
                        updated_at: "2026-12-09T00:00:00Z".to_owned(),
                    },
                )
                .await
                .unwrap_err();
            assert_eq!(err_conn, DbError::InvalidInput, "conn accepted {bad_url}");
        }

        // Valid public literal node succeeds.
        db.upsert_provider_node(&ProviderNodeInput {
            id: "node-ok".to_owned(),
            node_type: "openai-compatible".to_owned(),
            name: "Public Node".to_owned(),
            data: json!({ "baseUrl": "https://api.example.com/v1" }),
            created_at: "2026-12-09T00:00:00Z".to_owned(),
            updated_at: "2026-12-09T00:00:00Z".to_owned(),
        })
        .await
        .unwrap();
        assert_eq!(db.list_provider_nodes().await.unwrap().len(), 1);

        db.close().await;
        let _ = fs::remove_dir_all(&root);
    }
}
