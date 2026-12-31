//! Core SQLite + SQLx pool lifecycle, shared DB models, schema v3 migrations,
//! legacy JSON import, and request-detail header scrubbing.

pub(crate) mod helpers;
mod legacy_backup;
mod legacy_import;
mod migrations;
mod migrations_v9;
mod models;
mod routing_models;
mod sanitize;
mod usage_models;

use std::{
    fmt, fs,
    path::{Path, PathBuf},
    sync::{Arc, atomic::AtomicU64},
    time::Duration,
};

use serde_json::Value;
use sqlx::{
    SqlitePool,
    sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous},
};

use crate::features::usage::pricing_cache::PricingCache;
use crate::shared::{
    keys::KeyError,
    security::{
        SecurityError, create_new_private_file, create_private_dir, set_file_mode,
        validate_private_path, verify_existing_private_file,
    },
    storage::StorageError,
};

pub const SCHEMA_VERSION: i64 = 10;
/// Default per-key limits applied to new keys and backfilled onto existing
/// keys with NULL limits by the v5 migration.
pub const DEFAULT_KEY_RPM_LIMIT: i64 = 120;
pub const DEFAULT_KEY_CONCURRENT_LIMIT: i64 = 10;
pub const EXPORT_FORMAT_V1: &str = "routrix-encrypted-export-v1";
pub(crate) const MAX_LEGACY_JSON_BYTES: u64 = 16 * 1024 * 1024;
pub(crate) const MAX_IMPORT_ROWS: usize = 50_000;
pub(crate) const CHECKPOINT_SCOPE: &str = "monitoring";
pub(crate) static NEXT_STAGING_ID: AtomicU64 = AtomicU64::new(1);

#[allow(unused_imports)]
pub(crate) use migrations::{DELETE_ALL_TABLES, MigrationFailpoint};
pub use models::{
    ApiKeyAccessRecord, ApiKeyInput, ProviderConnectionInput, ProviderConnectionRecord,
    ProviderNodeInput, ProviderNodeRecord, ProxyPoolInput, ProxyPoolRecord, RequestDetailRecord,
    default_provider_base_url,
};
pub use routing_models::{
    ComboInput, ComboRecord, ExecutionCandidate, PricingRate, ProxyEndpointConfig,
};
pub(crate) use sanitize::is_sensitive_header_name;
pub use sanitize::sanitize_request_details_json;
pub use usage_models::{
    ApiKeyUsage, UsageBreakdown, UsageBreakdownDimension, UsageBreakdownItem, UsageDailyRecord,
    UsageHistoryRecord, UsageModelProviderDetail, UsageRecordInput, UsageSummary,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DbError {
    InvalidInput,
    Permission,
    UnsupportedVersion,
    Key(KeyError),
    Storage(StorageError),
    Sqlx,
    Internal,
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
            Self::Internal => "internal database aggregation failed",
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

#[derive(Clone)]
pub struct Database {
    pub(crate) data_dir: PathBuf,
    pub(crate) db_path: PathBuf,
    pub(crate) backups_dir: PathBuf,
    pub(crate) pool: SqlitePool,
    /// Shared by every clone; see `features::usage::pricing_cache` for the
    /// invalidation points.
    pub(crate) pricing_cache: Arc<PricingCache>,
}

impl fmt::Debug for Database {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Database")
            .field("data_dir", &self.data_dir)
            .finish()
    }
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
        let db_exists = verify_existing_private_file(&db_path)?;
        let _ = verify_existing_private_file(&sidecar_path(&db_path, "-wal"))?;
        let _ = verify_existing_private_file(&sidecar_path(&db_path, "-shm"))?;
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
            pricing_cache: Arc::default(),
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

    /// Runs a trivial query so a readiness probe can tell a live database from
    /// a closed pool or an unreadable file.
    pub async fn ping(&self) -> Result<(), DbError> {
        sqlx::query("SELECT 1").execute(&self.pool).await?;
        Ok(())
    }

    pub async fn close(&self) {
        self.pool.close().await;
    }

    pub(crate) fn enforce_sidecar_modes(&self) -> Result<(), DbError> {
        for suffix in ["-wal", "-shm"] {
            let sidecar = sidecar_path(&self.db_path, suffix);
            validate_private_path(&sidecar)?;
            enforce_single_sidecar_mode(&sidecar)?;
        }
        Ok(())
    }

    pub(crate) async fn delete_row_by_id(
        &self,
        sql: &'static str,
        id: &str,
    ) -> Result<bool, DbError> {
        if id.trim().is_empty() {
            return Err(DbError::InvalidInput);
        }
        let result = sqlx::query(sql).bind(id).execute(&self.pool).await?;
        self.enforce_sidecar_modes()?;
        Ok(result.rows_affected() > 0)
    }

    pub(crate) async fn get_raw_json_data(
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
}

fn enforce_single_sidecar_mode(sidecar: &Path) -> Result<(), DbError> {
    match fs::symlink_metadata(sidecar) {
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
                    .open(sidecar)
                    .map_err(|_| DbError::Permission)?;
                set_file_mode(&file).map_err(|_| DbError::Permission)?;
            }
            Ok(())
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err(DbError::Permission),
    }
}

pub(crate) fn sidecar_path(db_path: &Path, suffix: &str) -> PathBuf {
    let mut os = db_path.as_os_str().to_os_string();
    os.push(suffix);
    PathBuf::from(os)
}
