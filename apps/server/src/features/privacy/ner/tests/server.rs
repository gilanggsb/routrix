//! A tiny local HTTP server and fixtures for the NER manager tests.
//! Nothing here touches the real network.

use std::{
    collections::HashMap,
    net::{IpAddr, Ipv4Addr},
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use ring::digest::{SHA256, digest};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};

use super::super::{
    NerManager, Status,
    download::hex,
    manifest::{Asset, Manifest},
};
use crate::shared::outbound::{OutboundClient, OutboundClientConfig, StaticDnsResolver};

pub(super) enum Route {
    /// Full body with a Content-Length.
    Body(Vec<u8>),
    /// Body with no Content-Length (ends when the connection closes).
    Streamed(Vec<u8>),
    /// `{PORT}` in the location is replaced with the server port.
    Redirect(String),
    /// Declares `declared` bytes, sends `sent`, then stalls.
    Stall { declared: usize, sent: Vec<u8> },
    /// Always answers with this status and no body.
    Status(u16),
    /// The first request declares the whole body but closes after `cut` bytes (later ones
    /// without `Range` get the whole body).
    /// A request with `Range` is answered as `on_range` says.
    Flaky {
        body: Vec<u8>,
        cut: usize,
        /// The short first answer is well formed: its Content-Length is `cut`.
        clean: bool,
        on_range: OnRange,
    },
}

#[derive(Clone, Copy)]
pub(super) enum OnRange {
    /// A correct `206`.
    Honor,
    /// A `200` with the whole body.
    Ignore,
    /// A `206` whose `Content-Range` starts at the wrong byte.
    Wrong,
}

pub(super) struct TestServer {
    pub port: u16,
    pub hits: Arc<Mutex<Vec<String>>>,
    /// The `Range` header value of each request that had one.
    pub ranges: Arc<Mutex<Vec<String>>>,
}

impl TestServer {
    pub async fn start(routes: HashMap<String, Route>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let hits = Arc::new(Mutex::new(Vec::new()));
        let routes = Arc::new(routes);
        let ranges = Arc::new(Mutex::new(Vec::new()));
        let seen = (hits.clone(), ranges.clone());
        tokio::spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                tokio::spawn(serve(socket, port, routes.clone(), seen.clone()));
            }
        });
        Self { port, hits, ranges }
    }

    pub fn hit_count(&self, path: &str) -> usize {
        self.hits
            .lock()
            .unwrap()
            .iter()
            .filter(|p| *p == path)
            .count()
    }
}

async fn serve(
    mut socket: tokio::net::TcpStream,
    port: u16,
    routes: Arc<HashMap<String, Route>>,
    seen: (Log, Log),
) {
    let mut buf = [0u8; 4096];
    let n = socket.read(&mut buf).await.unwrap_or(0);
    let request = String::from_utf8_lossy(&buf[..n]).into_owned();
    let path = request.split_whitespace().nth(1).unwrap_or("").to_owned();
    let range = request.lines().find_map(|l| {
        l.to_ascii_lowercase()
            .strip_prefix("range:")
            .map(|v| v.trim().to_owned())
    });
    seen.0.lock().unwrap().push(path.clone());
    if let Some(range) = &range {
        seen.1.lock().unwrap().push(range.clone());
    }
    let head = |status: &str, extra: &str| {
        format!("HTTP/1.1 {status}\r\n{extra}Connection: close\r\n\r\n")
    };
    match routes.get(&path) {
        None => {
            let _ = socket
                .write_all(head("404 Not Found", "Content-Length: 0\r\n").as_bytes())
                .await;
        }
        Some(Route::Body(body)) => {
            let h = head("200 OK", &format!("Content-Length: {}\r\n", body.len()));
            let _ = socket.write_all(h.as_bytes()).await;
            let _ = socket.write_all(body).await;
        }
        Some(Route::Streamed(body)) => {
            let _ = socket.write_all(head("200 OK", "").as_bytes()).await;
            let _ = socket.write_all(body).await;
        }
        Some(Route::Redirect(to)) => {
            let h = head(
                "302 Found",
                &format!(
                    "Location: {}\r\nContent-Length: 0\r\n",
                    to.replace("{PORT}", &port.to_string())
                ),
            );
            let _ = socket.write_all(h.as_bytes()).await;
        }
        Some(Route::Status(code)) => {
            let h = head(&format!("{code} Error"), "Content-Length: 0\r\n");
            let _ = socket.write_all(h.as_bytes()).await;
        }
        Some(Route::Flaky {
            body,
            cut,
            clean,
            on_range,
        }) => {
            let first = hits_for(&seen.0, &path) == 1;
            let cut = if first { *cut } else { body.len() };
            flaky(
                &mut socket,
                body,
                (cut, *clean),
                *on_range,
                range.as_deref(),
            )
            .await;
        }
        Some(Route::Stall { declared, sent }) => {
            let h = head("200 OK", &format!("Content-Length: {declared}\r\n"));
            let _ = socket.write_all(h.as_bytes()).await;
            let _ = socket.write_all(sent).await;
            let _ = socket.flush().await;
            tokio::time::sleep(Duration::from_secs(30)).await;
        }
    }
    let _ = socket.shutdown().await;
}

fn hits_for(hits: &Mutex<Vec<String>>, path: &str) -> usize {
    hits.lock().unwrap().iter().filter(|p| *p == path).count()
}

async fn flaky(
    socket: &mut tokio::net::TcpStream,
    body: &[u8],
    (cut, clean): (usize, bool),
    on_range: OnRange,
    range: Option<&str>,
) {
    let total = body.len();
    let declared = if clean { cut } else { total };
    let start: usize = range
        .and_then(|r| r.strip_prefix("bytes="))
        .and_then(|r| r.trim_end_matches('-').parse().ok())
        .unwrap_or(0);
    let reply = match (range, on_range) {
        (None, _) => {
            format!("HTTP/1.1 200 OK\r\nContent-Length: {declared}\r\nConnection: close\r\n\r\n")
        }
        (Some(_), OnRange::Ignore) => {
            format!("HTTP/1.1 200 OK\r\nContent-Length: {total}\r\nConnection: close\r\n\r\n")
        }
        (Some(_), mode) => {
            let shown = if matches!(mode, OnRange::Wrong) {
                start + 1
            } else {
                start
            };
            format!(
                "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\n\
                 Content-Range: bytes {shown}-{}/{total}\r\nConnection: close\r\n\r\n",
                total - start,
                total - 1
            )
        }
    };
    let _ = socket.write_all(reply.as_bytes()).await;
    let from = if matches!(on_range, OnRange::Ignore) {
        0
    } else {
        start
    };
    let end = if range.is_none() { cut } else { total };
    let _ = socket.write_all(&body[from.min(end)..end]).await;
}

pub(super) fn temp_dir(name: &str) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let root = std::fs::canonicalize(std::env::temp_dir())
        .unwrap()
        .join(format!(
            "routrix-ner-{name}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    root
}

pub(super) const HOSTS: [&str; 3] = ["huggingface.co", "cdn.huggingface.co", "evil.example"];

/// A client that resolves the pinned host names to the local server.
pub(super) fn client(port: u16) -> OutboundClient {
    let loopback = vec![IpAddr::V4(Ipv4Addr::LOCALHOST)];
    let resolver = StaticDnsResolver::new(
        HOSTS
            .iter()
            .map(|h| ((*h).to_owned(), loopback.clone()))
            .collect(),
    );
    OutboundClient::for_test_loopback_ports(
        Arc::new(resolver),
        OutboundClientConfig::default(),
        vec![port],
    )
}

pub(super) fn sha(bytes: &[u8]) -> String {
    hex(digest(&SHA256, bytes).as_ref())
}

pub(super) fn asset(port: u16, name: &str, path: &str, body: &[u8]) -> Asset {
    Asset {
        name: name.to_owned(),
        url: format!("http://huggingface.co:{port}{path}"),
        size: body.len() as u64,
        sha256: sha(body),
        extract: None,
        hosts: vec!["huggingface.co".to_owned()],
    }
}

pub(super) fn manifest(version: &str, assets: Vec<Asset>) -> Manifest {
    Manifest {
        version: version.to_owned(),
        engine_api: 20,
        assets,
    }
}

pub(super) fn manager(dir: &std::path::Path, port: u16, m: Manifest) -> NerManager {
    NerManager::with_manifest(Some(dir), client(port), Ok(m), true)
}

/// Waits (up to 10 s) until the status matches.
pub(super) async fn wait_for(manager: &NerManager, want: impl Fn(&Status) -> bool) -> Status {
    for _ in 0..200 {
        let status = manager.status();
        if want(&status) {
            return status;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("timed out, status {:?}", manager.status());
}

/// Shared request log the test server appends to.
type Log = Arc<Mutex<Vec<String>>>;
