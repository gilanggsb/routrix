//! Durable SQLite + SQLx persistence, Schema v2 migrations, legacy JSON
//! import, at-rest secret encryption, and fsync-consistent live backup/restore.

use std::{
    borrow::Cow,
    collections::BTreeMap,
    fmt, fs,
    io::Read,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

use ring::hmac;
use serde_json::{Map, Value, json};
use sqlx::{
    Row, SqlitePool,
    sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous},
};

use crate::{
    keys::{ExternalKeyProvider, KeyError, KeyMaterial, open_string, seal_string},
    security::{
        REDACTED, SecurityError, create_new_private_file, create_private_dir,
        open_private_file_readonly, set_file_mode, validate_private_path, validate_url_literal,
        verify_existing_private_file,
    },
    storage::{
        BackupFailpoint, StorageError, commit_staged_file, open_sensitive_json_fields,
        project_settings_json, redact_sensitive_json_fields, seal_preserving_sensitive_json_fields,
        seal_sensitive_json_fields, write_backup,
    },
    translate::FormatLabel,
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
            .field("data", &REDACTED)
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

#[derive(Clone, PartialEq, Eq)]
pub struct ProxyPoolRecord {
    pub id: String,
    pub is_active: bool,
    pub test_status: Option<String>,
    pub data: Value,
    pub created_at: String,
    pub updated_at: String,
}

impl fmt::Debug for ProxyPoolRecord {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ProxyPoolRecord")
            .field("id", &self.id)
            .field("is_active", &self.is_active)
            .field("test_status", &self.test_status)
            .finish()
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct RequestDetailRecord {
    pub id: String,
    pub timestamp: String,
    pub provider: Option<String>,
    pub model: Option<String>,
    pub connection_id: Option<String>,
    pub status: i64,
    pub data: Value,
}

impl fmt::Debug for RequestDetailRecord {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("RequestDetailRecord")
            .field("id", &self.id)
            .field("timestamp", &self.timestamp)
            .field("provider", &self.provider)
            .field("model", &self.model)
            .field("status", &self.status)
            .finish()
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct ApiKeyInput {
    pub id: String,
    pub plaintext_key: String,
    pub name: String,
    pub machine_id: Option<String>,
    pub is_active: bool,
    pub created_at: String,
    pub access_restricted: bool,
    pub access_allow: Option<String>,
}

impl fmt::Debug for ApiKeyInput {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ApiKeyInput")
            .field("id", &self.id)
            .field("plaintext_key", &REDACTED)
            .field("name", &self.name)
            .field("is_active", &self.is_active)
            .field("access_restricted", &self.access_restricted)
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiKeyAccessRecord {
    pub id: String,
    pub name: String,
    pub is_active: bool,
    pub access_restricted: bool,
    pub access_allow: Option<String>,
}

impl ApiKeyAccessRecord {
    pub fn allows_model(&self, model: &str) -> bool {
        if !self.access_restricted {
            return true;
        }
        let Some(raw_allow) = self.access_allow.as_deref() else {
            return false;
        };
        let trimmed = raw_allow.trim();
        if trimmed.is_empty() {
            return false;
        }
        let patterns: Vec<String> = if trimmed.starts_with('[') {
            serde_json::from_str::<Vec<String>>(trimmed).unwrap_or_default()
        } else {
            trimmed
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect()
        };
        patterns
            .iter()
            .any(|pattern| wildcard_match(pattern.trim(), model))
    }
}

fn wildcard_match(pattern: &str, text: &str) -> bool {
    if pattern.is_empty() {
        return false;
    }
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let (mut star_pi, mut match_ti) = (None, 0usize);
    while ti < t.len() {
        if pi < p.len() && p[pi] == t[ti] {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star_pi = Some(pi);
            match_ti = ti;
            pi += 1;
        } else if let Some(sp) = star_pi {
            pi = sp + 1;
            match_ti += 1;
            ti = match_ti;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

fn default_provider_base_url(provider: &str) -> Option<&'static str> {
    if provider.eq_ignore_ascii_case("openai") || provider.eq_ignore_ascii_case("openai-responses")
    {
        Some("https://api.openai.com/v1")
    } else if provider.eq_ignore_ascii_case("claude") || provider.eq_ignore_ascii_case("anthropic")
    {
        Some("https://api.anthropic.com/v1")
    } else {
        None
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComboInput {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub models: Value,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComboRecord {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub models: Value,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Clone, PartialEq, Eq)]
pub struct ProxyEndpointConfig {
    pub url: String,
    pub username: Option<String>,
    pub password: Option<String>,
}

impl fmt::Debug for ProxyEndpointConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ProxyEndpointConfig")
            .field("url", &self.url)
            .field("username", &self.username)
            .field("password", &self.password.as_ref().map(|_| REDACTED))
            .finish()
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PricingRate {
    pub input: f64,
    pub output: f64,
}

#[derive(Clone, PartialEq, Eq)]
pub struct ExecutionCandidate {
    pub connection_id: String,
    pub provider: String,
    pub upstream_model: String,
    pub base_url: String,
    pub api_key: Option<String>,
    pub format: FormatLabel,
    pub proxy: Option<ProxyEndpointConfig>,
}

impl fmt::Debug for ExecutionCandidate {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ExecutionCandidate")
            .field("connection_id", &self.connection_id)
            .field("provider", &self.provider)
            .field("upstream_model", &self.upstream_model)
            .field("base_url", &self.base_url)
            .field("api_key", &REDACTED)
            .field("format", &self.format)
            .field("proxy", &self.proxy)
            .finish()
    }
}

#[derive(Clone, PartialEq)]
pub struct UsageRecordInput {
    pub timestamp: String,
    pub date_key: String,
    pub provider: Option<String>,
    pub model: Option<String>,
    pub connection_id: Option<String>,
    pub api_key_id: Option<String>,
    pub endpoint: Option<String>,
    pub prompt_tokens: i64,
    pub completion_tokens: i64,
    pub cost: f64,
    pub detail_id: String,
    pub status: i64,
    pub detail_data: Value,
}

impl fmt::Debug for UsageRecordInput {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("UsageRecordInput")
            .field("timestamp", &self.timestamp)
            .field("date_key", &self.date_key)
            .field("provider", &self.provider)
            .field("model", &self.model)
            .field("detail_data", &REDACTED)
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct UsageDailyRecord {
    pub date_key: String,
    pub data: Value,
}

#[derive(Debug, Clone, PartialEq)]
pub struct UsageHistoryRecord {
    pub id: i64,
    pub timestamp: String,
    pub provider: Option<String>,
    pub model: Option<String>,
    pub connection_id: Option<String>,
    pub api_key_id: Option<String>,
    pub endpoint: Option<String>,
    pub prompt_tokens: i64,
    pub completion_tokens: i64,
    pub cost: f64,
    pub meta: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct UsageSummary {
    pub total_requests: i64,
    pub total_prompt_tokens: i64,
    pub total_completion_tokens: i64,
    pub total_cost: f64,
    pub daily: Vec<UsageDailyRecord>,
    pub history: Vec<UsageHistoryRecord>,
}

pub fn sanitize_request_details_json(value: &mut Value) {
    redact_sensitive_json_fields(value);
    scrub_nested_headers_recursive(value, false);
}

fn is_sensitive_header_name(name: &str) -> bool {
    let lower = name.trim().to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "authorization"
            | "proxy-authorization"
            | "cookie"
            | "cookie2"
            | "set-cookie"
            | "x-api-key"
            | "api-key"
    ) || lower.starts_with("x-routrix-")
        || lower.contains("token")
        || lower.contains("secret")
        || lower.contains("password")
        || lower.contains("api-key")
        || lower.contains("apikey")
}

fn scrub_nested_headers_recursive(value: &mut Value, inside_headers_map: bool) {
    match value {
        Value::Object(map) => {
            for (key, inner) in map.iter_mut() {
                let lower = key.to_ascii_lowercase();
                let is_headers_container = matches!(
                    lower.as_str(),
                    "headers" | "requestheaders" | "responseheaders"
                );
                if (inside_headers_map
                    || matches!(
                        lower.as_str(),
                        "authorization"
                            | "proxy-authorization"
                            | "cookie"
                            | "cookie2"
                            | "set-cookie"
                            | "x-api-key"
                            | "api-key"
                    ))
                    && is_sensitive_header_name(&lower)
                {
                    match inner {
                        Value::String(text) if !text.is_empty() => {
                            *text = REDACTED.to_owned();
                        }
                        Value::Array(arr) => {
                            for entry in arr {
                                if let Value::String(text) = entry
                                    && !text.is_empty()
                                {
                                    *text = REDACTED.to_owned();
                                }
                            }
                        }
                        _ => scrub_nested_headers_recursive(inner, inside_headers_map),
                    }
                } else {
                    scrub_nested_headers_recursive(
                        inner,
                        inside_headers_map || is_headers_container,
                    );
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                scrub_nested_headers_recursive(item, inside_headers_map);
            }
        }
        _ => {}
    }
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
                    let normalized = normalize_9router_connection(item)?;
                    insert_legacy_connection(&mut tx, &normalized, key_provider, &active_key)
                        .await?;
                }
                expected_counts.push(("providerConnections", items.len() as i64));
            }
            if let Some(nodes) = db_doc.get("providerNodes") {
                let items = nodes.as_array().ok_or(DbError::InvalidInput)?;
                for item in items {
                    let normalized = normalize_9router_node(item)?;
                    insert_provider_node_row(&mut tx, &normalized).await?;
                }
                expected_counts.push(("providerNodes", items.len() as i64));
            }
            if let Some(pools) = db_doc.get("proxyPools") {
                let items = pools.as_array().ok_or(DbError::InvalidInput)?;
                for item in items {
                    let normalized = normalize_9router_proxy_pool(item)?;
                    insert_proxy_pool_row(&mut tx, &normalized).await?;
                }
                expected_counts.push(("proxyPools", items.len() as i64));
            }
            if let Some(keys) = db_doc.get("apiKeys") {
                let items = keys.as_array().ok_or(DbError::InvalidInput)?;
                for item in items {
                    let normalized = normalize_9router_api_key(item)?;
                    insert_legacy_api_key(&mut tx, &normalized, key_provider, &active_key).await?;
                }
                expected_counts.push(("apiKeys", items.len() as i64));
            }
            if let Some(combos) = db_doc.get("combos") {
                let items = combos.as_array().ok_or(DbError::InvalidInput)?;
                for item in items {
                    let normalized = normalize_9router_combo(item)?;
                    insert_combo_row(&mut tx, &normalized).await?;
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

    pub async fn list_aliases(&self) -> Result<Vec<(String, String)>, DbError> {
        let rows =
            sqlx::query("SELECT key, value FROM kv WHERE scope = 'model_aliases' ORDER BY key")
                .fetch_all(&self.pool)
                .await?;
        Ok(rows
            .into_iter()
            .map(|row| (row.get::<String, _>("key"), row.get::<String, _>("value")))
            .collect())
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

    pub async fn delete_alias(&self, alias: &str) -> Result<bool, DbError> {
        self.delete_row_by_id(
            "DELETE FROM kv WHERE scope = 'model_aliases' AND key = ?",
            alias,
        )
        .await
    }

    async fn delete_row_by_id(&self, sql: &'static str, id: &str) -> Result<bool, DbError> {
        if id.trim().is_empty() {
            return Err(DbError::InvalidInput);
        }
        let result = sqlx::query(sql).bind(id).execute(&self.pool).await?;
        self.enforce_sidecar_modes()?;
        Ok(result.rows_affected() > 0)
    }

    fn provider_connection_from_redacted_row(
        row: sqlx::sqlite::SqliteRow,
    ) -> Result<ProviderConnectionRecord, DbError> {
        let raw_data: String = row.get("data");
        let mut data: Value =
            serde_json::from_str(&raw_data).map_err(|_| DbError::UnsupportedVersion)?;
        redact_sensitive_json_fields(&mut data);
        Ok(ProviderConnectionRecord {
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
        })
    }

    fn proxy_pool_from_row(row: sqlx::sqlite::SqliteRow) -> Result<ProxyPoolRecord, DbError> {
        let raw_data: String = row.get("data");
        let mut data: Value =
            serde_json::from_str(&raw_data).map_err(|_| DbError::UnsupportedVersion)?;
        redact_sensitive_json_fields(&mut data);
        Ok(ProxyPoolRecord {
            id: row.get("id"),
            is_active: row.get::<i64, _>("isActive") != 0,
            test_status: row.get("testStatus"),
            data,
            created_at: row.get("createdAt"),
            updated_at: row.get("updatedAt"),
        })
    }

    fn api_key_metadata_from_row(row: &sqlx::sqlite::SqliteRow) -> Value {
        json!({
            "id": row.get::<String, _>("id"),
            "name": row.get::<String, _>("name"),
            "machineId": row.get::<Option<String>, _>("machineId"),
            "isActive": row.get::<i64, _>("isActive") != 0,
            "createdAt": row.get::<String, _>("createdAt"),
            "accessRestricted": row.get::<i64, _>("accessRestricted") != 0,
            "accessAllow": row.get::<Option<String>, _>("accessAllow"),
        })
    }

    fn combo_from_row(row: sqlx::sqlite::SqliteRow) -> Result<ComboRecord, DbError> {
        let raw_models: String = row.get("models");
        let models: Value =
            serde_json::from_str(&raw_models).map_err(|_| DbError::UnsupportedVersion)?;
        Ok(ComboRecord {
            id: row.get("id"),
            name: row.get("name"),
            kind: row.get("kind"),
            models,
            created_at: row.get("createdAt"),
            updated_at: row.get("updatedAt"),
        })
    }

    async fn get_raw_json_data(
        &self,
        sql: &'static str,
        id: &str,
    ) -> Result<Option<Value>, DbError> {
        if id.trim().is_empty() {
            return Err(DbError::InvalidInput);
        }
        let raw_data: Option<String> = sqlx::query_scalar(sql)
            .bind(id)
            .fetch_optional(&self.pool)
            .await?;
        raw_data
            .map(|raw| serde_json::from_str::<Value>(&raw).map_err(|_| DbError::UnsupportedVersion))
            .transpose()
    }

    pub(crate) async fn get_provider_connection_raw_data(
        &self,
        id: &str,
    ) -> Result<Option<Value>, DbError> {
        self.get_raw_json_data("SELECT data FROM providerConnections WHERE id = ?", id)
            .await
    }

    pub(crate) async fn get_proxy_pool_raw_data(&self, id: &str) -> Result<Option<Value>, DbError> {
        self.get_raw_json_data("SELECT data FROM proxyPools WHERE id = ?", id)
            .await
    }

    pub async fn upsert_provider_connection(
        &self,
        key_provider: &dyn ExternalKeyProvider,
        input: &ProviderConnectionInput,
    ) -> Result<(), DbError> {
        self.upsert_provider_connection_with_existing(key_provider, input, None)
            .await
    }

    pub(crate) async fn upsert_provider_connection_with_existing(
        &self,
        key_provider: &dyn ExternalKeyProvider,
        input: &ProviderConnectionInput,
        existing_raw: Option<&Value>,
    ) -> Result<(), DbError> {
        if input.id.trim().is_empty() || input.provider.trim().is_empty() {
            return Err(DbError::InvalidInput);
        }
        let active_key = key_provider.active_key()?;
        let mut data = input.data.clone();
        if !data.is_object() {
            return Err(DbError::InvalidInput);
        }
        seal_preserving_sensitive_json_fields(existing_raw, &mut data, &active_key)?;
        validate_outbound_urls_in_json(&data, false)?;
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

    pub async fn list_provider_connections_redacted(
        &self,
    ) -> Result<Vec<ProviderConnectionRecord>, DbError> {
        let rows = sqlx::query(
            "SELECT id, provider, authType, name, email, priority, isActive, data, createdAt, updatedAt FROM providerConnections ORDER BY priority, createdAt, id",
        )
        .fetch_all(&self.pool)
        .await?;
        let mut records = Vec::with_capacity(rows.len());
        for row in rows {
            records.push(Self::provider_connection_from_redacted_row(row)?);
        }
        Ok(records)
    }

    pub async fn get_provider_connection_redacted(
        &self,
        id: &str,
    ) -> Result<Option<ProviderConnectionRecord>, DbError> {
        if id.trim().is_empty() {
            return Err(DbError::InvalidInput);
        }
        let row = sqlx::query(
            "SELECT id, provider, authType, name, email, priority, isActive, data, createdAt, updatedAt FROM providerConnections WHERE id = ?",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await?;
        row.map(Self::provider_connection_from_redacted_row)
            .transpose()
    }

    pub async fn delete_provider_connection(&self, id: &str) -> Result<bool, DbError> {
        self.delete_row_by_id("DELETE FROM providerConnections WHERE id = ?", id)
            .await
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

    pub async fn delete_provider_node(&self, id: &str) -> Result<bool, DbError> {
        self.delete_row_by_id("DELETE FROM providerNodes WHERE id = ?", id)
            .await
    }

    pub async fn upsert_proxy_pool(
        &self,
        key_provider: &dyn ExternalKeyProvider,
        input: &ProxyPoolInput,
    ) -> Result<(), DbError> {
        self.upsert_proxy_pool_with_existing(key_provider, input, None)
            .await
    }

    pub(crate) async fn upsert_proxy_pool_with_existing(
        &self,
        key_provider: &dyn ExternalKeyProvider,
        input: &ProxyPoolInput,
        existing_raw: Option<&Value>,
    ) -> Result<(), DbError> {
        if input.id.trim().is_empty() || !input.data.is_object() {
            return Err(DbError::InvalidInput);
        }
        let active_key = key_provider.active_key()?;
        let mut data = input.data.clone();
        seal_preserving_sensitive_json_fields(existing_raw, &mut data, &active_key)?;
        validate_outbound_urls_in_json(&data, false)?;
        let encoded_data = serde_json::to_string(&data).map_err(|_| DbError::InvalidInput)?;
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

    pub async fn list_proxy_pools(&self) -> Result<Vec<ProxyPoolRecord>, DbError> {
        let rows = sqlx::query(
            "SELECT id, isActive, testStatus, data, createdAt, updatedAt FROM proxyPools ORDER BY createdAt, id",
        )
        .fetch_all(&self.pool)
        .await?;
        let mut pools = Vec::with_capacity(rows.len());
        for row in rows {
            pools.push(Self::proxy_pool_from_row(row)?);
        }
        Ok(pools)
    }

    pub async fn get_proxy_pool(&self, id: &str) -> Result<Option<ProxyPoolRecord>, DbError> {
        if id.trim().is_empty() {
            return Err(DbError::InvalidInput);
        }
        let row = sqlx::query(
            "SELECT id, isActive, testStatus, data, createdAt, updatedAt FROM proxyPools WHERE id = ?",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await?;
        row.map(Self::proxy_pool_from_row).transpose()
    }

    pub(crate) async fn get_proxy_pool_decrypted(
        &self,
        key_provider: &dyn ExternalKeyProvider,
        id: &str,
        allow_legacy_plaintext: bool,
    ) -> Result<Option<ProxyPoolRecord>, DbError> {
        if id.trim().is_empty() {
            return Err(DbError::InvalidInput);
        }
        let row = sqlx::query(
            "SELECT id, isActive, testStatus, data, createdAt, updatedAt FROM proxyPools WHERE id = ?",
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
        Ok(Some(ProxyPoolRecord {
            id: row.get("id"),
            is_active: row.get::<i64, _>("isActive") != 0,
            test_status: row.get("testStatus"),
            data,
            created_at: row.get("createdAt"),
            updated_at: row.get("updatedAt"),
        }))
    }

    pub(crate) async fn update_proxy_pool_test_status(
        &self,
        id: &str,
        test_status: &str,
        updated_at: &str,
    ) -> Result<bool, DbError> {
        if id.trim().is_empty() {
            return Err(DbError::InvalidInput);
        }
        let result =
            sqlx::query("UPDATE proxyPools SET testStatus = ?, updatedAt = ? WHERE id = ?")
                .bind(test_status)
                .bind(updated_at)
                .bind(id)
                .execute(&self.pool)
                .await?;
        self.enforce_sidecar_modes()?;
        Ok(result.rows_affected() > 0)
    }

    pub async fn delete_proxy_pool(&self, id: &str) -> Result<bool, DbError> {
        self.delete_row_by_id("DELETE FROM proxyPools WHERE id = ?", id)
            .await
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

    #[cfg(test)]
    pub(crate) async fn insert_raw_provider_connection_for_test(
        &self,
        key_provider: &dyn ExternalKeyProvider,
        input: &ProviderConnectionInput,
    ) -> Result<(), DbError> {
        let active_key = key_provider.active_key()?;
        let mut data = input.data.clone();
        seal_sensitive_json_fields(&mut data, &active_key)?;
        let encoded = serde_json::to_string(&data).map_err(|_| DbError::InvalidInput)?;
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
        .bind(encoded)
        .bind(&input.created_at)
        .bind(&input.updated_at)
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

    pub async fn list_api_key_metadata(&self) -> Result<Vec<Value>, DbError> {
        let rows = sqlx::query(
            "SELECT id, name, machineId, isActive, createdAt, accessRestricted, accessAllow FROM apiKeys ORDER BY createdAt, id",
        )
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.iter().map(Self::api_key_metadata_from_row).collect())
    }

    pub async fn get_api_key_metadata(&self, id: &str) -> Result<Option<Value>, DbError> {
        if id.trim().is_empty() {
            return Err(DbError::InvalidInput);
        }
        let row = sqlx::query(
            "SELECT id, name, machineId, isActive, createdAt, accessRestricted, accessAllow FROM apiKeys WHERE id = ?",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.as_ref().map(Self::api_key_metadata_from_row))
    }

    pub async fn update_api_key_metadata(
        &self,
        id: &str,
        name: Option<&str>,
        is_active: Option<bool>,
        access_restricted: Option<bool>,
        access_allow: Option<Option<&str>>,
    ) -> Result<Option<Value>, DbError> {
        if id.trim().is_empty() {
            return Err(DbError::InvalidInput);
        }
        if let Some(n) = name
            && n.trim().is_empty()
        {
            return Err(DbError::InvalidInput);
        }
        let mut tx = self.pool.begin().await?;
        let existing = sqlx::query(
            "SELECT id, name, machineId, isActive, createdAt, accessRestricted, accessAllow FROM apiKeys WHERE id = ?",
        )
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?;
        let Some(existing) = existing else {
            return Ok(None);
        };
        let next_name = name
            .map(str::to_owned)
            .unwrap_or_else(|| existing.get::<String, _>("name"));
        let next_active = is_active
            .map(|v| if v { 1i64 } else { 0i64 })
            .unwrap_or_else(|| existing.get::<i64, _>("isActive"));
        let next_restricted = access_restricted
            .map(|v| if v { 1i64 } else { 0i64 })
            .unwrap_or_else(|| existing.get::<i64, _>("accessRestricted"));
        let next_allow = match access_allow {
            Some(inner) => inner.map(str::to_owned),
            None => existing.get::<Option<String>, _>("accessAllow"),
        };
        sqlx::query(
            "UPDATE apiKeys SET name = ?, isActive = ?, accessRestricted = ?, accessAllow = ? WHERE id = ?",
        )
        .bind(&next_name)
        .bind(next_active)
        .bind(next_restricted)
        .bind(&next_allow)
        .bind(id)
        .execute(&mut *tx)
        .await?;
        let updated = sqlx::query(
            "SELECT id, name, machineId, isActive, createdAt, accessRestricted, accessAllow FROM apiKeys WHERE id = ?",
        )
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        self.enforce_sidecar_modes()?;
        Ok(Some(Self::api_key_metadata_from_row(&updated)))
    }

    pub async fn delete_api_key(&self, id: &str) -> Result<bool, DbError> {
        self.delete_row_by_id("DELETE FROM apiKeys WHERE id = ?", id)
            .await
    }

    pub async fn list_available_model_ids(&self) -> Result<Vec<String>, DbError> {
        let mut models = Vec::new();
        for combo in self.list_combos().await? {
            if !models.contains(&combo.name) {
                models.push(combo.name);
            }
        }
        let aliases: Vec<String> =
            sqlx::query_scalar("SELECT key FROM kv WHERE scope = 'model_aliases' ORDER BY key")
                .fetch_all(&self.pool)
                .await?;
        for alias in aliases {
            if !models.contains(&alias) {
                models.push(alias);
            }
        }
        let custom: Vec<String> =
            sqlx::query_scalar("SELECT key FROM kv WHERE scope = 'custom_models' ORDER BY key")
                .fetch_all(&self.pool)
                .await?;
        for model in custom {
            if !models.contains(&model) {
                models.push(model);
            }
        }
        Ok(models)
    }

    pub async fn upsert_api_key(
        &self,
        key_provider: &dyn ExternalKeyProvider,
        input: &ApiKeyInput,
    ) -> Result<(), DbError> {
        if input.id.trim().is_empty()
            || input.plaintext_key.is_empty()
            || input.name.trim().is_empty()
        {
            return Err(DbError::InvalidInput);
        }
        let active_key = key_provider.active_key()?;
        let sealed = seal_string(&active_key, &input.plaintext_key)?;
        sqlx::query(
            "INSERT OR REPLACE INTO apiKeys (id, key, name, machineId, isActive, createdAt, accessRestricted, accessAllow) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&input.id)
        .bind(sealed)
        .bind(&input.name)
        .bind(&input.machine_id)
        .bind(if input.is_active { 1i64 } else { 0i64 })
        .bind(&input.created_at)
        .bind(if input.access_restricted { 1i64 } else { 0i64 })
        .bind(&input.access_allow)
        .execute(&self.pool)
        .await?;
        self.enforce_sidecar_modes()?;
        Ok(())
    }

    pub async fn resolve_api_key_for_request(
        &self,
        key_provider: &dyn ExternalKeyProvider,
        raw_key: &str,
    ) -> Result<Option<ApiKeyAccessRecord>, DbError> {
        if raw_key.is_empty() {
            return Ok(None);
        }
        let rows = sqlx::query(
            "SELECT id, key, name, isActive, accessRestricted, accessAllow FROM apiKeys WHERE isActive = 1 ORDER BY createdAt, id",
        )
        .fetch_all(&self.pool)
        .await?;

        let cmp_key = hmac::Key::new(hmac::HMAC_SHA256, b"routrix-api-key-verify-v1");
        let candidate_tag = hmac::sign(&cmp_key, raw_key.as_bytes());
        let mut matched: Option<ApiKeyAccessRecord> = None;

        for row in rows {
            let stored: String = row.get("key");
            let (plaintext, _) = open_string(key_provider, &stored, false)?;
            if hmac::verify(&cmp_key, plaintext.as_bytes(), candidate_tag.as_ref()).is_ok()
                && matched.is_none()
            {
                matched = Some(ApiKeyAccessRecord {
                    id: row.get("id"),
                    name: row.get("name"),
                    is_active: row.get::<i64, _>("isActive") != 0,
                    access_restricted: row.get::<i64, _>("accessRestricted") != 0,
                    access_allow: row.get("accessAllow"),
                });
            }
        }
        Ok(matched)
    }

    pub async fn upsert_combo(&self, input: &ComboInput) -> Result<(), DbError> {
        if input.id.trim().is_empty() || input.name.trim().is_empty() || !input.models.is_array() {
            return Err(DbError::InvalidInput);
        }
        let encoded_models =
            serde_json::to_string(&input.models).map_err(|_| DbError::InvalidInput)?;
        let kind = if input.kind.trim().is_empty() {
            "fallback"
        } else {
            input.kind.trim()
        };
        sqlx::query(
            "INSERT OR REPLACE INTO combos (id, name, kind, models, createdAt, updatedAt) VALUES (?, ?, ?, ?, ?, ?)",
        )
        .bind(&input.id)
        .bind(&input.name)
        .bind(kind)
        .bind(encoded_models)
        .bind(&input.created_at)
        .bind(&input.updated_at)
        .execute(&self.pool)
        .await?;
        self.enforce_sidecar_modes()?;
        Ok(())
    }

    pub async fn list_combos(&self) -> Result<Vec<ComboRecord>, DbError> {
        let rows = sqlx::query(
            "SELECT id, name, kind, models, createdAt, updatedAt FROM combos ORDER BY createdAt, id",
        )
        .fetch_all(&self.pool)
        .await?;
        let mut combos = Vec::with_capacity(rows.len());
        for row in rows {
            combos.push(Self::combo_from_row(row)?);
        }
        Ok(combos)
    }

    pub async fn get_combo(&self, id: &str) -> Result<Option<ComboRecord>, DbError> {
        if id.trim().is_empty() {
            return Err(DbError::InvalidInput);
        }
        let row = sqlx::query(
            "SELECT id, name, kind, models, createdAt, updatedAt FROM combos WHERE id = ?",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await?;
        row.map(Self::combo_from_row).transpose()
    }

    pub async fn delete_combo(&self, id: &str) -> Result<bool, DbError> {
        self.delete_row_by_id("DELETE FROM combos WHERE id = ?", id)
            .await
    }

    pub async fn resolve_execution_candidates(
        &self,
        key_provider: &dyn ExternalKeyProvider,
        requested_model: &str,
    ) -> Result<Vec<ExecutionCandidate>, DbError> {
        let trimmed = requested_model.trim();
        if trimmed.is_empty() {
            return Err(DbError::InvalidInput);
        }

        let mut target_name = trimmed.to_owned();
        for _ in 0..5 {
            if let Some(next) = self.get_alias(&target_name).await? {
                if next == target_name {
                    break;
                }
                target_name = next;
            } else {
                break;
            }
        }

        let model_specs = self.expand_combo_or_single(&target_name).await?;
        let conn_rows = sqlx::query(
            "SELECT id, provider, data FROM providerConnections WHERE isActive = 1 ORDER BY priority DESC, createdAt ASC, id ASC",
        )
        .fetch_all(&self.pool)
        .await?;
        let nodes = self.list_provider_nodes().await?;
        let active_pools = self.list_active_proxy_endpoints(key_provider).await?;

        let mut candidates = Vec::new();
        for spec in model_specs {
            let (explicit_provider, upstream_model) = match spec.split_once('/') {
                Some((prov, mdl)) => (Some(prov.trim()), mdl.trim().to_owned()),
                None => (None, spec.trim().to_owned()),
            };
            if upstream_model.is_empty() {
                continue;
            }

            for row in &conn_rows {
                let conn_id: String = row.get("id");
                let provider: String = row.get("provider");
                let raw_data: String = row.get("data");
                let mut data: Value =
                    serde_json::from_str(&raw_data).map_err(|_| DbError::UnsupportedVersion)?;
                let _ = open_sensitive_json_fields(&mut data, key_provider, false)?;

                let data_obj = data.as_object();
                if let Some(req_prov) = explicit_provider
                    && !connection_matches_provider_token(&provider, data_obj, &nodes, req_prov)
                {
                    continue;
                }

                let linked_node = find_linked_node(&provider, data_obj, &nodes);
                let base_url = candidate_base_url(&provider, data_obj, linked_node);
                let Some(base_url) = base_url else {
                    continue;
                };

                let api_key = data_obj.and_then(|obj| {
                    obj.get("apiKey")
                        .or_else(|| obj.get("accessToken"))
                        .and_then(Value::as_str)
                        .or_else(|| {
                            obj.get("token")
                                .and_then(|t| t.get("accessToken"))
                                .and_then(Value::as_str)
                        })
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned)
                });

                let proxy = resolve_candidate_proxy(data_obj, &active_pools);
                let format = candidate_format(&provider, linked_node);

                candidates.push(ExecutionCandidate {
                    connection_id: conn_id,
                    provider: provider.clone(),
                    upstream_model: upstream_model.clone(),
                    base_url,
                    api_key,
                    format,
                    proxy,
                });
            }
        }
        Ok(candidates)
    }

    async fn list_active_proxy_endpoints(
        &self,
        key_provider: &dyn ExternalKeyProvider,
    ) -> Result<Vec<(String, ProxyEndpointConfig)>, DbError> {
        let rows = sqlx::query(
            "SELECT id, data FROM proxyPools WHERE isActive = 1 ORDER BY createdAt ASC, id ASC",
        )
        .fetch_all(&self.pool)
        .await?;
        let mut out = Vec::with_capacity(rows.len());
        for row in rows {
            let id: String = row.get("id");
            let raw_data: String = row.get("data");
            let mut data: Value =
                serde_json::from_str(&raw_data).map_err(|_| DbError::UnsupportedVersion)?;
            let _ = open_sensitive_json_fields(&mut data, key_provider, false)?;
            if let Some(cfg) = proxy_endpoint_from_json(&data) {
                out.push((id, cfg));
            }
        }
        Ok(out)
    }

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
        let mut parsed = Vec::with_capacity(updates.len());
        for (model_key, value) in updates {
            let trimmed_key = model_key.trim();
            if trimmed_key.is_empty() {
                return Err(DbError::InvalidInput);
            }
            if value.is_null() {
                parsed.push((trimmed_key.to_owned(), None));
            } else {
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
                parsed.push((
                    trimmed_key.to_owned(),
                    Some(
                        serde_json::to_string(&json!({ "input": input, "output": output }))
                            .map_err(|_| DbError::InvalidInput)?,
                    ),
                ));
            }
        }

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

    async fn expand_combo_or_single(&self, target: &str) -> Result<Vec<String>, DbError> {
        let row = sqlx::query("SELECT models FROM combos WHERE name = ? OR id = ?")
            .bind(target)
            .bind(target)
            .fetch_optional(&self.pool)
            .await?;
        let Some(row) = row else {
            return Ok(vec![target.to_owned()]);
        };
        let raw_models: String = row.get("models");
        let parsed: Value =
            serde_json::from_str(&raw_models).map_err(|_| DbError::UnsupportedVersion)?;
        let Some(arr) = parsed.as_array() else {
            return Err(DbError::UnsupportedVersion);
        };
        let mut out = Vec::new();
        for item in arr {
            match item {
                Value::String(s) if !s.trim().is_empty() => out.push(s.trim().to_owned()),
                Value::Object(map) => {
                    if let Some(m) = map.get("model").and_then(Value::as_str)
                        && !m.trim().is_empty()
                    {
                        out.push(m.trim().to_owned());
                    }
                }
                _ => {}
            }
        }
        Ok(out)
    }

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
            "INSERT INTO usageHistory (timestamp, provider, model, connectionId, apiKeyId, endpoint, promptTokens, completionTokens, cost, meta) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, NULL)",
        )
        .bind(&input.timestamp)
        .bind(&input.provider)
        .bind(&input.model)
        .bind(&input.connection_id)
        .bind(&input.api_key_id)
        .bind(&input.endpoint)
        .bind(input.prompt_tokens)
        .bind(input.completion_tokens)
        .bind(input.cost)
        .execute(&mut *tx)
        .await?;

        let existing_daily: Option<String> =
            sqlx::query_scalar("SELECT data FROM usageDaily WHERE dateKey = ?")
                .bind(&input.date_key)
                .fetch_optional(&mut *tx)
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
        let prev_cost = daily_map.get("cost").and_then(Value::as_f64).unwrap_or(0.0);

        let next_prompt = prev_prompt.saturating_add(input.prompt_tokens);
        let next_comp = prev_comp.saturating_add(input.completion_tokens);
        daily_map.insert("requests".to_owned(), json!(prev_req.saturating_add(1)));
        daily_map.insert("promptTokens".to_owned(), json!(next_prompt));
        daily_map.insert("completionTokens".to_owned(), json!(next_comp));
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
            .execute(&mut *tx)
            .await?;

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
            "SELECT COUNT(*) AS cnt, COALESCE(SUM(promptTokens), 0) AS p_tok, COALESCE(SUM(completionTokens), 0) AS c_tok, COALESCE(SUM(cost), 0.0) AS t_cost FROM usageHistory",
        )
        .fetch_one(&mut *tx)
        .await?;
        let total_requests: i64 = agg.get("cnt");
        let total_prompt_tokens: i64 = agg.get("p_tok");
        let total_completion_tokens: i64 = agg.get("c_tok");
        let total_cost: f64 = agg.get("t_cost");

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
            "SELECT id, timestamp, provider, model, connectionId, apiKeyId, endpoint, promptTokens, completionTokens, cost, meta FROM usageHistory ORDER BY id DESC LIMIT 100",
        )
        .fetch_all(&mut *tx)
        .await?;
        let mut history = Vec::with_capacity(hist_rows.len());
        for row in hist_rows {
            history.push(UsageHistoryRecord {
                id: row.get("id"),
                timestamp: row.get("timestamp"),
                provider: row.get("provider"),
                model: row.get("model"),
                connection_id: row.get("connectionId"),
                api_key_id: row.get("apiKeyId"),
                endpoint: row.get("endpoint"),
                prompt_tokens: row.get("promptTokens"),
                completion_tokens: row.get("completionTokens"),
                cost: row.get("cost"),
                meta: row.get("meta"),
            });
        }
        tx.commit().await?;
        Ok(UsageSummary {
            total_requests,
            total_prompt_tokens,
            total_completion_tokens,
            total_cost,
            daily,
            history,
        })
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
        let mut out = Vec::with_capacity(rows.len());
        for row in rows {
            let raw_data: String = row.get("data");
            let mut data: Value =
                serde_json::from_str(&raw_data).map_err(|_| DbError::UnsupportedVersion)?;
            sanitize_request_details_json(&mut data);
            out.push(RequestDetailRecord {
                id: row.get("id"),
                timestamp: row.get("timestamp"),
                provider: row.get("provider"),
                model: row.get("model"),
                connection_id: row.get("connectionId"),
                status: row.get("status"),
                data,
            });
        }
        Ok(out)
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

        rotated += Self::rotate_json_table(
            &mut tx,
            "SELECT id, data FROM providerConnections",
            "UPDATE providerConnections SET data = ? WHERE id = ?",
            key_provider,
            &target_key,
            allow_legacy_plaintext,
        )
        .await?;

        rotated += Self::rotate_json_table(
            &mut tx,
            "SELECT id, data FROM proxyPools",
            "UPDATE proxyPools SET data = ? WHERE id = ?",
            key_provider,
            &target_key,
            allow_legacy_plaintext,
        )
        .await?;

        tx.commit().await?;
        self.enforce_sidecar_modes()?;
        Ok(rotated)
    }

    async fn rotate_json_table(
        tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
        select_sql: &'static str,
        update_sql: &'static str,
        key_provider: &dyn ExternalKeyProvider,
        target_key: &crate::keys::KeyMaterial,
        allow_legacy_plaintext: bool,
    ) -> Result<usize, DbError> {
        let rows = sqlx::query(select_sql).fetch_all(&mut **tx).await?;
        let mut rotated = 0usize;
        for row in rows {
            let id: String = row.get("id");
            let raw_data: String = row.get("data");
            let mut parsed: Value =
                serde_json::from_str(&raw_data).map_err(|_| DbError::UnsupportedVersion)?;
            let _ = open_sensitive_json_fields(&mut parsed, key_provider, allow_legacy_plaintext)?;
            seal_sensitive_json_fields(&mut parsed, target_key)?;
            let encoded = serde_json::to_string(&parsed).map_err(|_| DbError::InvalidInput)?;
            sqlx::query(update_sql)
                .bind(encoded)
                .bind(id)
                .execute(&mut **tx)
                .await?;
            rotated += 1;
        }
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
                let mut data: Value =
                    serde_json::from_str(&data_str).map_err(|_| DbError::UnsupportedVersion)?;
                let _ = open_sensitive_json_fields(&mut data, key_provider, true)?;
                seal_sensitive_json_fields(&mut data, &active_key)?;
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
                let mut data: Value =
                    serde_json::from_str(&data_str).map_err(|_| DbError::UnsupportedVersion)?;
                sanitize_request_details_json(&mut data);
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
        let raw_object = payload.as_object().ok_or(DbError::InvalidInput)?;
        let (normalized_payload, allow_legacy_plaintext): (Cow<'_, Value>, bool) =
            if raw_object.contains_key("format") || raw_object.contains_key("schemaVersion") {
                if raw_object.get("format").and_then(Value::as_str) != Some(EXPORT_FORMAT_V1)
                    || raw_object.get("schemaVersion").and_then(Value::as_i64)
                        != Some(SCHEMA_VERSION)
                {
                    return Err(DbError::UnsupportedVersion);
                }
                (Cow::Borrowed(payload), false)
            } else if is_legacy_9router_payload(raw_object) {
                (
                    Cow::Owned(normalize_9router_import_payload(raw_object)?),
                    true,
                )
            } else {
                return Err(DbError::UnsupportedVersion);
            };

        let object = normalized_payload
            .as_object()
            .ok_or(DbError::InvalidInput)?;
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
            let _ = open_sensitive_json_fields(&mut data, key_provider, allow_legacy_plaintext)?;
            seal_sensitive_json_fields(&mut data, &active_key)?;
            validated_connections.push((conn, data));
        }

        for item in provider_nodes {
            let obj = item.as_object().ok_or(DbError::InvalidInput)?;
            let data = obj.get("data").ok_or(DbError::InvalidInput)?;
            validate_outbound_urls_in_json(data, true)?;
        }
        let mut validated_proxy_pools = Vec::with_capacity(proxy_pools.len());
        for item in proxy_pools {
            let obj = item.as_object().ok_or(DbError::InvalidInput)?;
            let mut data = obj.get("data").cloned().ok_or(DbError::InvalidInput)?;
            validate_outbound_urls_in_json(&data, false)?;
            let _ = open_sensitive_json_fields(&mut data, key_provider, allow_legacy_plaintext)?;
            seal_sensitive_json_fields(&mut data, &active_key)?;
            validated_proxy_pools.push((obj, data));
        }

        let mut validated_api_keys = Vec::with_capacity(api_keys.len());
        for item in api_keys {
            let row = item.as_object().ok_or(DbError::InvalidInput)?;
            let stored_key = row
                .get("key")
                .and_then(Value::as_str)
                .ok_or(DbError::InvalidInput)?;
            if stored_key.trim().is_empty() {
                return Err(DbError::InvalidInput);
            }
            let (plaintext, _) = open_string(key_provider, stored_key, allow_legacy_plaintext)?;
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
        for (obj, sealed_data) in validated_proxy_pools {
            insert_proxy_pool_row_with_data(&mut tx, obj, &sealed_data).await?;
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
    insert_proxy_pool_row_with_data(tx, obj, data_val).await
}

async fn insert_proxy_pool_row_with_data(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    obj: &Map<String, Value>,
    data_val: &Value,
) -> Result<(), DbError> {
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

pub const OUTBOUND_URL_KEYS: &[&str] = &[
    "baseUrl",
    "base_url",
    "apiBase",
    "api_base",
    "proxyUrl",
    "proxy_url",
    "url",
    "endpoint",
    "endpointUrl",
    "endpoint_url",
];

pub fn collect_outbound_url_strings(value: &Value, out: &mut Vec<String>) -> Result<(), DbError> {
    match value {
        Value::Object(map) => {
            let conn_proxy_enabled = map
                .get("connectionProxyEnabled")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            for (key, item) in map {
                if OUTBOUND_URL_KEYS.contains(&key.as_str()) {
                    match item {
                        Value::Null => {}
                        Value::String(raw) => out.push(raw.clone()),
                        _ => return Err(DbError::InvalidInput),
                    }
                } else if key == "connectionProxyUrl" {
                    if conn_proxy_enabled {
                        match item {
                            Value::Null => {}
                            Value::String(raw) if !raw.trim().is_empty() => out.push(raw.clone()),
                            Value::String(_) => {}
                            _ => return Err(DbError::InvalidInput),
                        }
                    }
                } else {
                    collect_outbound_url_strings(item, out)?;
                }
            }
            Ok(())
        }
        Value::Array(items) => {
            for item in items {
                collect_outbound_url_strings(item, out)?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

fn validate_outbound_urls_in_json(value: &Value, require_base_url: bool) -> Result<(), DbError> {
    let obj = value.as_object().ok_or(DbError::InvalidInput)?;
    if require_base_url {
        let base_url = obj
            .get("baseUrl")
            .and_then(Value::as_str)
            .ok_or(DbError::InvalidInput)?;
        validate_url_literal(base_url)?;
    }
    let mut urls = Vec::new();
    collect_outbound_url_strings(value, &mut urls)?;
    for url in urls {
        validate_url_literal(&url)?;
    }
    Ok(())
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

fn proxy_endpoint_from_json(data: &Value) -> Option<ProxyEndpointConfig> {
    let obj = data.as_object()?;
    let url = obj
        .get("proxyUrl")
        .or_else(|| obj.get("proxy_url"))
        .or_else(|| obj.get("url"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)?;
    let username = obj
        .get("username")
        .or_else(|| obj.get("proxyUsername"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let password = obj
        .get("password")
        .or_else(|| obj.get("proxyPassword"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    Some(ProxyEndpointConfig {
        url,
        username,
        password,
    })
}

fn resolve_candidate_proxy(
    data_obj: Option<&Map<String, Value>>,
    active_pools: &[(String, ProxyEndpointConfig)],
) -> Option<ProxyEndpointConfig> {
    if let Some(obj) = data_obj {
        if let Some(url) = obj
            .get("proxyUrl")
            .or_else(|| obj.get("proxy_url"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let username = obj
                .get("proxyUsername")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned);
            let password = obj
                .get("proxyPassword")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(str::to_owned);
            return Some(ProxyEndpointConfig {
                url: url.to_owned(),
                username,
                password,
            });
        }
        if let Some(pool_id) = obj
            .get("proxyPoolId")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            && let Some((_, cfg)) = active_pools.iter().find(|(id, _)| id == pool_id)
        {
            return Some(cfg.clone());
        }
        if let Some(specific) = obj.get("providerSpecificData").and_then(Value::as_object)
            && specific
                .get("connectionProxyEnabled")
                .and_then(Value::as_bool)
                == Some(true)
            && let Some(url) = specific
                .get("connectionProxyUrl")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
        {
            return Some(ProxyEndpointConfig {
                url: url.to_owned(),
                username: None,
                password: None,
            });
        }
    }
    active_pools.first().map(|(_, cfg)| cfg.clone())
}

fn find_linked_node<'a>(
    provider: &str,
    data_obj: Option<&Map<String, Value>>,
    nodes: &'a [ProviderNodeRecord],
) -> Option<&'a ProviderNodeRecord> {
    if let Some(node_id) = data_obj.and_then(|obj| obj.get("nodeId").and_then(Value::as_str))
        && let Some(node) = nodes.iter().find(|n| n.id == node_id)
    {
        return Some(node);
    }
    nodes.iter().find(|n| n.id == provider)
}

fn str_eq_ci(value: Option<&Value>, target: &str) -> bool {
    value
        .and_then(Value::as_str)
        .map(str::trim)
        .is_some_and(|s| s.eq_ignore_ascii_case(target))
}

fn connection_matches_provider_token(
    provider: &str,
    data_obj: Option<&Map<String, Value>>,
    nodes: &[ProviderNodeRecord],
    token: &str,
) -> bool {
    if provider.eq_ignore_ascii_case(token) {
        return true;
    }
    if let Some(obj) = data_obj {
        if str_eq_ci(obj.get("prefix"), token) {
            return true;
        }
        if let Some(specific) = obj.get("providerSpecificData").and_then(Value::as_object)
            && str_eq_ci(specific.get("prefix"), token)
        {
            return true;
        }
    }
    find_linked_node(provider, data_obj, nodes)
        .is_some_and(|node| str_eq_ci(node.data.get("prefix"), token))
}

fn candidate_base_url(
    provider: &str,
    data_obj: Option<&Map<String, Value>>,
    linked_node: Option<&ProviderNodeRecord>,
) -> Option<String> {
    data_obj
        .and_then(|obj| {
            obj.get("baseUrl")
                .or_else(|| obj.get("url"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .or_else(|| {
                    obj.get("providerSpecificData")
                        .and_then(Value::as_object)
                        .and_then(|s| s.get("baseUrl").and_then(Value::as_str))
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned)
                })
        })
        .or_else(|| {
            linked_node
                .and_then(|node| node.data.get("baseUrl").and_then(Value::as_str))
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
        })
        .or_else(|| default_provider_base_url(provider).map(str::to_owned))
}

fn candidate_format(provider: &str, linked_node: Option<&ProviderNodeRecord>) -> FormatLabel {
    let direct = FormatLabel::from_provider(provider);
    if direct != FormatLabel::OpenAi {
        return direct;
    }
    linked_node
        .map(|node| FormatLabel::from_provider(&node.node_type))
        .unwrap_or(direct)
}

fn is_legacy_9router_payload(object: &Map<String, Value>) -> bool {
    !object.contains_key("format")
        && !object.contains_key("schemaVersion")
        && [
            "providerConnections",
            "providerNodes",
            "apiKeys",
            "combos",
            "modelAliases",
            "customModels",
            "settings",
        ]
        .iter()
        .any(|key| object.contains_key(*key))
}

fn pack_data_excluding(obj: &Map<String, Value>, excluded: &[&str]) -> Map<String, Value> {
    let mut data = Map::new();
    for (key, value) in obj {
        if !excluded.contains(&key.as_str()) {
            data.insert(key.clone(), value.clone());
        }
    }
    data
}

fn non_empty_trimmed_str(value: Option<&Value>) -> Option<String> {
    value
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

fn normalize_9router_connection(item: &Value) -> Result<Value, DbError> {
    let obj = item.as_object().ok_or(DbError::InvalidInput)?;
    let id = req_str(obj, "id")?;
    let provider = req_str(obj, "provider")?;
    let auth_type = obj
        .get("authType")
        .and_then(Value::as_str)
        .unwrap_or("apikey");
    let name = obj.get("name").and_then(Value::as_str).unwrap_or("default");
    let priority = obj.get("priority").and_then(Value::as_i64).unwrap_or(0);
    let is_active = bool_int(obj, "isActive", true) != 0;
    let created_at = obj
        .get("createdAt")
        .and_then(Value::as_str)
        .unwrap_or("1970-01-01T00:00:00Z");
    let updated_at = obj
        .get("updatedAt")
        .and_then(Value::as_str)
        .unwrap_or("1970-01-01T00:00:00Z");

    let mut data = match obj.get("data") {
        Some(Value::Object(map)) => map.clone(),
        Some(_) => return Err(DbError::InvalidInput),
        None => pack_data_excluding(
            obj,
            &[
                "id",
                "provider",
                "authType",
                "name",
                "email",
                "priority",
                "isActive",
                "createdAt",
                "updatedAt",
            ],
        ),
    };

    if let Some(Value::Object(specific)) = data.get("providerSpecificData").cloned() {
        if non_empty_trimmed_str(data.get("baseUrl")).is_none()
            && let Some(url) = non_empty_trimmed_str(specific.get("baseUrl"))
        {
            data.insert("baseUrl".to_owned(), Value::String(url));
        }
        if non_empty_trimmed_str(data.get("prefix")).is_none()
            && let Some(prefix) = non_empty_trimmed_str(specific.get("prefix"))
        {
            data.insert("prefix".to_owned(), Value::String(prefix));
        }
        if specific
            .get("connectionProxyEnabled")
            .and_then(Value::as_bool)
            == Some(true)
            && non_empty_trimmed_str(data.get("proxyUrl")).is_none()
            && let Some(proxy_url) = non_empty_trimmed_str(specific.get("connectionProxyUrl"))
        {
            data.insert("proxyUrl".to_owned(), Value::String(proxy_url));
        }
    }

    Ok(json!({
        "id": id,
        "provider": provider,
        "authType": auth_type,
        "name": name,
        "email": obj.get("email").cloned().unwrap_or(Value::Null),
        "priority": priority,
        "isActive": is_active,
        "data": Value::Object(data),
        "createdAt": created_at,
        "updatedAt": updated_at,
    }))
}

fn normalize_9router_node(item: &Value) -> Result<Value, DbError> {
    let obj = item.as_object().ok_or(DbError::InvalidInput)?;
    let id = req_str(obj, "id")?;
    let node_type = req_str(obj, "type")?;
    let name = req_str(obj, "name")?;
    let created_at = obj
        .get("createdAt")
        .and_then(Value::as_str)
        .unwrap_or("1970-01-01T00:00:00Z");
    let updated_at = obj
        .get("updatedAt")
        .and_then(Value::as_str)
        .unwrap_or("1970-01-01T00:00:00Z");

    let data = match obj.get("data") {
        Some(Value::Object(map)) => map.clone(),
        Some(_) => return Err(DbError::InvalidInput),
        None => pack_data_excluding(obj, &["id", "type", "name", "createdAt", "updatedAt"]),
    };

    Ok(json!({
        "id": id,
        "type": node_type,
        "name": name,
        "data": Value::Object(data),
        "createdAt": created_at,
        "updatedAt": updated_at,
    }))
}

fn normalize_9router_proxy_pool(item: &Value) -> Result<Value, DbError> {
    let obj = item.as_object().ok_or(DbError::InvalidInput)?;
    let id = req_str(obj, "id")?;
    let is_active = bool_int(obj, "isActive", true) != 0;
    let test_status = obj.get("testStatus").cloned().unwrap_or(Value::Null);
    let created_at = obj
        .get("createdAt")
        .and_then(Value::as_str)
        .unwrap_or("1970-01-01T00:00:00Z");
    let updated_at = obj
        .get("updatedAt")
        .and_then(Value::as_str)
        .unwrap_or("1970-01-01T00:00:00Z");

    let data = match obj.get("data") {
        Some(Value::Object(map)) => map.clone(),
        Some(_) => return Err(DbError::InvalidInput),
        None => pack_data_excluding(
            obj,
            &["id", "isActive", "testStatus", "createdAt", "updatedAt"],
        ),
    };

    Ok(json!({
        "id": id,
        "isActive": is_active,
        "testStatus": test_status,
        "data": Value::Object(data),
        "createdAt": created_at,
        "updatedAt": updated_at,
    }))
}

fn normalize_9router_api_key(item: &Value) -> Result<Value, DbError> {
    let obj = item.as_object().ok_or(DbError::InvalidInput)?;
    let id = req_str(obj, "id")?;
    let key = req_str(obj, "key")?;
    if key.trim().is_empty() {
        return Err(DbError::InvalidInput);
    }
    let name = req_str(obj, "name")?;
    let is_active = bool_int(obj, "isActive", true) != 0;
    let created_at = obj
        .get("createdAt")
        .and_then(Value::as_str)
        .unwrap_or("1970-01-01T00:00:00Z");

    let (access_restricted, access_allow) = if let Some(Value::Object(access)) = obj.get("access") {
        let restricted = obj
            .get("accessRestricted")
            .and_then(Value::as_bool)
            .unwrap_or_else(|| {
                access
                    .get("restricted")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
            });
        let allow = if obj.contains_key("accessAllow") {
            obj.get("accessAllow").cloned().unwrap_or(Value::Null)
        } else if let Some(Value::Array(items)) = access.get("allow") {
            let patterns: Vec<&str> = items
                .iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .collect();
            if patterns.is_empty() {
                Value::Null
            } else {
                Value::String(serde_json::to_string(&patterns).map_err(|_| DbError::InvalidInput)?)
            }
        } else {
            Value::Null
        };
        (restricted, allow)
    } else {
        (
            bool_int(obj, "accessRestricted", false) != 0,
            obj.get("accessAllow").cloned().unwrap_or(Value::Null),
        )
    };

    Ok(json!({
        "id": id,
        "key": key,
        "name": name,
        "machineId": obj.get("machineId").cloned().unwrap_or(Value::Null),
        "isActive": is_active,
        "createdAt": created_at,
        "accessRestricted": access_restricted,
        "accessAllow": access_allow,
    }))
}

fn normalize_9router_combo(item: &Value) -> Result<Value, DbError> {
    let obj = item.as_object().ok_or(DbError::InvalidInput)?;
    let id = req_str(obj, "id")?;
    let name = req_str(obj, "name")?;
    let models = obj.get("models").cloned().ok_or(DbError::InvalidInput)?;
    if !models.is_array() {
        return Err(DbError::InvalidInput);
    }
    let kind = obj
        .get("kind")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("fallback");
    let created_at = obj
        .get("createdAt")
        .and_then(Value::as_str)
        .unwrap_or("1970-01-01T00:00:00Z");
    let updated_at = obj
        .get("updatedAt")
        .and_then(Value::as_str)
        .unwrap_or("1970-01-01T00:00:00Z");

    Ok(json!({
        "id": id,
        "name": name,
        "kind": kind,
        "models": models,
        "createdAt": created_at,
        "updatedAt": updated_at,
    }))
}

fn optional_array<'a>(object: &'a Map<String, Value>, key: &str) -> Result<&'a [Value], DbError> {
    match object.get(key) {
        None | Some(Value::Null) => Ok(&[]),
        Some(Value::Array(items)) => {
            if items.len() > MAX_IMPORT_ROWS {
                return Err(DbError::InvalidInput);
            }
            Ok(items.as_slice())
        }
        _ => Err(DbError::InvalidInput),
    }
}

fn normalize_9router_import_payload(object: &Map<String, Value>) -> Result<Value, DbError> {
    let mut settings = match object.get("settings") {
        None | Some(Value::Null) => Map::new(),
        Some(Value::Object(map)) => map.clone(),
        _ => return Err(DbError::InvalidInput),
    };
    settings.remove("password");
    settings.remove("oidcClientSecret");
    settings.remove("mitmSudoEncrypted");
    settings.remove("mitmSudoConfigured");

    let raw_connections = optional_array(object, "providerConnections")?;
    let mut connections = Vec::with_capacity(raw_connections.len());
    for item in raw_connections {
        connections.push(normalize_9router_connection(item)?);
    }

    let raw_nodes = optional_array(object, "providerNodes")?;
    let mut nodes = Vec::with_capacity(raw_nodes.len());
    for item in raw_nodes {
        nodes.push(normalize_9router_node(item)?);
    }

    let raw_pools = optional_array(object, "proxyPools")?;
    let mut pools = Vec::with_capacity(raw_pools.len());
    for item in raw_pools {
        pools.push(normalize_9router_proxy_pool(item)?);
    }

    let raw_keys = optional_array(object, "apiKeys")?;
    let mut keys = Vec::with_capacity(raw_keys.len());
    for item in raw_keys {
        keys.push(normalize_9router_api_key(item)?);
    }

    let raw_combos = optional_array(object, "combos")?;
    let mut combos = Vec::with_capacity(raw_combos.len());
    for item in raw_combos {
        combos.push(normalize_9router_combo(item)?);
    }

    let mut kv: Vec<Value> = optional_array(object, "kv")?.to_vec();

    if let Some(aliases_val) = object.get("modelAliases")
        && !aliases_val.is_null()
    {
        let aliases = aliases_val.as_object().ok_or(DbError::InvalidInput)?;
        for (alias, target) in aliases {
            let trimmed_alias = alias.trim();
            let target_str = target
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or(DbError::InvalidInput)?;
            if trimmed_alias.is_empty() {
                return Err(DbError::InvalidInput);
            }
            kv.push(json!({
                "scope": "model_aliases",
                "key": trimmed_alias,
                "value": target_str,
            }));
        }
    }

    if let Some(pricing_val) = object.get("pricing")
        && !pricing_val.is_null()
    {
        let pricing = pricing_val.as_object().ok_or(DbError::InvalidInput)?;
        for (model_key, rate_val) in pricing {
            let trimmed_key = model_key.trim();
            if trimmed_key.is_empty() {
                return Err(DbError::InvalidInput);
            }
            let rate_obj = rate_val.as_object().ok_or(DbError::InvalidInput)?;
            let input = rate_obj
                .get("input")
                .and_then(Value::as_f64)
                .filter(|v| v.is_finite() && *v >= 0.0)
                .ok_or(DbError::InvalidInput)?;
            let output = rate_obj
                .get("output")
                .and_then(Value::as_f64)
                .filter(|v| v.is_finite() && *v >= 0.0)
                .ok_or(DbError::InvalidInput)?;
            let encoded = serde_json::to_string(&json!({ "input": input, "output": output }))
                .map_err(|_| DbError::InvalidInput)?;
            kv.push(json!({
                "scope": "pricing",
                "key": trimmed_key,
                "value": encoded,
            }));
        }
    }

    let raw_custom = optional_array(object, "customModels")?;
    let mut seen_custom = BTreeMap::new();
    for item in raw_custom {
        let obj = item.as_object().ok_or(DbError::InvalidInput)?;
        let model_id = obj
            .get("id")
            .or_else(|| obj.get("name"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or(DbError::InvalidInput)?;
        seen_custom
            .entry(model_id.to_owned())
            .or_insert_with(|| item.clone());
    }
    for (model_id, item) in seen_custom {
        let encoded = serde_json::to_string(&item).map_err(|_| DbError::InvalidInput)?;
        kv.push(json!({
            "scope": "custom_models",
            "key": model_id,
            "value": encoded,
        }));
    }

    if kv.len() > MAX_IMPORT_ROWS {
        return Err(DbError::InvalidInput);
    }

    let usage_history = optional_array(object, "usageHistory")?.to_vec();
    let usage_daily = optional_array(object, "usageDaily")?.to_vec();
    let request_details = optional_array(object, "requestDetails")?.to_vec();

    Ok(json!({
        "format": EXPORT_FORMAT_V1,
        "schemaVersion": SCHEMA_VERSION,
        "settings": Value::Object(settings),
        "providerConnections": connections,
        "providerNodes": nodes,
        "proxyPools": pools,
        "apiKeys": keys,
        "combos": combos,
        "kv": kv,
        "usageHistory": usage_history,
        "usageDaily": usage_daily,
        "requestDetails": request_details,
    }))
}

fn default_pricing_map() -> BTreeMap<String, PricingRate> {
    BTreeMap::from([
        (
            "openai/gpt-4o".to_owned(),
            PricingRate {
                input: 2.50,
                output: 10.00,
            },
        ),
        (
            "openai/gpt-4o-mini".to_owned(),
            PricingRate {
                input: 0.15,
                output: 0.60,
            },
        ),
        (
            "openai/gpt-4.1".to_owned(),
            PricingRate {
                input: 2.00,
                output: 8.00,
            },
        ),
        (
            "openai/gpt-4.1-mini".to_owned(),
            PricingRate {
                input: 0.40,
                output: 1.60,
            },
        ),
        (
            "openai/o3-mini".to_owned(),
            PricingRate {
                input: 1.10,
                output: 4.40,
            },
        ),
        (
            "claude/claude-sonnet-4-20250514".to_owned(),
            PricingRate {
                input: 3.00,
                output: 15.00,
            },
        ),
        (
            "claude/claude-3-5-sonnet".to_owned(),
            PricingRate {
                input: 3.00,
                output: 15.00,
            },
        ),
        (
            "claude/claude-3-5-haiku".to_owned(),
            PricingRate {
                input: 0.80,
                output: 4.00,
            },
        ),
        (
            "claude/claude-opus-4".to_owned(),
            PricingRate {
                input: 15.00,
                output: 75.00,
            },
        ),
    ])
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
                .upsert_proxy_pool(
                    &keys,
                    &ProxyPoolInput {
                        id: "pool-bad".to_owned(),
                        is_active: true,
                        test_status: None,
                        data: json!({ "proxyUrl": bad_url }),
                        created_at: "2026-12-09T00:00:00Z".to_owned(),
                        updated_at: "2026-12-09T00:00:00Z".to_owned(),
                    },
                )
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

    #[tokio::test]
    async fn api_key_verification_and_restricted_model_policy() {
        let root = unique_dir("api-key-policy");
        let keys = InMemoryKeyProvider::single(1, [51u8; 32]).unwrap();
        let db = Database::open(&root).await.unwrap();
        db.migrate().await.unwrap();

        db.upsert_api_key(
            &keys,
            &ApiKeyInput {
                id: "k-active".to_owned(),
                plaintext_key: "sk-restricted-123".to_owned(),
                name: "Restricted Key".to_owned(),
                machine_id: None,
                is_active: true,
                created_at: "2026-12-10T00:00:00Z".to_owned(),
                access_restricted: true,
                access_allow: Some(json!(["openai/*", "fast"]).to_string()),
            },
        )
        .await
        .unwrap();

        db.upsert_api_key(
            &keys,
            &ApiKeyInput {
                id: "k-disabled".to_owned(),
                plaintext_key: "sk-disabled-999".to_owned(),
                name: "Disabled Key".to_owned(),
                machine_id: None,
                is_active: false,
                created_at: "2026-12-10T00:00:00Z".to_owned(),
                access_restricted: false,
                access_allow: None,
            },
        )
        .await
        .unwrap();

        let rec = db
            .resolve_api_key_for_request(&keys, "sk-restricted-123")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(rec.id, "k-active");
        assert!(rec.allows_model("openai/gpt-4o"));
        assert!(rec.allows_model("fast"));
        assert!(!rec.allows_model("claude/claude-sonnet"));

        assert!(
            db.resolve_api_key_for_request(&keys, "sk-disabled-999")
                .await
                .unwrap()
                .is_none()
        );
        assert!(
            db.resolve_api_key_for_request(&keys, "sk-wrong")
                .await
                .unwrap()
                .is_none()
        );

        db.close().await;
        let _ = fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn combo_fallback_and_alias_resolution() {
        let root = unique_dir("combo-alias-resolve");
        let keys = InMemoryKeyProvider::single(1, [52u8; 32]).unwrap();
        let db = Database::open(&root).await.unwrap();
        db.migrate().await.unwrap();

        db.set_alias("smart-chat", "primary-combo").await.unwrap();
        db.upsert_combo(&ComboInput {
            id: "combo-1".to_owned(),
            name: "primary-combo".to_owned(),
            kind: "fallback".to_owned(),
            models: json!(["openai/gpt-4o", "claude/claude-sonnet"]),
            created_at: "2026-12-10T00:00:00Z".to_owned(),
            updated_at: "2026-12-10T00:00:00Z".to_owned(),
        })
        .await
        .unwrap();

        db.upsert_provider_connection(
            &keys,
            &ProviderConnectionInput {
                id: "conn-oa-1".to_owned(),
                provider: "openai".to_owned(),
                auth_type: "apikey".to_owned(),
                name: "OpenAI High Priority".to_owned(),
                email: None,
                priority: 10,
                is_active: true,
                data: json!({ "baseUrl": "https://oa.example/v1", "apiKey": "oa-secret" }),
                created_at: "2026-12-10T00:00:00Z".to_owned(),
                updated_at: "2026-12-10T00:00:00Z".to_owned(),
            },
        )
        .await
        .unwrap();
        db.upsert_provider_connection(
            &keys,
            &ProviderConnectionInput {
                id: "conn-cl-1".to_owned(),
                provider: "claude".to_owned(),
                auth_type: "apikey".to_owned(),
                name: "Claude Secondary".to_owned(),
                email: None,
                priority: 5,
                is_active: true,
                data: json!({ "baseUrl": "https://cl.example/v1", "apiKey": "cl-secret" }),
                created_at: "2026-12-10T00:00:00Z".to_owned(),
                updated_at: "2026-12-10T00:00:00Z".to_owned(),
            },
        )
        .await
        .unwrap();

        let candidates = db
            .resolve_execution_candidates(&keys, "smart-chat")
            .await
            .unwrap();
        assert_eq!(candidates.len(), 2);
        assert_eq!(candidates[0].connection_id, "conn-oa-1");
        assert_eq!(candidates[0].upstream_model, "gpt-4o");
        assert_eq!(candidates[0].format, FormatLabel::OpenAi);
        assert_eq!(candidates[1].connection_id, "conn-cl-1");
        assert_eq!(candidates[1].upstream_model, "claude-sonnet");
        assert_eq!(candidates[1].format, FormatLabel::Claude);
        assert!(!format!("{:?}", candidates[0]).contains("oa-secret"));

        db.close().await;
        let _ = fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn usage_recording_daily_rollup_and_detail_header_sanitization() {
        let root = unique_dir("usage-sanitization");
        let db = Database::open(&root).await.unwrap();
        db.migrate().await.unwrap();

        for (detail_id, p_tok, c_tok, cost) in [("d-1", 10, 5, 0.01), ("d-2", 20, 15, 0.02)] {
            db.record_usage_and_detail(&UsageRecordInput {
                timestamp: "2026-12-10T01:00:00Z".to_owned(),
                date_key: "2026-12-10".to_owned(),
                provider: Some("openai".to_owned()),
                model: Some("gpt-4o".to_owned()),
                connection_id: Some("conn-1".to_owned()),
                api_key_id: Some("k-1".to_owned()),
                endpoint: Some("/v1/chat/completions".to_owned()),
                prompt_tokens: p_tok,
                completion_tokens: c_tok,
                cost,
                detail_id: detail_id.to_owned(),
                status: 200,
                detail_data: json!({
                    "request": {
                        "headers": {
                            "Authorization": "Bearer super-secret",
                            "x-api-key": "raw-client-key",
                            "content-type": "application/json"
                        }
                    },
                    "provider": {
                        "response": {
                            "headers": {
                                "set-cookie": "upstream=secret",
                                "authorization": "Bearer provider-secret",
                                "x-request-id": "req-123"
                            },
                            "apiKey": "nested-provider-key"
                        }
                    }
                }),
            })
            .await
            .unwrap();
        }

        let summary = db.query_usage_summary().await.unwrap();
        assert_eq!(summary.total_requests, 2);
        assert_eq!(summary.total_prompt_tokens, 30);
        assert_eq!(summary.total_completion_tokens, 20);
        assert_eq!(summary.daily.len(), 1);
        assert_eq!(summary.daily[0].date_key, "2026-12-10");
        assert_eq!(summary.daily[0].data["requests"], 2);
        assert_eq!(summary.daily[0].data["totalTokens"], 50);

        let raw_detail: String =
            sqlx::query_scalar("SELECT data FROM requestDetails WHERE id = 'd-1'")
                .fetch_one(&db.pool)
                .await
                .unwrap();
        assert!(!raw_detail.contains("super-secret"));
        assert!(!raw_detail.contains("raw-client-key"));
        assert!(!raw_detail.contains("upstream=secret"));
        assert!(!raw_detail.contains("provider-secret"));
        assert!(!raw_detail.contains("nested-provider-key"));
        assert!(raw_detail.contains("req-123"));
        assert!(raw_detail.contains("application/json"));

        db.close().await;
        let _ = fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn compatibility_crud_redaction_and_delete_roundtrip() {
        let root = unique_dir("p5-crud-roundtrip");
        let db = Database::open(&root).await.unwrap();
        db.migrate().await.unwrap();
        let keys = InMemoryKeyProvider::single(1, [0x44u8; 32]).unwrap();

        db.set_alias("fast", "openai/gpt-4o-mini").await.unwrap();
        assert_eq!(
            db.list_aliases().await.unwrap(),
            vec![("fast".to_owned(), "openai/gpt-4o-mini".to_owned())]
        );
        assert!(db.delete_alias("fast").await.unwrap());
        assert!(!db.delete_alias("fast").await.unwrap());

        db.upsert_provider_connection(
            &keys,
            &ProviderConnectionInput {
                id: "conn-1".to_owned(),
                provider: "openai".to_owned(),
                auth_type: "apikey".to_owned(),
                name: "Primary OpenAI".to_owned(),
                email: None,
                priority: 1,
                is_active: true,
                data: json!({
                    "apiKey": "sk-super-secret-provider",
                    "accessToken": "tok-super-secret",
                    "baseUrl": "https://api.openai.com/v1"
                }),
                created_at: "2026-12-10T00:00:00Z".to_owned(),
                updated_at: "2026-12-10T00:00:00Z".to_owned(),
            },
        )
        .await
        .unwrap();
        let listed_conns = db.list_provider_connections_redacted().await.unwrap();
        assert_eq!(listed_conns.len(), 1);
        assert_eq!(listed_conns[0].data["apiKey"], "[REDACTED]");
        assert_eq!(listed_conns[0].data["accessToken"], "[REDACTED]");
        assert_eq!(listed_conns[0].data["baseUrl"], "https://api.openai.com/v1");
        let got_conn = db
            .get_provider_connection_redacted("conn-1")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(got_conn.data["apiKey"], "[REDACTED]");
        assert!(db.delete_provider_connection("conn-1").await.unwrap());
        assert!(
            db.get_provider_connection_redacted("conn-1")
                .await
                .unwrap()
                .is_none()
        );

        db.upsert_provider_node(&ProviderNodeInput {
            id: "node-1".to_owned(),
            node_type: "openai-compatible".to_owned(),
            name: "Custom Node".to_owned(),
            data: json!({ "baseUrl": "https://api.example.com/v1" }),
            created_at: "2026-12-10T00:00:00Z".to_owned(),
            updated_at: "2026-12-10T00:00:00Z".to_owned(),
        })
        .await
        .unwrap();
        assert!(db.delete_provider_node("node-1").await.unwrap());
        assert!(db.get_provider_node("node-1").await.unwrap().is_none());

        db.upsert_combo(&ComboInput {
            id: "combo-1".to_owned(),
            name: "smart".to_owned(),
            kind: "fallback".to_owned(),
            models: json!(["openai/gpt-4o"]),
            created_at: "2026-12-10T00:00:00Z".to_owned(),
            updated_at: "2026-12-10T00:00:00Z".to_owned(),
        })
        .await
        .unwrap();
        assert_eq!(
            db.get_combo("combo-1").await.unwrap().unwrap().name,
            "smart"
        );
        assert!(db.delete_combo("combo-1").await.unwrap());
        assert!(db.get_combo("combo-1").await.unwrap().is_none());

        db.upsert_proxy_pool(
            &keys,
            &ProxyPoolInput {
                id: "pool-1".to_owned(),
                is_active: true,
                test_status: Some("ok".to_owned()),
                data: json!({ "proxyUrl": "https://proxy.example.com:8443", "password": "pool-secret" }),
                created_at: "2026-12-10T00:00:00Z".to_owned(),
                updated_at: "2026-12-10T00:00:00Z".to_owned(),
            },
        )
        .await
        .unwrap();
        let raw_pool = db.get_proxy_pool_raw_data("pool-1").await.unwrap().unwrap();
        assert!(
            raw_pool["password"]
                .as_str()
                .unwrap()
                .starts_with("rtxe:v1:")
        );
        assert_ne!(raw_pool["password"], "pool-secret");
        let pools = db.list_proxy_pools().await.unwrap();
        assert_eq!(pools.len(), 1);
        assert_eq!(pools[0].data["password"], "[REDACTED]");
        assert_eq!(
            db.get_proxy_pool("pool-1").await.unwrap().unwrap().id,
            "pool-1"
        );
        assert!(db.delete_proxy_pool("pool-1").await.unwrap());
        assert!(db.get_proxy_pool("pool-1").await.unwrap().is_none());

        db.insert_api_key(
            &keys,
            "k-1",
            "sk-raw-api-key",
            "Main",
            "2026-12-10T00:00:00Z",
        )
        .await
        .unwrap();
        assert_eq!(
            db.get_api_key_metadata("k-1").await.unwrap().unwrap()["name"],
            "Main"
        );
        let updated = db
            .update_api_key_metadata(
                "k-1",
                Some("Renamed"),
                Some(false),
                Some(true),
                Some(Some("gpt-*")),
            )
            .await
            .unwrap()
            .unwrap();
        assert_eq!(updated["name"], "Renamed");
        assert_eq!(updated["isActive"], false);
        assert!(db.delete_api_key("k-1").await.unwrap());
        assert!(db.get_api_key_metadata("k-1").await.unwrap().is_none());

        db.record_usage_and_detail(&UsageRecordInput {
            timestamp: "2026-12-10T02:00:00Z".to_owned(),
            date_key: "2026-12-10".to_owned(),
            provider: Some("openai".to_owned()),
            model: Some("gpt-4o".to_owned()),
            connection_id: Some("conn-1".to_owned()),
            api_key_id: Some("k-1".to_owned()),
            endpoint: Some("/v1/chat/completions".to_owned()),
            prompt_tokens: 5,
            completion_tokens: 5,
            cost: 0.01,
            detail_id: "det-red".to_owned(),
            status: 200,
            detail_data: json!({
                "request": { "headers": { "authorization": "Bearer top-secret" } }
            }),
        })
        .await
        .unwrap();
        let details = db.list_request_details_sanitized(10).await.unwrap();
        assert_eq!(details.len(), 1);
        assert_eq!(
            details[0].data["request"]["headers"]["authorization"],
            "[REDACTED]"
        );

        // Verify export_database seals proxyPools credentials and sanitizes raw requestDetails rows.
        db.upsert_proxy_pool(
            &keys,
            &ProxyPoolInput {
                id: "pool-export".to_owned(),
                is_active: true,
                test_status: None,
                data: json!({ "proxyUrl": "https://proxy.example.com:8443", "password": "pool-export-secret" }),
                created_at: "2026-12-10T00:00:00Z".to_owned(),
                updated_at: "2026-12-10T00:00:00Z".to_owned(),
            },
        )
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO requestDetails (id, timestamp, provider, model, connectionId, status, data) VALUES ('det-raw-sql', '2026-12-10T03:00:00Z', 'openai', 'gpt-4o', 'c1', 200, ?)",
        )
        .bind(r#"{"request":{"headers":{"authorization":"Bearer raw-sql-secret"}}}"#)
        .execute(&db.pool)
        .await
        .unwrap();
        let exported = db.export_database(&keys).await.unwrap();
        let export_str = serde_json::to_string(&exported).unwrap();
        assert!(!export_str.contains("pool-export-secret"));
        assert!(!export_str.contains("raw-sql-secret"));
        assert!(export_str.contains("rtxe:v1:"));
        db.import_database(&keys, &exported).await.unwrap();

        db.close().await;
        let _ = fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn rotate_encryption_key_reseals_imported_proxy_pools_across_key_retirement() {
        let root = unique_dir("p6-rotate-proxy-pool");
        let db = Database::open(&root).await.unwrap();
        db.migrate().await.unwrap();

        let mut keys = InMemoryKeyProvider::single(1, [0x11u8; 32]).unwrap();
        db.upsert_proxy_pool(
            &keys,
            &ProxyPoolInput {
                id: "pool-rot".to_owned(),
                is_active: true,
                test_status: None,
                data: json!({
                    "proxyUrl": "https://proxy.example.com:8443",
                    "password": "pool-rot-secret"
                }),
                created_at: "2026-12-10T00:00:00Z".to_owned(),
                updated_at: "2026-12-10T00:00:00Z".to_owned(),
            },
        )
        .await
        .unwrap();

        let exported_v1 = db.export_database(&keys).await.unwrap();
        db.import_database(&keys, &exported_v1).await.unwrap();

        keys.add_version(2, [0x22u8; 32], true).unwrap();
        assert_eq!(db.rotate_encryption_key(&keys, 2, false).await.unwrap(), 1);

        let keys_v2_only = InMemoryKeyProvider::single(2, [0x22u8; 32]).unwrap();
        let exported_v2 = db.export_database(&keys_v2_only).await.unwrap();
        let encoded = serde_json::to_string(&exported_v2).unwrap();
        assert!(!encoded.contains("pool-rot-secret"));
        assert!(encoded.contains("rtxe:v1:00000002:"));

        db.close().await;
        let _ = fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn proxy_pool_writes_seal_at_rest_and_preserve_secrets_on_partial_update() {
        let root = unique_dir("p9-proxy-pool-preserve");
        let keys = InMemoryKeyProvider::single(1, [0x33u8; 32]).unwrap();
        let db = Database::open(&root).await.unwrap();
        db.migrate().await.unwrap();

        db.upsert_proxy_pool(
            &keys,
            &ProxyPoolInput {
                id: "pool-1".to_owned(),
                is_active: true,
                test_status: Some("ok".to_owned()),
                data: json!({
                    "proxyUrl": "https://proxy.example.com:8443",
                    "password": "initial-pool-password"
                }),
                created_at: "2026-12-10T00:00:00Z".to_owned(),
                updated_at: "2026-12-10T00:00:00Z".to_owned(),
            },
        )
        .await
        .unwrap();

        let raw_initial = db.get_proxy_pool_raw_data("pool-1").await.unwrap().unwrap();
        let sealed_initial = raw_initial["password"].as_str().unwrap().to_owned();
        assert!(sealed_initial.starts_with("rtxe:v1:"));
        assert_ne!(sealed_initial, "initial-pool-password");

        // Partial update omitting password retains exact sealed ciphertext (no double-sealing).
        db.upsert_proxy_pool_with_existing(
            &keys,
            &ProxyPoolInput {
                id: "pool-1".to_owned(),
                is_active: false,
                test_status: Some("retested".to_owned()),
                data: json!({ "proxyUrl": "https://proxy2.example.com:8443" }),
                created_at: "2026-12-10T00:00:00Z".to_owned(),
                updated_at: "2026-12-10T01:00:00Z".to_owned(),
            },
            Some(&raw_initial),
        )
        .await
        .unwrap();

        let raw_after = db.get_proxy_pool_raw_data("pool-1").await.unwrap().unwrap();
        assert_eq!(raw_after["password"], sealed_initial);
        assert_eq!(raw_after["proxyUrl"], "https://proxy2.example.com:8443");

        let mut decrypted = raw_after.clone();
        open_sensitive_json_fields(&mut decrypted, &keys, false).unwrap();
        assert_eq!(decrypted["password"], "initial-pool-password");

        db.close().await;
        let _ = fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn pricing_overrides_cost_calculation_and_candidate_proxy_resolution() {
        let root = unique_dir("p11-pricing-proxy");
        let keys = InMemoryKeyProvider::single(1, [0x55u8; 32]).unwrap();
        let db = Database::open(&root).await.unwrap();
        db.migrate().await.unwrap();

        // Built-in default pricing calculates exact per-1M token cost and longest prefix wins.
        let mini_cost = db
            .calculate_usage_cost("openai", "gpt-4o-mini", 1_000_000, 500_000)
            .await
            .unwrap();
        assert!((mini_cost - 0.45).abs() < 1e-9);

        let dated_sonnet = db
            .calculate_usage_cost("claude", "claude-3-5-sonnet-20241022", 2_000_000, 1_000_000)
            .await
            .unwrap();
        assert!((dated_sonnet - 21.0).abs() < 1e-9);

        // Custom pricing override persists in SQLite kv and takes precedence.
        let mut updates = Map::new();
        updates.insert(
            "openai/gpt-4o-mini".to_owned(),
            json!({ "input": 1.0, "output": 2.0 }),
        );
        db.patch_pricing(&updates).await.unwrap();
        let overridden_cost = db
            .calculate_usage_cost("openai", "gpt-4o-mini", 1_000_000, 1_000_000)
            .await
            .unwrap();
        assert!((overridden_cost - 3.0).abs() < 1e-9);
        assert_eq!(
            db.delete_pricing(Some("openai/gpt-4o-mini")).await.unwrap(),
            1
        );

        // Proxy pool fallback & connection proxy priority + Debug redaction.
        db.upsert_proxy_pool(
            &keys,
            &ProxyPoolInput {
                id: "pool-fallback".to_owned(),
                is_active: true,
                test_status: None,
                data: json!({
                    "proxyUrl": "https://pool-proxy.example.com:8443",
                    "username": "pool-user",
                    "password": "pool-secret-password"
                }),
                created_at: "2026-12-10T00:00:00Z".to_owned(),
                updated_at: "2026-12-10T00:00:00Z".to_owned(),
            },
        )
        .await
        .unwrap();

        db.upsert_provider_connection(
            &keys,
            &ProviderConnectionInput {
                id: "conn-uses-pool".to_owned(),
                provider: "openai".to_owned(),
                auth_type: "apikey".to_owned(),
                name: "Uses Pool".to_owned(),
                email: None,
                priority: 1,
                is_active: true,
                data: json!({ "baseUrl": "https://api.openai.com/v1", "apiKey": "sk-1" }),
                created_at: "2026-12-10T00:00:00Z".to_owned(),
                updated_at: "2026-12-10T00:00:00Z".to_owned(),
            },
        )
        .await
        .unwrap();

        let candidates = db
            .resolve_execution_candidates(&keys, "openai/gpt-4o-mini")
            .await
            .unwrap();
        assert_eq!(candidates.len(), 1);
        let proxy = candidates[0].proxy.as_ref().unwrap();
        assert_eq!(proxy.url, "https://pool-proxy.example.com:8443");
        assert_eq!(proxy.username.as_deref(), Some("pool-user"));
        assert_eq!(proxy.password.as_deref(), Some("pool-secret-password"));
        assert!(!format!("{:?}", candidates[0]).contains("pool-secret-password"));

        db.close().await;
        let _ = fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn import_database_supports_9router_db_json_and_prefix_routing() {
        let root = unique_dir("p12-import-9router");
        let keys = InMemoryKeyProvider::single(1, [19u8; 32]).unwrap();
        let db = Database::open(&root).await.unwrap();
        db.migrate().await.unwrap();

        let nine_router_doc = json!({
            "settings": {
                "password": "$2b$10$legacybcryptplaceholder",
                "mitmSudoEncrypted": "untrusted-remote-mitm",
                "fallbackStrategy": "round-robin",
                "requireApiKey": true
            },
            "providerConnections": [
                {
                    "id": "conn-weize",
                    "provider": "openai-compatible-chat-5963",
                    "authType": "apikey",
                    "name": "premkey",
                    "email": null,
                    "priority": 1,
                    "isActive": true,
                    "apiKey": "plain-weize-secret",
                    "providerSpecificData": {
                        "prefix": "weize",
                        "apiType": "chat",
                        "baseUrl": "https://weizerouter.web.id/v1",
                        "connectionProxyEnabled": false,
                        "connectionProxyUrl": "",
                        "connectionNoProxy": ""
                    },
                    "createdAt": "2026-10-15T01:29:01.427Z",
                    "updatedAt": "2026-12-10T09:36:36.586Z"
                },
                {
                    "id": "conn-wrclaude",
                    "provider": "anthropic-compatible-38f1",
                    "authType": "apikey",
                    "name": "prod",
                    "email": null,
                    "priority": 1,
                    "isActive": true,
                    "apiKey": "plain-claude-secret",
                    "providerSpecificData": {
                        "prefix": "wrclaude",
                        "baseUrl": "https://weizerouter.web.id/v1",
                        "connectionProxyEnabled": false,
                        "connectionProxyUrl": ""
                    },
                    "createdAt": "2026-11-10T07:49:14.496Z",
                    "updatedAt": "2026-11-11T02:07:07.069Z"
                },
                {
                    "id": "conn-disabled",
                    "provider": "openai-compatible-chat-dead",
                    "authType": "apikey",
                    "name": "disabled",
                    "email": null,
                    "priority": 1,
                    "isActive": false,
                    "apiKey": "plain-inactive-secret",
                    "providerSpecificData": {
                        "prefix": "ont",
                        "baseUrl": "https://api.ontoken.id/v1"
                    },
                    "createdAt": "2026-12-08T07:00:36.898Z",
                    "updatedAt": "2026-12-09T14:16:55.659Z"
                }
            ],
            "providerNodes": [
                {
                    "id": "openai-compatible-chat-5963",
                    "type": "openai-compatible",
                    "name": "Weize Router",
                    "prefix": "weize",
                    "apiType": "chat",
                    "baseUrl": "https://weizerouter.web.id/v1",
                    "createdAt": "2026-10-15T01:28:26.295Z",
                    "updatedAt": "2026-10-15T01:28:26.295Z"
                }
            ],
            "proxyPools": [],
            "apiKeys": [
                {
                    "id": "key-mac",
                    "key": "sk-legacy-client-key",
                    "name": "MacHost",
                    "machineId": "machine-1",
                    "isActive": true,
                    "createdAt": "2026-07-13T00:41:10.298Z",
                    "access": { "restricted": true, "allow": ["Fast", "weize/*"] }
                }
            ],
            "combos": [
                {
                    "id": "combo-fast",
                    "name": "Fast",
                    "kind": null,
                    "models": ["weize/wz/deepseek-v4.1-flash", "ont/deepseek-v4.1-flash-1017"],
                    "createdAt": "2026-07-13T00:38:26.467Z",
                    "updatedAt": "2026-11-26T06:54:44.775Z"
                }
            ],
            "modelAliases": { "quick": "Fast" },
            "customModels": [
                {
                    "providerAlias": "openai-compatible-chat-5963",
                    "id": "wz/deepseek-v4.1-flash",
                    "type": "llm",
                    "name": "wz/deepseek-v4.1-flash"
                }
            ],
            "pricing": {
                "wz/deepseek-v4.1-flash": { "input": 0.4, "output": 1.2 }
            }
        });

        db.set_mitm_sudo_encrypted_for_test("local-mitm-secret")
            .await
            .unwrap();
        db.import_database(&keys, &nine_router_doc).await.unwrap();

        let projected = db.get_settings_projected().await.unwrap();
        assert!(projected.get("password").is_none());
        assert_eq!(projected["mitmSudoConfigured"], true);
        assert_eq!(projected["fallbackStrategy"], "round-robin");

        let redacted_conns = db.list_provider_connections_redacted().await.unwrap();
        assert_eq!(redacted_conns.len(), 3);
        let weize_redacted = redacted_conns
            .iter()
            .find(|c| c.id == "conn-weize")
            .unwrap();
        assert_eq!(weize_redacted.data["apiKey"], REDACTED);
        assert_eq!(
            weize_redacted.data["baseUrl"],
            "https://weizerouter.web.id/v1"
        );

        let access = db
            .resolve_api_key_for_request(&keys, "sk-legacy-client-key")
            .await
            .unwrap()
            .unwrap();
        assert!(access.access_restricted);
        assert!(access.allows_model("Fast"));
        assert!(!access.allows_model("blocked/model"));

        let candidates = db
            .resolve_execution_candidates(&keys, "quick")
            .await
            .unwrap();
        assert_eq!(candidates.len(), 1);
        assert_eq!(candidates[0].connection_id, "conn-weize");
        assert_eq!(candidates[0].upstream_model, "wz/deepseek-v4.1-flash");
        assert_eq!(candidates[0].base_url, "https://weizerouter.web.id/v1");
        assert_eq!(candidates[0].api_key.as_deref(), Some("plain-weize-secret"));
        assert_eq!(candidates[0].format, FormatLabel::OpenAi);

        let claude_candidates = db
            .resolve_execution_candidates(&keys, "wrclaude/claude-opus-5")
            .await
            .unwrap();
        assert_eq!(claude_candidates.len(), 1);
        assert_eq!(claude_candidates[0].connection_id, "conn-wrclaude");
        assert_eq!(claude_candidates[0].upstream_model, "claude-opus-5");
        assert_eq!(claude_candidates[0].format, FormatLabel::Claude);

        let models = db.list_available_model_ids().await.unwrap();
        assert!(models.contains(&"Fast".to_owned()));
        assert!(models.contains(&"quick".to_owned()));
        assert!(models.contains(&"wz/deepseek-v4.1-flash".to_owned()));

        // Strict export/re-import roundtrip still works on the migrated DB.
        let exported = db.export_database(&keys).await.unwrap();
        db.import_database(&keys, &exported).await.unwrap();

        // SSRF check rejects private baseUrl inside 9router payload atomically.
        let mut ssrf_doc = nine_router_doc.clone();
        ssrf_doc["providerConnections"][0]["providerSpecificData"]["baseUrl"] =
            json!("http://127.0.0.1:9999/v1");
        assert_eq!(
            db.import_database(&keys, &ssrf_doc).await,
            Err(DbError::InvalidInput)
        );
        // SSRF check also rejects enabled private connectionProxyUrl whether data.proxyUrl is absent or set.
        let mut ssrf_proxy_doc = nine_router_doc.clone();
        ssrf_proxy_doc["providerConnections"][0]["providerSpecificData"]["connectionProxyEnabled"] =
            json!(true);
        ssrf_proxy_doc["providerConnections"][0]["providerSpecificData"]["connectionProxyUrl"] =
            json!("http://127.0.0.1:8080");
        assert_eq!(
            db.import_database(&keys, &ssrf_proxy_doc).await,
            Err(DbError::InvalidInput)
        );
        ssrf_proxy_doc["providerConnections"][0]["proxyUrl"] =
            json!("https://proxy.example.com:8443");
        assert_eq!(
            db.import_database(&keys, &ssrf_proxy_doc).await,
            Err(DbError::InvalidInput)
        );

        // Blank/whitespace apiKeys[].key in 9router payload fails atomically.
        let mut empty_key_doc = nine_router_doc.clone();
        empty_key_doc["apiKeys"][0]["key"] = json!("   ");
        assert_eq!(
            db.import_database(&keys, &empty_key_doc).await,
            Err(DbError::InvalidInput)
        );

        // Existing live rows remain intact after rejected imports.
        assert_eq!(db.list_combos().await.unwrap().len(), 1);

        // Unrecognized non-9router payload still returns UnsupportedVersion.
        assert_eq!(
            db.import_database(&keys, &json!({ "unknown": true })).await,
            Err(DbError::UnsupportedVersion)
        );

        db.close().await;
        let _ = fs::remove_dir_all(&root);
    }
}
