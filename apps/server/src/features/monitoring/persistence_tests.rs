use super::*;
use crate::{
    features::monitoring::health::HealthHistorySample,
    shared::{
        http::monitoring::{ApiKeyLabel, MonitoringRequest, RequestOutcome},
        keys::InMemoryKeyProvider,
    },
};
use serde_json::json;
use std::sync::atomic::{AtomicU64, Ordering};

const NOW: u64 = 1_800_000_000_000;
fn keys() -> InMemoryKeyProvider {
    InMemoryKeyProvider::single(1, [9; 32]).unwrap()
}

struct Fixture {
    root: PathBuf,
    db: Arc<Database>,
    tracker: Arc<MonitoringTracker>,
    health: Arc<HealthProbe>,
    wall: Arc<AtomicU64>,
    start: Instant,
    coordinator: Coordinator,
    worker: JoinHandle<()>,
}
impl Fixture {
    async fn new(name: &str, now: u64) -> Self {
        let root = std::fs::canonicalize(std::env::temp_dir())
            .unwrap()
            .join(format!("routrix-t3-{}-{name}", std::process::id()));
        let db = Arc::new(Database::open(&root).await.unwrap());
        db.migrate(&keys()).await.unwrap();
        sqlx::raw_sql("CREATE TABLE writes(n INTEGER); INSERT INTO writes VALUES(0);\n            CREATE TRIGGER count_insert AFTER INSERT ON kv WHEN new.scope='monitoring' BEGIN UPDATE writes SET n=n+1; END;\n            CREATE TRIGGER count_update AFTER UPDATE ON kv WHEN new.scope='monitoring' BEGIN UPDATE writes SET n=n+1; END;")
            .execute(&db.pool).await.unwrap();
        let tracker = Arc::new(MonitoringTracker::new());
        let health = Arc::new(HealthProbe::default());
        let wall = Arc::new(AtomicU64::new(now));
        let start = Instant::now();
        let clock = wall.clone();
        let (coordinator, worker) = Coordinator::launch(
            db.clone(),
            tracker.clone(),
            health.clone(),
            Ok(PersistencePolicy::default()),
            Arc::new(move || clock.load(Ordering::Relaxed)),
            Some(start),
        )
        .await
        .unwrap();
        Self {
            root,
            db,
            tracker,
            health,
            wall,
            start,
            coordinator,
            worker,
        }
    }
    fn now(&self) -> u64 {
        self.wall.load(Ordering::Relaxed)
    }
    fn at(&self, minute: u32) -> Instant {
        self.start + MINUTE * minute
    }
    async fn tick(&self, minute: u32) -> Result<(), PersistenceError> {
        self.coordinator.advance(self.at(minute)).await
    }
    fn complete(&self) {
        self.tracker.complete_for_checkpoint_test(self.now());
    }
    fn recent(&self) -> usize {
        self.tracker.snapshot_at(self.now()).recent_requests.len()
    }
    async fn patch(&self, value: Value) -> Result<Value, PersistenceError> {
        self.coordinator
            .reconfigure(value.as_object().unwrap().clone())
            .await
    }
    async fn writes(&self) -> i64 {
        sqlx::query_scalar("SELECT n FROM writes")
            .fetch_one(&self.db.pool)
            .await
            .unwrap()
    }
    async fn bytes(&self) -> usize {
        self.db.monitoring_checkpoint_bytes().await.unwrap()
    }
    async fn close(self) {
        self.coordinator.shutdown().await.unwrap();
        self.worker.await.unwrap();
        self.db.close().await;
        std::fs::remove_dir_all(self.root).unwrap();
    }
}

#[tokio::test]
async fn checkpoint_missed_ticks_and_interval_write_count() {
    let f = Fixture::new("writes", NOW).await;
    f.complete();
    f.tick(4).await.unwrap();
    assert_eq!(f.bytes().await, 0);
    f.tick(20).await.unwrap();
    assert!(
        f.bytes().await > 0,
        "elapsed interval must persist without subscribers"
    );
    assert_eq!(
        f.writes().await,
        1,
        "four elapsed intervals coalesce with no subscribers"
    );
    f.tick(20).await.unwrap();
    f.wall.fetch_add(300_000, Ordering::Relaxed);
    f.tick(25).await.unwrap();
    assert_eq!(
        f.writes().await,
        1,
        "wall time and idle bucket movement alone are not changes"
    );
    let tabs: Vec<_> = (0..32).map(|_| f.tracker.subscribe()).collect();
    let guard = f.tracker.begin(MonitoringRequest::default());
    for _ in 0..500 {
        guard.stream_progress(1, true);
    }
    guard.complete(RequestOutcome::Completed);
    f.complete();
    assert_eq!(f.writes().await, 1);
    let (tick, patch) =
        tokio::join!(biased; f.tick(25), f.patch(json!({"monitoringFlushIntervalMinutes":1})));
    tick.unwrap();
    patch.unwrap();
    assert_eq!(f.writes().await, 1);
    f.tick(26).await.unwrap();
    assert_eq!(f.writes().await, 2);
    assert_eq!(tabs.len(), 32);
    f.close().await;
}

#[tokio::test]
async fn checkpoint_ordering_clear_preserves_active_and_notifies() {
    let f = Fixture::new("clear", wall_ms()).await;
    let prior = f.tracker.begin(MonitoringRequest::default());
    prior.start_stream();
    let active = f.tracker.begin(MonitoringRequest::default());
    active.start_stream();
    prior.complete(RequestOutcome::Completed);
    f.wall.store(wall_ms(), Ordering::Relaxed);
    let label = ApiKeyLabel::default();
    let body = json!({"messages":[{"content":"fixture"}]});
    f.tracker.record_loop(&label, "gpt-4", &body);
    f.health.restore_history(
        vec![HealthHistorySample {
            timestamp_ms: f.now(),
            cpu_percent: None,
            rss_bytes: Some(1),
            network_bytes_per_sec: None,
        }],
        f.now(),
    );
    let mut updates = f.tracker.subscribe();
    let (tick, clear) = tokio::join!(biased; f.tick(5),f.coordinator.clear());
    tick.unwrap();
    clear.unwrap();
    assert_eq!(f.writes().await, 1);
    assert_eq!(f.bytes().await, 0);
    updates.try_recv().unwrap();
    f.coordinator.clear().await.unwrap();
    assert_eq!(f.bytes().await, 0);
    assert!(f.health.history(f.now()).is_empty());
    assert_eq!(f.tracker.record_loop(&label, "gpt-4", &body).repeats, 1);
    let snapshot = f.tracker.snapshot_at(f.now());
    assert!(snapshot.recent_requests.is_empty());
    assert_eq!(snapshot.active_requests.len(), 1);
    assert_eq!(
        snapshot.window_buckets.iter().filter(|&&n| n > 0).count(),
        1
    );
    assert_eq!(snapshot.window_buckets.last(), Some(&1));
    assert_eq!(snapshot.model_buckets[0].counts.last(), Some(&1));
    active.stream_progress(1, true);
    active.complete(RequestOutcome::Completed);
    f.wall.store(wall_ms(), Ordering::Relaxed);
    assert_eq!(f.recent(), 1);
    f.close().await;
}

#[tokio::test]
async fn checkpoint_off_and_ttl_commit_and_keep_pruning() {
    let f = Fixture::new("off", NOW).await;
    f.complete();
    f.tick(5).await.unwrap();
    f.wall.fetch_add(3_600_000, Ordering::Relaxed);
    f.patch(json!({"monitoringRecentRetentionHours":1}))
        .await
        .unwrap();
    let text: String = sqlx::query_scalar("SELECT value FROM kv WHERE scope='monitoring'")
        .fetch_one(&f.db.pool)
        .await
        .unwrap();
    let value: Value = serde_json::from_str(&text).unwrap();
    assert!(value["recent"].as_array().unwrap().is_empty());
    f.complete();
    f.patch(json!({"monitoringFlushIntervalMinutes":0,"monitoringRecentRetentionHours":24}))
        .await
        .unwrap();
    assert_eq!(
        f.db.get_settings_projected().await.unwrap()["monitoringFlushIntervalMinutes"],
        0
    );
    assert_eq!(f.coordinator.summary().status, StorageStatus::Off);
    assert_eq!(f.bytes().await, 0);
    assert_eq!(
        f.recent(),
        1,
        "Off retains live RAM; a TTL increase cannot resurrect rows"
    );
    let before = f.now();
    f.wall.fetch_add(86_400_000, Ordering::Relaxed);
    f.tick(6).await.unwrap();
    assert_eq!(f.coordinator.summary().last_cleanup_at_ms, Some(f.now()));
    f.wall.store(before, Ordering::Relaxed);
    assert_eq!(f.recent(), 0, "sweep pruned RAM while Off");
    f.complete();
    f.patch(json!({"monitoringFlushIntervalMinutes":1}))
        .await
        .unwrap();
    assert_eq!(f.bytes().await, 0);
    f.tick(7).await.unwrap();
    assert!(f.bytes().await > 0);
    f.close().await;
}

#[tokio::test]
async fn checkpoint_busy_preserves_commit_point_and_retries_next_interval() {
    let f = Fixture::new("busy", NOW).await;
    f.complete();
    f.tick(5).await.unwrap();
    let saved = f.coordinator.summary().last_saved_at_ms;
    f.wall.fetch_add(100, Ordering::Relaxed);
    f.complete();
    let lock = f.db.pool.begin_with("BEGIN IMMEDIATE").await.unwrap();
    assert!(f.tick(10).await.is_err());
    assert_eq!(f.coordinator.summary().last_saved_at_ms, saved);
    assert_eq!(f.coordinator.summary().status, StorageStatus::Error);
    lock.rollback().await.unwrap();
    sqlx::query("CREATE TRIGGER fail_delete BEFORE DELETE ON kv WHEN old.scope='monitoring' BEGIN SELECT RAISE(ABORT,'fixture'); END").execute(&f.db.pool).await.unwrap();
    let mut updates = f.tracker.subscribe();
    assert!(f.coordinator.clear().await.is_err());
    assert!(
        f.patch(json!({"monitoringFlushIntervalMinutes":0}))
            .await
            .is_err()
    );
    assert!(updates.try_recv().is_err());
    assert_eq!(f.recent(), 2);
    assert_eq!(
        f.db.get_settings_projected().await.unwrap()["monitoringFlushIntervalMinutes"],
        5
    );
    assert_eq!(
        f.db.get_settings_projected().await.unwrap()["monitoringRecentRetentionHours"],
        24
    );
    f.tick(10).await.unwrap();
    assert_eq!(f.writes().await, 1);
    f.tick(15).await.unwrap();
    assert_eq!(f.writes().await, 2);
    assert_eq!(f.coordinator.summary().status, StorageStatus::Saved);
    f.close().await;
}

#[tokio::test]
async fn checkpoint_ordering_import_commit_and_rollback() {
    let f = Fixture::new("import", NOW).await;
    let mut bundle = f.db.export_database(&keys()).await.unwrap();
    let mut invalid = bundle.clone();
    invalid["kv"] = json!([{"scope":"fixture","key":"first","value":"value"},{"scope":"fixture","key":"first","value":"duplicate"}]);
    f.complete();
    f.tick(5).await.unwrap();
    let bytes = f.bytes().await;
    assert!(
        f.coordinator
            .import(Arc::new(keys()), invalid, false)
            .await
            .is_err()
    );
    assert_eq!(f.bytes().await, bytes);
    assert_eq!(f.recent(), 1);
    f.wall.fetch_add(50, Ordering::Relaxed);
    f.complete();
    bundle["kv"] = json!([{"scope":"fixture","key":"first","value":"value"}]);
    let (tick, import, after) = tokio::join!(biased; f.tick(10),f.coordinator.import(Arc::new(keys()),bundle,false),f.tick(20));
    tick.unwrap();
    import.unwrap();
    after.unwrap();
    assert_eq!(f.writes().await, 2);
    assert_eq!(f.bytes().await, 0);
    assert_eq!(f.recent(), 0);
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM kv WHERE scope='fixture'")
        .fetch_one(&f.db.pool)
        .await
        .unwrap();
    assert_eq!(rows, 1);
    f.close().await;
}

#[tokio::test]
async fn checkpoint_ordering_single_worker_and_final_flush() {
    let f = Fixture::new("lease", NOW).await;
    let duplicate = Coordinator::start(
        f.db.clone(),
        f.tracker.clone(),
        f.health.clone(),
        Ok(PersistencePolicy::default()),
    )
    .await;
    assert!(matches!(duplicate, Err(PersistenceError::AlreadyRunning)));
    f.complete();
    let clone = f.coordinator.clone();
    clone.shutdown().await.unwrap();
    f.worker.await.unwrap();
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT n FROM writes")
            .fetch_one(&f.db.pool)
            .await
            .unwrap(),
        1
    );
    assert_eq!(clone.clear().await, Err(PersistenceError::Closed));
    f.db.close().await;
    std::fs::remove_dir_all(f.root).unwrap();
}
