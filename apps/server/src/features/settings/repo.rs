use std::{
    fs,
    path::Path,
    sync::{Arc, atomic::Ordering},
    time::Duration,
};

use serde_json::{Map, Value};
use sqlx::{
    Row,
    sqlite::{SqliteConnectOptions, SqlitePoolOptions},
};

use crate::features::privacy::policy::SETTINGS_KEY;
use crate::features::providers::env_vars::rotate_env_vars;
use crate::shared::{
    db_core::{Database, DbError, NEXT_STAGING_ID, SCHEMA_VERSION, sidecar_path},
    keys::{ExternalKeyProvider, KeyMaterial},
    security::{
        create_private_dir, open_private_file_readonly, validate_private_path,
        verify_existing_private_file,
    },
    storage::{
        BackupFailpoint, commit_staged_file, open_sensitive_json_fields, project_settings_json,
        seal_sensitive_json_fields,
    },
    stream::StreamLimits,
};

impl Database {
    pub async fn get_settings_projected(&self) -> Result<Value, DbError> {
        let raw: Option<String> = sqlx::query_scalar("SELECT data FROM settings WHERE id = 1")
            .fetch_optional(&self.pool)
            .await?;
        Ok(project_settings_json(raw.as_deref())?)
    }

    pub async fn patch_settings(&self, patch: &Map<String, Value>) -> Result<Value, DbError> {
        let mut tx = self.pool.begin().await?;
        let projected = patch_settings_in(&mut tx, patch).await?;
        tx.commit().await?;
        self.enforce_sidecar_modes()?;
        Ok(projected)
    }

    /// Replaces `privacyFirewall` with what `next` makes of the stored value, with the same
    /// checks as a PATCH. The read and the write share one write transaction, so no other
    /// save can land between them. Nothing is written when `next` returns `Err`.
    pub(crate) async fn replace_privacy_firewall<T, E>(
        &self,
        next: impl FnOnce(Option<&Value>) -> Result<(Value, T), E>,
    ) -> Result<Result<T, E>, DbError> {
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let raw: Option<String> = sqlx::query_scalar("SELECT data FROM settings WHERE id = 1")
            .fetch_optional(&mut *tx)
            .await?;
        let current = parse_settings_map(raw.as_deref())?;
        let (value, extra) = match next(current.get(SETTINGS_KEY)) {
            Ok(accepted) => accepted,
            Err(refused) => return Ok(Err(refused)),
        };
        let patch = Map::from_iter([(SETTINGS_KEY.to_owned(), value)]);
        patch_settings_in(&mut tx, &patch).await?;
        tx.commit().await?;
        self.enforce_sidecar_modes()?;
        Ok(Ok(extra))
    }

    pub async fn set_mitm_sudo_encrypted_for_test(&self, ciphertext: &str) -> Result<(), DbError> {
        let mut tx = self.pool.begin().await?;
        let raw: Option<String> = sqlx::query_scalar("SELECT data FROM settings WHERE id = 1")
            .fetch_optional(&mut *tx)
            .await?;
        let mut current = parse_settings_map(raw.as_deref())?;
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

    pub async fn rotate_encryption_key(
        &self,
        key_provider: &dyn ExternalKeyProvider,
        target_version: u32,
        allow_legacy_plaintext: bool,
    ) -> Result<usize, DbError> {
        let target_key = key_provider.key_for_version(target_version)?;
        let mut tx = self.pool.begin().await?;
        let mut rotated = 0usize;

        // Gateway keys are stored as hashes only, so there is nothing to re-seal.
        rotated += rotate_json_table(
            &mut tx,
            "SELECT id, data FROM providerConnections",
            "UPDATE providerConnections SET data = ? WHERE id = ?",
            key_provider,
            &target_key,
            allow_legacy_plaintext,
        )
        .await?;

        rotated += rotate_json_table(
            &mut tx,
            "SELECT id, data FROM proxyPools",
            "UPDATE proxyPools SET data = ? WHERE id = ?",
            key_provider,
            &target_key,
            allow_legacy_plaintext,
        )
        .await?;

        rotated += rotate_json_table(
            &mut tx,
            "SELECT id, data FROM providerNodes",
            "UPDATE providerNodes SET data = ? WHERE id = ?",
            key_provider,
            &target_key,
            allow_legacy_plaintext,
        )
        .await?;

        rotated += rotate_env_vars(&mut tx, key_provider, &target_key).await?;

        tx.commit().await?;
        self.enforce_sidecar_modes()?;
        Ok(rotated)
    }

    pub async fn backup_live_to(&self, destination: &Path) -> Result<(), DbError> {
        self.backup_live_inner(destination, BackupFailpoint::None)
            .await
    }

    pub(crate) async fn backup_live_inner(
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
            pricing_cache: Arc::default(),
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

pub(crate) fn validate_monitoring_settings_patch(
    patch: &Map<String, Value>,
) -> Result<(), DbError> {
    if patch.keys().any(|key| {
        matches!(
            key.as_str(),
            "status" | "storedRequests" | "checkpointBytes" | "lastSavedAtMs" | "lastCleanupAtMs"
        )
    }) {
        return Err(DbError::InvalidInput);
    }
    if ["chatUsageAccess", "chatPrivacyAccess"]
        .iter()
        .any(|key| patch.get(*key).is_some_and(|value| !value.is_boolean()))
    {
        return Err(DbError::InvalidInput);
    }
    validate_monitoring_enum(
        patch,
        "monitoringFlushIntervalMinutes",
        &[0, 1, 5, 15, 30, 60],
    )?;
    validate_monitoring_enum(
        patch,
        "monitoringRecentRetentionHours",
        &[1, 6, 12, 24, 72, 168],
    )?;
    validate_timeout_range(patch, "upstreamHandshakeTimeoutSecs", 10, 300)?;
    validate_timeout_range(patch, "upstreamIdleTimeoutSecs", 15, 600)?;
    Ok(())
}

fn validate_timeout_range(
    patch: &Map<String, Value>,
    key: &str,
    min: u64,
    max: u64,
) -> Result<(), DbError> {
    if let Some(value) = patch.get(key)
        && !value
            .as_u64()
            .is_some_and(|secs| (min..=max).contains(&secs))
    {
        return Err(DbError::InvalidInput);
    }
    Ok(())
}

pub(crate) fn resolve_stream_limits_from_settings(
    base: StreamLimits,
    settings: &Value,
) -> StreamLimits {
    let mut limits = base;
    if let Some(secs) = settings
        .get("upstreamHandshakeTimeoutSecs")
        .and_then(Value::as_u64)
        .filter(|secs| (10..=300).contains(secs))
    {
        limits.handshake_timeout = Duration::from_secs(secs);
    }
    if let Some(secs) = settings
        .get("upstreamIdleTimeoutSecs")
        .and_then(Value::as_u64)
        .filter(|secs| (15..=600).contains(secs))
    {
        limits.idle_timeout = Duration::from_secs(secs);
    }
    limits
}

fn validate_monitoring_enum(
    patch: &Map<String, Value>,
    key: &str,
    allowed: &[u64],
) -> Result<(), DbError> {
    if let Some(value) = patch.get(key)
        && !value
            .as_u64()
            .is_some_and(|number| allowed.contains(&number))
    {
        return Err(DbError::InvalidInput);
    }
    Ok(())
}

pub(crate) async fn patch_settings_in(
    conn: &mut sqlx::SqliteConnection,
    patch: &Map<String, Value>,
) -> Result<Value, DbError> {
    validate_monitoring_settings_patch(patch)?;
    if patch.contains_key("mitmSudoEncrypted")
        || patch.contains_key("mitmSudoConfigured")
        || patch.contains_key("password")
        || patch.contains_key("oidcClientSecret")
    {
        return Err(DbError::InvalidInput);
    }
    crate::features::usage::catalog_sync::validate_pricing_sync_settings_patch(patch)?;
    crate::features::probe::settings::validate_probe_model_settings_patch(patch)?;
    crate::features::privacy::policy::validate_settings_patch(patch)?;
    let raw: Option<String> = sqlx::query_scalar("SELECT data FROM settings WHERE id = 1")
        .fetch_optional(&mut *conn)
        .await?;
    let mut current = parse_settings_map(raw.as_deref())?;
    for (key, value) in patch {
        current.insert(key.clone(), value.clone());
    }
    let encoded =
        serde_json::to_string(&Value::Object(current)).map_err(|_| DbError::InvalidInput)?;
    sqlx::query("INSERT OR REPLACE INTO settings (id, data) VALUES (1, ?)")
        .bind(&encoded)
        .execute(&mut *conn)
        .await?;
    Ok(project_settings_json(Some(&encoded))?)
}

fn parse_settings_map(raw: Option<&str>) -> Result<Map<String, Value>, DbError> {
    match raw {
        Some(text) if !text.trim().is_empty() => match serde_json::from_str::<Value>(text) {
            Ok(Value::Object(map)) => Ok(map),
            _ => Err(DbError::UnsupportedVersion),
        },
        _ => Ok(Map::new()),
    }
}

async fn rotate_json_table(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    select_sql: &'static str,
    update_sql: &'static str,
    key_provider: &dyn ExternalKeyProvider,
    target_key: &KeyMaterial,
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn resolve_stream_limits_uses_defaults_and_bounded_overrides() {
        let base = StreamLimits::default();
        let empty = resolve_stream_limits_from_settings(base, &json!({}));
        assert_eq!(empty.handshake_timeout, Duration::from_secs(60));
        assert_eq!(empty.idle_timeout, Duration::from_secs(120));

        let custom = resolve_stream_limits_from_settings(
            base,
            &json!({
                "upstreamHandshakeTimeoutSecs": 180,
                "upstreamIdleTimeoutSecs": 300
            }),
        );
        assert_eq!(custom.handshake_timeout, Duration::from_secs(180));
        assert_eq!(custom.idle_timeout, Duration::from_secs(300));
    }

    #[test]
    fn validate_timeout_range_rejects_out_of_bounds_and_non_integers() {
        let valid = serde_json::from_value::<Map<String, Value>>(json!({
            "upstreamHandshakeTimeoutSecs": 30,
            "upstreamIdleTimeoutSecs": 600
        }))
        .unwrap();
        assert!(validate_monitoring_settings_patch(&valid).is_ok());

        for bad in [
            json!({ "upstreamHandshakeTimeoutSecs": 9 }),
            json!({ "upstreamHandshakeTimeoutSecs": 301 }),
            json!({ "upstreamHandshakeTimeoutSecs": "60" }),
            json!({ "upstreamIdleTimeoutSecs": 14 }),
            json!({ "upstreamIdleTimeoutSecs": 601 }),
            json!({ "upstreamIdleTimeoutSecs": 60.5 }),
        ] {
            let map = bad.as_object().unwrap().clone();
            assert!(matches!(
                validate_monitoring_settings_patch(&map),
                Err(DbError::InvalidInput)
            ));
        }
    }
}
