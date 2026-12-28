use super::*;
use axum::{
    body::Body,
    http::{Method, Request},
};
use std::{
    fs,
    sync::atomic::{AtomicU64, Ordering},
};
use tower::ServiceExt;

#[cfg(feature = "e2e-fixture")]
mod fixture_precedence_tests;
mod persistence_tests;
mod restart_tests;
mod security_headers_tests;
mod startup_tests;
mod stream_limit_tests;

pub(super) fn temp_root(name: &str) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    fs::canonicalize(std::env::temp_dir())
        .unwrap()
        .join(format!(
            "routrix-main-{name}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ))
}

#[test]
fn bare_relative_auth_config_path_resolves_against_current_directory() {
    let cwd = std::env::current_dir().unwrap();
    assert_eq!(
        server::shared::http::resolve_auth_config_path(PathBuf::from("auth.json")),
        cwd.join("auth.json")
    );
    assert_eq!(
        server::shared::http::resolve_auth_config_path(PathBuf::from("state/auth.json")),
        PathBuf::from("state/auth.json")
    );
    let abs = cwd.join("auth.json");
    assert_eq!(
        server::shared::http::resolve_auth_config_path(abs.clone()),
        abs
    );
}

#[test]
fn default_address_is_loopback_only() {
    let address: SocketAddr = DEFAULT_ADDRESS.parse().unwrap();
    assert!(address.ip().is_loopback());
    assert_eq!(address.port(), 20127);
}

#[cfg(not(feature = "e2e-fixture"))]
#[tokio::test]
async fn default_app_and_malformed_production_arguments_fail_closed() {
    for router in [
        app(),
        app_from_args(&["--unexpected".to_owned()]).await,
        app_from_args(&[
            "--auth-config".to_owned(),
            "owned-missing".to_owned(),
            "--data-dir".to_owned(),
            "owned-data".to_owned(),
        ])
        .await,
    ] {
        let request = Request::builder()
            .method(Method::GET)
            .uri("/api/auth/session")
            .body(Body::empty())
            .unwrap();
        let response = router.oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    }
}

#[cfg(feature = "e2e-fixture")]
#[tokio::test]
async fn malformed_production_arguments_fail_closed_under_fixture_build() {
    let request = Request::builder()
        .method(Method::GET)
        .uri("/api/auth/session")
        .body(Body::empty())
        .unwrap();
    let response = app_from_args(&["--unexpected".to_owned()])
        .await
        .oneshot(request)
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
}
