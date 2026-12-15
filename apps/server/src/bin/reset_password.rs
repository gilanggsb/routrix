use std::{
    ffi::OsString,
    fmt, fs,
    io::ErrorKind,
    path::{Path, PathBuf},
    process::ExitCode,
};

use ring::rand::SystemRandom;
use server::{
    auth::{AuthConfig, DEFAULT_PASSWORD},
    shared::http::resolve_auth_config_path,
};

#[derive(Debug)]
enum ResetError {
    Usage(String),
    MissingConfig(PathBuf),
    Failed(String),
}

impl fmt::Display for ResetError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Usage(message) => write!(formatter, "{message}"),
            Self::MissingConfig(path) => {
                write!(
                    formatter,
                    "auth config not found at {}: run make provision",
                    path.display()
                )
            }
            Self::Failed(message) => write!(formatter, "{message}"),
        }
    }
}

fn parse_args<I>(args: I) -> Result<PathBuf, ResetError>
where
    I: IntoIterator<Item = OsString>,
{
    let mut paths = args.into_iter().map(PathBuf::from);
    let path = paths
        .next()
        .ok_or_else(|| ResetError::Usage("usage: reset_password <auth-config-path>".to_owned()))?;
    if paths.next().is_some() {
        return Err(ResetError::Usage(
            "unexpected argument; usage: reset_password <auth-config-path>".to_owned(),
        ));
    }
    Ok(path)
}

fn reset_password_at(path: &Path) -> Result<String, ResetError> {
    let resolved = resolve_auth_config_path(path.to_path_buf());
    match fs::symlink_metadata(&resolved) {
        Ok(_) => {}
        Err(error) if error.kind() == ErrorKind::NotFound => {
            return Err(ResetError::MissingConfig(resolved));
        }
        Err(_) => {
            return Err(ResetError::Failed(format!(
                "failed to inspect auth config at {}",
                resolved.display()
            )));
        }
    }

    let rng = SystemRandom::new();
    AuthConfig::reset_password(&resolved, DEFAULT_PASSWORD.as_bytes(), &rng).map_err(|error| {
        ResetError::Failed(format!(
            "failed to reset password in {}: {error}",
            resolved.display()
        ))
    })?;

    Ok(format!(
        "Password reset to default in {}. Restart the server for changes to take effect.",
        resolved.display()
    ))
}

fn run<I>(args: I) -> Result<String, ResetError>
where
    I: IntoIterator<Item = OsString>,
{
    let path = parse_args(args)?;
    reset_password_at(&path)
}

fn main() -> ExitCode {
    match run(std::env::args_os().skip(1)) {
        Ok(message) => {
            println!("{message}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU64, Ordering};

    use ring::rand::SecureRandom;
    use server::{
        auth::{CookieTransport, MIN_PBKDF2_ITERATIONS},
        keys::{FileExternalKeyProvider, KEY_LEN},
    };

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
                    "routrix-reset-password-{label}-{}-{}",
                    std::process::id(),
                    NEXT.fetch_add(1, Ordering::Relaxed)
                ));
            fs::create_dir_all(&root).unwrap();
            Self { path: root }
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    #[test]
    fn reset_sets_default_password_and_preserves_state_and_prints_restart_notice() {
        let dir = TempDir::new("ok");
        let auth_path = dir.path.join("auth.json");
        let key_path = dir.path.join("master.key");
        let data_dir = dir.path.join("data");
        fs::create_dir_all(&data_dir).unwrap();
        let data_file = data_dir.join("sentinel.db");
        fs::write(&data_file, b"persisted-data-bytes").unwrap();

        let rng = SystemRandom::new();
        AuthConfig::provision(
            &auth_path,
            b"custom-user-password-999",
            b"custom-cli-token-999",
            CookieTransport::LoopbackHttp,
            "http://127.0.0.1:20127",
            MIN_PBKDF2_ITERATIONS,
            900,
            &rng,
        )
        .unwrap();

        let mut key_bytes = [0u8; KEY_LEN];
        rng.fill(&mut key_bytes).unwrap();
        FileExternalKeyProvider::provision(&key_path, &key_bytes, 1).unwrap();

        let before = AuthConfig::load(&auth_path).unwrap();
        let key_before = fs::read(&key_path).unwrap();
        let data_before = fs::read(&data_file).unwrap();
        let session_before = before.session_codec().issue(100).unwrap();

        let message = run(vec![auth_path.as_os_str().to_os_string()]).unwrap();
        assert!(message.to_ascii_lowercase().contains("restart the server"));

        let after = AuthConfig::load(&auth_path).unwrap();
        assert!(after.verify_password(DEFAULT_PASSWORD.as_bytes()).is_ok());
        assert!(after.verify_password(b"custom-user-password-999").is_err());
        assert!(after.verify_cli_token(b"custom-cli-token-999").is_ok());
        assert_eq!(after.cookie_transport(), before.cookie_transport());
        assert_eq!(
            after.session_lifetime_secs(),
            before.session_lifetime_secs()
        );
        assert_eq!(after.canonical_origin(), before.canonical_origin());
        assert!(after.session_codec().verify(&session_before, 100).is_ok());

        assert_eq!(fs::read(&key_path).unwrap(), key_before);
        assert_eq!(fs::read(&data_file).unwrap(), data_before);

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(&auth_path).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
    }

    #[test]
    fn missing_auth_config_returns_run_make_provision_error() {
        let dir = TempDir::new("missing");
        let missing = dir.path.join("auth.json");

        let error = run(vec![missing.as_os_str().to_os_string()]).unwrap_err();
        assert!(error.to_string().contains("run make provision"));
        assert!(!missing.exists());
    }

    #[test]
    fn bare_filename_is_resolved_against_the_current_directory() {
        let name = format!("routrix-reset-password-absent-{}.json", std::process::id());

        let error = run(vec![OsString::from(&name)]).unwrap_err();

        let expected = std::env::current_dir().unwrap().join(&name);
        assert!(matches!(error, ResetError::MissingConfig(path) if path == expected));
    }

    #[test]
    fn parse_args_requires_single_path() {
        assert!(matches!(
            parse_args(Vec::<OsString>::new()),
            Err(ResetError::Usage(_))
        ));
        assert!(matches!(
            parse_args(vec![OsString::from("a"), OsString::from("b")]),
            Err(ResetError::Usage(_))
        ));
        assert_eq!(
            parse_args(vec![OsString::from("state/auth.json")]).unwrap(),
            PathBuf::from("state/auth.json")
        );
    }
}
