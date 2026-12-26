//! Optional NER model: manifest, download, verification and status.
//!
//! `NerManager` manages the files and, through `runtime`, hands out the engine and the model
//! detector. The detector itself (chunking, thresholds, address cues) never names the
//! inference library: that stays in the `ner-engine` crate.
//! States: `not_installed`, `downloading{bytes,total}`, `verifying`, `ready`,
//! `update_available` (installed manifest version differs), `failed{reason}` and
//! `unavailable{reason}` (no data dir, or no pinned runtime for this platform).

pub mod address_cues;
mod archive;
mod batch;
mod chunk;
pub mod config;
pub mod detector;
mod download;
pub(crate) mod idle;
mod job;
pub(crate) mod labels;
pub mod manifest;
mod retry;
mod runtime;
pub mod store;

#[cfg(test)]
mod tests;

use std::{
    path::Path,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use serde_json::{Value, json};

use crate::shared::outbound::OutboundClient;
use manifest::Manifest;
use store::{Installed, Store};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    NotInstalled,
    Downloading { bytes: u64, total: u64 },
    Verifying,
    Ready,
    UpdateAvailable,
    Failed(String),
}

/// Why `start` did nothing.
#[derive(Debug, PartialEq, Eq)]
pub enum StartError {
    Unavailable(String),
    Busy,
    AlreadyInstalled,
}

pub(super) struct Shared {
    pub(super) status: Status,
    pub(super) installed: Option<Installed>,
    pub(super) cancel: Arc<AtomicBool>,
}

pub struct NerManager {
    store: Option<Store>,
    client: OutboundClient,
    manifest: Result<Arc<Manifest>, String>,
    allow_http: bool,
    shared: Arc<Mutex<Shared>>,
    /// The loaded engine, shared by every request (see `runtime`).
    engine: runtime::Slot,
    loader: runtime::LoadFn,
    /// Pauses between download tries.
    backoff: Vec<Duration>,
}

pub(super) fn lock(shared: &Mutex<Shared>) -> MutexGuard<'_, Shared> {
    shared.lock().unwrap_or_else(|e| e.into_inner())
}

/// Status of an install at rest: nothing, current, or from an older manifest.
pub(super) fn resting(installed: Option<&Installed>, manifest: &Manifest) -> Status {
    match installed {
        None => Status::NotInstalled,
        Some(i) if i.version == manifest.version && i.engine_api == manifest.engine_api => {
            Status::Ready
        }
        Some(_) => Status::UpdateAvailable,
    }
}

impl NerManager {
    /// Production manager: the pinned manifest for this platform, files under `data_dir/ner`.
    pub fn new(data_dir: Option<&Path>, client: OutboundClient) -> Self {
        Self::with_manifest(data_dir, client, Manifest::for_current_platform(), false)
    }

    /// `allow_http` lets tests use a local plain-http server. Production passes false.
    pub fn with_manifest(
        data_dir: Option<&Path>,
        client: OutboundClient,
        manifest: Result<Manifest, String>,
        allow_http: bool,
    ) -> Self {
        let store = data_dir.map(Store::new);
        let manifest = manifest.map(Arc::new);
        let installed = store.as_ref().and_then(Store::recover);
        let status = manifest
            .as_ref()
            .map_or(Status::NotInstalled, |m| resting(installed.as_ref(), m));
        Self {
            store,
            client,
            manifest,
            allow_http,
            engine: runtime::Slot::default(),
            loader: runtime::load_gliner,
            backoff: retry::BACKOFF.to_vec(),
            shared: Arc::new(Mutex::new(Shared {
                status,
                installed,
                cancel: Arc::new(AtomicBool::new(false)),
            })),
        }
    }

    fn unavailable(&self) -> Option<String> {
        match (&self.store, &self.manifest) {
            (None, _) => {
                Some("Routrix has no data directory, so the model cannot be stored.".into())
            }
            (_, Err(reason)) => Some(reason.clone()),
            _ => None,
        }
    }

    pub fn status(&self) -> Status {
        lock(&self.shared).status.clone()
    }

    /// Starts the background check that unloads an idle engine. Needs a tokio runtime.
    pub fn spawn_idle_unload(self: &Arc<Self>, source: idle::TimeoutSource) {
        idle::spawn(self, source);
    }

    /// Path of an installed file, only when the install is ready (for the T5 engine).
    pub fn ready_file(&self, name: &str) -> Option<std::path::PathBuf> {
        let ready = lock(&self.shared).status == Status::Ready;
        self.store.as_ref().filter(|_| ready).map(|s| s.file(name))
    }

    pub fn status_json(&self) -> Value {
        let (state, extra) = match (self.unavailable(), self.status()) {
            (Some(reason), _) => ("unavailable", json!({ "reason": reason })),
            (None, Status::NotInstalled) => ("not_installed", json!({})),
            (None, Status::Downloading { bytes, total }) => {
                ("downloading", json!({ "bytes": bytes, "total": total }))
            }
            (None, Status::Verifying) => ("verifying", json!({})),
            (None, Status::Ready) => ("ready", json!({})),
            (None, Status::UpdateAvailable) => ("update_available", json!({})),
            (None, Status::Failed(reason)) => ("failed", json!({ "reason": reason })),
        };
        let mut body = json!({
            "state": state,
            "model": manifest::MODEL_NAME,
            "license": manifest::MODEL_LICENSE,
            "installedVersion": lock(&self.shared).installed.as_ref().map(|i| i.version.clone()),
        });
        if let Ok(m) = &self.manifest {
            body["version"] = json!(m.version);
            body["downloadBytes"] = json!(m.total_bytes());
        }
        if let (Some(target), Some(extra)) = (body.as_object_mut(), extra.as_object()) {
            target.extend(extra.clone());
        }
        body
    }

    /// Starts the download in the background. One download at a time.
    pub fn start(&self) -> Result<(), StartError> {
        if let Some(reason) = self.unavailable() {
            return Err(StartError::Unavailable(reason));
        }
        let (Some(store), Ok(manifest)) = (&self.store, &self.manifest) else {
            return Err(StartError::Unavailable(String::new()));
        };
        let mut shared = lock(&self.shared);
        match shared.status {
            Status::Downloading { .. } | Status::Verifying => return Err(StartError::Busy),
            Status::Ready => return Err(StartError::AlreadyInstalled),
            _ => {}
        }
        let cancel = Arc::new(AtomicBool::new(false));
        shared.cancel = cancel.clone();
        shared.status = Status::Downloading {
            bytes: 0,
            total: manifest.total_bytes(),
        };
        drop(shared);
        tokio::spawn(job::run(job::Job {
            store: store.clone(),
            client: self.client.clone(),
            manifest: manifest.clone(),
            allow_http: self.allow_http,
            shared: self.shared.clone(),
            cancel,
            backoff: self.backoff.clone(),
        }));
        Ok(())
    }

    /// While a download runs: stops it (an older install stays). Otherwise removes the
    /// installed files and any partial download.
    pub fn delete(&self) {
        let mut shared = lock(&self.shared);
        if matches!(
            shared.status,
            Status::Downloading { .. } | Status::Verifying
        ) {
            shared.cancel.store(true, Ordering::SeqCst);
            return;
        }
        if let Some(store) = &self.store {
            store.remove_all();
        }
        if self.engine.clear() {
            crate::shared::alloc::release_free_memory_soon();
        }
        shared.installed = None;
        shared.status = Status::NotInstalled;
    }
}
