use std::{
    io::{BufRead, BufReader, Write as _},
    net::TcpListener,
    sync::atomic::{AtomicU64, Ordering},
};

use ring::rand::SystemRandom;

use super::*;

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(label: &str) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = fs::canonicalize(std::env::temp_dir())
            .unwrap_or_else(|_| std::env::temp_dir())
            .join(format!(
                "routrix-bootstrap-{label}-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
        fs::create_dir_all(&root).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
        }
        Self { path: root }
    }

    fn join(&self, name: &str) -> PathBuf {
        self.path.join(name)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn settings(origin: Option<&str>, password_file: Option<PathBuf>) -> FirstRunSettings {
    FirstRunSettings {
        origin: origin.map(str::to_owned),
        initial_password_file: password_file,
    }
}

fn load(dir: &TempDir) -> AuthConfig {
    let keys = FileExternalKeyProvider::load(&dir.join("master.key")).unwrap();
    AuthConfig::load_with_keys(&dir.join("auth.json"), &keys).unwrap()
}

fn write_private(path: &Path, contents: &[u8]) {
    create_new_private_file(path, contents).unwrap();
}

#[test]
fn generated_passwords_are_long_unambiguous_and_distinct() {
    let rng = SystemRandom::new();
    let first = generate_password(&rng).unwrap();
    let second = generate_password(&rng).unwrap();
    assert_eq!(first.len(), GENERATED_PASSWORD_LEN);
    assert!(first.bytes().all(|b| PASSWORD_ALPHABET.contains(&b)));
    assert!(!first.contains(['0', 'O', '1', 'l', 'I']));
    assert_ne!(first, second);
    assert!(first.len() >= MIN_PASSWORD_BYTES);
}

#[test]
fn dashboard_origin_accepts_https_and_loopback_http_only() {
    assert_eq!(
        dashboard_origin("https://routrix.example.com/").unwrap(),
        (
            CookieTransport::Https,
            "https://routrix.example.com".to_owned()
        )
    );
    assert_eq!(
        dashboard_origin("http://127.0.0.1:20127").unwrap().0,
        CookieTransport::LoopbackHttp
    );
    for bad in [
        "http://routrix.example.com",
        "https://routrix.example.com/path",
        "ftp://x",
        "nope",
    ] {
        assert!(dashboard_origin(bad).is_err(), "{bad} should be rejected");
    }
}

#[test]
fn empty_folder_without_origin_explains_how_to_provision() {
    let dir = TempDir::new("no-origin");
    let error = first_run(
        &dir.join("auth.json"),
        &dir.join("master.key"),
        &settings(None, None),
        &SystemRandom::new(),
    )
    .unwrap_err();
    assert!(error.contains(ORIGIN_ENV), "{error}");
    assert!(fs::read_dir(&dir.path).unwrap().next().is_none());
}

#[test]
fn first_run_generates_a_password_that_must_change_and_is_idempotent() {
    let dir = TempDir::new("generated");
    let rng = SystemRandom::new();
    let auth = dir.join("auth.json");
    let key = dir.join("master.key");
    let result = first_run(
        &auth,
        &key,
        &settings(Some("https://routrix.example.com"), None),
        &rng,
    )
    .unwrap();
    let FirstRun::Provisioned {
        origin,
        generated_password: Some(password),
    } = result
    else {
        panic!("expected a generated password, got {result:?}");
    };
    assert_eq!(origin, "https://routrix.example.com");
    assert!(dir.join(CLI_TOKEN_FILE_NAME).is_file());

    let config = load(&dir);
    assert!(config.password_change_required());
    assert!(config.verify_password(password.as_bytes()).is_ok());
    assert_eq!(config.canonical_origin(), "https://routrix.example.com");
    assert_eq!(config.cookie_transport(), CookieTransport::Https);
    let token = fs::read(dir.join(CLI_TOKEN_FILE_NAME)).unwrap();
    assert!(config.verify_cli_token(&token).is_ok());

    let before = fs::read(&auth).unwrap();
    assert_eq!(
        first_run(
            &auth,
            &key,
            &settings(Some("https://other.example.com"), None),
            &rng
        )
        .unwrap(),
        FirstRun::AlreadyProvisioned
    );
    assert_eq!(fs::read(&auth).unwrap(), before);
}

#[test]
fn first_run_takes_the_password_file_without_its_newline_and_no_forced_change() {
    let dir = TempDir::new("password-file");
    let password_file = dir.join("initial-password");
    write_private(&password_file, b"my-own-long-password\r\n");
    let result = first_run(
        &dir.join("auth.json"),
        &dir.join("master.key"),
        &settings(Some("http://127.0.0.1:20127"), Some(password_file)),
        &SystemRandom::new(),
    )
    .unwrap();
    assert_eq!(
        result,
        FirstRun::Provisioned {
            origin: "http://127.0.0.1:20127".to_owned(),
            generated_password: None,
        }
    );
    let config = load(&dir);
    assert!(!config.password_change_required());
    assert!(config.verify_password(b"my-own-long-password").is_ok());
}

#[test]
fn first_run_rejects_bad_input_and_leaves_no_files() {
    let rng = SystemRandom::new();

    let dir = TempDir::new("short-password");
    let password_file = dir.join("initial-password");
    write_private(&password_file, b"short\n");
    let error = first_run(
        &dir.join("auth.json"),
        &dir.join("master.key"),
        &settings(Some("https://routrix.example.com"), Some(password_file)),
        &rng,
    )
    .unwrap_err();
    assert!(error.contains("shorter than"), "{error}");
    assert!(!dir.join("auth.json").exists());

    let dir = TempDir::new("missing-password-file");
    assert!(
        first_run(
            &dir.join("auth.json"),
            &dir.join("master.key"),
            &settings(
                Some("https://routrix.example.com"),
                Some(dir.join("missing"))
            ),
            &rng,
        )
        .is_err()
    );

    let dir = TempDir::new("bad-origin");
    let error = first_run(
        &dir.join("auth.json"),
        &dir.join("master.key"),
        &settings(Some("http://routrix.example.com"), None),
        &rng,
    )
    .unwrap_err();
    assert!(error.contains(ORIGIN_ENV), "{error}");
    assert!(fs::read_dir(&dir.path).unwrap().next().is_none());
}

#[test]
fn partial_state_is_reported_and_never_overwritten() {
    let rng = SystemRandom::new();
    for present in ["auth.json", "master.key", CLI_TOKEN_FILE_NAME] {
        let dir = TempDir::new("partial");
        write_private(&dir.join(present), b"keep me");
        let error = first_run(
            &dir.join("auth.json"),
            &dir.join("master.key"),
            &settings(Some("https://routrix.example.com"), None),
            &rng,
        )
        .unwrap_err();
        assert!(error.contains("partial state"), "{error}");
        assert_eq!(fs::read(dir.join(present)).unwrap(), b"keep me");
    }
}

#[test]
fn origin_mismatch_warns_only_when_the_origin_differs() {
    let configured = "https://routrix.example.com";
    assert_eq!(origin_mismatch_warning(configured, None), None);
    assert_eq!(origin_mismatch_warning(configured, Some("  ")), None);
    assert_eq!(
        origin_mismatch_warning(configured, Some("https://routrix.example.com/")),
        None
    );
    let warning = origin_mismatch_warning(configured, Some("https://new.example.com")).unwrap();
    assert!(warning.contains("https://new.example.com"), "{warning}");
    assert!(warning.contains(configured), "{warning}");
    assert!(origin_mismatch_warning(configured, Some("http://new.example.com")).is_some());
}

#[test]
fn health_check_address_maps_wildcards_to_loopback() {
    assert_eq!(
        health_check_address("0.0.0.0:20127".parse().unwrap()),
        "127.0.0.1:20127".parse().unwrap()
    );
    assert_eq!(
        health_check_address("[::]:20127".parse().unwrap()),
        "[::1]:20127".parse().unwrap()
    );
    assert_eq!(
        health_check_address("10.0.0.2:80".parse().unwrap()),
        "10.0.0.2:80".parse().unwrap()
    );
}

fn serve_once(status_line: &'static str) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        assert_eq!(line, "GET /health HTTP/1.1\r\n");
        let mut stream = stream;
        write!(stream, "{status_line}\r\ncontent-length: 2\r\n\r\nok").unwrap();
    });
    address
}

#[test]
fn health_check_passes_on_200_and_fails_otherwise() {
    let timeout = Duration::from_secs(5);
    assert!(health_check(serve_once("HTTP/1.1 200 OK"), timeout).is_ok());
    let error = health_check(serve_once("HTTP/1.1 503 Service Unavailable"), timeout).unwrap_err();
    assert!(error.contains("503"), "{error}");
    let closed = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    assert!(health_check(closed, Duration::from_millis(500)).is_err());
}
