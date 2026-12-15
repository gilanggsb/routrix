use std::{net::SocketAddr, path::PathBuf, sync::Arc};

use axum::{Router, http::StatusCode, routing::get};
use server::{
    api::{self, SystemClock},
    auth::AuthConfig,
    db::Database,
    keys::{ExternalKeyProvider, FileExternalKeyProvider},
    routes,
    shared::http::resolve_auth_config_path,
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

    let mut router = api_router.route(routes::HEALTH, get(health));
    for (route, rel_path) in routes::DASHBOARD_HTML_ROUTES {
        router = router.route_service(route, ServeFile::new(frontend.join(rel_path)));
    }
    router.fallback_service(static_files)
}

pub fn app() -> Router {
    with_static(default_api_router())
}

pub fn app_with_config(config: Option<AuthConfig>) -> Router {
    app_with_config_and_path(config, None)
}

pub fn app_with_config_and_path(
    config: Option<AuthConfig>,
    auth_config_path: Option<PathBuf>,
) -> Router {
    app_with_persistence_and_path(config, auth_config_path, None, None)
}

pub fn app_with_persistence(
    config: Option<AuthConfig>,
    db: Option<Arc<Database>>,
    keys: Option<Arc<dyn ExternalKeyProvider>>,
) -> Router {
    app_with_persistence_and_path(config, None, db, keys)
}

pub fn app_with_persistence_and_path(
    config: Option<AuthConfig>,
    auth_config_path: Option<PathBuf>,
    db: Option<Arc<Database>>,
    keys: Option<Arc<dyn ExternalKeyProvider>>,
) -> Router {
    with_static(api::production_router_with_persistence_and_auth_path(
        config,
        auth_config_path,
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
    let auth_config_path = resolve_auth_config_path(parsed.auth_config);
    let Ok(auth_config) = AuthConfig::load(&auth_config_path) else {
        return app_with_config(None);
    };
    let Some((data_dir, key_file)) = parsed.persistence else {
        return app_with_config_and_path(Some(auth_config), Some(auth_config_path));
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
    app_with_persistence_and_path(
        Some(auth_config),
        Some(auth_config_path),
        Some(Arc::new(db)),
        Some(keys),
    )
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
#[path = "main_tests/mod.rs"]
mod tests;
