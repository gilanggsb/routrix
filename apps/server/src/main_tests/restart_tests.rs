use std::{
    io,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use axum::{Router, routing::get};
use server::{features::system::RestartController, shared::console_log::console_log};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::Notify,
};

use crate::serve_loop::{ServeParts, serve_until_stopped};

static EXEC_CALLS: AtomicUsize = AtomicUsize::new(0);

fn failing_exec() -> io::Error {
    EXEC_CALLS.fetch_add(1, Ordering::SeqCst);
    io::Error::new(io::ErrorKind::NotFound, "exec test failure")
}

async fn get_text(address: std::net::SocketAddr, path: &str) -> String {
    let mut stream = TcpStream::connect(address).await.unwrap();
    let request = format!("GET {path} HTTP/1.1\r\nhost: t\r\nconnection: close\r\n\r\n");
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut body = String::new();
    stream.read_to_string(&mut body).await.unwrap();
    body
}

#[tokio::test]
async fn in_flight_request_finishes_then_exec_failure_keeps_serving() {
    let listener = Arc::new(TcpListener::bind("127.0.0.1:0").await.unwrap());
    let address = listener.local_addr().unwrap();
    let controller = RestartController::new();
    let app = Router::new()
        .route(
            "/slow",
            get(|| async {
                tokio::time::sleep(Duration::from_millis(600)).await;
                "slow-done"
            }),
        )
        .route("/ping", get(|| async { "pong" }));
    let stop = Arc::new(Notify::new());
    let stop_for_signal = Arc::clone(&stop);
    let serve = tokio::spawn(serve_until_stopped(ServeParts {
        listener,
        active: Arc::default(),
        app,
        tracker: None,
        coordinator: None,
        worker: None,
        controller: Arc::clone(&controller),
        exec: failing_exec,
        stop_signal: move || {
            let stop = Arc::clone(&stop_for_signal);
            async move { stop.notified().await }
        },
    }));

    let slow = tokio::spawn(async move { get_text(address, "/slow").await });
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert!(controller.request());

    // The request that was running when the restart came still completes.
    assert!(slow.await.unwrap().contains("slow-done"));

    // exec fails: the error is logged, the restart can be asked again, and the
    // same socket still answers.
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while EXEC_CALLS.load(Ordering::SeqCst) == 0 {
        assert!(tokio::time::Instant::now() < deadline, "exec was not tried");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(
        console_log()
            .snapshot()
            .iter()
            .any(|entry| entry.message.contains("restart failed, still serving"))
    );
    let mut answered = false;
    for _ in 0..50 {
        if get_text(address, "/ping").await.contains("pong") {
            answered = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(answered, "server stopped answering after a failed exec");
    assert!(controller.request(), "pending flag was not cleared");

    // A stop signal still ends the loop cleanly.
    tokio::time::sleep(Duration::from_millis(200)).await;
    stop.notify_waiters();
    stop.notify_one();
    let ended = tokio::time::timeout(Duration::from_secs(12), serve).await;
    assert!(ended.is_ok(), "serve loop did not stop");
}
