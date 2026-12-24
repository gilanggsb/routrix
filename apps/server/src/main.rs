mod counting_listener;

use std::{
    ffi::OsString,
    net::SocketAddr,
    path::{Path, PathBuf},
    process::ExitCode,
    sync::{Arc, atomic::AtomicUsize},
    time::Duration,
};

use axum::{Router, http::StatusCode, routing::get};
use server::{
    api::{self, SystemClock},
    auth::{AuthConfig, CookieTransport},
    bootstrap::{self, FirstRun, FirstRunSettings},
    db::Database,
    features::monitoring::{HealthProbe, persistence::Coordinator},
    keys::{ExternalKeyProvider, FileExternalKeyProvider},
    routes,
    shared::http::MonitoringTracker,
    shared::{
        console_log::{LogEntry, console_log},
        http::{TrustedProxies, resolve_auth_config_path, with_http_observability},
    },
    stream::StreamLimits,
};
use tower_http::services::{ServeDir, ServeFile};

pub const DEFAULT_ADDRESS: &str = "127.0.0.1:20127";
/// Environment fallback for `--bind`.
pub const BIND_ENV: &str = "ROUTRIX_BIND";
/// Environment fallback for `--static-dir`.
pub const STATIC_DIR_ENV: &str = "ROUTRIX_STATIC_DIR";
/// Environment fallback for `--trust-cf-connecting-ip` (`1` or `true`).
pub const TRUST_CF_IP_ENV: &str = "ROUTRIX_TRUST_CF_CONNECTING_IP";
/// Environment fallback for `--trusted-proxy`.
pub const TRUSTED_PROXY_ENV: &str = "ROUTRIX_TRUSTED_PROXY";
/// Seconds to wait for upstream response headers.
pub const STREAM_HANDSHAKE_TIMEOUT_ENV: &str = "ROUTRIX_STREAM_HANDSHAKE_TIMEOUT_SECS";
/// Longest upstream silence, in seconds.
pub const STREAM_IDLE_TIMEOUT_ENV: &str = "ROUTRIX_STREAM_IDLE_TIMEOUT_SECS";
/// Largest single upstream SSE event, in bytes.
pub const STREAM_MAX_EVENT_BYTES_ENV: &str = "ROUTRIX_STREAM_MAX_EVENT_BYTES";
/// Total size of a relayed stream, in bytes; unset or empty is unlimited.
pub const STREAM_MAX_TOTAL_BYTES_ENV: &str = "ROUTRIX_STREAM_MAX_TOTAL_BYTES";
/// Timeout for `--health-check`.
const HEALTH_CHECK_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);

/// The SvelteKit build directory of the checkout this binary was compiled in.
fn compiled_frontend_directory() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../frontend/web/build")
}

fn has_index(directory: &Path) -> bool {
    directory.join("index.html").is_file()
}

/// Dashboard assets when neither `--static-dir` nor `ROUTRIX_STATIC_DIR` is
/// given: the checkout's build directory while it still exists (local
/// `cargo run`), otherwise a `web/` directory next to the executable, which is
/// where a copied release binary looks for its assets.
fn default_frontend_directory() -> PathBuf {
    let compiled = compiled_frontend_directory();
    if has_index(&compiled) {
        return compiled;
    }
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|parent| parent.join("web")))
        .filter(|candidate| has_index(candidate))
        .unwrap_or(compiled)
}

/// What `/health` checks: an auth config is loaded and, with persistence, the
/// database answers a query. The e2e fixture build passes `None` and always
/// answers `ok`.
#[derive(Clone)]
struct Readiness {
    configured: bool,
    db: Option<Arc<Database>>,
}

impl Readiness {
    async fn check(&self) -> (StatusCode, &'static str) {
        if !self.configured {
            return (StatusCode::SERVICE_UNAVAILABLE, "unavailable");
        }
        if let Some(db) = &self.db
            && db.ping().await.is_err()
        {
            return (StatusCode::SERVICE_UNAVAILABLE, "unavailable");
        }
        (StatusCode::OK, "ok")
    }
}

fn with_static(api_router: Router, frontend: &Path, readiness: Option<Readiness>) -> Router {
    let static_files = ServeDir::new(frontend)
        .precompressed_br()
        .precompressed_gzip()
        .not_found_service(get(not_found));

    let health = get(move || {
        let readiness = readiness.clone();
        async move {
            match readiness {
                Some(readiness) => readiness.check().await,
                None => (StatusCode::OK, "ok"),
            }
        }
    });
    let mut router = api_router.route(routes::HEALTH, health);
    for (route, rel_path) in routes::DASHBOARD_HTML_ROUTES {
        router = router.route_service(route, ServeFile::new(frontend.join(rel_path)));
    }
    let csp = content_security_policy(&load_csp_hashes(frontend));
    with_security_headers_and_csp(
        with_http_observability(router.fallback_service(static_files)),
        &csp,
    )
}

/// File written by `frontend/web/scripts/write-csp-hashes.mjs` into the build
/// directory: the SHA-256 hashes the CSP needs.
const CSP_HASHES_FILE: &str = "csp-hashes.json";

/// Hashes produced by the frontend build.
#[derive(Default)]
struct CspHashes {
    /// Inline `<script>` bodies. The SvelteKit static build embeds a small
    /// bootstrap script in each HTML page whose body carries a per-build
    /// `version`, so these are computed at build time, never hardcoded.
    script_hashes: Vec<String>,
    /// Fixed `style` attribute of SvelteKit's own `#svelte-announcer`.
    style_attr_hashes: Vec<String>,
}

fn is_sha256_source(hash: &str) -> bool {
    hash.strip_prefix("sha256-").is_some_and(|b64| {
        !b64.is_empty()
            && b64
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'+' | b'/' | b'='))
    })
}

/// Reads the hashes the frontend build produced. A missing or malformed file
/// yields no hashes: inline scripts are then blocked rather than allowed.
/// Entries that are not plain `sha256-` base64 values are dropped.
fn load_csp_hashes(frontend: &Path) -> CspHashes {
    let Some(document) = std::fs::read_to_string(frontend.join(CSP_HASHES_FILE))
        .ok()
        .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok())
    else {
        return CspHashes::default();
    };
    let read = |key: &str| -> Vec<String> {
        document
            .get(key)
            .and_then(|value| value.as_array())
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| item.as_str())
                    .filter(|hash| is_sha256_source(hash))
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default()
    };
    CspHashes {
        script_hashes: read("scriptHashes"),
        style_attr_hashes: read("styleAttrHashes"),
    }
}

fn hash_sources(hashes: &[String]) -> String {
    hashes.iter().map(|hash| format!(" '{hash}'")).collect()
}

/// Content-Security-Policy for the dashboard and every other response.
///
/// Neither `script-src` nor `style-src` allows `'unsafe-inline'`. Inline
/// scripts are allowed only by build-time hash; the frontend sets dynamic
/// styles through the CSSOM. The one exception is SvelteKit's own
/// `#svelte-announcer` style attribute, allowed by exact hash through
/// `style-src-attr` with `'unsafe-hashes'`. No third-party origins are
/// allowed and everything else is locked to same origin.
fn content_security_policy(hashes: &CspHashes) -> String {
    let script_hashes = hash_sources(&hashes.script_hashes);
    let style_attr = if hashes.style_attr_hashes.is_empty() {
        "style-src-attr 'none'; ".to_string()
    } else {
        format!(
            "style-src-attr 'unsafe-hashes'{}; ",
            hash_sources(&hashes.style_attr_hashes)
        )
    };
    format!(
        "default-src 'self'; \
        script-src 'self'{script_hashes}; \
        style-src 'self'; \
        {style_attr}\
        img-src 'self' data: blob:; \
        font-src 'self' data:; \
        connect-src 'self'; \
        object-src 'none'; \
        base-uri 'self'; \
        form-action 'self'; \
        frame-ancestors 'none'"
    )
}

/// Adds baseline security headers to every response (static files, API,
/// gateway, health, streaming). A header a handler already set is kept.
/// HSTS is deliberately not set: the app speaks plain HTTP and the TLS edge
/// owns it.
#[cfg(test)]
fn with_security_headers(router: Router) -> Router {
    with_security_headers_and_csp(router, &content_security_policy(&CspHashes::default()))
}

fn with_security_headers_and_csp(router: Router, csp: &str) -> Router {
    let csp = axum::http::HeaderValue::from_str(csp).expect("CSP is valid header text");
    router.layer(axum::middleware::map_response(
        move |mut response: axum::response::Response| {
            let csp = csp.clone();
            async move {
                let headers = response.headers_mut();
                for (name, value) in [
                    ("x-content-type-options", "nosniff"),
                    ("referrer-policy", "no-referrer"),
                    ("x-frame-options", "DENY"),
                ] {
                    if !headers.contains_key(name) {
                        headers.insert(
                            axum::http::HeaderName::from_static(name),
                            axum::http::HeaderValue::from_static(value),
                        );
                    }
                }
                if !headers.contains_key("content-security-policy") {
                    headers.insert(
                        axum::http::HeaderName::from_static("content-security-policy"),
                        csp,
                    );
                }
                response
            }
        },
    ))
}

pub fn app() -> Router {
    app_in(&default_frontend_directory())
}

fn app_in(frontend: &Path) -> Router {
    #[cfg(feature = "e2e-fixture")]
    let readiness = None;
    #[cfg(not(feature = "e2e-fixture"))]
    let readiness = Some(Readiness {
        configured: false,
        db: None,
    });
    with_static(default_api_router(), frontend, readiness)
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
    production_app(
        &default_frontend_directory(),
        config,
        auth_config_path,
        db,
        keys,
        &ClientIpPolicy::default(),
        None,
        None,
        StreamLimits::default(),
    )
}

fn production_app(
    frontend: &Path,
    config: Option<AuthConfig>,
    auth_config_path: Option<PathBuf>,
    db: Option<Arc<Database>>,
    keys: Option<Arc<dyn ExternalKeyProvider>>,
    client_ip: &ClientIpPolicy,
    active_connections: Option<Arc<AtomicUsize>>,
    monitoring: Option<(
        Arc<MonitoringTracker>,
        Arc<HealthProbe>,
        Arc<dyn server::features::monitoring::persistence::PersistenceCoordinator>,
    )>,
    stream_limits: StreamLimits,
) -> Router {
    let readiness = Readiness {
        configured: config.is_some(),
        db: db.clone(),
    };
    with_static(
        api::production_router_with_client_ip_policy_and_connections(
            config,
            auth_config_path,
            db,
            keys,
            Arc::new(SystemClock),
            client_ip.trust_cf_connecting_ip,
            client_ip.trusted_proxies.clone(),
            active_connections,
            monitoring,
            stream_limits,
        ),
        frontend,
        Some(readiness),
    )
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

#[derive(Debug, Default)]
struct ParsedArgs {
    bind: Option<String>,
    static_dir: Option<PathBuf>,
    trust_cf_connecting_ip: bool,
    trusted_proxy: Option<String>,
    production: Option<ProductionArgs>,
}

/// How the login lockout finds the client address behind a proxy.
#[derive(Debug, Clone, Default)]
struct ClientIpPolicy {
    trust_cf_connecting_ip: bool,
    trusted_proxies: TrustedProxies,
}

#[derive(Debug)]
struct ProductionArgs {
    auth_config: PathBuf,
    persistence: Option<(PathBuf, PathBuf)>,
}

const USAGE: &str = "usage: server [--auth-config PATH --data-dir DIR --key-file PATH] \
                     [--bind IP:PORT] [--static-dir DIR] [--trust-cf-connecting-ip] \
                     [--trusted-proxy IP|CIDR[,...]]\n       server --health-check [--bind IP:PORT]";

fn set_once<T>(slot: &mut Option<T>, flag: &str, value: T) -> Result<(), String> {
    if slot.is_some() {
        return Err(format!("{flag} given more than once"));
    }
    *slot = Some(value);
    Ok(())
}

fn parse_args(args: &[String]) -> Result<ParsedArgs, String> {
    let mut auth_config: Option<PathBuf> = None;
    let mut data_dir: Option<PathBuf> = None;
    let mut key_file: Option<PathBuf> = None;
    let mut bind: Option<String> = None;
    let mut static_dir: Option<PathBuf> = None;
    let mut trust_cf_connecting_ip = false;
    let mut trusted_proxy: Option<String> = None;

    let mut index = 0;
    while index < args.len() {
        let flag = args[index].as_str();
        if flag == "--trust-cf-connecting-ip" {
            if trust_cf_connecting_ip {
                return Err(format!("{flag} given more than once"));
            }
            trust_cf_connecting_ip = true;
            index += 1;
            continue;
        }
        if !matches!(
            flag,
            "--auth-config"
                | "--data-dir"
                | "--key-file"
                | "--bind"
                | "--static-dir"
                | "--trusted-proxy"
        ) {
            return Err(format!("unknown argument {flag:?}\n{USAGE}"));
        }
        let value = args
            .get(index + 1)
            .ok_or_else(|| format!("{flag} needs a value\n{USAGE}"))?;
        match flag {
            "--auth-config" => set_once(&mut auth_config, flag, PathBuf::from(value))?,
            "--data-dir" => set_once(&mut data_dir, flag, PathBuf::from(value))?,
            "--key-file" => set_once(&mut key_file, flag, PathBuf::from(value))?,
            "--bind" => set_once(&mut bind, flag, value.clone())?,
            "--trusted-proxy" => set_once(&mut trusted_proxy, flag, value.clone())?,
            _ => set_once(&mut static_dir, flag, PathBuf::from(value))?,
        }
        index += 2;
    }

    let persistence = match (data_dir, key_file) {
        (None, None) => None,
        (Some(data_dir), Some(key_file)) => Some((data_dir, key_file)),
        _ => return Err("--data-dir and --key-file must be given together".to_owned()),
    };
    let production = match (auth_config, persistence) {
        (None, None) => None,
        (None, Some(_)) => return Err("--data-dir and --key-file need --auth-config".to_owned()),
        (Some(_), None) => {
            return Err(format!(
                "--auth-config needs --data-dir and --key-file: the master key file is \
                 required to unseal the session key\n{USAGE}"
            ));
        }
        (Some(auth_config), persistence) => Some(ProductionArgs {
            auth_config,
            persistence,
        }),
    };
    Ok(ParsedArgs {
        bind,
        static_dir,
        trust_cf_connecting_ip,
        trusted_proxy,
        production,
    })
}

fn non_empty(value: Option<OsString>) -> Option<OsString> {
    value.filter(|value| !value.is_empty())
}

/// `--bind`, then `ROUTRIX_BIND`, then the loopback default.
fn resolve_bind(flag: Option<&str>, env: Option<OsString>) -> Result<SocketAddr, String> {
    let raw = match (flag, non_empty(env)) {
        (Some(flag), _) => flag.to_owned(),
        (None, Some(env)) => env
            .into_string()
            .map_err(|_| format!("{BIND_ENV} is not valid UTF-8"))?,
        (None, None) => DEFAULT_ADDRESS.to_owned(),
    };
    raw.parse().map_err(|_| {
        format!(
            "invalid bind address {raw:?}: expected IP:PORT such as 0.0.0.0:20127 or [::]:20127"
        )
    })
}

/// `--trust-cf-connecting-ip`, then `ROUTRIX_TRUST_CF_CONNECTING_IP` (`1` or `true`).
fn resolve_trust_cf_ip(flag: bool, env: Option<OsString>) -> bool {
    flag || non_empty(env)
        .and_then(|value| value.into_string().ok())
        .is_some_and(|value| matches!(value.trim(), "1" | "true" | "TRUE" | "True"))
}

/// `--trusted-proxy`, then `ROUTRIX_TRUSTED_PROXY`; empty trusts no proxy.
fn resolve_trusted_proxies(
    flag: Option<&str>,
    env: Option<OsString>,
) -> Result<TrustedProxies, String> {
    let raw = match (flag, non_empty(env)) {
        (Some(flag), _) => flag.to_owned(),
        (None, Some(env)) => env
            .into_string()
            .map_err(|_| format!("{TRUSTED_PROXY_ENV} is not valid UTF-8"))?,
        (None, None) => return Ok(TrustedProxies::default()),
    };
    TrustedProxies::parse(&raw)
}

/// A positive whole number from the variable `name`; `None` when unset or empty.
fn positive_number(name: &str, value: Option<OsString>) -> Result<Option<u64>, String> {
    let Some(value) = non_empty(value) else {
        return Ok(None);
    };
    value
        .to_str()
        .and_then(|raw| raw.parse::<u64>().ok())
        .filter(|number| *number > 0)
        .map(Some)
        .ok_or_else(|| format!("invalid {name}: expected a whole number above zero"))
}

/// Gateway limits from the `ROUTRIX_STREAM_*` variables.
fn resolve_stream_limits(env: impl Fn(&str) -> Option<OsString>) -> Result<StreamLimits, String> {
    let number = |name: &str| positive_number(name, env(name));
    let bytes = |name: &str| {
        number(name)?
            .map(|value| usize::try_from(value).map_err(|_| format!("invalid {name}: too large")))
            .transpose()
    };
    let defaults = StreamLimits::default();
    Ok(StreamLimits {
        handshake_timeout: number(STREAM_HANDSHAKE_TIMEOUT_ENV)?
            .map_or(defaults.handshake_timeout, Duration::from_secs),
        idle_timeout: number(STREAM_IDLE_TIMEOUT_ENV)?
            .map_or(defaults.idle_timeout, Duration::from_secs),
        max_event_bytes: bytes(STREAM_MAX_EVENT_BYTES_ENV)?.unwrap_or(defaults.max_event_bytes),
        max_total_bytes: bytes(STREAM_MAX_TOTAL_BYTES_ENV)?,
        first_content_timeout: defaults.first_content_timeout,
    })
}

/// First-run settings from `ROUTRIX_ORIGIN` and `ROUTRIX_INITIAL_PASSWORD_FILE`.
fn first_run_settings(
    origin: Option<OsString>,
    password_file: Option<OsString>,
) -> Result<FirstRunSettings, String> {
    let origin = non_empty(origin)
        .map(|value| {
            value
                .into_string()
                .map_err(|_| format!("{} is not valid UTF-8", bootstrap::ORIGIN_ENV))
        })
        .transpose()?;
    Ok(FirstRunSettings {
        origin,
        initial_password_file: non_empty(password_file).map(PathBuf::from),
    })
}

/// Provisions an empty data folder before the first start, and reports a
/// generated password once on stdout (never in the dashboard's console log).
fn run_first_start(args: &ProductionArgs, settings: &FirstRunSettings) -> Result<(), String> {
    let Some((_, key_file)) = &args.persistence else {
        return Ok(());
    };
    let auth_config_path = resolve_auth_config_path(args.auth_config.clone());
    let outcome = bootstrap::first_run(
        &auth_config_path,
        key_file,
        settings,
        &ring::rand::SystemRandom::new(),
    )?;
    if let FirstRun::Provisioned {
        origin,
        generated_password,
    } = outcome
    {
        println!(
            "routrix: first start: provisioned {} for {origin}",
            auth_config_path.display()
        );
        match generated_password {
            Some(password) => {
                println!("routrix: initial password: {password}");
                println!(
                    "routrix: sign in with it at {origin}; you will be asked to set a new \
                     password first."
                );
            }
            None => println!(
                "routrix: the password is the one in {}.",
                bootstrap::INITIAL_PASSWORD_FILE_ENV
            ),
        }
    }
    Ok(())
}

/// `server --health-check`: probe `/health` on the configured listen address.
fn run_health_check(args: &[String]) -> Result<(), String> {
    let bind = match args {
        [] => None,
        [flag, value] if flag == "--bind" => Some(value.as_str()),
        _ => return Err(format!("unexpected arguments for --health-check\n{USAGE}")),
    };
    let address = resolve_bind(bind, std::env::var_os(BIND_ENV))?;
    bootstrap::health_check(
        bootstrap::health_check_address(address),
        HEALTH_CHECK_TIMEOUT,
    )
}

/// `--static-dir`, then `ROUTRIX_STATIC_DIR`, then [`default_frontend_directory`].
/// A directory given explicitly must hold `index.html`.
fn resolve_frontend_dir(flag: Option<PathBuf>, env: Option<OsString>) -> Result<PathBuf, String> {
    let Some(directory) = flag.or_else(|| non_empty(env).map(PathBuf::from)) else {
        return Ok(default_frontend_directory());
    };
    let directory = std::path::absolute(&directory).unwrap_or(directory);
    if !has_index(&directory) {
        return Err(format!(
            "static dir {} has no index.html (build it with `npm --prefix frontend/web run build`)",
            directory.display()
        ));
    }
    Ok(directory)
}

struct LoadedProduction {
    auth_config: AuthConfig,
    auth_config_path: PathBuf,
    persistence: Option<(Arc<Database>, Arc<dyn ExternalKeyProvider>)>,
}

/// Loads every production input and names the first one that fails. Only
/// paths and error kinds are reported, never secrets.
async fn load_production(args: &ProductionArgs) -> Result<LoadedProduction, String> {
    let auth_config_path = resolve_auth_config_path(args.auth_config.clone());
    let Some((data_dir, key_file)) = &args.persistence else {
        return Err(
            "a master key file is required (--key-file with --data-dir); \
                    starting without one is not supported"
                .to_owned(),
        );
    };
    // The master key loads first: it unseals the session key in the auth config.
    let keys = FileExternalKeyProvider::load(key_file)
        .map_err(|error| format!("cannot load key file {}: {error}", key_file.display()))?;
    let keys: Arc<dyn ExternalKeyProvider> = Arc::new(keys);
    let auth_config =
        AuthConfig::load_with_keys(&auth_config_path, keys.as_ref()).map_err(|error| {
            format!(
                "cannot load auth config {} with the key file: {error}",
                auth_config_path.display()
            )
        })?;
    let db = Database::open(data_dir)
        .await
        .map_err(|error| format!("cannot open database in {}: {error}", data_dir.display()))?;
    if let Err(error) = db.migrate(keys.as_ref()).await {
        db.close().await;
        return Err(format!("database migration failed: {error}"));
    }
    if let Err(error) = db.import_legacy_json_if_needed(keys.as_ref()).await {
        db.close().await;
        return Err(format!("legacy data import failed: {error}"));
    }
    Ok(LoadedProduction {
        auth_config,
        auth_config_path,
        persistence: Some((Arc::new(db), keys)),
    })
}

fn loaded_app(
    frontend: &Path,
    loaded: LoadedProduction,
    client_ip: &ClientIpPolicy,
    active_connections: Option<Arc<AtomicUsize>>,
    monitoring: Option<(
        Arc<MonitoringTracker>,
        Arc<HealthProbe>,
        Arc<dyn server::features::monitoring::persistence::PersistenceCoordinator>,
    )>,
    stream_limits: StreamLimits,
) -> Router {
    let (db, keys) = match loaded.persistence {
        Some((db, keys)) => (Some(db), Some(keys)),
        None => (None, None),
    };
    production_app(
        frontend,
        Some(loaded.auth_config),
        Some(loaded.auth_config_path),
        db,
        keys,
        client_ip,
        active_connections,
        monitoring,
        stream_limits,
    )
}

/// Test helper with the old fail-closed shape: any argument or startup problem
/// yields a router whose API answers 503. The real binary exits instead.
#[cfg(test)]
async fn app_from_args(args: &[String]) -> Router {
    let frontend = default_frontend_directory();
    let Ok(parsed) = parse_args(args) else {
        return app_with_config(None);
    };
    let Some(production) = &parsed.production else {
        return app_in(&frontend);
    };
    match load_production(production).await {
        Ok(loaded) => loaded_app(
            &frontend,
            loaded,
            &ClientIpPolicy {
                trust_cf_connecting_ip: parsed.trust_cf_connecting_ip,
                trusted_proxies: parsed
                    .trusted_proxy
                    .as_deref()
                    .map(TrustedProxies::parse)
                    .transpose()
                    .ok()
                    .flatten()
                    .unwrap_or_default(),
            },
            None,
            None,
            StreamLimits::default(),
        ),
        Err(_) => app_with_config(None),
    }
}

/// Setups that start but will not work as the operator probably expects.
fn startup_warnings(
    address: SocketAddr,
    frontend: &Path,
    origin: Option<(CookieTransport, &str)>,
) -> Vec<String> {
    let mut warnings = Vec::new();
    if !has_index(frontend) {
        warnings.push(format!(
            "dashboard assets not found in {}; dashboard pages will answer 404. \
             Pass --static-dir or set {STATIC_DIR_ENV}.",
            frontend.display()
        ));
    }
    match origin {
        None if !cfg!(feature = "e2e-fixture") => warnings.push(
            "no --auth-config given; login and every API route answer 503 until the server \
             is started with a provisioned auth config."
                .to_owned(),
        ),
        Some((CookieTransport::LoopbackHttp, origin)) if !address.ip().is_loopback() => warnings
            .push(format!(
                "listening on {address}, but the auth config only accepts dashboard logins from \
                 {origin}. Provision it with --origin https://<your-host> and put a TLS \
                 reverse proxy in front of routrix."
            )),
        _ => {}
    }
    warnings
}

async fn run(args: &[String]) -> Result<(), String> {
    let parsed = parse_args(args)?;
    let address = resolve_bind(parsed.bind.as_deref(), std::env::var_os(BIND_ENV))?;
    let frontend =
        resolve_frontend_dir(parsed.static_dir.clone(), std::env::var_os(STATIC_DIR_ENV))?;
    let client_ip = ClientIpPolicy {
        trust_cf_connecting_ip: resolve_trust_cf_ip(
            parsed.trust_cf_connecting_ip,
            std::env::var_os(TRUST_CF_IP_ENV),
        ),
        trusted_proxies: resolve_trusted_proxies(
            parsed.trusted_proxy.as_deref(),
            std::env::var_os(TRUSTED_PROXY_ENV),
        )?,
    };
    let stream_limits = resolve_stream_limits(|name| std::env::var_os(name))?;
    let first_run = first_run_settings(
        std::env::var_os(bootstrap::ORIGIN_ENV),
        std::env::var_os(bootstrap::INITIAL_PASSWORD_FILE_ENV),
    )?;

    let active_connections = Arc::new(AtomicUsize::new(0));
    let mut shutdown_coordinator: Option<Coordinator> = None;
    let mut shutdown_tracker: Option<Arc<MonitoringTracker>> = None;
    let mut persistence_worker = None;
    let (app, warnings) = match &parsed.production {
        None => (
            app_in(&frontend),
            startup_warnings(address, &frontend, None),
        ),
        Some(production) => {
            run_first_start(production, &first_run)?;
            let mut loaded = load_production(production).await?;
            if let Some((_, keys)) = &loaded.persistence {
                let current = loaded.auth_config.clone();
                let (config, changed) = bootstrap::apply_env_origin(
                    &loaded.auth_config_path,
                    keys.as_ref(),
                    current,
                    first_run.origin.as_deref(),
                )?;
                loaded.auth_config = config;
                if let Some((from, to)) = changed {
                    let message = format!("origin changed from {from} to {to}");
                    println!("routrix: {message}");
                    console_log().push(LogEntry::info("startup", message));
                }
            }
            let monitoring = if let Some((db, _)) = &loaded.persistence {
                let tracker = Arc::new(MonitoringTracker::new());
                let health = Arc::new(HealthProbe::default());
                health.prime_baseline();
                let (coordinator, worker) = Coordinator::start_from_settings(
                    Arc::clone(db),
                    Arc::clone(&tracker),
                    Arc::clone(&health),
                )
                .await
                .map_err(|error| format!("cannot start monitoring persistence: {error:?}"))?;
                shutdown_coordinator = Some(coordinator.clone());
                shutdown_tracker = Some(Arc::clone(&tracker));
                persistence_worker = Some(worker);
                Some((
                    tracker,
                    health,
                    Arc::new(coordinator)
                        as Arc<
                            dyn server::features::monitoring::persistence::PersistenceCoordinator,
                        >,
                ))
            } else {
                None
            };
            let warnings = startup_warnings(
                address,
                &frontend,
                Some((
                    loaded.auth_config.cookie_transport(),
                    loaded.auth_config.canonical_origin(),
                )),
            );
            if let Some((db, _)) = &loaded.persistence {
                api::spawn_pricing_sync_scheduler(db.clone(), Arc::new(SystemClock));
                server::features::privacy::retention::spawn_retention_scheduler(
                    db.clone(),
                    Arc::new(SystemClock),
                );
            }
            (
                loaded_app(
                    &frontend,
                    loaded,
                    &client_ip,
                    Some(Arc::clone(&active_connections)),
                    monitoring,
                    stream_limits,
                ),
                warnings,
            )
        }
    };
    for warning in warnings {
        console_log().push_stderr(LogEntry::warn(
            "startup",
            format!("routrix: warning: {warning}"),
        ));
    }

    let listener = tokio::net::TcpListener::bind(address)
        .await
        .map_err(|error| format!("cannot listen on {address}: {error}"))?;
    let listener = counting_listener::CountingListener::new(listener, active_connections);
    console_log().push(LogEntry::info(
        "startup",
        format!("Routrix listening on http://{address}"),
    ));
    println!("Routrix listening on http://{address}");
    let (shutdown_tx, mut shutdown_rx) = tokio::sync::oneshot::channel::<()>();
    let mut server = tokio::spawn(async move {
        axum::serve(listener, counting_listener::CountingMakeService::new(app))
            .with_graceful_shutdown(async move {
                shutdown_signal().await;
                if let Some(tracker) = shutdown_tracker {
                    tracker.signal_shutdown();
                }
                let _ = shutdown_tx.send(());
            })
            .await
    });
    // Drain and final-flush deadlines start only after a shutdown signal arrives.
    let served = tokio::select! {
        joined = &mut server => match joined {
            Ok(result) => result.map_err(|error| format!("server stopped: {error}")),
            Err(error) => Err(format!("server task stopped: {error}")),
        },
        _ = &mut shutdown_rx => {
            match tokio::time::timeout(Duration::from_secs(5), &mut server).await {
                Ok(Ok(result)) => result.map_err(|error| format!("server stopped: {error}")),
                Ok(Err(error)) => Err(format!("server task stopped: {error}")),
                Err(_) => {
                    server.abort();
                    let _ = server.await;
                    Err("server drain timed out after 5 seconds".to_owned())
                }
            }
        }
    };
    let shutdown_deadline = tokio::time::Instant::now() + Duration::from_secs(6);
    if let Some(coordinator) = shutdown_coordinator {
        let remaining = shutdown_deadline.saturating_duration_since(tokio::time::Instant::now());
        if let Err(error) = tokio::time::timeout(remaining, coordinator.shutdown()).await {
            console_log().push_stderr(LogEntry::warn(
                "shutdown",
                format!("routrix: monitoring persistence shutdown timed out: {error}"),
            ));
        }
    }
    if let Some(worker) = persistence_worker {
        let remaining = shutdown_deadline.saturating_duration_since(tokio::time::Instant::now());
        if tokio::time::timeout(remaining, worker).await.is_err() {
            console_log().push_stderr(LogEntry::warn(
                "shutdown",
                "routrix: monitoring persistence worker did not stop before exit".to_owned(),
            ));
        }
    }
    served
}

async fn shutdown_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        let mut interrupt = signal(SignalKind::interrupt()).expect("install SIGINT handler");
        let mut terminate = signal(SignalKind::terminate()).expect("install SIGTERM handler");
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = interrupt.recv() => {}
            _ = terminate.recv() => {}
        }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}

async fn not_found() -> (StatusCode, &'static str) {
    (StatusCode::NOT_FOUND, "not found")
}

#[tokio::main]
async fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("--health-check") {
        return match run_health_check(&args[1..]) {
            Ok(()) => ExitCode::SUCCESS,
            Err(message) => {
                eprintln!("routrix: health check failed: {message}");
                ExitCode::FAILURE
            }
        };
    }
    match run(&args).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            console_log().push_stderr(LogEntry::error(
                "startup",
                format!("routrix: startup failed: {message}"),
            ));
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
#[path = "main_tests/mod.rs"]
mod tests;
