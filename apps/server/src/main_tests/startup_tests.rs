use super::*;
use ring::rand::SystemRandom;
use server::auth::{CookieTransport, MIN_PBKDF2_ITERATIONS, MIN_SESSION_LIFETIME_SECS};
use std::fs;

fn strings(args: &[&str]) -> Vec<String> {
    args.iter().map(|arg| (*arg).to_owned()).collect()
}

fn provision_auth(root: &Path, origin: &str, transport: CookieTransport) -> PathBuf {
    fs::create_dir_all(root).unwrap();
    let auth_path = root.join("auth.bin");
    AuthConfig::provision(
        &auth_path,
        b"startup-password-1234",
        b"startup-cli-token-1234",
        transport,
        origin,
        MIN_PBKDF2_ITERATIONS,
        MIN_SESSION_LIFETIME_SECS,
        &SystemRandom::new(),
    )
    .unwrap();
    auth_path
}

async fn health_status(router: Router) -> StatusCode {
    router
        .oneshot(
            Request::builder()
                .uri("/health")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap()
        .status()
}

#[test]
fn parse_args_accepts_server_flags_without_auth_config() {
    let parsed = parse_args(&strings(&[
        "--bind",
        "0.0.0.0:8080",
        "--static-dir",
        "/srv/routrix/web",
    ]))
    .unwrap();
    assert_eq!(parsed.bind.as_deref(), Some("0.0.0.0:8080"));
    assert_eq!(parsed.static_dir, Some(PathBuf::from("/srv/routrix/web")));
    assert!(parsed.production.is_none());
}

#[test]
fn trust_cf_connecting_ip_flag_and_env_are_opt_in() {
    assert!(!parse_args(&strings(&[])).unwrap().trust_cf_connecting_ip);
    let parsed = parse_args(&strings(&["--trust-cf-connecting-ip", "--bind", "[::1]:1"])).unwrap();
    assert!(parsed.trust_cf_connecting_ip);
    assert_eq!(parsed.bind.as_deref(), Some("[::1]:1"));
    assert!(
        parse_args(&strings(&[
            "--trust-cf-connecting-ip",
            "--trust-cf-connecting-ip"
        ]))
        .is_err()
    );
    assert!(!resolve_trust_cf_ip(false, None));
    assert!(!resolve_trust_cf_ip(false, Some(OsString::from("0"))));
    assert!(!resolve_trust_cf_ip(false, Some(OsString::new())));
    assert!(resolve_trust_cf_ip(false, Some(OsString::from("1"))));
    assert!(resolve_trust_cf_ip(false, Some(OsString::from("true"))));
    assert!(resolve_trust_cf_ip(true, None));
}

#[test]
fn trusted_proxy_flag_wins_over_env_and_rejects_bad_ranges() {
    assert!(parse_args(&strings(&[])).unwrap().trusted_proxy.is_none());
    let parsed = parse_args(&strings(&["--trusted-proxy", "172.16.0.0/12"])).unwrap();
    assert_eq!(parsed.trusted_proxy.as_deref(), Some("172.16.0.0/12"));
    assert!(parse_args(&strings(&["--trusted-proxy"])).is_err());

    assert!(resolve_trusted_proxies(None, None).unwrap().is_empty());
    assert!(
        resolve_trusted_proxies(None, Some(OsString::new()))
            .unwrap()
            .is_empty()
    );
    let from_env =
        resolve_trusted_proxies(None, Some(OsString::from("10.0.0.0/8, 172.16.0.0/12"))).unwrap();
    assert!(from_env.contains("172.18.0.2".parse().unwrap()));
    assert!(!from_env.contains("192.168.1.1".parse().unwrap()));
    let flag_wins =
        resolve_trusted_proxies(Some("192.168.0.0/16"), Some(OsString::from("10.0.0.0/8")))
            .unwrap();
    assert!(flag_wins.contains("192.168.1.1".parse().unwrap()));
    assert!(!flag_wins.contains("10.1.1.1".parse().unwrap()));
    assert!(resolve_trusted_proxies(Some("0.0.0.0/0"), None).is_err());
    assert!(resolve_trusted_proxies(Some("not-an-ip"), None).is_err());
}

#[test]
fn first_run_settings_ignore_empty_values() {
    let empty = first_run_settings(Some(OsString::new()), Some(OsString::new())).unwrap();
    assert!(empty.origin.is_none());
    assert!(empty.initial_password_file.is_none());
    let set = first_run_settings(
        Some(OsString::from("https://routrix.example.com")),
        Some(OsString::from("/run/secrets/routrix_password")),
    )
    .unwrap();
    assert_eq!(set.origin.as_deref(), Some("https://routrix.example.com"));
    assert_eq!(
        set.initial_password_file,
        Some(PathBuf::from("/run/secrets/routrix_password"))
    );
}

#[test]
fn parse_args_reads_production_flags_in_any_order() {
    let parsed = parse_args(&strings(&[
        "--key-file",
        "k",
        "--bind",
        "[::]:20127",
        "--data-dir",
        "d",
        "--auth-config",
        "a",
    ]))
    .unwrap();
    let production = parsed.production.unwrap();
    assert_eq!(production.auth_config, PathBuf::from("a"));
    assert_eq!(
        production.persistence,
        Some((PathBuf::from("d"), PathBuf::from("k")))
    );
}

#[test]
fn parse_args_rejects_malformed_input_with_a_reason() {
    for (args, reason) in [
        (vec!["--unexpected", "x"], "unknown argument"),
        (vec!["--bind"], "needs a value"),
        (vec!["--bind", "a", "--bind", "b"], "more than once"),
        (vec!["--auth-config", "a", "--data-dir", "d"], "together"),
        (vec!["--auth-config", "a"], "key file is required"),
        (
            vec!["--data-dir", "d", "--key-file", "k"],
            "need --auth-config",
        ),
    ] {
        let error = parse_args(&strings(&args)).unwrap_err();
        assert!(error.contains(reason), "{args:?}: {error}");
    }
}

#[test]
fn bind_defaults_to_loopback_and_flag_wins_over_env() {
    assert_eq!(
        resolve_bind(None, None).unwrap(),
        DEFAULT_ADDRESS.parse::<SocketAddr>().unwrap()
    );
    assert_eq!(
        resolve_bind(None, Some(OsString::new())).unwrap(),
        DEFAULT_ADDRESS.parse::<SocketAddr>().unwrap()
    );
    assert_eq!(
        resolve_bind(None, Some("0.0.0.0:9000".into())).unwrap(),
        "0.0.0.0:9000".parse::<SocketAddr>().unwrap()
    );
    assert_eq!(
        resolve_bind(Some("[::1]:7000"), Some("0.0.0.0:9000".into())).unwrap(),
        "[::1]:7000".parse::<SocketAddr>().unwrap()
    );
    assert!(resolve_bind(Some("example.com"), None).is_err());
    assert!(resolve_bind(None, Some("0.0.0.0".into())).is_err());
}

#[test]
fn explicit_static_dir_must_contain_index_html() {
    let root = temp_root("static-dir");
    fs::create_dir_all(&root).unwrap();
    let error = resolve_frontend_dir(Some(root.clone()), None).unwrap_err();
    assert!(error.contains("index.html"), "{error}");

    fs::write(root.join("index.html"), "<!doctype html>").unwrap();
    assert_eq!(
        resolve_frontend_dir(Some(root.clone()), None).unwrap(),
        root
    );
    assert_eq!(
        resolve_frontend_dir(None, Some(root.clone().into_os_string())).unwrap(),
        root
    );
    let _ = fs::remove_dir_all(&root);
}

#[cfg(not(feature = "e2e-fixture"))]
#[tokio::test]
async fn dashboard_is_served_from_the_chosen_static_dir() {
    let root = temp_root("static-serve");
    let web = root.join("web");
    fs::create_dir_all(&web).unwrap();
    fs::write(web.join("index.html"), "routrix-index-marker").unwrap();
    fs::write(web.join("asset.txt"), "routrix-asset-marker").unwrap();

    let router = app_in(&web);
    for (uri, marker) in [
        ("/", "routrix-index-marker"),
        ("/asset.txt", "routrix-asset-marker"),
    ] {
        let response = router
            .clone()
            .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK, "{uri}");
        let body = axum::body::to_bytes(response.into_body(), 1024)
            .await
            .unwrap();
        assert_eq!(&body[..], marker.as_bytes());
    }
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn startup_warns_when_exposed_with_a_loopback_origin() {
    let public: SocketAddr = "0.0.0.0:20127".parse().unwrap();
    let local: SocketAddr = DEFAULT_ADDRESS.parse().unwrap();
    let root = temp_root("warn");
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join("index.html"), "x").unwrap();

    let loopback = Some((CookieTransport::LoopbackHttp, "http://127.0.0.1:20127"));
    let https = Some((CookieTransport::Https, "https://routrix.example.com"));
    assert!(startup_warnings(local, &root, loopback).is_empty());
    assert!(startup_warnings(public, &root, https).is_empty());
    let warnings = startup_warnings(public, &root, loopback);
    assert_eq!(warnings.len(), 1);
    assert!(warnings[0].contains("--origin https://"), "{}", warnings[0]);

    let missing = root.join("missing");
    let warnings = startup_warnings(local, &missing, https);
    assert!(warnings[0].contains("dashboard assets not found"));
    let _ = fs::remove_dir_all(&root);
}

#[tokio::test]
async fn load_production_names_the_input_that_failed() {
    let root = temp_root("load-errors");
    let key_file = root.join("external.key");
    FileExternalKeyProvider::provision(&key_file, &[9u8; 32], 1).unwrap();
    let missing = ProductionArgs {
        auth_config: root.join("missing-auth.bin"),
        persistence: Some((root.join("data"), key_file)),
    };
    let error = load_production(&missing).await.err().unwrap();
    assert!(error.contains("cannot load auth config"), "{error}");
    assert!(error.contains("missing-auth.bin"), "{error}");

    let auth_config = provision_auth(
        &root,
        "http://127.0.0.1:20127",
        CookieTransport::LoopbackHttp,
    );
    let bad_key = ProductionArgs {
        auth_config,
        persistence: Some((root.join("data"), root.join("missing.key"))),
    };
    let error = load_production(&bad_key).await.err().unwrap();
    assert!(error.contains("cannot load key file"), "{error}");

    let no_key = ProductionArgs {
        auth_config: bad_key.auth_config.clone(),
        persistence: None,
    };
    let error = load_production(&no_key).await.err().unwrap();
    assert!(error.contains("master key file is required"), "{error}");
    let _ = fs::remove_dir_all(&root);
}

#[cfg(not(feature = "e2e-fixture"))]
#[tokio::test]
async fn health_reports_unavailable_without_auth_config() {
    assert_eq!(health_status(app()).await, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(
        health_status(app_with_config(None)).await,
        StatusCode::SERVICE_UNAVAILABLE
    );
    assert_eq!(
        health_status(app_from_args(&strings(&["--unexpected"])).await).await,
        StatusCode::SERVICE_UNAVAILABLE
    );
}

#[cfg(feature = "e2e-fixture")]
#[tokio::test]
async fn fixture_health_stays_ok() {
    assert_eq!(health_status(app()).await, StatusCode::OK);
}

#[tokio::test]
async fn health_checks_the_database() {
    let root = temp_root("health-db");
    let auth_config = provision_auth(
        &root,
        "http://127.0.0.1:20127",
        CookieTransport::LoopbackHttp,
    );
    let key_file = root.join("external.key");
    FileExternalKeyProvider::provision(&key_file, &[9u8; 32], 1).unwrap();
    let loaded = load_production(&ProductionArgs {
        auth_config,
        persistence: Some((root.join("data"), key_file)),
    })
    .await
    .unwrap();
    let db = loaded.persistence.as_ref().unwrap().0.clone();
    let router = loaded_app(
        &root,
        loaded,
        &ClientIpPolicy::default(),
        None,
        None,
        Default::default(),
        None,
    );

    assert_eq!(health_status(router.clone()).await, StatusCode::OK);
    db.close().await;
    assert_eq!(health_status(router).await, StatusCode::SERVICE_UNAVAILABLE);
    let _ = fs::remove_dir_all(&root);
}

#[tokio::test]
async fn https_origin_config_loads_for_a_public_bind() {
    let root = temp_root("https-origin");
    let auth_config = provision_auth(&root, "https://routrix.example.com", CookieTransport::Https);
    let key_file = root.join("external.key");
    FileExternalKeyProvider::provision(&key_file, &[9u8; 32], 1).unwrap();
    let loaded = load_production(&ProductionArgs {
        auth_config,
        persistence: Some((root.join("data"), key_file)),
    })
    .await
    .unwrap();
    assert_eq!(
        loaded.auth_config.cookie_transport(),
        CookieTransport::Https
    );
    assert!(
        startup_warnings(
            "0.0.0.0:20127".parse().unwrap(),
            &compiled_frontend_directory(),
            Some((
                loaded.auth_config.cookie_transport(),
                loaded.auth_config.canonical_origin()
            )),
        )
        .iter()
        .all(|warning| !warning.contains("--origin")),
    );
    assert_eq!(
        health_status(loaded_app(
            &root,
            loaded,
            &ClientIpPolicy::default(),
            None,
            None,
            Default::default(),
            None,
        ))
        .await,
        StatusCode::OK
    );
    let _ = fs::remove_dir_all(&root);
}
