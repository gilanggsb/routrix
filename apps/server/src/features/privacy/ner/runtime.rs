//! The loaded engine: verified, loaded once, shared by every request.
//!
//! Loading a native library runs its code, so before the load every file is hashed and
//! compared with the manifest, whatever the install record says. The engine is loaded lazily
//! on the first scan (inside `spawn_blocking`) and kept in an `Arc`. A load failure is
//! remembered for `RETRY_AFTER` so a broken install does not hash 200 MB on every request.
//! The slot is keyed by the installed manifest version, so an update loads a new engine.

use std::{
    collections::HashMap,
    io::Read,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime},
};

use ner_engine::{EngineError, EnginePaths, GlinerConfig, GlinerEngine, NerEngine};

use crate::shared::alloc::release_free_memory_soon;

use super::{
    NerManager, Status,
    config::{NerConfig, intra_threads},
    detector::{DEFAULT_BUDGET, EngineSource, NerDetector, SourceError},
    lock,
    manifest::{Asset, Manifest},
};
use crate::features::privacy::detector::Detector;

const RETRY_AFTER: Duration = Duration::from_secs(30);
const MODEL_FILE: &str = "model.onnx";
const TOKENIZER_FILE: &str = "tokenizer.json";

type Checks<'a> = Vec<(std::path::PathBuf, &'a Asset)>;

pub type LoadFn = fn(&EnginePaths) -> Result<Arc<dyn NerEngine>, EngineError>;

/// The balanced profile (O3): threads share the cores between concurrent runs, memory pattern
/// off, arena shrunk after each run. Prepacking stays on: off cost 20 % latency at one request.
fn engine_config() -> GlinerConfig {
    GlinerConfig {
        threads: intra_threads(),
        prepacking: None,
        memory_pattern: Some(false),
        arena_shrink: true,
    }
}

pub(super) fn load_gliner(paths: &EnginePaths) -> Result<Arc<dyn NerEngine>, EngineError> {
    Ok(Arc::new(GlinerEngine::load_with(paths, &engine_config())?))
}

/// The engine of one install key, or the failure and when it happened.
pub(super) enum Loaded {
    Engine(Arc<dyn NerEngine>),
    Failed(Instant),
}

/// The time source of the slot. A test swaps it for a fake clock.
pub(super) type Clock = fn() -> Instant;

pub(super) struct Slot {
    state: Mutex<Option<(String, Loaded)>>,
    last_use: Mutex<Instant>,
    clock: Clock,
    verified: Verified,
}

/// What a passed hash check was about: the file as the disk shows it, and the manifest hash.
#[derive(PartialEq, Eq)]
struct Stamp {
    size: u64,
    mtime: SystemTime,
    sha256: String,
}

/// Files that passed the hash check, so a reload after an idle unload does not hash 200 MB
/// again. A file that changed on disk (size or mtime) or a new manifest hash is hashed again.
#[derive(Default)]
struct Verified {
    memo: Mutex<HashMap<PathBuf, Stamp>>,
    #[cfg(test)]
    hashes: std::sync::atomic::AtomicUsize,
}

impl Verified {
    fn stamp(path: &Path, asset: &Asset) -> Option<Stamp> {
        let meta = std::fs::metadata(path).ok()?;
        Some(Stamp {
            size: meta.len(),
            mtime: meta.modified().ok()?,
            sha256: asset.file_sha256().to_owned(),
        })
    }

    fn check(&self, path: &Path, asset: &Asset) -> bool {
        // The stamp is taken before the hash: a write during the hash shows up next time.
        let stamp = Self::stamp(path, asset);
        let mut memo = self.memo.lock().unwrap_or_else(|e| e.into_inner());
        if stamp.is_some() && memo.get(path) == stamp.as_ref() {
            return true;
        }
        memo.remove(path);
        #[cfg(test)]
        self.hashes
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let ok = verify(path, asset);
        if let (true, Some(stamp)) = (ok, stamp) {
            memo.insert(path.to_path_buf(), stamp);
        }
        ok
    }

    fn clear(&self) {
        self.memo.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }
}

impl Default for Slot {
    fn default() -> Self {
        Self::with_clock(Instant::now)
    }
}

impl Slot {
    pub(super) fn with_clock(clock: Clock) -> Self {
        Self {
            state: Mutex::new(None),
            last_use: Mutex::new(clock()),
            clock,
            verified: Verified::default(),
        }
    }

    #[cfg(test)]
    pub(super) fn hash_count(&self) -> usize {
        self.verified
            .hashes
            .load(std::sync::atomic::Ordering::SeqCst)
    }

    /// Hash check of an installed file; skipped when the same file passed before.
    pub(super) fn verify_file(&self, path: &Path, asset: &Asset) -> bool {
        self.verified.check(path, asset)
    }

    fn touch(&self) {
        *self.last_use.lock().unwrap_or_else(|e| e.into_inner()) = (self.clock)();
    }

    /// Drops the engine when it has been idle for `timeout` (the policy value, see `idle`) and
    /// nothing else holds it. Takes the slot lock, so call it off the async workers.
    /// Returns true when it unloaded.
    pub(super) fn unload_idle(&self, timeout: Duration) -> bool {
        let mut slot = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let last = *self.last_use.lock().unwrap_or_else(|e| e.into_inner());
        let idle = (self.clock)().saturating_duration_since(last) >= timeout;
        match &*slot {
            Some((_, Loaded::Engine(engine))) if idle && Arc::strong_count(engine) == 1 => {
                *slot = None;
                true
            }
            _ => false,
        }
    }

    /// The engine for `key`, loading it with `load` when the slot holds another key, nothing,
    /// or an old failure. The lock is held during the load, so one load runs at a time.
    pub(super) fn get(
        &self,
        key: &str,
        load: impl FnOnce() -> Result<Arc<dyn NerEngine>, SourceError>,
    ) -> Result<Arc<dyn NerEngine>, SourceError> {
        let mut slot = self.state.lock().unwrap_or_else(|e| e.into_inner());
        self.touch();
        match &*slot {
            Some((k, Loaded::Engine(engine))) if k == key => return Ok(engine.clone()),
            Some((k, Loaded::Failed(at))) if k == key && at.elapsed() < RETRY_AFTER => {
                return Err(SourceError::LoadFailed);
            }
            Some(_) => self.verified.clear(),
            None => {}
        }
        // A new version never sits next to the old model: free it before the load.
        *slot = None;
        match load() {
            Ok(engine) => {
                *slot = Some((key.to_owned(), Loaded::Engine(engine.clone())));
                Ok(engine)
            }
            Err(error) => {
                *slot = Some((key.to_owned(), Loaded::Failed(Instant::now())));
                Err(error)
            }
        }
    }

    /// Empties the slot. Returns true when a model was in it, so the caller can trim the heap.
    pub(super) fn clear(&self) -> bool {
        self.verified.clear();
        let old = self.state.lock().unwrap_or_else(|e| e.into_inner()).take();
        old.is_some()
    }
}

fn sha256_hex(path: &Path) -> std::io::Result<String> {
    let mut file = std::fs::File::open(path)?;
    let mut ctx = ring::digest::Context::new(&ring::digest::SHA256);
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        ctx.update(&buf[..n]);
    }
    Ok(ctx
        .finish()
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

/// Hashes the installed file of `asset` and compares it with the manifest.
fn verify(path: &Path, asset: &Asset) -> bool {
    sha256_hex(path).is_ok_and(|hex| hex == asset.file_sha256())
}

impl NerManager {
    /// Key of the model that can run now: the installed manifest version, only while the
    /// install is ready. `None` means NER is a no-op (not installed, downloading, update
    /// pending, failed, or unavailable).
    pub fn ready_key(&self) -> Option<String> {
        let shared = lock(&self.shared);
        (shared.status == Status::Ready)
            .then(|| {
                shared
                    .installed
                    .as_ref()
                    .map(|i| format!("{}/{}", i.version, i.engine_api))
            })
            .flatten()
    }

    /// The model detector for a rule set. `None` when NER is off or the model is not ready.
    pub fn detector(self: &Arc<Self>, config: &NerConfig) -> Option<Box<dyn Detector>> {
        let key = self.ready_key().filter(|_| config.enabled)?;
        Some(Box::new(NerDetector::new(
            self.clone(),
            config.thresholds,
            DEFAULT_BUDGET,
            key,
        )))
    }

    fn engine_paths<'a>(&self, manifest: &'a Manifest) -> Option<(EnginePaths, Checks<'a>)> {
        let store = self.store.as_ref()?;
        let find = |pick: &dyn Fn(&Asset) -> bool| manifest.assets.iter().find(|a| pick(a));
        let model = find(&|a| a.name == MODEL_FILE)?;
        let tokenizer = find(&|a| a.name == TOKENIZER_FILE)?;
        let lib = find(&|a| a.extract.is_some())?;
        let paths = EnginePaths {
            ort_lib: store.file(&lib.name),
            model: store.file(&model.name),
            tokenizer: store.file(&tokenizer.name),
        };
        let checks = vec![
            (paths.ort_lib.clone(), lib),
            (paths.model.clone(), model),
            (paths.tokenizer.clone(), tokenizer),
        ];
        Some((paths, checks))
    }

    fn load_engine(&self) -> Result<Arc<dyn NerEngine>, SourceError> {
        let manifest = self
            .manifest
            .as_ref()
            .map_err(|_| SourceError::Unavailable)?;
        let (paths, checks) = self.engine_paths(manifest).ok_or(SourceError::LoadFailed)?;
        if !checks
            .iter()
            .all(|(path, asset)| self.engine.verify_file(path, asset))
        {
            return Err(SourceError::LoadFailed);
        }
        (self.loader)(&paths).map_err(|_| SourceError::LoadFailed)
    }
}

#[cfg(test)]
impl NerManager {
    /// Replaces the engine loader, so a test never loads the real model.
    pub(super) fn with_loader(mut self, loader: LoadFn) -> Self {
        self.loader = loader;
        self
    }

    /// Replaces the slot clock, so a test moves time by hand.
    pub(super) fn with_clock(mut self, clock: Clock) -> Self {
        self.engine = Slot::with_clock(clock);
        self
    }
}

impl EngineSource for NerManager {
    fn engine(&self) -> Result<Arc<dyn NerEngine>, SourceError> {
        let Some(key) = self.ready_key() else {
            if self.engine.clear() {
                release_free_memory_soon();
            }
            return Err(SourceError::Unavailable);
        };
        self.engine.get(&key, || self.load_engine())
    }
}
