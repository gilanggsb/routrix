//! Restart, update and availability states of the NER manager.

use std::collections::HashMap;

use super::{
    super::{NerManager, StartError, Status, store::Store},
    server::{Route, TestServer, asset, client, manager, manifest, temp_dir, wait_for},
};

const MODEL: &[u8] = b"fake model bytes, small and local";

fn routes(pairs: Vec<(&str, Route)>) -> HashMap<String, Route> {
    pairs.into_iter().map(|(p, r)| (p.to_owned(), r)).collect()
}

#[tokio::test]
async fn restart_with_partial_files_is_not_installed_and_cleaned() {
    let dir = temp_dir("partial");
    let ner_dir = dir.join("ner");
    std::fs::create_dir_all(ner_dir.join("tmp")).unwrap();
    std::fs::create_dir_all(ner_dir.join("files")).unwrap();
    std::fs::write(ner_dir.join("tmp/model.onnx.part"), b"half").unwrap();
    std::fs::write(ner_dir.join("files/model.onnx"), b"orphan, no record").unwrap();
    let server = TestServer::start(HashMap::new()).await;
    let ner = manager(
        &dir,
        server.port,
        manifest("1", vec![asset(server.port, "model.onnx", "/model", MODEL)]),
    );
    assert_eq!(ner.status(), Status::NotInstalled);
    assert!(!ner_dir.join("tmp").exists());
    assert!(!ner_dir.join("files").exists());
}

#[tokio::test]
async fn new_manifest_version_shows_update_available_and_reinstalls() {
    let server = TestServer::start(routes(vec![("/model", Route::Body(MODEL.to_vec()))])).await;
    let dir = temp_dir("update");
    let assets = || vec![asset(server.port, "model.onnx", "/model", MODEL)];
    let first = manager(&dir, server.port, manifest("1", assets()));
    first.start().unwrap();
    wait_for(&first, |s| *s == Status::Ready).await;
    drop(first);
    // Same files, same version: still ready after a restart.
    let same = manager(&dir, server.port, manifest("1", assets()));
    assert_eq!(same.status(), Status::Ready);
    drop(same);
    let next = manager(&dir, server.port, manifest("2", assets()));
    assert_eq!(next.status(), Status::UpdateAvailable);
    assert_eq!(next.status_json()["state"], "update_available");
    assert_eq!(next.status_json()["installedVersion"], "1");
    assert_eq!(next.ready_file("model.onnx"), None);
    next.start().unwrap();
    wait_for(&next, |s| *s == Status::Ready).await;
    assert_eq!(next.status_json()["installedVersion"], "2");
}

#[tokio::test]
async fn a_lost_file_after_install_means_not_installed() {
    let server = TestServer::start(routes(vec![("/model", Route::Body(MODEL.to_vec()))])).await;
    let dir = temp_dir("lost");
    let ner = manager(
        &dir,
        server.port,
        manifest("1", vec![asset(server.port, "model.onnx", "/model", MODEL)]),
    );
    ner.start().unwrap();
    wait_for(&ner, |s| *s == Status::Ready).await;
    std::fs::write(Store::new(&dir).file("model.onnx"), b"truncated").unwrap();
    let again = manager(
        &dir,
        server.port,
        manifest("1", vec![asset(server.port, "model.onnx", "/model", MODEL)]),
    );
    assert_eq!(again.status(), Status::NotInstalled);
}

#[tokio::test]
async fn unavailable_without_data_dir_or_platform_entry() {
    let server = TestServer::start(HashMap::new()).await;
    let no_dir =
        NerManager::with_manifest(None, client(server.port), Ok(manifest("1", vec![])), false);
    assert_eq!(no_dir.status_json()["state"], "unavailable");
    assert!(matches!(no_dir.start(), Err(StartError::Unavailable(_))));
    let dir = temp_dir("platform");
    let no_platform = NerManager::with_manifest(
        Some(&dir),
        client(server.port),
        Err("No ONNX Runtime build is pinned for plan9 mips.".into()),
        false,
    );
    let body = no_platform.status_json();
    assert_eq!(body["state"], "unavailable");
    assert!(body["reason"].as_str().unwrap().contains("plan9"));
    assert!(matches!(
        no_platform.start(),
        Err(StartError::Unavailable(_))
    ));
}

#[test]
fn builtin_manifest_pins_every_platform() {
    for platform in ["osx-arm64", "linux-x64", "linux-aarch64"] {
        let m = super::super::manifest::Manifest::for_platform(platform).unwrap();
        assert_eq!(m.assets.len(), 3);
        for a in &m.assets {
            assert!(a.url.starts_with("https://"), "{}", a.url);
            assert_eq!(a.sha256.len(), 64);
            assert!(a.sha256.bytes().all(|b| b.is_ascii_hexdigit()));
            assert!(a.size > 0 && !a.hosts.is_empty());
        }
        assert!(
            m.assets[0]
                .url
                .contains("5401231a6168725c3e8c7255a8992d6160db4f3d")
        );
        assert!(m.assets[2].extract.is_some());
    }
    assert!(super::super::manifest::Manifest::for_platform("windows-x64").is_none());
}
