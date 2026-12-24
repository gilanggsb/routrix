use serde::Deserialize;
use sqlx::{Sqlite, SqliteConnection, Transaction};

use crate::shared::{
    console_log::{LogEntry, console_log},
    db_core::{CHECKPOINT_SCOPE, Database, DbError},
    http::monitoring::checkpoint::{MAX_CHECKPOINT_BYTES, MonitoringCheckpointV1},
};

const CHECKPOINT_KEY: &str = "checkpoint.v1";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Header {
    version: serde_json::Value,
    saved_at_ms: Option<serde_json::Value>,
}

enum Stored {
    Missing,
    Oversized,
    Foreign,
    Invalid,
    V1 {
        checkpoint: MonitoringCheckpointV1,
        saved_at_ms: u64,
    },
}

impl Stored {
    async fn read(conn: &mut SqliteConnection) -> Result<Self, DbError> {
        // CASE distinguishes a missing row from an oversized row without
        // returning any part of the latter's value (including its revision).
        let raw: Option<Option<Vec<u8>>> = sqlx::query_scalar(
            "SELECT CASE WHEN length(CAST(value AS BLOB)) <= ? THEN CAST(value AS BLOB) END \
             FROM kv WHERE scope = ? AND key = ?",
        )
        .bind(MAX_CHECKPOINT_BYTES as i64)
        .bind(CHECKPOINT_SCOPE)
        .bind(CHECKPOINT_KEY)
        .fetch_optional(conn)
        .await?;
        Ok(match raw {
            None => Self::Missing,
            Some(None) => Self::Oversized,
            Some(Some(raw)) => Self::decode(&raw),
        })
    }

    fn decode(raw: &[u8]) -> Self {
        // Check the revision before validating the shape of a v1 payload.
        let Ok(header) = serde_json::from_slice::<Header>(raw) else {
            return Self::Invalid;
        };
        if header.version.as_u64() != Some(1) {
            return Self::Foreign;
        }
        let Some(saved_at_ms) = header.saved_at_ms.and_then(|value| value.as_u64()) else {
            return Self::Invalid;
        };
        match std::str::from_utf8(raw)
            .ok()
            .and_then(|text| MonitoringCheckpointV1::decode(text).ok())
        {
            Some(checkpoint) => Self::V1 {
                checkpoint,
                saved_at_ms,
            },
            None => Self::Invalid,
        }
    }
}

impl Database {
    pub(crate) async fn load_monitoring_checkpoint(
        &self,
        now_ms: u64,
        ttl_ms: u64,
    ) -> Result<Option<MonitoringCheckpointV1>, DbError> {
        let mut tx = self.pool.begin().await?;
        let (reason, discard) = match Stored::read(&mut tx).await? {
            Stored::Missing => return Ok(None),
            Stored::Foreign => ("unsupported checkpoint revision; row preserved", false),
            Stored::Oversized => ("checkpoint exceeds the byte limit; row preserved", false),
            Stored::Invalid => ("invalid checkpoint; row discarded", true),
            Stored::V1 {
                checkpoint,
                saved_at_ms,
            } => {
                if !now_ms
                    .checked_sub(saved_at_ms)
                    .is_some_and(|age| age >= ttl_ms)
                {
                    return Ok(Some(checkpoint));
                }
                ("expired checkpoint; row discarded", true)
            }
        };
        if discard {
            delete_row(&mut tx).await?;
        }
        tx.commit().await?;
        console_log().push_stderr(LogEntry::warn("monitoring", reason));
        Ok(None)
    }

    pub(crate) async fn upsert_monitoring_checkpoint(
        &self,
        checkpoint: MonitoringCheckpointV1,
    ) -> Result<(), DbError> {
        let mut tx = self.pool.begin().await?;
        let written = write_checkpoint(&mut tx, checkpoint).await;
        finish_tx(tx, written).await
    }

    pub(crate) async fn delete_monitoring_checkpoint(&self) -> Result<bool, DbError> {
        let mut tx = self.pool.begin().await?;
        let deleted = delete_checkpoint(&mut tx).await;
        finish_tx(tx, deleted).await
    }

    pub(crate) async fn monitoring_checkpoint_bytes(&self) -> Result<usize, DbError> {
        let bytes: Option<i64> = sqlx::query_scalar(
            "SELECT length(CAST(value AS BLOB)) FROM kv WHERE scope = ? AND key = ?",
        )
        .bind(CHECKPOINT_SCOPE)
        .bind(CHECKPOINT_KEY)
        .fetch_optional(&self.pool)
        .await?;
        usize::try_from(bytes.unwrap_or(0)).map_err(|_| DbError::Internal)
    }
}

/// Commits on success. On failure it rolls back now: a dropped sqlx transaction rolls back
/// later, so its write lock could still be held when the next statement runs and fail it
/// with SQLITE_BUSY (a read-then-write upgrade does not wait for `busy_timeout`).
pub(super) async fn finish_tx<T>(
    tx: Transaction<'_, Sqlite>,
    result: Result<T, DbError>,
) -> Result<T, DbError> {
    match result {
        Ok(value) => {
            tx.commit().await?;
            Ok(value)
        }
        Err(error) => {
            let _ = tx.rollback().await;
            Err(error)
        }
    }
}

pub(super) async fn write_checkpoint(
    conn: &mut SqliteConnection,
    checkpoint: MonitoringCheckpointV1,
) -> Result<(), DbError> {
    match Stored::read(conn).await? {
        Stored::Foreign | Stored::Oversized => return Err(DbError::UnsupportedVersion),
        Stored::Invalid => return Err(DbError::InvalidInput),
        Stored::Missing | Stored::V1 { .. } => {}
    }
    write_value(conn, checkpoint).await
}

async fn write_value(
    conn: &mut SqliteConnection,
    checkpoint: MonitoringCheckpointV1,
) -> Result<(), DbError> {
    let value = checkpoint.encode().map_err(|_| DbError::InvalidInput)?;
    sqlx::query(
        "INSERT INTO kv (scope, key, value) VALUES (?, ?, ?) \
         ON CONFLICT(scope, key) DO UPDATE SET value = excluded.value",
    )
    .bind(CHECKPOINT_SCOPE)
    .bind(CHECKPOINT_KEY)
    .bind(value)
    .execute(conn)
    .await?;
    Ok(())
}

pub(super) async fn delete_checkpoint(conn: &mut SqliteConnection) -> Result<bool, DbError> {
    match Stored::read(conn).await? {
        Stored::Foreign | Stored::Oversized | Stored::Missing => Ok(false),
        _ => delete_row(conn).await,
    }
}

pub(super) async fn prune_checkpoint(
    conn: &mut SqliteConnection,
    now_ms: u64,
    ttl_ms: u64,
) -> Result<Option<MonitoringCheckpointV1>, DbError> {
    match Stored::read(conn).await? {
        Stored::V1 { mut checkpoint, .. } => {
            if checkpoint.prune_recent(now_ms, ttl_ms) {
                write_value(conn, checkpoint.clone()).await?;
            }
            Ok(Some(checkpoint))
        }
        Stored::Invalid => {
            delete_row(conn).await?;
            Ok(None)
        }
        _ => Ok(None),
    }
}

async fn delete_row(conn: &mut SqliteConnection) -> Result<bool, DbError> {
    let result = sqlx::query("DELETE FROM kv WHERE scope = ? AND key = ?")
        .bind(CHECKPOINT_SCOPE)
        .bind(CHECKPOINT_KEY)
        .execute(conn)
        .await?;
    Ok(result.rows_affected() != 0)
}

#[cfg(test)]
#[path = "checkpoint_repo_tests.rs"]
mod tests;
