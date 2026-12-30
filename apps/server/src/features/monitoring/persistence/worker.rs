use super::*;
use crate::{
    features::{
        monitoring::checkpoint_repo::{delete_checkpoint, finish_tx, prune_checkpoint},
        settings::{import_repo::import_payload_in, repo::patch_settings_in},
    },
    shared::http::monitoring::checkpoint::MonitoringCheckpointV1,
};

type Staged = (
    Value,
    PersistencePolicy,
    Option<MonitoringCheckpointV1>,
    bool,
);

pub(super) struct Worker {
    db: Arc<Database>,
    tracker: Arc<MonitoringTracker>,
    health: Arc<HealthProbe>,
    clock: Arc<dyn Fn() -> u64 + Send + Sync>,
    publish: watch::Sender<Summary>,
    policy: Option<PersistencePolicy>,
    last: Option<MonitoringCheckpointV1>,
    time: Instant,
    sweep_at: Instant,
    flush_at: Option<Instant>,
    restore_pending: bool,
}

impl Worker {
    pub(super) fn new(
        db: Arc<Database>,
        tracker: Arc<MonitoringTracker>,
        health: Arc<HealthProbe>,
        clock: Arc<dyn Fn() -> u64 + Send + Sync>,
        publish: watch::Sender<Summary>,
        time: Instant,
    ) -> Self {
        Self {
            db,
            tracker,
            health,
            clock,
            publish,
            policy: None,
            last: None,
            time,
            sweep_at: time + MINUTE,
            flush_at: None,
            restore_pending: false,
        }
    }

    pub(super) async fn bootstrap(&mut self, policy: Result<PersistencePolicy, DbError>) {
        if let Ok(policy) = policy {
            self.apply_policy(policy);
            if policy.interval.is_none() {
                if self.db.delete_monitoring_checkpoint().await.is_err() {
                    self.report_error();
                }
                self.publish_storage();
                return;
            }
            self.restore_pending = true;
            if self.load_checkpoint(true).await.is_err() {
                self.report_error();
            }
        } else {
            self.report_error();
        }
    }

    async fn load_checkpoint(&mut self, restore: bool) -> Result<(), DbError> {
        let now = (self.clock)();
        let saved = self.db.load_monitoring_checkpoint(now, self.ttl()).await?;
        if restore && let Some(saved) = &saved {
            saved
                .clone()
                .restore(&self.tracker, &self.health, now, self.ttl());
        }
        self.last = saved;
        self.restore_pending = false;
        self.publish_storage();
        Ok(())
    }

    pub(super) async fn run(mut self, mut rx: mpsc::Receiver<Command>, automatic: bool) {
        loop {
            let deadline = self
                .flush_at
                .map_or(self.sweep_at, |flush| flush.min(self.sweep_at));
            tokio::select! {
                biased;
                _ = tokio::time::sleep_until(deadline), if automatic => {
                    let start = Instant::now();
                    let _reported = self.advance(start).await;
                    // Never run catch-up flushes after a slow database operation.
                    let end = Instant::now();
                    if self.sweep_at <= end { self.sweep_at = end + MINUTE; }
                    if self.flush_at.is_some_and(|at| at <= end) {
                        self.flush_at = self.policy.and_then(|policy| policy.interval).map(|interval| end + interval);
                    }
                }
                command = rx.recv() => {
                    let Some(command) = command else { break; };
                    if automatic { self.time = Instant::now(); }
                    if self.command(command).await { break; }
                }
            }
        }
    }

    async fn command(&mut self, command: Command) -> bool {
        match command {
            Command::Reconfigure(patch, reply) => {
                let result = self.reconfigure(patch).await;
                self.reply(reply, result);
            }
            Command::Clear(reply) => {
                let result = self.clear().await;
                self.reply(reply, result);
            }
            Command::Import(keys, payload, portable, reply) => {
                let result = self.import(keys.as_ref(), &payload, portable).await;
                self.reply(reply, result);
            }
            Command::Shutdown(reply) => {
                let result = self.flush().await;
                self.reply(reply, result);
                return true;
            }
            #[cfg(test)]
            Command::Advance(now, reply) => {
                let _ = reply.send(self.advance(now).await);
            }
        }
        false
    }

    fn reply<T>(&self, reply: Reply<T>, result: Result<T, DbError>) {
        if matches!(
            result,
            Err(DbError::Sqlx | DbError::Io | DbError::Permission)
        ) {
            self.report_error();
        }
        // An accepted mutation still runs to completion if the requester disconnects.
        let _ = reply.send(result);
    }

    async fn advance(&mut self, now: Instant) -> Result<(), DbError> {
        self.time = self.time.max(now);
        if self.sweep_at <= self.time {
            self.sweep_at = self.time + MINUTE;
            let now = (self.clock)();
            self.tracker.sweep(now, self.ttl());
            self.health.prune_history(now);
            self.publish
                .send_modify(|summary| summary.last_cleanup_at_ms = Some(now));
        }
        if self.flush_at.is_some_and(|at| at <= self.time) {
            self.flush_at = self
                .policy
                .and_then(|policy| policy.interval)
                .map(|interval| self.time + interval);
            return self.flush().await;
        }
        Ok(())
    }

    fn ttl(&self) -> u64 {
        self.policy.map_or(DEFAULT_TTL_MS, |policy| policy.ttl_ms)
    }

    fn apply_policy(&mut self, policy: PersistencePolicy) {
        if self.policy.and_then(|old| old.interval) != policy.interval {
            self.flush_at = policy.interval.map(|interval| self.time + interval);
        }
        self.policy = Some(policy);
        self.tracker.prune_recent((self.clock)(), policy.ttl_ms);
        self.publish_storage();
    }

    async fn flush(&mut self) -> Result<(), DbError> {
        if self.policy.and_then(|policy| policy.interval).is_none() {
            return Ok(());
        }
        let result = self.flush_enabled().await;
        if result.is_err() {
            self.report_error();
        }
        result
    }

    async fn flush_enabled(&mut self) -> Result<(), DbError> {
        // A failed boot read cannot be treated as an empty or corrupt row.
        if self.restore_pending {
            self.load_checkpoint(false).await?;
        }
        let checkpoint = MonitoringCheckpointV1::capture(
            &self.tracker,
            &self.health,
            (self.clock)(),
            self.ttl(),
        );
        match &self.last {
            None if checkpoint.is_empty() => {}
            Some(last) if checkpoint.same_history(last) => {}
            _ if checkpoint.is_empty() => {
                self.db.delete_monitoring_checkpoint().await?;
                self.last = None;
            }
            _ => {
                self.db
                    .upsert_monitoring_checkpoint(checkpoint.clone())
                    .await?;
                self.last = Some(checkpoint);
            }
        }
        self.publish_storage();
        Ok(())
    }

    async fn reconfigure(&mut self, patch: Map<String, Value>) -> Result<Value, DbError> {
        self.db.enforce_sidecar_modes()?;
        let mut tx = self.db.pool.begin().await?;
        let staged = self.stage_reconfigure(&mut tx, &patch).await;
        let (projected, policy, last, restore_pending) = finish_tx(tx, staged).await?;
        self.last = last;
        self.restore_pending = restore_pending;
        self.apply_policy(policy);
        self.tracker.notify();
        Ok(projected)
    }

    async fn stage_reconfigure(
        &self,
        tx: &mut sqlx::SqliteConnection,
        patch: &Map<String, Value>,
    ) -> Result<Staged, DbError> {
        let projected = patch_settings_in(tx, patch).await?;
        let policy =
            PersistencePolicy::from_settings(projected.as_object().ok_or(DbError::InvalidInput)?)?;
        let mut last = self.last.clone();
        let mut restore_pending = self.restore_pending;
        if policy.interval.is_none() {
            delete_checkpoint(tx).await?;
            last = None;
            restore_pending = false;
        } else if policy.ttl_ms < self.ttl() {
            last = prune_checkpoint(tx, (self.clock)(), policy.ttl_ms).await?;
            restore_pending = false;
        }
        Ok((projected, policy, last, restore_pending))
    }

    async fn clear(&mut self) -> Result<(), DbError> {
        self.db.delete_monitoring_checkpoint().await?;
        self.reset_history();
        Ok(())
    }

    async fn import(
        &mut self,
        keys: &dyn ExternalKeyProvider,
        payload: &Value,
        portable: bool,
    ) -> Result<(), DbError> {
        self.db.enforce_sidecar_modes()?;
        let mut tx = self.db.pool.begin().await?;
        let staged = async {
            let policy = import_payload_in(
                &mut tx,
                keys,
                payload,
                portable,
                PersistencePolicy::from_settings,
            )
            .await?;
            delete_checkpoint(&mut tx).await?;
            Ok(policy)
        }
        .await;
        let policy = finish_tx(tx, staged).await?;
        self.db.pricing_cache.invalidate();
        self.policy = None; // Schedule from import, not from the previous database contents.
        self.flush_at = None;
        self.apply_policy(policy);
        self.reset_history();
        Ok(())
    }

    fn reset_history(&mut self) {
        self.tracker.clear_history((self.clock)());
        self.health.clear_history();
        self.last = None;
        self.restore_pending = false;
        self.publish_storage();
        self.tracker.notify();
    }

    fn report_error(&self) {
        self.publish
            .send_modify(|summary| summary.status = StorageStatus::Error);
    }

    fn publish_storage(&self) {
        self.publish.send_modify(|summary| {
            summary.last_saved_at_ms = self.last.as_ref().map(MonitoringCheckpointV1::saved_at_ms);
            summary.status = match (self.policy, self.restore_pending, &self.last) {
                (None, _, _) | (_, true, _) => StorageStatus::Error,
                (Some(policy), _, _) if policy.interval.is_none() => StorageStatus::Off,
                (_, _, Some(_)) => StorageStatus::Saved,
                _ => StorageStatus::Empty,
            };
        });
    }
}
