use std::{
    fs,
    net::{IpAddr, Ipv4Addr, SocketAddr},
    path::PathBuf,
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicU64, Ordering},
    },
};

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{
        Method, Request,
        header::{CONTENT_TYPE, COOKIE, ORIGIN, SET_COOKIE},
    },
    response::Response,
};
use ring::rand::SystemRandom;
use serde_json::Value;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};
use tower::ServiceExt;

use crate::{
    api::{
        DASHBOARD_AUTH_HEADER, DashboardAuthVerifier, ManualClock, ProductionState,
        production_router_from_state, production_router_with_mock_peer,
        production_router_with_outbound, production_router_with_outbound_and_limiter_for_test,
    },
    auth::{AuthConfig, CookieTransport, MIN_PBKDF2_ITERATIONS, MIN_SESSION_LIFETIME_SECS},
    db::Database,
    keys::{ExternalKeyProvider, InMemoryKeyProvider},
    outbound::{OutboundClient, OutboundClientConfig, StaticDnsResolver},
    shared::http::production_state_with_outbound,
    shared::http::{ApiState, CSRF_HEADER, MAX_BODY_BYTES, SEC_FETCH_SITE, router_with_state},
    stream::StreamLimits,
};

pub(super) const TOKEN: &str = "dashboard-synthetic-token";
pub(super) const ORIGIN_VALUE: &str = "http://localhost:20127";
pub(super) const PASSWORD: &str = "synthetic-password";
pub(super) const CLI_TOKEN: &str = "synthetic-cli-token";

pub(super) fn temp_test_dir(prefix: &str) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let root = fs::canonicalize(std::env::temp_dir())
        .unwrap()
        .join(format!(
            "routrix-{prefix}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
    let _ = fs::remove_dir_all(&root);
    root
}

pub(super) fn auth_config(mode: CookieTransport) -> AuthConfig {
    auth_config_with_lifetime(mode, MIN_SESSION_LIFETIME_SECS)
}

fn auth_config_with_lifetime(mode: CookieTransport, session_secs: u64) -> AuthConfig {
    let path = temp_test_dir("api-auth");
    let origin = match mode {
        CookieTransport::LoopbackHttp => ORIGIN_VALUE,
        CookieTransport::Https => "https://localhost:20127",
    };
    AuthConfig::provision(
        &path,
        PASSWORD.as_bytes(),
        CLI_TOKEN.as_bytes(),
        mode,
        origin,
        MIN_PBKDF2_ITERATIONS,
        session_secs,
        &SystemRandom::new(),
    )
    .unwrap();
    let config = AuthConfig::load(&path).unwrap();
    fs::remove_file(path).unwrap();
    config
}

pub(super) fn production_test_router(
    config: AuthConfig,
    clock: Arc<ManualClock>,
    peer: &str,
) -> Router {
    production_router_with_mock_peer(Some(config), clock, peer.parse().unwrap())
}

pub(super) fn production_request(method: Method, uri: &str, body: &str) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(uri)
        .header(CONTENT_TYPE, "application/json")
        .header(ORIGIN, ORIGIN_VALUE)
        .header(SEC_FETCH_SITE, "same-origin")
        .body(Body::from(body.to_owned()))
        .unwrap()
}

pub(super) fn authed_request(
    method: Method,
    uri: &str,
    cookie: &str,
    csrf: &str,
    body: &str,
) -> Request<Body> {
    let mut req = production_request(method, uri, body);
    req.headers_mut().insert(COOKIE, cookie.parse().unwrap());
    req.headers_mut().insert(CSRF_HEADER, csrf.parse().unwrap());
    req
}

pub(super) async fn login(router: &Router, password: &str) -> Response {
    router
        .clone()
        .oneshot(production_request(
            Method::POST,
            "/api/auth/login",
            &format!(r#"{{"password":"{password}"}}"#),
        ))
        .await
        .unwrap()
}

pub(super) fn cookie_from(response: &Response) -> String {
    response
        .headers()
        .get(SET_COOKIE)
        .unwrap()
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_owned()
}

pub(super) async fn csrf_for(router: &Router, cookie: &str) -> String {
    let request = Request::builder()
        .uri("/api/auth/csrf")
        .header(COOKIE, cookie)
        .body(Body::empty())
        .unwrap();
    let response = router.clone().oneshot(request).await.unwrap();
    response_json(response).await["csrfToken"]
        .as_str()
        .unwrap()
        .to_owned()
}

pub(super) async fn wait_for_peer_lock_references(
    state: &ProductionState,
    peer: IpAddr,
    minimum: usize,
) {
    for _ in 0..10_000 {
        let references = state
            .peer_login_locks
            .lock()
            .unwrap()
            .get(&peer)
            .and_then(Weak::upgrade)
            .map(|lock| Arc::strong_count(&lock))
            .unwrap_or(0);
        if references >= minimum {
            return;
        }
        tokio::task::yield_now().await;
    }
    panic!("login attempt did not reach peer admission queue");
}

pub(super) fn verifier() -> DashboardAuthVerifier {
    DashboardAuthVerifier::configured(TOKEN).unwrap()
}

pub(super) fn fixture_router() -> Router {
    router_with_state(ApiState::fixture(verifier()))
}

pub(super) fn request(method: Method, uri: &str, token: Option<&str>, body: &str) -> Request<Body> {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(token) = token {
        builder = builder.header(DASHBOARD_AUTH_HEADER, token);
    }
    builder
        .header(CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_owned()))
        .unwrap()
}

pub(super) async fn response_json(response: Response) -> Value {
    let bytes = to_bytes(response.into_body(), MAX_BODY_BYTES)
        .await
        .unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

pub(super) async fn setup_outbound_db_router(
    dir_prefix: &str,
    key_byte: u8,
    clock_secs: u64,
    peer: &str,
    hosts: Vec<(&str, IpAddr)>,
    ports: Vec<u16>,
) -> (PathBuf, Arc<Database>, Arc<dyn ExternalKeyProvider>, Router) {
    setup_outbound_db_router_with_barrier(
        dir_prefix, key_byte, clock_secs, peer, hosts, ports, None,
    )
    .await
}

pub(super) async fn setup_outbound_db_router_with_barrier(
    dir_prefix: &str,
    key_byte: u8,
    clock_secs: u64,
    peer: &str,
    hosts: Vec<(&str, IpAddr)>,
    ports: Vec<u16>,
    barrier: Option<crate::shared::outbound::cleanup::TestBarrier>,
) -> (PathBuf, Arc<Database>, Arc<dyn ExternalKeyProvider>, Router) {
    setup_outbound_db_router_with_config(
        dir_prefix,
        key_byte,
        clock_secs,
        peer,
        hosts,
        ports,
        barrier,
        OutboundClientConfig::default(),
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn setup_outbound_db_router_with_config(
    dir_prefix: &str,
    key_byte: u8,
    clock_secs: u64,
    peer: &str,
    hosts: Vec<(&str, IpAddr)>,
    ports: Vec<u16>,
    barrier: Option<crate::shared::outbound::cleanup::TestBarrier>,
    config: OutboundClientConfig,
) -> (PathBuf, Arc<Database>, Arc<dyn ExternalKeyProvider>, Router) {
    let root = temp_test_dir(dir_prefix);
    let db = Arc::new(Database::open(&root).await.unwrap());
    let keys: Arc<dyn ExternalKeyProvider> =
        Arc::new(InMemoryKeyProvider::single(1, [key_byte; 32]).unwrap());
    db.migrate(keys.as_ref()).await.unwrap();
    let resolver = Arc::new(StaticDnsResolver::new(
        hosts
            .into_iter()
            .map(|(h, ip)| (h.to_owned(), vec![ip]))
            .collect(),
    ));
    let handshake_timeout = config.request_timeout;
    let mut outbound = OutboundClient::for_test_loopback_ports(resolver, config, ports);
    if let Some(barrier) = barrier {
        outbound = outbound.with_test_barrier(barrier);
    }
    let outbound = Arc::new(outbound);
    let state = production_state_with_outbound(
        Some(auth_config(CookieTransport::LoopbackHttp)),
        Some(db.clone()),
        Some(keys.clone()),
        outbound,
        Arc::new(ManualClock::new(clock_secs)),
    )
    // The gateway sets its own handshake limit; take it from the test config.
    .with_stream_limits(StreamLimits {
        handshake_timeout,
        ..StreamLimits::default()
    });
    let router = production_router_from_state(state).layer(
        axum::extract::connect_info::MockConnectInfo(peer.parse::<SocketAddr>().unwrap()),
    );
    (root, db, keys, router)
}

type ClockRouter = (
    PathBuf,
    Arc<Database>,
    Arc<dyn ExternalKeyProvider>,
    Arc<ManualClock>,
    Router,
);

pub(super) async fn setup_outbound_db_router_with_clock(
    dir_prefix: &str,
    key_byte: u8,
    clock_secs: u64,
    peer: &str,
    hosts: Vec<(&str, IpAddr)>,
    ports: Vec<u16>,
) -> ClockRouter {
    let session_secs = MIN_SESSION_LIFETIME_SECS;
    setup_outbound_db_router_with_session(
        dir_prefix,
        key_byte,
        clock_secs,
        session_secs,
        peer,
        hosts,
        ports,
    )
    .await
}

/// Like `setup_outbound_db_router_with_clock`, with sessions that live `session_secs`.
pub(super) async fn setup_outbound_db_router_with_session(
    dir_prefix: &str,
    key_byte: u8,
    clock_secs: u64,
    session_secs: u64,
    peer: &str,
    hosts: Vec<(&str, IpAddr)>,
    ports: Vec<u16>,
) -> ClockRouter {
    let root = temp_test_dir(dir_prefix);
    let db = Arc::new(Database::open(&root).await.unwrap());
    let keys: Arc<dyn ExternalKeyProvider> =
        Arc::new(InMemoryKeyProvider::single(1, [key_byte; 32]).unwrap());
    db.migrate(keys.as_ref()).await.unwrap();
    let resolver = Arc::new(StaticDnsResolver::new(
        hosts
            .into_iter()
            .map(|(h, ip)| (h.to_owned(), vec![ip]))
            .collect(),
    ));
    let outbound = Arc::new(OutboundClient::for_test_loopback_ports(
        resolver,
        OutboundClientConfig::default(),
        ports,
    ));
    let clock = Arc::new(ManualClock::new(clock_secs));
    let router = production_router_with_outbound(
        Some(auth_config_with_lifetime(
            CookieTransport::LoopbackHttp,
            session_secs,
        )),
        Some(db.clone()),
        Some(keys.clone()),
        outbound,
        clock.clone(),
    )
    .layer(axum::extract::connect_info::MockConnectInfo(
        peer.parse::<SocketAddr>().unwrap(),
    ));
    (root, db, keys, clock, router)
}

pub(super) fn test_router_with_limiter(
    db: Arc<Database>,
    keys: Arc<dyn ExternalKeyProvider>,
    port: u16,
    limiter: Arc<dyn crate::features::keys::limiter::Limiter>,
) -> Router {
    let resolver = Arc::new(StaticDnsResolver::new(
        [(
            "rl.example".to_owned(),
            vec![IpAddr::V4(Ipv4Addr::LOCALHOST)],
        )]
        .into_iter()
        .collect(),
    ));
    let outbound = Arc::new(OutboundClient::for_test_loopback_ports(
        resolver,
        OutboundClientConfig::default(),
        vec![port],
    ));
    production_router_with_outbound_and_limiter_for_test(
        Some(auth_config(CookieTransport::LoopbackHttp)),
        Some(db),
        Some(keys),
        outbound,
        Arc::new(ManualClock::new(1_765_325_000)),
        limiter,
    )
    .layer(axum::extract::connect_info::MockConnectInfo(
        "127.0.0.1:4316".parse::<SocketAddr>().unwrap(),
    ))
}

pub(super) async fn spawn_http_script_server(
    responses: Vec<String>,
) -> (u16, Arc<Mutex<Vec<String>>>, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let captured = Arc::new(Mutex::new(Vec::new()));
    let captured_clone = Arc::clone(&captured);
    let handle = tokio::spawn(async move {
        for response in responses {
            let Ok((mut socket, _)) = listener.accept().await else {
                break;
            };
            let mut raw = Vec::new();
            let mut chunk = [0u8; 4096];
            while !has_whole_body(&raw) {
                match socket.read(&mut chunk).await {
                    Ok(0) | Err(_) => break,
                    Ok(n) => raw.extend_from_slice(&chunk[..n]),
                }
            }
            captured_clone
                .lock()
                .unwrap()
                .push(String::from_utf8_lossy(&raw).to_string());
            let _ = socket.write_all(response.as_bytes()).await;
            let _ = socket.shutdown().await;
        }
    });
    (port, captured, handle)
}

/// Whether the headers and the declared body have arrived. No declared length means no body.
fn has_whole_body(raw: &[u8]) -> bool {
    let Some(end) = raw.windows(4).position(|window| window == b"\r\n\r\n") else {
        return false;
    };
    let head = String::from_utf8_lossy(&raw[..end]).to_ascii_lowercase();
    let length = head
        .lines()
        .find_map(|line| line.strip_prefix("content-length:"))
        .and_then(|length| length.trim().parse::<usize>().ok());
    raw.len() - (end + 4) >= length.unwrap_or(0)
}

pub(super) fn localhost_entry(host: &str) -> (&str, IpAddr) {
    (host, IpAddr::V4(Ipv4Addr::LOCALHOST))
}
