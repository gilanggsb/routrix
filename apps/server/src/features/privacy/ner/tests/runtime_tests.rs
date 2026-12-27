//! The engine slot of the NER manager: hash check before load, one load, failures remembered.

use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use ner_engine::{EngineError, EnginePaths, NerEngine};

use super::{
    server::{asset, manager, manifest, sha, temp_dir},
    stub::StubEngine,
};
use crate::features::privacy::ner::{
    NerManager, Status,
    config::NerConfig,
    detector::{EngineSource, SourceError},
    manifest::{Extract, Manifest},
    store::{Installed, InstalledFile},
};

const MODEL: &[u8] = b"model bytes";
const TOKENIZER: &[u8] = b"tokenizer bytes";
const LIB: &[u8] = b"library bytes";

fn manifest_with_lib() -> Manifest {
    let mut lib = asset(1, "libort.so.1", "/ort.tgz", b"archive");
    lib.extract = Some(Extract {
        member: "pkg/lib/libort.so.1".into(),
        max_bytes: 1024,
        sha256: sha(LIB),
    });
    manifest(
        "7",
        vec![
            asset(1, "model.onnx", "/m", MODEL),
            asset(1, "tokenizer.json", "/t", TOKENIZER),
            lib,
        ],
    )
}

/// An install that looks finished: the files and the record, as `promote` writes them.
fn install(dir: &std::path::Path, lib: &[u8]) {
    let files = dir.join("ner/files");
    std::fs::create_dir_all(&files).unwrap();
    let list = [
        ("model.onnx", MODEL),
        ("tokenizer.json", TOKENIZER),
        ("libort.so.1", lib),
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
    std::fs::write(
        dir.join("ner/installed.json"),
        serde_json::to_vec(&record).unwrap(),
    )
    .unwrap();
}

fn ready_manager(
    name: &str,
    lib: &[u8],
    loader: super::super::runtime::LoadFn,
) -> (NerManager, std::path::PathBuf) {
    let dir = temp_dir(name);
    install(&dir, lib);
    let ner = manager(&dir, 1, manifest_with_lib()).with_loader(loader);
    assert_eq!(ner.status(), Status::Ready);
    (ner, dir)
}

static OK_LOADS: AtomicUsize = AtomicUsize::new(0);

fn load_ok(paths: &EnginePaths) -> Result<Arc<dyn NerEngine>, EngineError> {
    OK_LOADS.fetch_add(1, Ordering::SeqCst);
    assert!(paths.ort_lib.ends_with("ner/files/libort.so.1"));
    assert!(paths.model.ends_with("ner/files/model.onnx"));
    assert!(paths.tokenizer.ends_with("ner/files/tokenizer.json"));
    Ok(StubEngine::new(vec![]) as Arc<dyn NerEngine>)
}

#[tokio::test]
async fn loads_once_after_the_hashes_match_and_shares_the_engine() {
    let (ner, _dir) = ready_manager("rt-ok", LIB, load_ok);
    let first = ner.engine().expect("loads");
    let second = ner.engine().expect("cached");
    assert!(Arc::ptr_eq(&first, &second));
    assert_eq!(OK_LOADS.load(Ordering::SeqCst), 1);
}

static TAMPERED_LOADS: AtomicUsize = AtomicUsize::new(0);

fn load_counting(_: &EnginePaths) -> Result<Arc<dyn NerEngine>, EngineError> {
    TAMPERED_LOADS.fetch_add(1, Ordering::SeqCst);
    Err(EngineError::Load("boom".into()))
}

#[tokio::test]
async fn a_changed_library_is_never_loaded() {
    let (ner, _dir) = ready_manager("rt-tamper", b"evil library", load_counting);
    assert_eq!(ner.engine().err(), Some(SourceError::LoadFailed));
    assert_eq!(TAMPERED_LOADS.load(Ordering::SeqCst), 0);
}

static FAILING_LOADS: AtomicUsize = AtomicUsize::new(0);

fn load_failing(_: &EnginePaths) -> Result<Arc<dyn NerEngine>, EngineError> {
    FAILING_LOADS.fetch_add(1, Ordering::SeqCst);
    Err(EngineError::Load("boom".into()))
}

#[tokio::test]
async fn a_failed_load_is_remembered_and_not_retried_at_once() {
    let (ner, _dir) = ready_manager("rt-fail", LIB, load_failing);
    for _ in 0..3 {
        assert_eq!(ner.engine().err(), Some(SourceError::LoadFailed));
    }
    assert_eq!(FAILING_LOADS.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn detector_needs_ner_on_and_a_ready_model() {
    let on = NerConfig {
        enabled: true,
        ..NerConfig::default()
    };
    let dir = temp_dir("rt-detector");
    let ner = Arc::new(manager(&dir, 1, manifest_with_lib()));
    assert_eq!(ner.ready_key(), None);
    assert!(ner.detector(&on).is_none(), "not installed");
    install(&dir, LIB);
    let ready = Arc::new(manager(&dir, 1, manifest_with_lib()));
    assert_eq!(ready.ready_key().as_deref(), Some("7/20"));
    assert!(ready.detector(&NerConfig::default()).is_none(), "NER off");
    let detector = ready.detector(&on).expect("on and ready");
    assert!(detector.is_fallible());
    assert_eq!(detector.version_part(), b"ner:7/20");
}

#[tokio::test]
async fn an_older_install_is_not_ready_and_remove_makes_the_engine_unavailable() {
    let dir = temp_dir("rt-old");
    install(&dir, LIB);
    let mut newer = manifest_with_lib();
    newer.version = "8".into();
    let old = manager(&dir, 1, newer);
    assert_eq!(old.status(), Status::UpdateAvailable);
    assert_eq!(old.ready_key(), None);
    assert_eq!(old.engine().err(), Some(SourceError::Unavailable));

    let (ner, _dir) = ready_manager("rt-remove", LIB, load_ok);
    ner.delete();
    assert_eq!(ner.ready_key(), None);
    assert_eq!(ner.engine().err(), Some(SourceError::Unavailable));
}

fn load_stub(_: &EnginePaths) -> Result<Arc<dyn NerEngine>, EngineError> {
    Ok(StubEngine::new(vec![]) as Arc<dyn NerEngine>)
}

fn set_mtime(path: &std::path::Path, secs: u64) {
    let time = std::time::UNIX_EPOCH + std::time::Duration::from_secs(secs);
    let file = std::fs::OpenOptions::new().write(true).open(path).unwrap();
    file.set_modified(time).unwrap();
}

#[tokio::test]
async fn a_reload_skips_the_hash_of_files_that_did_not_change() {
    let (ner, dir) = ready_manager("rt-memo", LIB, load_stub);
    let model = dir.join("ner/files/model.onnx");
    ner.engine().expect("loads");
    assert_eq!(ner.engine.hash_count(), 3);
    assert!(ner.engine.unload_idle(std::time::Duration::ZERO));
    ner.engine().expect("reloads");
    assert_eq!(ner.engine.hash_count(), 3, "no hash on the reload");

    // Same size, other mtime: hashed again, and the same bytes still pass.
    set_mtime(&model, 1_000);
    assert!(ner.engine.unload_idle(std::time::Duration::ZERO));
    ner.engine().expect("reloads");
    assert_eq!(ner.engine.hash_count(), 4);

    // Other bytes and another mtime: refused as before.
    std::fs::write(&model, b"evil model!").unwrap();
    set_mtime(&model, 2_000);
    assert!(ner.engine.unload_idle(std::time::Duration::ZERO));
    assert_eq!(ner.engine().err(), Some(SourceError::LoadFailed));
    assert_eq!(ner.engine.hash_count(), 5);
}

#[tokio::test]
async fn a_changed_size_or_a_clear_hashes_again() {
    let (ner, dir) = ready_manager("rt-memo-size", LIB, load_stub);
    ner.engine().expect("loads");
    assert!(ner.engine.clear());
    ner.engine().expect("reloads");
    assert_eq!(ner.engine.hash_count(), 6, "clear forgets the memo");

    let tokenizer = dir.join("ner/files/tokenizer.json");
    let before = std::fs::metadata(&tokenizer).unwrap().modified().unwrap();
    std::fs::write(&tokenizer, b"tokenizer bytes+").unwrap();
    let file = std::fs::OpenOptions::new()
        .write(true)
        .open(&tokenizer)
        .unwrap();
    file.set_modified(before).unwrap();
    assert!(ner.engine.unload_idle(std::time::Duration::ZERO));
    assert_eq!(ner.engine().err(), Some(SourceError::LoadFailed));
}
