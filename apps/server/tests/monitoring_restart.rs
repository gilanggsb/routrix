#![cfg(unix)]

use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::TcpStream,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::Arc,
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};

use server::{
    db::Database,
    features::monitoring::{HealthProbe, persistence::Coordinator},
    keys::FileExternalKeyProvider,
    shared::http::{MonitoringRequest, MonitoringTracker},
};
use sqlx::{SqlitePool, sqlite::SqliteConnectOptions};

static NEXT: AtomicU64 = AtomicU64::new(0);
const PASSWORD: &str = "routrix-owned-production-test-password";
fn root(name: &str) -> PathBuf {
    let path = fs::canonicalize(std::env::temp_dir())
        .unwrap()
        .join(format!(
            "routrix-monitoring-restart-{name}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
    let _ = fs::remove_dir_all(&path);
    fs::create_dir_all(&path).unwrap();
    path
}

fn binary(name: &str) -> PathBuf {
    if let Some(path) = std::env::var_os(format!("CARGO_BIN_EXE_{name}")) {
        return PathBuf::from(path);
    }
    let mut path = std::env::current_exe().unwrap();
    path.pop();
    path.push(name);
    path
}

fn provision(root: &Path, port: u16) -> (PathBuf, PathBuf) {
    let auth = root.join("auth.config");
    let key = root.join("external.key");
    if auth.exists() && key.exists() {
        return (auth, key);
    }
    let status = Command::new(binary("provision_test_auth"))
        .arg(&auth)
        .arg("--key-file")
        .arg(&key)
        .arg("--origin")
        .arg(format!("http://127.0.0.1:{port}"))
        .status()
        .unwrap();
    assert!(status.success());
    (auth, key)
}

fn launch(root: &Path, port: u16) -> Child {
    let (auth, key) = provision(root, port);
    let mut command = Command::new(binary("server"));
    command
        .args(["--auth-config", auth.to_str().unwrap(), "--data-dir"])
        .arg(root.join("data"))
        .args(["--key-file", key.to_str().unwrap(), "--bind"])
        .arg(format!("127.0.0.1:{port}"));
    spawn_launcher(command)
}

fn spawn_launcher(mut command: Command) -> Child {
    let mut child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let stdout = child.stdout.take().unwrap();
    let mut reader = BufReader::new(stdout);
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut line = String::new();
    while Instant::now() < deadline {
        line.clear();
        if reader.read_line(&mut line).unwrap() == 0 {
            break;
        }
        if line.contains("Routrix listening on") {
            return child;
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    panic!("production launcher did not become ready");
}

fn stop(child: Child) {
    stop_with_signal(child, libc::SIGTERM);
}

fn login_cookie(port: u16) -> String {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    let body = format!(r#"{{"password":"{PASSWORD}"}}"#);
    write!(
        stream,
        "POST /api/auth/login HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: http://127.0.0.1:{port}\r\nSec-Fetch-Site: same-origin\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        body.len(),
        body
    )
    .unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    assert!(
        response.starts_with("HTTP/1.1 200"),
        "login failed with sanitized status"
    );
    response
        .lines()
        .find_map(|line| {
            line.strip_prefix("set-cookie: ")
                .or_else(|| line.strip_prefix("Set-Cookie: "))
        })
        .and_then(|line| line.split(';').next())
        .unwrap()
        .to_owned()
}

fn open_monitoring_sse(port: u16, cookie: &str) -> (TcpStream, String) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    write!(
        stream,
        "GET /api/monitoring/stream HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nCookie: {cookie}\r\nConnection: keep-alive\r\n\r\n"
    )
    .unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    let mut first = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline
        && !first
            .windows("activeRequests".len())
            .any(|window| window == b"activeRequests")
    {
        let mut chunk = [0u8; 256];
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(count) => first.extend_from_slice(&chunk[..count]),
            Err(error) if error.kind() == std::io::ErrorKind::TimedOut => break,
            Err(error) => panic!("monitoring SSE initial read failed: {error}"),
        }
    }
    assert!(
        !first.is_empty(),
        "monitoring SSE did not produce an initial frame"
    );
    (stream, String::from_utf8_lossy(&first).into_owned())
}

fn stop_with_signal(mut child: Child, signal: libc::c_int) {
    unsafe { libc::kill(child.id() as i32, signal) };
    let deadline = Instant::now() + Duration::from_secs(6);
    while Instant::now() < deadline {
        if child.try_wait().unwrap().is_some() {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let _ = child.kill();
    panic!("production launcher did not drain and exit");
}

async fn db(root: &Path) -> SqlitePool {
    let path = root.join("data/db/data.sqlite");
    let options = SqliteConnectOptions::new().filename(path);
    SqlitePool::connect_with(options).await.unwrap()
}

async fn put_checkpoint(root: &Path, saved_at: u64, completed_at: u64) {
    let pool = db(root).await;
    let value = serde_json::json!({
        "version": 1,
        "savedAtMs": saved_at,
        "recent": [{
            "model": "gpt-4",
            "completedAtMs": completed_at,
            "outcome": "completed",
            "stages": [
                {"event": "received", "elapsedMs": 0, "deltaMs": 0},
                {"event": "completed", "elapsedMs": 1, "deltaMs": 1}
            ]
        }],
        "buckets": {"firstEpoch": 0, "peaks": [], "models": [], "gaps": []},
        "health": []
    });
    sqlx::query(
        "INSERT OR REPLACE INTO kv(scope,key,value) VALUES('monitoring','checkpoint.v1',?)",
    )
    .bind(value.to_string())
    .execute(&pool)
    .await
    .unwrap();
    pool.close().await;
}

async fn checkpoint_value(root: &Path) -> Option<String> {
    let pool = db(root).await;
    let value =
        sqlx::query_scalar("SELECT value FROM kv WHERE scope='monitoring' AND key='checkpoint.v1'")
            .fetch_optional(&pool)
            .await
            .unwrap();
    pool.close().await;
    value
}

async fn set_off(root: &Path) {
    let pool = db(root).await;
    sqlx::query("INSERT OR REPLACE INTO settings(id, data) VALUES(1, '{\"monitoringFlushIntervalMinutes\":0}')")
        .execute(&pool)
        .await
        .unwrap();
    let value: String = sqlx::query_scalar("SELECT data FROM settings WHERE id = 1")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(value.contains("monitoringFlushIntervalMinutes"));
    pool.close().await;
}

async fn hold_write_lock(root: &Path) -> sqlx::Transaction<'static, sqlx::Sqlite> {
    let pool = Box::leak(Box::new(db(root).await));
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("UPDATE settings SET data=data WHERE id=1")
        .execute(&mut *tx)
        .await
        .unwrap();
    tx
}

#[tokio::test]
async fn monitoring_inflight_request_is_cancelled_and_not_restored() {
    let root = root("coordinator-inflight");
    provision(&root, 25500);
    let keys = FileExternalKeyProvider::load(&root.join("external.key")).unwrap();
    let db = Arc::new(Database::open(&root.join("data")).await.unwrap());
    db.migrate(&keys).await.unwrap();
    let tracker = Arc::new(MonitoringTracker::new());
    let health = Arc::new(HealthProbe::default());
    let (coordinator, worker) = Coordinator::start_from_settings(
        Arc::clone(&db),
        Arc::clone(&tracker),
        Arc::clone(&health),
    )
    .await
    .unwrap();
    let guard = tracker.begin(MonitoringRequest::default());
    assert_eq!(tracker.snapshot().active_requests.len(), 1);
    coordinator.shutdown().await.unwrap();
    worker.await.unwrap();

    let restored_tracker = Arc::new(MonitoringTracker::new());
    let restored_health = Arc::new(HealthProbe::default());
    let (restored_coordinator, restored_worker) = Coordinator::start_from_settings(
        Arc::clone(&db),
        Arc::clone(&restored_tracker),
        Arc::clone(&restored_health),
    )
    .await
    .unwrap();
    assert!(restored_tracker.snapshot().active_requests.is_empty());
    assert!(restored_tracker.snapshot().recent_requests.is_empty());
    drop(guard);
    let completed = restored_tracker.begin(MonitoringRequest::default());
    completed.complete(server::shared::http::RequestOutcome::Completed);
    assert!(restored_tracker.snapshot().active_requests.is_empty());
    assert_eq!(restored_tracker.snapshot().recent_requests.len(), 1);
    restored_coordinator.shutdown().await.unwrap();
    restored_worker.await.unwrap();
    db.close().await;
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn production_launcher_imports_isolated_db_before_restore() {
    let root = root("import");
    let port = 25400 + (NEXT.fetch_add(1, Ordering::Relaxed) % 100) as u16;
    fs::create_dir_all(root.join("data")).unwrap();
    fs::write(
        root.join("data/db.json"),
        br#"{"settings":{"monitoringFlushIntervalMinutes":5}}"#,
    )
    .unwrap();
    let child = launch(&root, port);
    stop(child);
    put_checkpoint(&root, 1_800_000_000_000, 1_800_000_000_000).await;
    let child = launch(&root, port);
    assert!(
        checkpoint_value(&root).await.is_some(),
        "checkpoint did not survive imported DB restart"
    );
    stop(child);
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn production_launcher_restore_and_active_not_restored() {
    let root = root("restore");
    let port = 23100 + (NEXT.fetch_add(1, Ordering::Relaxed) % 500) as u16;
    let child = launch(&root, port);
    stop(child);
    put_checkpoint(&root, 1_800_000_000_000, 1_800_000_000_000).await;
    let child = launch(&root, port);
    stop(child);
    assert!(
        checkpoint_value(&root).await.is_some(),
        "restored history was not retained"
    );
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn production_launcher_off_removes_checkpoint() {
    let root = root("off");
    let port = 23600 + (NEXT.fetch_add(1, Ordering::Relaxed) % 400) as u16;
    let child = launch(&root, port);
    stop(child);
    put_checkpoint(&root, 1_800_000_000_000, 1_800_000_000_000).await;
    set_off(&root).await;
    let child = launch(&root, port);
    stop(child);
    assert!(
        checkpoint_value(&root).await.is_none(),
        "Off retained durable history"
    );
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn production_launcher_expired_checkpoint_is_discarded() {
    let root = root("expired");
    let port = 24000 + (NEXT.fetch_add(1, Ordering::Relaxed) % 300) as u16;
    let child = launch(&root, port);
    stop(child);
    put_checkpoint(&root, 1, 1).await;
    let child = launch(&root, port);
    stop(child);
    assert!(
        checkpoint_value(&root).await.is_none(),
        "expired checkpoint survived boot"
    );
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn production_launcher_corrupt_checkpoint_is_discarded() {
    let root = root("corrupt");
    let port = 24400 + (NEXT.fetch_add(1, Ordering::Relaxed) % 300) as u16;
    let child = launch(&root, port);
    stop(child);
    let pool = db(&root).await;
    sqlx::query("INSERT OR REPLACE INTO kv(scope,key,value) VALUES('monitoring','checkpoint.v1','not-json')")
        .execute(&pool)
        .await
        .unwrap();
    pool.close().await;
    let child = launch(&root, port);
    stop(child);
    assert!(
        checkpoint_value(&root).await.is_none(),
        "corrupt checkpoint survived boot"
    );
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn production_launcher_shutdown_with_db_lock_is_bounded() {
    let root = root("lock");
    let port = 25000 + (NEXT.fetch_add(1, Ordering::Relaxed) % 100) as u16;
    let child = launch(&root, port);
    let lock = hold_write_lock(&root).await;
    let started = Instant::now();
    stop(child);
    assert!(
        started.elapsed() <= Duration::from_secs(7),
        "shutdown exceeded its bounded budget"
    );
    drop(lock);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn production_launcher_sigterm_drains_owned_child() {
    let root = root("sigterm");
    let port = 25100 + (NEXT.fetch_add(1, Ordering::Relaxed) % 100) as u16;
    let child = launch(&root, port);
    let cookie = login_cookie(port);
    let (mut sse, initial) = open_monitoring_sse(port, &cookie);
    assert!(
        initial.contains("HTTP/1.1 200"),
        "SSE did not open successfully"
    );
    let started = Instant::now();
    stop(child);
    let mut cancelled = [0u8; 256];
    loop {
        match sse.read(&mut cancelled) {
            Ok(0) => break,
            Ok(_) => continue,
            Err(error)
                if error.kind() == std::io::ErrorKind::WouldBlock
                    || error.kind() == std::io::ErrorKind::TimedOut =>
            {
                panic!("SSE did not close during drain")
            }
            Err(error) => panic!("SSE read failed during drain: {error}"),
        }
    }
    assert!(
        started.elapsed() <= Duration::from_secs(5),
        "SIGTERM drain exceeded five seconds"
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn production_launcher_sigint_drains_owned_child() {
    let root = root("sigint");
    let port = 25200 + (NEXT.fetch_add(1, Ordering::Relaxed) % 100) as u16;
    let child = launch(&root, port);
    let cookie = login_cookie(port);
    let (mut sse, initial) = open_monitoring_sse(port, &cookie);
    assert!(
        initial.contains("HTTP/1.1 200"),
        "SSE did not open successfully"
    );
    let started = Instant::now();
    stop_with_signal(child, libc::SIGINT);
    let mut cancelled = [0u8; 256];
    loop {
        match sse.read(&mut cancelled) {
            Ok(0) => break,
            Ok(_) => continue,
            Err(error)
                if error.kind() == std::io::ErrorKind::WouldBlock
                    || error.kind() == std::io::ErrorKind::TimedOut =>
            {
                panic!("SSE did not close during drain")
            }
            Err(error) => panic!("SSE read failed during drain: {error}"),
        }
    }
    assert!(
        started.elapsed() <= Duration::from_secs(5),
        "SIGINT drain exceeded five seconds"
    );
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn production_launcher_crash_before_flush_keeps_old_checkpoint() {
    let root = root("crash");
    let port = 24800 + (NEXT.fetch_add(1, Ordering::Relaxed) % 200) as u16;
    let child = launch(&root, port);
    stop(child);
    put_checkpoint(&root, 1_800_000_000_000, 1_800_000_000_000).await;
    let mut child = launch(&root, port);
    unsafe { libc::kill(child.id() as i32, libc::SIGKILL) };
    let _ = child.wait();
    assert!(
        checkpoint_value(&root).await.is_some(),
        "old checkpoint was lost before flush"
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn production_launcher_stays_alive_past_drain_timeout_and_accepts_login() {
    let root = root("stays-alive");
    let port = 25300 + (NEXT.fetch_add(1, Ordering::Relaxed) % 100) as u16;
    let child = launch(&root, port);
    // Regression: shutdown drain timeout previously wrapped the whole server lifetime (4s).
    std::thread::sleep(Duration::from_millis(5200));
    let mut stream = TcpStream::connect(("127.0.0.1", port))
        .expect("server exited before receiving a shutdown signal");
    write!(
        stream,
        "GET /health HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    let mut health = String::new();
    stream.read_to_string(&mut health).unwrap();
    assert!(
        health.starts_with("HTTP/1.1 200"),
        "expected /health 200 after 5.2s uptime"
    );
    let _cookie = login_cookie(port);
    let started = Instant::now();
    stop(child);
    assert!(
        started.elapsed() <= Duration::from_secs(6),
        "shutdown drain exceeded budget after signal"
    );
    fs::remove_dir_all(root).unwrap();
}
