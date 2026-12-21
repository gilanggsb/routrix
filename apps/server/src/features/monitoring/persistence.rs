mod worker;

use std::{
    collections::HashSet,
    future::Future,
    path::PathBuf,
    pin::Pin,
    sync::{Arc, Mutex},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use serde_json::{Map, Value};
use tokio::{
    sync::{mpsc, oneshot, watch},
    task::JoinHandle,
    time::Instant,
};

use super::HealthProbe;
use crate::shared::{
    db_core::{Database, DbError},
    http::monitoring::MonitoringTracker,
    keys::ExternalKeyProvider,
};
use worker::Worker;

const QUEUE_CAPACITY: usize = 16;
const MINUTE: Duration = Duration::from_secs(60);
const DEFAULT_TTL_MS: u64 = 86_400_000;
static ACTIVE_DATABASES: Mutex<Option<HashSet<PathBuf>>> = Mutex::new(None);

struct Lease(PathBuf);
impl Lease {
    fn acquire(db: &Database) -> Result<Self, PersistenceError> {
        let path = db.db_path().canonicalize().map_err(|_| DbError::Io)?;
        let mut active = ACTIVE_DATABASES.lock().unwrap_or_else(|e| e.into_inner());
        if !active.get_or_insert_with(HashSet::new).insert(path.clone()) {
            return Err(PersistenceError::AlreadyRunning);
        }
        Ok(Self(path))
    }
}
impl Drop for Lease {
    fn drop(&mut self) {
        if let Some(active) = ACTIVE_DATABASES
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_mut()
        {
            active.remove(&self.0);
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PersistencePolicy {
    interval: Option<Duration>,
    ttl_ms: u64,
}
impl Default for PersistencePolicy {
    fn default() -> Self {
        Self {
            interval: Some(5 * MINUTE),
            ttl_ms: DEFAULT_TTL_MS,
        }
    }
}
impl PersistencePolicy {
    pub(crate) fn from_settings(settings: &Map<String, Value>) -> Result<Self, DbError> {
        let minutes = policy_field(
            settings,
            "monitoringFlushIntervalMinutes",
            5,
            &[0, 1, 5, 15, 30, 60],
        )?;
        let hours = policy_field(
            settings,
            "monitoringRecentRetentionHours",
            24,
            &[1, 6, 12, 24, 72, 168],
        )?;
        Ok(Self {
            interval: (minutes != 0).then(|| MINUTE * minutes),
            ttl_ms: u64::from(hours) * 3_600_000,
        })
    }
}

fn policy_field(
    settings: &Map<String, Value>,
    key: &str,
    default: u32,
    allowed: &[u32],
) -> Result<u32, DbError> {
    match settings.get(key) {
        None => Ok(default),
        Some(value) => value
            .as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .filter(|n| allowed.contains(n))
            .ok_or(DbError::InvalidInput),
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum PersistenceError {
    Closed,
    AlreadyRunning,
    Database(DbError),
}
impl From<DbError> for PersistenceError {
    fn from(error: DbError) -> Self {
        Self::Database(error)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StorageStatus {
    Off,
    Empty,
    Saved,
    Error,
}

#[derive(Debug, Clone, Copy)]
pub struct Summary {
    pub(crate) status: StorageStatus,
    pub(crate) last_saved_at_ms: Option<u64>,
    pub(crate) last_cleanup_at_ms: Option<u64>,
}

pub trait PersistenceCoordinator: Send + Sync {
    fn summary(&self) -> Summary;
    fn clear(&self) -> Pin<Box<dyn Future<Output = Result<(), PersistenceError>> + Send + '_>>;
    fn reconfigure(
        &self,
        patch: Map<String, Value>,
    ) -> Pin<Box<dyn Future<Output = Result<Value, PersistenceError>> + Send + '_>>;
    fn import(
        &self,
        keys: Arc<dyn ExternalKeyProvider>,
        payload: Value,
        portable: bool,
    ) -> Pin<Box<dyn Future<Output = Result<(), PersistenceError>> + Send + '_>>;
}

#[derive(Clone)]
pub struct Coordinator {
    tx: mpsc::Sender<Command>,
    summary: watch::Receiver<Summary>,
}

type Reply<T = ()> = oneshot::Sender<Result<T, DbError>>;
enum Command {
    Reconfigure(Map<String, Value>, Reply<Value>),
    Clear(Reply),
    Import(Arc<dyn ExternalKeyProvider>, Value, bool, Reply),
    Shutdown(Reply),
    #[cfg(test)]
    Advance(Instant, Reply),
}

impl PersistenceCoordinator for Coordinator {
    fn summary(&self) -> Summary {
        Coordinator::summary(self)
    }

    fn clear(&self) -> Pin<Box<dyn Future<Output = Result<(), PersistenceError>> + Send + '_>> {
        Box::pin(Coordinator::clear(self))
    }

    fn reconfigure(
        &self,
        patch: Map<String, Value>,
    ) -> Pin<Box<dyn Future<Output = Result<Value, PersistenceError>> + Send + '_>> {
        Box::pin(Coordinator::reconfigure(self, patch))
    }

    fn import(
        &self,
        keys: Arc<dyn ExternalKeyProvider>,
        payload: Value,
        portable: bool,
    ) -> Pin<Box<dyn Future<Output = Result<(), PersistenceError>> + Send + '_>> {
        Box::pin(Coordinator::import(self, keys, payload, portable))
    }
}

impl Coordinator {
    #[cfg(test)]
    /// Call after migration and before serving traffic in persistence tests.
    pub(crate) async fn start(
        db: Arc<Database>,
        tracker: Arc<MonitoringTracker>,
        health: Arc<HealthProbe>,
        policy: Result<PersistencePolicy, DbError>,
    ) -> Result<(Self, JoinHandle<()>), PersistenceError> {
        Self::launch(db, tracker, health, policy, Arc::new(wall_ms), None).await
    }

    pub async fn start_from_settings(
        db: Arc<Database>,
        tracker: Arc<MonitoringTracker>,
        health: Arc<HealthProbe>,
    ) -> Result<(Self, JoinHandle<()>), PersistenceError> {
        let policy = match db.get_settings_projected().await {
            Ok(settings) => settings
                .as_object()
                .ok_or(DbError::InvalidInput)
                .and_then(PersistencePolicy::from_settings),
            Err(error) => Err(error),
        };
        Self::launch(db, tracker, health, policy, Arc::new(wall_ms), None)
            .await
            .map_err(|error| match error {
                PersistenceError::Database(error) => PersistenceError::Database(error),
                other => other,
            })
    }

    async fn launch(
        db: Arc<Database>,
        tracker: Arc<MonitoringTracker>,
        health: Arc<HealthProbe>,
        policy: Result<PersistencePolicy, DbError>,
        clock: Arc<dyn Fn() -> u64 + Send + Sync>,
        manual_start: Option<Instant>,
    ) -> Result<(Self, JoinHandle<()>), PersistenceError> {
        let lease = Lease::acquire(&db)?;
        let (tx, rx) = mpsc::channel(QUEUE_CAPACITY);
        let (publish, summary) = watch::channel(Summary {
            status: StorageStatus::Empty,
            last_saved_at_ms: None,
            last_cleanup_at_ms: None,
        });
        let mut worker = Worker::new(
            db,
            tracker,
            health,
            clock,
            publish,
            manual_start.unwrap_or_else(Instant::now),
        );
        worker.bootstrap(policy).await;
        let task = tokio::spawn(async move {
            worker.run(rx, manual_start.is_none()).await;
            drop(lease);
        });
        Ok((Self { tx, summary }, task))
    }

    pub(crate) fn summary(&self) -> Summary {
        *self.summary.borrow()
    }

    pub(crate) async fn reconfigure(
        &self,
        patch: Map<String, Value>,
    ) -> Result<Value, PersistenceError> {
        self.request(|reply| Command::Reconfigure(patch, reply))
            .await
    }

    pub(crate) async fn clear(&self) -> Result<(), PersistenceError> {
        self.request(Command::Clear).await
    }

    pub(crate) async fn import(
        &self,
        keys: Arc<dyn ExternalKeyProvider>,
        payload: Value,
        portable: bool,
    ) -> Result<(), PersistenceError> {
        self.request(|reply| Command::Import(keys, payload, portable, reply))
            .await
    }

    pub async fn shutdown(&self) -> Result<(), PersistenceError> {
        self.request(Command::Shutdown).await
    }

    #[cfg(test)]
    async fn advance(&self, now: Instant) -> Result<(), PersistenceError> {
        self.request(|reply| Command::Advance(now, reply)).await
    }

    async fn request<T>(
        &self,
        command: impl FnOnce(Reply<T>) -> Command,
    ) -> Result<T, PersistenceError> {
        let (send, receive) = oneshot::channel();
        self.tx
            .send(command(send))
            .await
            .map_err(|_| PersistenceError::Closed)?;
        Ok(receive.await.map_err(|_| PersistenceError::Closed)??)
    }
}

fn wall_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .try_into()
        .unwrap_or(u64::MAX)
}

#[cfg(test)]
#[path = "persistence_tests.rs"]
mod tests;
