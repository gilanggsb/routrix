use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use serde::{Deserialize, Serialize};
use sqlx::Row;

use crate::shared::{
    console_log::{LogEntry, console_log},
    db_core::{Database, DbError},
    http::{Clock, format_epoch_utc, seconds_until_next_utc_day},
    outbound::OutboundClient,
};

use super::{
    reference::download::ensure_reference_files,
    settings::{ProbeSourceKind, extract_probe_model_settings, resolve_reference_source},
};

pub const PROBE_REFERENCE_KV_SCOPE: &str = "probe_reference";
pub const PROBE_REFERENCE_META_KEY: &str = "meta";
pub const PROBE_REFERENCE_DIR_NAME: &str = "probe-reference";

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProbeReferenceMeta {
    pub version: Option<String>,
    pub built_at: Option<String>,
    pub last_checked_at: Option<String>,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProbeReferenceStatus {
    pub enabled: bool,
    pub daily_check: bool,
    pub source: ProbeSourceKind,
    pub version: Option<String>,
    pub built_at: Option<String>,
    pub last_checked_at: Option<String>,
    pub last_error: Option<String>,
    pub running: bool,
}

pub struct ProbeReferenceCoordinator {
    in_flight: tokio::sync::Mutex<()>,
    running: AtomicBool,
}

impl Default for ProbeReferenceCoordinator {
    fn default() -> Self {
        Self {
            in_flight: tokio::sync::Mutex::new(()),
            running: AtomicBool::new(false),
        }
    }
}

impl ProbeReferenceCoordinator {
    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }

    pub fn reference_dir(db: &Database) -> PathBuf {
        db.data_dir.join(PROBE_REFERENCE_DIR_NAME)
    }

    /// True if a daily check has not yet run for the UTC date of `now_secs`.
    pub fn is_due(now_secs: u64, last_checked_at: Option<&str>) -> bool {
        let (today, _) = format_epoch_utc(now_secs);
        let last_day = last_checked_at.and_then(|ts| ts.get(..10));
        last_day != Some(today.as_str())
    }

    /// Returns `0` when the UTC date has rolled over since `last_checked_at` (missed midnight
    /// while server was down or exact 00:00 UTC), otherwise seconds until next 00:00 UTC.
    pub fn seconds_until_next_check(now_secs: u64, last_checked_at: Option<&str>) -> u64 {
        if Self::is_due(now_secs, last_checked_at) {
            0
        } else {
            seconds_until_next_utc_day(now_secs)
        }
    }

    pub async fn status(&self, db: &Database) -> Result<ProbeReferenceStatus, DbError> {
        let settings = db.get_settings_projected().await?;
        let cfg = extract_probe_model_settings(&settings);
        let meta = db.load_probe_reference_meta().await?;
        Ok(ProbeReferenceStatus {
            enabled: cfg.enabled,
            daily_check: cfg.daily_check,
            source: cfg.source,
            version: meta.version,
            built_at: meta.built_at,
            last_checked_at: meta.last_checked_at,
            last_error: meta.last_error,
            running: self.is_running(),
        })
    }

    pub async fn refresh_now(
        &self,
        db: &Database,
        outbound: &OutboundClient,
        now_secs: u64,
    ) -> Result<ProbeReferenceStatus, DbError> {
        let _guard = self.in_flight.lock().await;
        self.running.store(true, Ordering::SeqCst);
        let result = self.run_refresh_inner(db, outbound, now_secs).await;
        self.running.store(false, Ordering::SeqCst);
        result
    }

    pub async fn tick_if_due(
        &self,
        db: &Database,
        outbound: &OutboundClient,
        now_secs: u64,
    ) -> Result<bool, DbError> {
        let settings = db.get_settings_projected().await?;
        let cfg = extract_probe_model_settings(&settings);
        if !cfg.enabled || !cfg.daily_check {
            return Ok(false);
        }
        let meta = db.load_probe_reference_meta().await?;
        if !Self::is_due(now_secs, meta.last_checked_at.as_deref()) {
            return Ok(false);
        }
        self.refresh_now(db, outbound, now_secs).await?;
        Ok(true)
    }

    async fn run_refresh_inner(
        &self,
        db: &Database,
        outbound: &OutboundClient,
        now_secs: u64,
    ) -> Result<ProbeReferenceStatus, DbError> {
        let settings = db.get_settings_projected().await?;
        let cfg = extract_probe_model_settings(&settings);
        let mut meta = db.load_probe_reference_meta().await?;
        let (_, now_iso) = format_epoch_utc(now_secs);

        if !cfg.enabled {
            return Ok(ProbeReferenceStatus {
                enabled: false,
                daily_check: cfg.daily_check,
                source: cfg.source,
                version: meta.version,
                built_at: meta.built_at,
                last_checked_at: meta.last_checked_at,
                last_error: meta.last_error,
                running: false,
            });
        }

        match resolve_reference_source(&cfg) {
            Ok(source) => {
                let ref_dir = Self::reference_dir(db);
                match ensure_reference_files(outbound, &source, &ref_dir).await {
                    Ok(dl) => {
                        meta.version = Some(dl.version);
                        if !dl.built_at.is_empty() {
                            meta.built_at = Some(dl.built_at);
                        }
                        meta.last_checked_at = Some(now_iso);
                        meta.last_error = None;
                    }
                    Err(err) => {
                        meta.last_checked_at = Some(now_iso);
                        meta.last_error = Some(err.to_string());
                        console_log().push_stderr(LogEntry::error(
                            "probe",
                            format!("reference refresh failed: {err}"),
                        ));
                    }
                }
            }
            Err(err) => {
                meta.last_checked_at = Some(now_iso);
                meta.last_error = Some(err.to_string());
            }
        }

        db.save_probe_reference_meta(&meta).await?;

        Ok(ProbeReferenceStatus {
            enabled: cfg.enabled,
            daily_check: cfg.daily_check,
            source: cfg.source,
            version: meta.version,
            built_at: meta.built_at,
            last_checked_at: meta.last_checked_at,
            last_error: meta.last_error,
            running: false,
        })
    }
}

pub fn spawn_probe_reference_scheduler(
    coordinator: Arc<ProbeReferenceCoordinator>,
    db: Database,
    outbound: OutboundClient,
    clock: Arc<dyn Clock>,
) {
    tokio::spawn(async move {
        // Brief startup delay so boot finishes cleanly before checking for missed midnight.
        tokio::time::sleep(Duration::from_secs(10)).await;
        loop {
            let now_secs = clock.now();
            let last_checked_at = db
                .load_probe_reference_meta()
                .await
                .ok()
                .and_then(|m| m.last_checked_at);
            let wait_secs = ProbeReferenceCoordinator::seconds_until_next_check(
                now_secs,
                last_checked_at.as_deref(),
            );
            if wait_secs > 0 {
                // Re-evaluate periodically in case settings or clock change, capped at wait_secs.
                let sleep_secs = wait_secs.min(3_600);
                tokio::time::sleep(Duration::from_secs(sleep_secs)).await;
                continue;
            }
            let _ = coordinator.tick_if_due(&db, &outbound, clock.now()).await;
            tokio::time::sleep(Duration::from_secs(60)).await;
        }
    });
}

impl Database {
    pub async fn load_probe_reference_meta(&self) -> Result<ProbeReferenceMeta, DbError> {
        let row = sqlx::query("SELECT value FROM kv WHERE scope = ? AND key = ?")
            .bind(PROBE_REFERENCE_KV_SCOPE)
            .bind(PROBE_REFERENCE_META_KEY)
            .fetch_optional(&self.pool)
            .await?;
        let Some(row) = row else {
            return Ok(ProbeReferenceMeta::default());
        };
        let raw: String = row.get("value");
        Ok(serde_json::from_str(&raw).unwrap_or_default())
    }

    pub async fn save_probe_reference_meta(
        &self,
        meta: &ProbeReferenceMeta,
    ) -> Result<(), DbError> {
        let encoded = serde_json::to_string(meta).map_err(|_| DbError::InvalidInput)?;
        sqlx::query("INSERT OR REPLACE INTO kv (scope, key, value) VALUES (?, ?, ?)")
            .bind(PROBE_REFERENCE_KV_SCOPE)
            .bind(PROBE_REFERENCE_META_KEY)
            .bind(encoded)
            .execute(&self.pool)
            .await?;
        self.enforce_sidecar_modes()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        net::{IpAddr, Ipv4Addr},
        path::PathBuf,
        sync::{Arc, Mutex},
    };

    use serde_json::{Map, json};
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };

    use crate::shared::{
        http::ManualClock,
        keys::InMemoryKeyProvider,
        outbound::{OutboundClient, OutboundClientConfig, StaticDnsResolver},
    };

    use super::*;

    async fn test_db(label: &str) -> (Database, PathBuf) {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = fs::canonicalize(std::env::temp_dir())
            .unwrap()
            .join(format!("routrix-probe-sched-{label}-{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        let kp = InMemoryKeyProvider::single(1, [5u8; 32]).unwrap();
        let db = Database::open(&dir).await.unwrap();
        db.migrate(&kp).await.unwrap();
        (db, dir)
    }

    async fn spawn_bundle_server(
        hits: Arc<Mutex<usize>>,
        bundle: Vec<u8>,
        part: Vec<u8>,
    ) -> (u16, tokio::task::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                let mut buf = [0u8; 4096];
                let n = socket.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                *hits.lock().unwrap() += 1;
                let (ct, body) = if req.contains("bundle.json") {
                    ("application/json", bundle.as_slice())
                } else {
                    ("application/octet-stream", part.as_slice())
                };
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: {ct}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = socket.write_all(head.as_bytes()).await;
                let _ = socket.write_all(body).await;
                let _ = socket.shutdown().await;
            }
        });
        (port, handle)
    }

    #[test]
    fn utc_midnight_and_missed_midnight_schedule_logic() {
        // 2026-12-30T23:59:50Z
        let before_midnight = 1_798_675_190u64;
        // 2026-12-31T00:00:00Z
        let exact_midnight = 1_798_675_200u64;
        // 2026-12-31T03:15:00Z
        let after_midnight = exact_midnight + 3 * 3_600 + 15 * 60;

        let checked_prev_day = "2026-12-30T00:00:00Z";
        assert!(!ProbeReferenceCoordinator::is_due(
            before_midnight,
            Some(checked_prev_day)
        ));
        assert_eq!(
            ProbeReferenceCoordinator::seconds_until_next_check(
                before_midnight,
                Some(checked_prev_day)
            ),
            10
        );
        assert!(ProbeReferenceCoordinator::is_due(
            exact_midnight,
            Some(checked_prev_day)
        ));
        assert_eq!(
            ProbeReferenceCoordinator::seconds_until_next_check(
                exact_midnight,
                Some(checked_prev_day)
            ),
            0
        );
        assert_eq!(
            ProbeReferenceCoordinator::seconds_until_next_check(
                after_midnight,
                Some(checked_prev_day)
            ),
            0
        );

        let checked_today = "2026-12-31T00:00:00Z";
        assert!(!ProbeReferenceCoordinator::is_due(
            after_midnight,
            Some(checked_today)
        ));
    }

    #[tokio::test]
    async fn tick_if_due_runs_once_per_utc_day_and_respects_disabled_flag() {
        let (db, dir) = test_db("tick").await;
        let detector_bytes = b"detector-bytes";
        let sha = super::super::reference::download::sha256_hex(detector_bytes);
        let bundle = serde_json::to_vec(&json!({
            "schema": "lmfpd-data-v1",
            "detector_schema": "shared-detector-v2",
            "built_at": "2026-12-30T00:00:00Z",
            "models": [{"id": "gpt-4o", "display_name": "GPT-4o", "family": "gpt-4", "family_name": "GPT-4", "response_count": 10}],
            "files": {"shared_detector.bin": {"sha256": sha, "parts": ["part-0.zst"]}}
        }))
        .unwrap();
        let mut part = vec![0x28, 0xB5, 0x2F, 0xFD, 0x00, 0x00];
        let bh = ((detector_bytes.len() as u32) << 3) | 1;
        part.extend_from_slice(&bh.to_le_bytes()[..3]);
        part.extend_from_slice(detector_bytes);

        let hits = Arc::new(Mutex::new(0usize));
        let (port, server) = spawn_bundle_server(Arc::clone(&hits), bundle, part).await;
        let resolver = Arc::new(StaticDnsResolver::new(vec![(
            "sched.example".to_owned(),
            vec![IpAddr::V4(Ipv4Addr::LOCALHOST)],
        )]));
        let client = OutboundClient::for_test_loopback_ports(
            resolver,
            OutboundClientConfig::default(),
            vec![port],
        );

        let patch = Map::from_iter([(
            "probeModel".to_owned(),
            json!({
                "enabled": true,
                "dailyCheck": true,
                "source": "custom",
                "customSourceUrl": format!("http://sched.example:{port}/data/")
            }),
        )]);
        db.patch_settings(&patch).await.unwrap();

        let clock = ManualClock::new(1_798_675_200); // 2026-12-31T00:00:00Z
        let coord = ProbeReferenceCoordinator::default();

        // First tick at 00:00 UTC runs.
        assert!(coord.tick_if_due(&db, &client, clock.now()).await.unwrap());
        assert_eq!(*hits.lock().unwrap(), 2); // bundle + part

        // Same UTC day does not double-run.
        clock.set(1_798_675_200 + 3_600);
        assert!(!coord.tick_if_due(&db, &client, clock.now()).await.unwrap());
        assert_eq!(*hits.lock().unwrap(), 2);

        // Next UTC day (missed midnight by 2 hours) runs immediately.
        clock.set(1_798_675_200 + 86_400 + 7_200);
        assert!(coord.tick_if_due(&db, &client, clock.now()).await.unwrap());
        assert_eq!(*hits.lock().unwrap(), 3); // bundle only, SHA unchanged

        // When disabled, does not download even on a new UTC day.
        let disable_patch = Map::from_iter([(
            "probeModel".to_owned(),
            json!({ "enabled": false, "dailyCheck": true, "source": "custom", "customSourceUrl": format!("http://sched.example:{port}/data/") }),
        )]);
        db.patch_settings(&disable_patch).await.unwrap();
        clock.set(1_798_675_200 + 2 * 86_400);
        assert!(!coord.tick_if_due(&db, &client, clock.now()).await.unwrap());
        assert_eq!(*hits.lock().unwrap(), 3);

        server.abort();
        let _ = fs::remove_dir_all(&dir);
    }
}
