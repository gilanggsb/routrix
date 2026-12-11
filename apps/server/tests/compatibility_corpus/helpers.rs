use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use axum::{
    body::{Body, to_bytes},
    http::{Method, Request, header},
    response::Response,
};
use ring::rand::SystemRandom;
use serde_json::Value;
use server::auth::{AuthConfig, CookieTransport, MIN_PBKDF2_ITERATIONS, MIN_SESSION_LIFETIME_SECS};

pub(super) const ORIGIN_VALUE: &str = "http://localhost:20127";
pub(super) const PASSWORD: &str = "p5-corpus-password";
pub(super) const CLI_TOKEN: &str = "p5-corpus-cli-token";

pub(super) fn parse_appendix_routes(md: &str) -> Vec<String> {
    let mut rows = Vec::new();
    for line in md.lines() {
        let trimmed = line.trim();
        if !trimmed.starts_with("| /api/") {
            continue;
        }
        let cols: Vec<&str> = trimmed.split('|').map(str::trim).collect();
        if cols.len() >= 6 {
            rows.push(cols[1].to_owned());
        }
    }
    rows
}

pub(super) fn unique_dir(name: &str) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let dir = fs::canonicalize(std::env::temp_dir())
        .unwrap()
        .join(format!(
            "routrix-p5-corpus-{name}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
    let _ = fs::remove_dir_all(&dir);
    dir
}

pub(super) fn test_auth_config(root: &Path) -> AuthConfig {
    let path = root.join("auth.json");
    AuthConfig::provision(
        &path,
        PASSWORD.as_bytes(),
        CLI_TOKEN.as_bytes(),
        CookieTransport::LoopbackHttp,
        ORIGIN_VALUE,
        MIN_PBKDF2_ITERATIONS,
        MIN_SESSION_LIFETIME_SECS,
        &SystemRandom::new(),
    )
    .unwrap();
    AuthConfig::load(&path).unwrap()
}

pub(super) fn cookie_from(resp: &Response) -> String {
    resp.headers()
        .get(header::SET_COOKIE)
        .unwrap()
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_owned()
}

pub(super) async fn response_json(resp: Response) -> Value {
    let bytes = to_bytes(resp.into_body(), 1024 * 1024).await.unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

pub(super) fn session_json_req(
    method: Method,
    uri: &str,
    cookie: &str,
    csrf: &str,
    body: Value,
) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::ORIGIN, ORIGIN_VALUE)
        .header("sec-fetch-site", "same-origin")
        .header(header::COOKIE, cookie)
        .header("x-csrf-token", csrf)
        .body(Body::from(serde_json::to_vec(&body).unwrap()))
        .unwrap()
}
