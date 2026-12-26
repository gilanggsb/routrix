//! Idle unload: fake clock, in-flight runs, reload, and one model at a time on a version swap.

use std::{
    cell::Cell,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

use ner_engine::{EngineError, EnginePaths, LabelSet, NerEngine, Span};

use super::{
    server::{asset, manager, manifest, sha, temp_dir},
    stub::StubEngine,
};
use crate::features::privacy::ner::{
    NerManager,
    detector::{EngineSource, SourceError},
    idle::{TimeoutSource, tick, unload_tick},
    manifest::{Extract, Manifest},
    runtime::Slot,
    store::{Installed, InstalledFile},
};

thread_local! {
    static SKEW: Cell<u64> = const { Cell::new(0) };
}

fn base() -> Instant {
    static BASE: OnceLock<Instant> = OnceLock::new();
    *BASE.get_or_init(Instant::now)
}

/// Fake clock of the current thread: `advance` moves it.
fn fake_now() -> Instant {
    base() + Duration::from_secs(SKEW.with(Cell::get))
}

fn advance(secs: u64) {
    SKEW.with(|s| s.set(s.get() + secs));
}

/// Counts live engines through a shared counter.
struct Counted(Arc<AtomicUsize>);

impl Counted {
    fn make(live: &Arc<AtomicUsize>) -> Result<Arc<dyn NerEngine>, SourceError> {
        live.fetch_add(1, Ordering::SeqCst);
        Ok(Arc::new(Self(live.clone())))
    }
}

impl Drop for Counted {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

impl NerEngine for Counted {
    fn load(_: &EnginePaths) -> Result<Self, EngineError> {
        Err(EngineError::Load("stub".into()))
    }

    fn infer(&self, _: &[&str], _: &LabelSet) -> Result<Vec<Vec<Span>>, EngineError> {
        Ok(vec![])
    }
}

const IDLE: u64 = 15 * 60;

fn timeout(secs: u64) -> Duration {
    Duration::from_secs(secs)
}

#[test]
fn unloads_after_fifteen_minutes_and_not_before() {
    let live = Arc::new(AtomicUsize::new(0));
    let slot = Slot::with_clock(fake_now);
    drop(slot.get("a", || Counted::make(&live)).unwrap());
    advance(IDLE - 1);
    assert!(!slot.unload_idle(timeout(IDLE)));
    assert_eq!(live.load(Ordering::SeqCst), 1);
    advance(1);
    assert!(slot.unload_idle(timeout(IDLE)));
    assert_eq!(live.load(Ordering::SeqCst), 0);
}

#[test]
fn unloads_after_configured_minutes() {
    let live = Arc::new(AtomicUsize::new(0));
    let slot = Slot::with_clock(fake_now);
    drop(slot.get("a", || Counted::make(&live)).unwrap());
    advance(2 * 60 + 59);
    assert!(!slot.unload_idle(timeout(3 * 60)), "loaded at 2:59");
    assert_eq!(live.load(Ordering::SeqCst), 1);
    advance(1);
    assert!(slot.unload_idle(timeout(3 * 60)), "unloaded at 3:00");
    assert_eq!(live.load(Ordering::SeqCst), 0);
}

#[test]
fn clear_reports_a_loaded_model_and_frees_it() {
    let live = Arc::new(AtomicUsize::new(0));
    let slot = Slot::with_clock(fake_now);
    assert!(!slot.clear(), "empty slot: nothing to trim");
    drop(slot.get("a", || Counted::make(&live)).unwrap());
    assert!(slot.clear(), "loaded model: caller trims");
    assert_eq!(live.load(Ordering::SeqCst), 0);
    assert!(!slot.clear(), "second clear: nothing left");
}

#[test]
fn a_use_restarts_the_idle_time() {
    let live = Arc::new(AtomicUsize::new(0));
    let slot = Slot::with_clock(fake_now);
    drop(slot.get("a", || Counted::make(&live)).unwrap());
    advance(IDLE - 1);
    drop(slot.get("a", || Counted::make(&live)).unwrap());
    advance(IDLE - 1);
    assert!(!slot.unload_idle(timeout(IDLE)));
}

#[test]
fn an_in_flight_run_keeps_the_engine_and_the_next_get_reloads() {
    let live = Arc::new(AtomicUsize::new(0));
    let slot = Slot::with_clock(fake_now);
    let held = slot.get("a", || Counted::make(&live)).unwrap();
    advance(IDLE * 2);
    assert!(
        !slot.unload_idle(timeout(IDLE)),
        "a run still holds the engine"
    );
    drop(held);
    assert!(slot.unload_idle(timeout(IDLE)));
    assert_eq!(live.load(Ordering::SeqCst), 0);
    drop(slot.get("a", || Counted::make(&live)).unwrap());
    assert_eq!(live.load(Ordering::SeqCst), 1, "reloaded on demand");
}

#[test]
fn a_version_swap_frees_the_old_model_before_the_load() {
    let live = Arc::new(AtomicUsize::new(0));
    let slot = Slot::with_clock(fake_now);
    drop(slot.get("v1", || Counted::make(&live)).unwrap());
    let seen = slot.get("v2", || {
        assert_eq!(live.load(Ordering::SeqCst), 0, "old model is gone");
        Counted::make(&live)
    });
    assert!(seen.is_ok());
    assert_eq!(live.load(Ordering::SeqCst), 1);
}

static TICK_CLOCK: AtomicUsize = AtomicUsize::new(0);

fn tick_now() -> Instant {
    base() + Duration::from_secs(TICK_CLOCK.load(Ordering::SeqCst) as u64)
}

// Tests run in parallel, so each tick test owns its clock.
static POLICY_CLOCK: AtomicUsize = AtomicUsize::new(0);

fn policy_now() -> Instant {
    base() + Duration::from_secs(POLICY_CLOCK.load(Ordering::SeqCst) as u64)
}

static FAIL_CLOCK: AtomicUsize = AtomicUsize::new(0);

fn fail_now() -> Instant {
    base() + Duration::from_secs(FAIL_CLOCK.load(Ordering::SeqCst) as u64)
}

fn load_stub(_: &EnginePaths) -> Result<Arc<dyn NerEngine>, EngineError> {
    Ok(StubEngine::new(vec![]) as Arc<dyn NerEngine>)
}

pub(super) fn ready_manifest() -> Manifest {
    let mut lib = asset(1, "libort.so.1", "/ort.tgz", b"archive");
    lib.extract = Some(Extract {
        member: "pkg/lib/libort.so.1".into(),
        max_bytes: 1024,
        sha256: sha(b"lib"),
    });
    manifest(
        "7",
        vec![
            asset(1, "model.onnx", "/m", b"model"),
            asset(1, "tokenizer.json", "/t", b"tok"),
            lib,
        ],
    )
}

pub(super) fn install(dir: &std::path::Path) {
    let files = dir.join("ner/files");
    std::fs::create_dir_all(&files).unwrap();
    let list: [(&str, &[u8]); 3] = [
        ("model.onnx", b"model"),
        ("tokenizer.json", b"tok"),
        ("libort.so.1", b"lib"),
    ];
    for (name, bytes) in list {
        std::fs::write(files.join(name), bytes).unwrap();
    }
    let record = Installed {
        version: "7".into(),
        engine_api: 20,
        files: list
            .iter()
            .map(|(name, bytes)| InstalledFile {
                name: (*name).into(),
                size: bytes.len() as u64,
            })
            .collect(),
    };
    let json = serde_json::to_vec(&record).unwrap();
    std::fs::write(dir.join("ner/installed.json"), json).unwrap();
}

#[tokio::test]
async fn the_tick_unloads_through_the_manager_and_the_engine_comes_back() {
    let dir = temp_dir("idle-tick");
    install(&dir);
    let ner: NerManager = manager(&dir, 1, ready_manifest())
        .with_loader(load_stub)
        .with_clock(tick_now);
    let ner = Arc::new(ner);
    let first = ner.engine().expect("loads");
    TICK_CLOCK.store(IDLE as usize + 1, Ordering::SeqCst);
    assert!(
        !unload_tick(ner.clone(), timeout(IDLE)).await,
        "first is in flight"
    );
    drop(first);
    assert!(unload_tick(ner.clone(), timeout(IDLE)).await);
    assert!(ner.engine().is_ok(), "reloaded");
}

/// A policy source whose timeout the test changes between ticks. `None` is a failed read.
fn source(minutes: &Arc<AtomicUsize>) -> TimeoutSource {
    let minutes = minutes.clone();
    Arc::new(move || {
        let value = minutes.load(Ordering::SeqCst) as u64;
        Box::pin(async move { (value > 0).then(|| timeout(value * 60)) })
    })
}

#[tokio::test]
async fn policy_change_applies_next_tick() {
    let dir = temp_dir("idle-policy");
    install(&dir);
    let ner: NerManager = manager(&dir, 1, ready_manifest())
        .with_loader(load_stub)
        .with_clock(policy_now);
    let ner = Arc::new(ner);
    drop(ner.engine().expect("loads"));
    POLICY_CLOCK.store(2 * 60, Ordering::SeqCst);
    let minutes = Arc::new(AtomicUsize::new(15));
    let source = source(&minutes);
    assert!(!tick(ner.clone(), &source).await, "15 min: still loaded");
    minutes.store(1, Ordering::SeqCst);
    assert!(
        tick(ner.clone(), &source).await,
        "1 min: unloaded next tick"
    );
}

#[tokio::test]
async fn an_unreadable_policy_keeps_the_model() {
    let dir = temp_dir("idle-policy-fail");
    install(&dir);
    let ner: NerManager = manager(&dir, 1, ready_manifest())
        .with_loader(load_stub)
        .with_clock(fail_now);
    let ner = Arc::new(ner);
    drop(ner.engine().expect("loads"));
    FAIL_CLOCK.store(24 * 60 * 60, Ordering::SeqCst);
    let minutes = Arc::new(AtomicUsize::new(0));
    assert!(!tick(ner.clone(), &source(&minutes)).await, "read failed");
    minutes.store(1, Ordering::SeqCst);
    assert!(
        tick(ner, &source(&minutes)).await,
        "retry next tick unloads"
    );
}
