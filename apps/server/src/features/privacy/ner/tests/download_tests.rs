//! Retry and resume of one download, against the local test server.

use std::time::Duration;

use super::{
    MODEL, NerManager, Status, failed_reason, routes,
    server::{OnRange, Route, TestServer, asset, manager, manifest, temp_dir, wait_for},
    tmp_is_empty,
};

fn body() -> Vec<u8> {
    (0..=199u8).collect()
}

fn fast(ner: &mut NerManager) {
    ner.backoff = vec![Duration::from_millis(10); 3];
}

fn flaky(on_range: OnRange) -> Route {
    Route::Flaky {
        body: body(),
        cut: 80,
        clean: false,
        on_range,
    }
}

/// Runs one download of `body()` from `/f` and returns the server and the final status.
async fn run(route: Route) -> (TestServer, NerManager, Status, std::path::PathBuf) {
    let server = TestServer::start(routes(vec![("/f", route)])).await;
    let dir = temp_dir("dl");
    let mut ner = manager(
        &dir,
        server.port,
        manifest("1", vec![asset(server.port, "model.onnx", "/f", &body())]),
    );
    fast(&mut ner);
    ner.start().unwrap();
    let status = wait_for(&ner, |s| matches!(s, Status::Ready | Status::Failed(_))).await;
    (server, ner, status, dir)
}

#[tokio::test]
async fn a_dropped_connection_resumes_with_range() {
    let (server, ner, status, dir) = run(flaky(OnRange::Honor)).await;
    assert_eq!(status, Status::Ready);
    assert_eq!(server.hit_count("/f"), 2);
    assert_eq!(*server.ranges.lock().unwrap(), vec!["bytes=80-".to_owned()]);
    let file = ner.ready_file("model.onnx").unwrap();
    assert_eq!(std::fs::read(file).unwrap(), body());
    assert!(tmp_is_empty(&dir));
}

#[tokio::test]
async fn a_clean_short_body_resumes_with_range() {
    let route = Route::Flaky {
        body: body(),
        cut: 80,
        clean: true,
        on_range: OnRange::Honor,
    };
    let (server, ner, status, dir) = run(route).await;
    assert_eq!(status, Status::Ready);
    assert_eq!(server.hit_count("/f"), 2);
    assert_eq!(*server.ranges.lock().unwrap(), vec!["bytes=80-".to_owned()]);
    let file = ner.ready_file("model.onnx").unwrap();
    assert_eq!(std::fs::read(file).unwrap(), body());
    assert!(tmp_is_empty(&dir));
}

#[tokio::test]
async fn a_server_that_ignores_range_restarts_from_zero() {
    let (server, ner, status, _dir) = run(flaky(OnRange::Ignore)).await;
    assert_eq!(status, Status::Ready);
    assert_eq!(server.hit_count("/f"), 2);
    assert_eq!(server.ranges.lock().unwrap().len(), 1);
    let file = ner.ready_file("model.onnx").unwrap();
    assert_eq!(std::fs::read(file).unwrap(), body());
}

#[tokio::test]
async fn a_wrong_content_range_restarts_from_zero() {
    let (server, ner, status, _dir) = run(flaky(OnRange::Wrong)).await;
    assert_eq!(status, Status::Ready);
    // First try, the bad resume, then a clean full request.
    assert_eq!(server.hit_count("/f"), 3);
    assert_eq!(server.ranges.lock().unwrap().len(), 1);
    let file = ner.ready_file("model.onnx").unwrap();
    assert_eq!(std::fs::read(file).unwrap(), body());
}

#[tokio::test]
async fn four_server_errors_fail_the_download() {
    let (server, _ner, status, dir) = run(Route::Status(503)).await;
    let reason = failed_reason(status);
    assert!(reason.contains("server"), "{reason}");
    assert_eq!(server.hit_count("/f"), 4);
    assert!(!dir.join("ner/files").exists());
}

#[tokio::test]
async fn a_404_is_not_retried() {
    let (server, _ner, status, _dir) = run(Route::Status(404)).await;
    failed_reason(status);
    assert_eq!(server.hit_count("/f"), 1);
}

#[tokio::test]
async fn cancel_during_the_pause_returns_to_rest() {
    let server = TestServer::start(routes(vec![("/f", Route::Status(503))])).await;
    let dir = temp_dir("dl-cancel");
    let mut ner = manager(
        &dir,
        server.port,
        manifest("1", vec![asset(server.port, "model.onnx", "/f", MODEL)]),
    );
    ner.backoff = vec![Duration::from_secs(60); 3];
    ner.start().unwrap();
    for _ in 0..100 {
        if server.hit_count("/f") == 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    ner.delete();
    wait_for(&ner, |s| *s == Status::NotInstalled).await;
    assert_eq!(server.hit_count("/f"), 1);
}
