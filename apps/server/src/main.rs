use std::{net::SocketAddr, path::PathBuf, sync::Arc};

use axum::{Router, http::StatusCode, routing::get};
use server::{
    api::{self, SystemClock},
    auth::AuthConfig,
    db::Database,
    keys::{ExternalKeyProvider, FileExternalKeyProvider},
};
use tower_http::services::{ServeDir, ServeFile};

pub const DEFAULT_ADDRESS: &str = "127.0.0.1:20127";

fn frontend_directory() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../frontend/web/build")
}

const DASHBOARD_HTML_ROUTES: &[(&str, &str)] = &[
    ("/dashboard", "dashboard.html"),
    ("/dashboard/chat", "dashboard/chat.html"),
    ("/dashboard/login", "dashboard/login.html"),
    ("/dashboard/fixture", "dashboard/fixture.html"),
    ("/dashboard/providers", "dashboard/providers.html"),
    ("/dashboard/keys", "dashboard/keys.html"),
    ("/dashboard/models", "dashboard/models.html"),
    ("/dashboard/proxy-pools", "dashboard/proxy-pools.html"),
    ("/dashboard/usage", "dashboard/usage.html"),
    ("/dashboard/settings", "dashboard/settings.html"),
];

fn with_static(api_router: Router) -> Router {
    let frontend = frontend_directory();
    let static_files = ServeDir::new(&frontend)
        .precompressed_br()
        .precompressed_gzip()
        .not_found_service(get(not_found));

    let mut router = api_router.route("/health", get(health));
    for (route, rel_path) in DASHBOARD_HTML_ROUTES {
        router = router.route_service(route, ServeFile::new(frontend.join(rel_path)));
    }
    router.fallback_service(static_files)
}

pub fn app() -> Router {
    with_static(default_api_router())
}

pub fn app_with_config(config: Option<AuthConfig>) -> Router {
    with_static(api::production_router(config, Arc::new(SystemClock)))
}

pub fn app_with_persistence(
    config: Option<AuthConfig>,
    db: Option<Arc<Database>>,
    keys: Option<Arc<dyn ExternalKeyProvider>>,
) -> Router {
    with_static(api::production_router_with_persistence(
        config,
        db,
        keys,
        Arc::new(SystemClock),
    ))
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

struct ParsedArgs {
    auth_config: PathBuf,
    persistence: Option<(PathBuf, PathBuf)>,
}

fn parse_production_args(args: &[String]) -> Option<ParsedArgs> {
    let mut auth_config: Option<PathBuf> = None;
    let mut data_dir: Option<PathBuf> = None;
    let mut key_file: Option<PathBuf> = None;

    let mut index = 0;
    while index < args.len() {
        let flag = args[index].as_str();
        let value = args.get(index + 1)?;
        match flag {
            "--auth-config" if auth_config.is_none() => {
                auth_config = Some(PathBuf::from(value));
            }
            "--data-dir" if data_dir.is_none() => {
                data_dir = Some(PathBuf::from(value));
            }
            "--key-file" if key_file.is_none() => {
                key_file = Some(PathBuf::from(value));
            }
            _ => return None,
        }
        index += 2;
    }

    let auth_config = auth_config?;
    let persistence = match (data_dir, key_file) {
        (None, None) => None,
        (Some(data_dir), Some(key_file)) => Some((data_dir, key_file)),
        _ => return None,
    };
    Some(ParsedArgs {
        auth_config,
        persistence,
    })
}

async fn app_from_args(args: &[String]) -> Router {
    if args.is_empty() {
        return app();
    }
    let Some(parsed) = parse_production_args(args) else {
        // Any supplied but malformed production argument selects the fail-closed
        // production runtime, even in an e2e-fixture build.
        return app_with_config(None);
    };
    let Ok(auth_config) = AuthConfig::load(&parsed.auth_config) else {
        return app_with_config(None);
    };
    let Some((data_dir, key_file)) = parsed.persistence else {
        return app_with_config(Some(auth_config));
    };
    let Ok(keys) = FileExternalKeyProvider::load(&key_file) else {
        return app_with_config(None);
    };
    let keys: Arc<dyn ExternalKeyProvider> = Arc::new(keys);
    let Ok(db) = Database::open(&data_dir).await else {
        return app_with_config(None);
    };
    if db.migrate().await.is_err()
        || db
            .import_legacy_json_if_needed(keys.as_ref())
            .await
            .is_err()
    {
        db.close().await;
        return app_with_config(None);
    }
    app_with_persistence(Some(auth_config), Some(Arc::new(db)), Some(keys))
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
    let app = app_from_args(&args).await;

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
    use ring::rand::SystemRandom;
    use server::auth::{CookieTransport, MIN_PBKDF2_ITERATIONS, MIN_SESSION_LIFETIME_SECS};
    use std::{
        fs,
        sync::atomic::{AtomicU64, Ordering},
    };
    use tower::ServiceExt;

    fn temp_root(name: &str) -> PathBuf {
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

    #[tokio::test]
    async fn valid_persistence_flags_persist_settings_and_aliases_across_restarts() {
        const ORIGIN: &str = "http://127.0.0.1:20127";
        const PASSWORD: &str = "main-persistence-password";
        let root = temp_root("persistence");
        let auth_path = root.join("auth.bin");
        let key_path = root.join("external.key");
        let data_dir = root.join("data");

        AuthConfig::provision(
            &auth_path,
            PASSWORD.as_bytes(),
            b"main-persistence-cli",
            CookieTransport::LoopbackHttp,
            ORIGIN,
            MIN_PBKDF2_ITERATIONS,
            MIN_SESSION_LIFETIME_SECS,
            &SystemRandom::new(),
        )
        .unwrap();
        FileExternalKeyProvider::provision(&key_path, &[7u8; 32], 1).unwrap();

        let args = vec![
            "--auth-config".to_owned(),
            auth_path.to_str().unwrap().to_owned(),
            "--data-dir".to_owned(),
            data_dir.to_str().unwrap().to_owned(),
            "--key-file".to_owned(),
            key_path.to_str().unwrap().to_owned(),
        ];

        let router1 =
            app_from_args(&args)
                .await
                .layer(axum::extract::connect_info::MockConnectInfo(
                    "127.0.0.1:3201".parse::<SocketAddr>().unwrap(),
                ));
        let login = Request::builder()
            .method(Method::POST)
            .uri("/api/auth/login")
            .header("content-type", "application/json")
            .header("origin", ORIGIN)
            .header("sec-fetch-site", "same-origin")
            .body(Body::from(format!(r#"{{"password":"{PASSWORD}"}}"#)))
            .unwrap();
        let login_res = router1.clone().oneshot(login).await.unwrap();
        assert_eq!(login_res.status(), StatusCode::OK);
        let cookie = login_res
            .headers()
            .get(axum::http::header::SET_COOKIE)
            .unwrap()
            .to_str()
            .unwrap()
            .split(';')
            .next()
            .unwrap()
            .to_owned();
        let csrf_res = router1
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/auth/csrf")
                    .header("cookie", &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let csrf_body = axum::body::to_bytes(csrf_res.into_body(), 4096)
            .await
            .unwrap();
        let csrf = serde_json::from_slice::<serde_json::Value>(&csrf_body).unwrap()["csrfToken"]
            .as_str()
            .unwrap()
            .to_owned();

        let put_alias = router1
            .oneshot(
                Request::builder()
                    .method(Method::PUT)
                    .uri("/api/models/alias")
                    .header("cookie", &cookie)
                    .header("x-csrf-token", &csrf)
                    .header("origin", ORIGIN)
                    .header("sec-fetch-site", "same-origin")
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"alias":"durable","model":"model-v2"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(put_alias.status(), StatusCode::OK);

        // Rebuild router from same --data-dir and --key-file (simulating restart).
        let router2 =
            app_from_args(&args)
                .await
                .layer(axum::extract::connect_info::MockConnectInfo(
                    "127.0.0.1:3202".parse::<SocketAddr>().unwrap(),
                ));
        let login2 = Request::builder()
            .method(Method::POST)
            .uri("/api/auth/login")
            .header("content-type", "application/json")
            .header("origin", ORIGIN)
            .header("sec-fetch-site", "same-origin")
            .body(Body::from(format!(r#"{{"password":"{PASSWORD}"}}"#)))
            .unwrap();
        let login2_res = router2.clone().oneshot(login2).await.unwrap();
        let cookie2 = login2_res
            .headers()
            .get(axum::http::header::SET_COOKIE)
            .unwrap()
            .to_str()
            .unwrap()
            .split(';')
            .next()
            .unwrap()
            .to_owned();
        let get_alias = router2
            .oneshot(
                Request::builder()
                    .uri("/api/models/alias/durable")
                    .header("cookie", &cookie2)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(get_alias.status(), StatusCode::OK);
        let body = axum::body::to_bytes(get_alias.into_body(), 4096)
            .await
            .unwrap();
        let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(json["model"], "model-v2");

        let _ = fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn invalid_key_file_with_persistence_fails_closed() {
        const ORIGIN: &str = "http://127.0.0.1:20127";
        let root = temp_root("bad-key");
        let auth_path = root.join("auth.bin");
        AuthConfig::provision(
            &auth_path,
            b"password-1234",
            b"cli-token-1234",
            CookieTransport::LoopbackHttp,
            ORIGIN,
            MIN_PBKDF2_ITERATIONS,
            MIN_SESSION_LIFETIME_SECS,
            &SystemRandom::new(),
        )
        .unwrap();
        let args = vec![
            "--auth-config".to_owned(),
            auth_path.to_str().unwrap().to_owned(),
            "--data-dir".to_owned(),
            root.join("data").to_str().unwrap().to_owned(),
            "--key-file".to_owned(),
            root.join("missing.key").to_str().unwrap().to_owned(),
        ];
        let res = app_from_args(&args)
            .await
            .oneshot(
                Request::builder()
                    .uri("/api/auth/session")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::SERVICE_UNAVAILABLE);
        let _ = fs::remove_dir_all(&root);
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
        let router = app_from_args(&["--auth-config".to_owned(), path_arg])
            .await
            .layer(axum::extract::connect_info::MockConnectInfo(
                "127.0.0.1:3200".parse::<SocketAddr>().unwrap(),
            ));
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
        .await
        .oneshot(request)
        .await
        .unwrap();
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    }
}
