use std::{fmt, time::Duration};

use ring::rand::{SecureRandom, SystemRandom};

use crate::shared::{
    console_log::{LogEntry, console_log},
    db_core::{ApiKeyInput, Database, DbError},
    http::{format_epoch_utc, parse_epoch_utc},
    keys::ExternalKeyProvider,
    security::REDACTED,
};

pub const PROBE_KEY_NAME_PREFIX: &str = "Probe Model ";
pub const PROBE_KEY_ID_PREFIX: &str = "probe-";
pub const ORPHAN_MAX_AGE_SECS: u64 = 3_600;

/// Guard for a temporary, model-scoped gateway API key used during a single probe run.
/// Automatically deletes the key on `cleanup()` or `Drop` (including panics/cancellations).
pub struct TempProbeKey {
    db: Database,
    id: String,
    name: String,
    plaintext_key: String,
    cleaned: bool,
}

impl fmt::Debug for TempProbeKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TempProbeKey")
            .field("id", &self.id)
            .field("name", &self.name)
            .field("plaintext_key", &REDACTED)
            .field("cleaned", &self.cleaned)
            .finish()
    }
}

impl TempProbeKey {
    pub async fn create(
        db: &Database,
        key_provider: &dyn ExternalKeyProvider,
        target_model: &str,
        now_secs: u64,
    ) -> Result<Self, DbError> {
        let target = target_model.trim();
        if target.is_empty() {
            return Err(DbError::InvalidInput);
        }
        let id = format!("{PROBE_KEY_ID_PREFIX}{}", random_hex(12)?);
        let plaintext_key = format!("rtx-probe-{}", random_hex(20)?);
        let (_, created_at) = format_epoch_utc(now_secs);
        let name = format!("{PROBE_KEY_NAME_PREFIX}{created_at}");
        let access_allow = serde_json::to_string(&[target]).map_err(|_| DbError::InvalidInput)?;

        let input = ApiKeyInput {
            id: id.clone(),
            plaintext_key: plaintext_key.clone(),
            name: name.clone(),
            machine_id: None,
            is_active: true,
            created_at,
            access_restricted: true,
            access_allow: Some(access_allow),
        };
        db.upsert_api_key(key_provider, &input).await?;

        Ok(Self {
            db: db.clone(),
            id,
            name,
            plaintext_key,
            cleaned: false,
        })
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn plaintext_key(&self) -> &str {
        &self.plaintext_key
    }

    pub async fn cleanup(mut self) -> Result<(), DbError> {
        self.cleaned = true;
        clear_string(&mut self.plaintext_key);
        delete_key_with_retry(&self.db, &self.id).await
    }
}

impl Drop for TempProbeKey {
    fn drop(&mut self) {
        clear_string(&mut self.plaintext_key);
        if self.cleaned {
            return;
        }
        self.cleaned = true;
        let db = self.db.clone();
        let id = self.id.clone();
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            handle.spawn(async move {
                let _ = delete_key_with_retry(&db, &id).await;
            });
        }
    }
}

/// Deletes any orphaned `Probe Model ...` keys older than 1 hour (called at startup).
pub async fn sweep_orphan_probe_keys(db: &Database, now_secs: u64) -> Result<usize, DbError> {
    let candidates = db.list_probe_api_keys().await?;
    let mut deleted = 0usize;
    for (id, created_at) in candidates {
        let is_orphan = parse_epoch_utc(&created_at)
            .is_some_and(|ts| now_secs.saturating_sub(ts) > ORPHAN_MAX_AGE_SECS);
        if is_orphan && delete_key_with_retry(db, &id).await.is_ok() {
            deleted += 1;
        }
    }
    Ok(deleted)
}

async fn delete_key_with_retry(db: &Database, id: &str) -> Result<(), DbError> {
    const DELAYS_MS: [u64; 3] = [0, 15, 60];
    let mut last_err = None;
    for delay_ms in DELAYS_MS {
        if delay_ms > 0 {
            tokio::time::sleep(Duration::from_millis(delay_ms)).await;
        }
        match db.delete_api_key(id).await {
            Ok(_) => return Ok(()),
            Err(err) => last_err = Some(err),
        }
    }
    let err = last_err.unwrap_or(DbError::InvalidInput);
    console_log().push_stderr(LogEntry::error(
        "probe",
        format!("failed to delete temporary probe key {id}: {err}"),
    ));
    Err(err)
}

fn clear_string(s: &mut String) {
    // SAFETY: zeroing UTF-8 bytes with 0x00 keeps valid UTF-8, then `clear()` empties it.
    unsafe {
        for b in s.as_bytes_mut() {
            *b = 0;
        }
    }
    s.clear();
}

fn random_hex(num_bytes: usize) -> Result<String, DbError> {
    let rng = SystemRandom::new();
    let mut bytes = vec![0u8; num_bytes];
    rng.fill(&mut bytes).map_err(|_| DbError::InvalidInput)?;
    let mut out = String::with_capacity(num_bytes * 2);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use std::{fs, path::PathBuf, sync::Arc};

    use crate::shared::{
        db_core::{Database, helpers::gateway_key_hash},
        keys::InMemoryKeyProvider,
    };

    use super::*;

    async fn test_db(label: &str) -> (Database, Arc<InMemoryKeyProvider>, PathBuf) {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = fs::canonicalize(std::env::temp_dir())
            .unwrap()
            .join(format!("routrix-probe-key-{label}-{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        let key_provider = Arc::new(InMemoryKeyProvider::single(1, [7u8; 32]).unwrap());
        let db = Database::open(&dir).await.unwrap();
        db.migrate(key_provider.as_ref()).await.unwrap();
        (db, key_provider, dir)
    }

    #[tokio::test]
    async fn temp_key_scoped_to_target_model_and_deleted_on_cleanup() {
        let (db, kp, dir) = test_db("cleanup").await;
        let now = 1_767_225_600u64; // 2026-01-01T00:00:00Z
        let key = TempProbeKey::create(&db, kp.as_ref(), "openai/gpt-4o", now)
            .await
            .unwrap();
        let key_id = key.id().to_owned();
        let key_hash = gateway_key_hash(key.plaintext_key());

        assert!(db.api_key_hash_exists(&key_hash).await.unwrap());
        let record = db
            .get_active_api_key_access_record(&key_id)
            .await
            .unwrap()
            .expect("temp key must exist");
        assert!(record.access_restricted);
        assert!(record.allows_model("openai/gpt-4o"));
        assert!(!record.allows_model("anthropic/claude-3-5-sonnet"));
        assert!(record.privacy_policy.is_none());

        key.cleanup().await.unwrap();
        assert!(!db.api_key_hash_exists(&key_hash).await.unwrap());
        assert!(db.get_api_key_metadata(&key_id).await.unwrap().is_none());

        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn temp_key_deleted_on_drop_and_panic() {
        let (db, kp, dir) = test_db("drop-panic").await;
        let now = 1_767_225_600u64;

        // 1. Normal drop (e.g. error/timeout/cancellation)
        let key = TempProbeKey::create(&db, kp.as_ref(), "gpt-4o", now)
            .await
            .unwrap();
        let key_id_drop = key.id().to_owned();
        drop(key);
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(
            db.get_api_key_metadata(&key_id_drop)
                .await
                .unwrap()
                .is_none()
        );

        // 2. Panic unwind
        let key2 = TempProbeKey::create(&db, kp.as_ref(), "gpt-4o", now)
            .await
            .unwrap();
        let key_id_panic = key2.id().to_owned();
        let handle = tokio::spawn(async move {
            let _guard = key2;
            panic!("simulated probe panic");
        });
        assert!(handle.await.is_err());
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(
            db.get_api_key_metadata(&key_id_panic)
                .await
                .unwrap()
                .is_none()
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn sweep_orphan_probe_keys_removes_only_older_than_one_hour() {
        let (db, kp, dir) = test_db("sweep").await;
        let now = 1_767_225_600u64;

        let old_key = TempProbeKey::create(&db, kp.as_ref(), "gpt-4o", now - 3_601)
            .await
            .unwrap();
        let old_id = old_key.id().to_owned();
        std::mem::forget(old_key);

        let fresh_key = TempProbeKey::create(&db, kp.as_ref(), "gpt-4o", now - 100)
            .await
            .unwrap();
        let fresh_id = fresh_key.id().to_owned();
        std::mem::forget(fresh_key);

        let swept = sweep_orphan_probe_keys(&db, now).await.unwrap();
        assert_eq!(swept, 1);
        assert!(db.get_api_key_metadata(&old_id).await.unwrap().is_none());
        assert!(db.get_api_key_metadata(&fresh_id).await.unwrap().is_some());

        let _ = db.delete_api_key(&fresh_id).await;
        let _ = fs::remove_dir_all(&dir);
    }
}
