//! NER manager tests against a local server. Plain http is allowed here only through the
//! test manifest path (`allow_http`); production always requires https.

mod archive_tests;
mod cached_tests;
mod detector_tests;
mod download_tests;
mod fallback_tests;
mod golden_tests;
mod idle_tests;
mod limit_tests;
mod preview_tests;
mod ruleset_tests;
mod runtime_tests;
mod server;
mod state_tests;
mod stub;

use std::collections::HashMap;

use super::{NerManager, StartError, Status, manifest::Extract, store::Store};
use archive_tests::tgz;
use server::{Route, TestServer, asset, client, manager, manifest, temp_dir, wait_for};

const MODEL: &[u8] = b"fake model bytes, small and local";
const TOKENIZER: &[u8] = b"{\"fake\":\"tokenizer\"}";

fn routes(pairs: Vec<(&str, Route)>) -> HashMap<String, Route> {
    pairs.into_iter().map(|(p, r)| (p.to_owned(), r)).collect()
}

fn failed_reason(status: Status) -> String {
    match status {
        Status::Failed(reason) => reason,
        other => panic!("expected failed, got {other:?}"),
    }
}

fn tmp_is_empty(dir: &std::path::Path) -> bool {
    !dir.join("ner/tmp").exists()
}

#[tokio::test]
async fn ok_path_downloads_verifies_extracts_and_installs() {
    let archive = tgz(&[("pkg/lib/libort.so.1", b'0', b"ORT-LIBRARY")]);
    let server = TestServer::start(routes(vec![
        // The model redirects to a subdomain of an allowed host.
        (
            "/model",
            Route::Redirect("http://cdn.huggingface.co:{PORT}/blob".into()),
        ),
        ("/tok", Route::Body(TOKENIZER.to_vec())),
        ("/ort.tgz", Route::Body(archive.clone())),
        ("/blob", Route::Body(MODEL.to_vec())),
    ]))
    .await;
    let port = server.port;
    let mut lib = asset(port, "libort.so.1", "/ort.tgz", &archive);
    lib.extract = Some(Extract {
        member: "pkg/lib/libort.so.1".into(),
        max_bytes: 1024,
        sha256: String::new(),
    });
    let dir = temp_dir("ok");
    let ner = manager(
        &dir,
        port,
        manifest(
            "1",
            vec![
                asset(port, "model.onnx", "/model", MODEL),
                asset(port, "tokenizer.json", "/tok", TOKENIZER),
                lib,
            ],
        ),
    );
    assert_eq!(ner.status(), Status::NotInstalled);
    ner.start().unwrap();
    assert_eq!(ner.start(), Err(StartError::Busy));
    wait_for(&ner, |s| *s == Status::Ready).await;
    let store = Store::new(&dir);
    assert_eq!(std::fs::read(store.file("model.onnx")).unwrap(), MODEL);
    assert_eq!(
        std::fs::read(store.file("tokenizer.json")).unwrap(),
        TOKENIZER
    );
    assert_eq!(
        std::fs::read(store.file("libort.so.1")).unwrap(),
        b"ORT-LIBRARY"
    );
    assert!(tmp_is_empty(&dir));
    assert_eq!(ner.ready_file("model.onnx"), Some(store.file("model.onnx")));
    let body = ner.status_json();
    assert_eq!(body["state"], "ready");
    assert_eq!(body["installedVersion"], "1");
    assert_eq!(ner.start(), Err(StartError::AlreadyInstalled));
    ner.delete();
    assert_eq!(ner.status(), Status::NotInstalled);
    assert!(!dir.join("ner/files").exists());
}

#[tokio::test]
async fn wrong_hash_fails_and_leaves_no_file() {
    let wrong = vec![b'x'; MODEL.len()];
    let server = TestServer::start(routes(vec![("/model", Route::Body(wrong))])).await;
    let dir = temp_dir("hash");
    let ner = manager(
        &dir,
        server.port,
        manifest("1", vec![asset(server.port, "model.onnx", "/model", MODEL)]),
    );
    ner.start().unwrap();
    let reason = failed_reason(wait_for(&ner, |s| matches!(s, Status::Failed(_))).await);
    assert!(reason.contains("checksum"), "{reason}");
    assert!(tmp_is_empty(&dir));
    assert!(!dir.join("ner/files").exists());
    assert_eq!(ner.status_json()["state"], "failed");
    // A new try is allowed after a failure.
    assert!(ner.start().is_ok());
}

#[tokio::test]
async fn too_large_body_is_cut_off_and_removed() {
    let server = TestServer::start(routes(vec![
        ("/stream", Route::Streamed(vec![b'a'; 4096])),
        ("/declared", Route::Body(vec![b'a'; 4096])),
    ]))
    .await;
    for path in ["/stream", "/declared"] {
        let dir = temp_dir("large");
        let small = asset(server.port, "model.onnx", path, &[b'a'; 100]);
        let ner = manager(&dir, server.port, manifest("1", vec![small]));
        ner.start().unwrap();
        let reason = failed_reason(wait_for(&ner, |s| matches!(s, Status::Failed(_))).await);
        assert!(reason.contains("larger than expected"), "{path}: {reason}");
        assert!(tmp_is_empty(&dir));
        assert!(!dir.join("ner/files").exists());
    }
}

#[tokio::test]
async fn short_body_fails_as_incomplete() {
    let server =
        TestServer::start(routes(vec![("/model", Route::Body(MODEL[..5].to_vec()))])).await;
    let dir = temp_dir("short");
    let mut ner = manager(
        &dir,
        server.port,
        manifest("1", vec![asset(server.port, "model.onnx", "/model", MODEL)]),
    );
    ner.backoff = vec![std::time::Duration::from_millis(10); 3];
    ner.start().unwrap();
    let reason = failed_reason(wait_for(&ner, |s| matches!(s, Status::Failed(_))).await);
    assert!(reason.contains("ended early"), "{reason}");
    assert!(tmp_is_empty(&dir));
}

#[tokio::test]
async fn cancel_stops_the_download_and_cleans_up() {
    let server = TestServer::start(routes(vec![(
        "/model",
        Route::Stall {
            declared: MODEL.len(),
            sent: MODEL[..10].to_vec(),
        },
    )]))
    .await;
    let dir = temp_dir("cancel");
    let ner = manager(
        &dir,
        server.port,
        manifest("1", vec![asset(server.port, "model.onnx", "/model", MODEL)]),
    );
    ner.start().unwrap();
    wait_for(
        &ner,
        |s| matches!(s, Status::Downloading { bytes, .. } if *bytes > 0),
    )
    .await;
    ner.delete();
    wait_for(&ner, |s| *s == Status::NotInstalled).await;
    // The job removes its temp dir just after it sets the status.
    for _ in 0..100 {
        if tmp_is_empty(&dir) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert!(tmp_is_empty(&dir));
    assert!(!dir.join("ner/files").exists());
}

#[tokio::test]
async fn redirect_to_another_host_is_refused() {
    let server = TestServer::start(routes(vec![
        (
            "/model",
            Route::Redirect("http://evil.example:{PORT}/steal".into()),
        ),
        ("/steal", Route::Body(MODEL.to_vec())),
    ]))
    .await;
    let dir = temp_dir("redirect");
    let ner = manager(
        &dir,
        server.port,
        manifest("1", vec![asset(server.port, "model.onnx", "/model", MODEL)]),
    );
    ner.start().unwrap();
    let reason = failed_reason(wait_for(&ner, |s| matches!(s, Status::Failed(_))).await);
    assert!(reason.contains("not allowed"), "{reason}");
    assert_eq!(server.hit_count("/model"), 1);
    assert_eq!(
        server.hit_count("/steal"),
        0,
        "the redirect target was fetched"
    );
    assert!(!dir.join("ner/files").exists());
}

#[tokio::test]
async fn a_manifest_url_with_plain_http_or_a_foreign_host_never_connects() {
    let server = TestServer::start(routes(vec![("/model", Route::Body(MODEL.to_vec()))])).await;
    let dir = temp_dir("pinned");
    let mut foreign = asset(server.port, "model.onnx", "/model", MODEL);
    foreign.url = format!("http://evil.example:{}/model", server.port);
    // Production flag: plain http is refused even for an allowed host.
    let strict = NerManager::with_manifest(
        Some(&dir),
        client(server.port),
        Ok(manifest(
            "1",
            vec![asset(server.port, "model.onnx", "/model", MODEL)],
        )),
        false,
    );
    strict.start().unwrap();
    wait_for(&strict, |s| matches!(s, Status::Failed(_))).await;
    let lax = manager(&dir, server.port, manifest("1", vec![foreign]));
    lax.start().unwrap();
    wait_for(&lax, |s| matches!(s, Status::Failed(_))).await;
    assert_eq!(server.hit_count("/model"), 0);
}
