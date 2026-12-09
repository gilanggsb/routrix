use std::{net::SocketAddr, path::PathBuf, sync::Arc};

use axum::{Router, http::StatusCode, routing::get};
use server::{
    api::{self, SystemClock},
    auth::AuthConfig,
};
use tower_http::services::{ServeDir, ServeFile};

pub const DEFAULT_ADDRESS: &str = "127.0.0.1:20127";

fn frontend_directory() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../frontend/web/build")
}

fn with_static(api_router: Router) -> Router {
    let frontend = frontend_directory();
    let static_files = ServeDir::new(&frontend)
        .precompressed_br()
        .precompressed_gzip()
        .not_found_service(get(not_found));
    let dashboard_chat_refresh = ServeFile::new(frontend.join("dashboard/chat.html"));
    let dashboard_login_refresh = ServeFile::new(frontend.join("dashboard/login.html"));
    let dashboard_fixture_refresh = ServeFile::new(frontend.join("dashboard/fixture.html"));

    api_router
        .route("/health", get(health))
        .route_service("/dashboard/chat", dashboard_chat_refresh)
        .route_service("/dashboard/login", dashboard_login_refresh)
        .route_service("/dashboard/fixture", dashboard_fixture_refresh)
        .fallback_service(static_files)
}

pub fn app() -> Router {
    with_static(default_api_router())
}

pub fn app_with_config(config: Option<AuthConfig>) -> Router {
    with_static(api::production_router(config, Arc::new(SystemClock)))
}

fn default_api_router() -> Router {
    #[cfg(feature = "e2e-fixture")]
    {
        api::e2e_fixture_router()
    }
    #[cfg(not(feature = "e2e-fixture"))]
    {
        api::production_router(None, Arc::new(SystemClock))
    }
}

fn app_from_args(args: &[String]) -> Router {
    if args.is_empty() {
        return app();
    }
    if args.len() == 2 && args[0] == "--auth-config" {
        return app_with_config(AuthConfig::load(std::path::Path::new(&args[1])).ok());
    }
    // Any supplied but malformed production argument selects the fail-closed
    // production runtime, even in an e2e-fixture build.
    app_with_config(None)
}

async fn health() -> &'static str {
    "ok"
}

async fn not_found() -> (StatusCode, &'static str) {
    (StatusCode::NOT_FOUND, "not found")
}

#[tokio::main]
async fn main() -> std::io::Result<()> {
    let address: SocketAddr = DEFAULT_ADDRESS.parse().expect("valid server address");
    let listener = tokio::net::TcpListener::bind(address).await?;
    let args: Vec<String> = std::env::args().skip(1).collect();
    let app = app_from_args(&args);

    println!("Routrix listening on http://{address}");
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(feature = "e2e-fixture")]
    use axum::http::header::SET_COOKIE;
    use axum::{
        body::Body,
        http::{Method, Request},
    };
    #[cfg(feature = "e2e-fixture")]
    use ring::rand::SystemRandom;
    #[cfg(feature = "e2e-fixture")]
    use server::auth::{CookieTransport, MIN_PBKDF2_ITERATIONS, MIN_SESSION_LIFETIME_SECS};
    #[cfg(feature = "e2e-fixture")]
    use std::{
        fs,
        sync::atomic::{AtomicU64, Ordering},
    };
    use tower::ServiceExt;

    #[test]
    fn default_address_is_loopback_only() {
        let address: SocketAddr = DEFAULT_ADDRESS.parse().unwrap();
        assert!(address.ip().is_loopback());
        assert_eq!(address.port(), 20127);
    }

    #[cfg(not(feature = "e2e-fixture"))]
    #[tokio::test]
    async fn default_app_and_malformed_production_arguments_fail_closed() {
        for router in [app(), app_from_args(&["--unexpected".to_owned()])] {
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
            .oneshot(request)
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    }

    #[cfg(feature = "e2e-fixture")]
    fn fixture_auth_config_path() -> PathBuf {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        fs::canonicalize(std::env::temp_dir())
            .unwrap()
            .join(format!(
                "routrix-main-auth-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ))
    }

    #[cfg(feature = "e2e-fixture")]
    #[tokio::test]
    async fn valid_production_config_wins_over_fixture_in_actual_argument_path() {
        const ORIGIN: &str = "http://localhost:20127";
        const PASSWORD: &str = "main-test-password";
        let path = fixture_auth_config_path();
        AuthConfig::provision(
            &path,
            PASSWORD.as_bytes(),
            b"main-test-cli-token",
            CookieTransport::LoopbackHttp,
            ORIGIN,
            MIN_PBKDF2_ITERATIONS,
            MIN_SESSION_LIFETIME_SECS,
            &SystemRandom::new(),
        )
        .unwrap();
        let path_arg = path.to_str().unwrap().to_owned();
        let router = app_from_args(&["--auth-config".to_owned(), path_arg]).layer(
            axum::extract::connect_info::MockConnectInfo(
                "127.0.0.1:3200".parse::<SocketAddr>().unwrap(),
            ),
        );
        fs::remove_file(&path).unwrap();

        let fixture_only = Request::builder()
            .uri("/api/auth/session")
            .header(
                api::DASHBOARD_AUTH_HEADER,
                "routrix-e2e-synthetic-dashboard",
            )
            .body(Body::empty())
            .unwrap();
        let response = router.clone().oneshot(fixture_only).await.unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

        let login = Request::builder()
            .method(Method::POST)
            .uri("/api/auth/login")
            .header("content-type", "application/json")
            .header("origin", ORIGIN)
            .header("sec-fetch-site", "same-origin")
            .body(Body::from(format!(r#"{{"password":"{PASSWORD}"}}"#)))
            .unwrap();
        let response = router.clone().oneshot(login).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let cookie = response
            .headers()
            .get(SET_COOKIE)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.split(';').next())
            .expect("production login must issue a session cookie");
        let session = Request::builder()
            .uri("/api/auth/session")
            .header("cookie", cookie)
            .body(Body::empty())
            .unwrap();
        assert_eq!(
            router.oneshot(session).await.unwrap().status(),
            StatusCode::OK
        );
    }

    #[cfg(feature = "e2e-fixture")]
    #[tokio::test]
    async fn production_argument_wins_over_fixture_even_when_invalid() {
        let request = Request::builder()
            .method(Method::POST)
            .uri("/api/dashboard/chat/completions")
            .header(
                api::DASHBOARD_AUTH_HEADER,
                "routrix-e2e-synthetic-dashboard",
            )
            .header("content-type", "application/json")
            .body(Body::from(r#"{"requireLogin":true}"#))
            .unwrap();
        let response = app_from_args(&[
            "--auth-config".to_owned(),
            "owned-missing-config".to_owned(),
        ])
        .oneshot(request)
        .await
        .unwrap();
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    }
}
