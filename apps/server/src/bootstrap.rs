//! First-run provisioning and the container health check.
//!
//! A server started with `--auth-config`, `--data-dir` and `--key-file` on an
//! empty data folder provisions itself when `ROUTRIX_ORIGIN` is set: it writes
//! the auth config, the master key and a CLI token, with the password from
//! `ROUTRIX_INITIAL_PASSWORD_FILE` or a generated one that must be changed at
//! the first login. This is what lets the published image start with a single
//! `docker compose up`.

use std::{
    fs,
    io::{ErrorKind, Read, Write},
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpStream},
    path::{Path, PathBuf},
    time::Duration,
};

use ring::rand::SecureRandom;

use crate::{
    auth::{AuthConfig, CookieTransport, MIN_PASSWORD_BYTES, MIN_PBKDF2_ITERATIONS},
    keys::{FileExternalKeyProvider, KEY_LEN},
    security::create_new_private_file,
};

/// Dashboard origin for first-run provisioning.
pub const ORIGIN_ENV: &str = "ROUTRIX_ORIGIN";
/// File with the first password; without it a password is generated.
pub const INITIAL_PASSWORD_FILE_ENV: &str = "ROUTRIX_INITIAL_PASSWORD_FILE";
/// Session lifetime written at first run, as `make provision` does.
pub const FIRST_RUN_SESSION_LIFETIME_SECS: u64 = 900;
/// Name of the CLI token file, next to the auth config.
pub const CLI_TOKEN_FILE_NAME: &str = "cli-token";

const CLI_TOKEN_BYTES: usize = 32;
const GENERATED_PASSWORD_LEN: usize = 24;
/// Letters and digits without look-alikes (no 0/O, 1/l/I).
const PASSWORD_ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789";

/// Normalizes a dashboard origin and picks the cookie transport for it:
/// `https://` origins get `Secure` cookies for a server behind a TLS proxy,
/// and `http://` is allowed only for a loopback host.
pub fn dashboard_origin(raw: &str) -> Result<(CookieTransport, String), String> {
    const HINT: &str =
        "use https://<your-host> for a server, or an http:// loopback origin for local use";
    let parsed = url::Url::parse(raw.trim()).map_err(|_| format!("invalid origin {raw:?}"))?;
    if !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.query().is_some()
        || parsed.fragment().is_some()
        || parsed.path() != "/"
    {
        return Err(format!(
            "the origin must be scheme, host and optional port only, got {raw:?}"
        ));
    }
    let transport = match parsed.scheme() {
        "https" => CookieTransport::Https,
        "http" => {
            let loopback = match parsed.host() {
                Some(url::Host::Ipv4(address)) => address.is_loopback(),
                Some(url::Host::Ipv6(address)) => address.is_loopback(),
                Some(url::Host::Domain(domain)) => domain.eq_ignore_ascii_case("localhost"),
                None => false,
            };
            if !loopback {
                return Err(format!(
                    "origin {raw:?} is plain http on a public host; {HINT}"
                ));
            }
            CookieTransport::LoopbackHttp
        }
        _ => return Err(format!("origin {raw:?} has an unsupported scheme; {HINT}")),
    };
    Ok((transport, parsed.origin().ascii_serialization()))
}

/// Hex-encoded random CLI token from the system CSPRNG.
pub fn generate_cli_token(rng: &dyn SecureRandom) -> Result<String, &'static str> {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut bytes = [0u8; CLI_TOKEN_BYTES];
    rng.fill(&mut bytes).map_err(|_| "csprng failed")?;
    let mut token = String::with_capacity(CLI_TOKEN_BYTES * 2);
    for byte in bytes {
        token.push(HEX[(byte >> 4) as usize] as char);
        token.push(HEX[(byte & 0x0f) as usize] as char);
    }
    bytes.fill(0);
    Ok(token)
}

/// A random password of letters and digits (about 140 bits), easy to copy
/// from a log line.
pub fn generate_password(rng: &dyn SecureRandom) -> Result<String, &'static str> {
    // Rejection sampling keeps every character equally likely.
    let limit = (256 / PASSWORD_ALPHABET.len() * PASSWORD_ALPHABET.len()) as u8;
    let mut password = String::with_capacity(GENERATED_PASSWORD_LEN);
    let mut buffer = [0u8; 64];
    while password.len() < GENERATED_PASSWORD_LEN {
        rng.fill(&mut buffer).map_err(|_| "csprng failed")?;
        for byte in buffer {
            if byte < limit && password.len() < GENERATED_PASSWORD_LEN {
                password.push(PASSWORD_ALPHABET[byte as usize % PASSWORD_ALPHABET.len()] as char);
            }
        }
    }
    buffer.fill(0);
    Ok(password)
}

/// Where the provisioned files go.
#[derive(Debug, Clone)]
pub struct InstallPaths {
    pub auth_config: PathBuf,
    pub key_file: PathBuf,
    pub cli_token_file: Option<PathBuf>,
}

/// Writes a new install: CLI token file (when asked for), auth config and
/// master key, with the session key sealed right away. When
/// `require_password_change` is set, the dashboard stays behind the
/// change-password gate until the password is changed. Files written before a
/// failure are removed, so a failed run leaves no partial state.
pub fn provision_install(
    paths: &InstallPaths,
    origin: &str,
    session_lifetime_secs: u64,
    password: &[u8],
    require_password_change: bool,
    rng: &dyn SecureRandom,
) -> Result<(), String> {
    let (transport, origin) = dashboard_origin(origin)?;
    let mut written: Vec<&Path> = Vec::new();
    let result = (|| -> Result<(), String> {
        let mut cli_token = generate_cli_token(rng)?;
        if let Some(token_path) = &paths.cli_token_file {
            let created = create_new_private_file(token_path, cli_token.as_bytes());
            if created.is_err() {
                zeroize_string(&mut cli_token);
                return Err(format!(
                    "cannot write the CLI token file {}",
                    token_path.display()
                ));
            }
            written.push(token_path);
        }
        let provisioned = AuthConfig::provision(
            &paths.auth_config,
            password,
            cli_token.as_bytes(),
            transport,
            &origin,
            MIN_PBKDF2_ITERATIONS,
            session_lifetime_secs,
            rng,
        );
        zeroize_string(&mut cli_token);
        provisioned.map_err(|error| {
            format!(
                "cannot write the auth config {}: {error}",
                paths.auth_config.display()
            )
        })?;
        written.push(&paths.auth_config);
        if require_password_change {
            AuthConfig::require_password_change(&paths.auth_config).map_err(|error| {
                format!(
                    "cannot flag the auth config {}: {error}",
                    paths.auth_config.display()
                )
            })?;
        }

        let mut key_bytes = [0u8; KEY_LEN];
        rng.fill(&mut key_bytes).map_err(|_| "csprng failed")?;
        let key_written = FileExternalKeyProvider::provision(&paths.key_file, &key_bytes, 1);
        key_bytes.fill(0);
        key_written.map_err(|error| {
            format!(
                "cannot write the key file {}: {error}",
                paths.key_file.display()
            )
        })?;
        written.push(&paths.key_file);
        // Seal the session key in the auth config with the new master key.
        let keys = FileExternalKeyProvider::load(&paths.key_file)
            .map_err(|error| format!("cannot load the new key file: {error}"))?;
        AuthConfig::load_with_keys(&paths.auth_config, &keys)
            .map_err(|error| format!("cannot seal the auth config: {error}"))?;
        Ok(())
    })();
    if result.is_err() {
        for path in written {
            let _ = fs::remove_file(path);
        }
    }
    result
}

/// What the first-run check did.
#[derive(Debug, PartialEq, Eq)]
pub enum FirstRun {
    /// The auth config and key file were already there.
    AlreadyProvisioned,
    /// A new install was written. `generated_password` holds the password
    /// when none was given; it must be changed at the first login.
    Provisioned {
        origin: String,
        generated_password: Option<String>,
    },
}

/// First-run settings, read from the environment by the server binary.
#[derive(Debug, Default, Clone)]
pub struct FirstRunSettings {
    pub origin: Option<String>,
    pub initial_password_file: Option<PathBuf>,
}

fn exists(path: &Path) -> Result<bool, String> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
        Err(_) => Err(format!("cannot inspect {}", path.display())),
    }
}

/// Reads the first password from a file. One trailing newline is dropped, so a
/// file written with `echo` holds what was typed.
fn read_password_file(path: &Path) -> Result<Vec<u8>, String> {
    let mut password = fs::read(path).map_err(|_| {
        format!(
            "cannot read the initial password file {} (set by {INITIAL_PASSWORD_FILE_ENV})",
            path.display()
        )
    })?;
    if password.last() == Some(&b'\n') {
        password.pop();
        if password.last() == Some(&b'\r') {
            password.pop();
        }
    }
    if password.len() < MIN_PASSWORD_BYTES {
        password.fill(0);
        return Err(format!(
            "the initial password in {} is shorter than {MIN_PASSWORD_BYTES} bytes",
            path.display()
        ));
    }
    Ok(password)
}

/// Provisions an empty data folder when an origin is configured. A folder that
/// already holds the auth config and key file is left alone; one that holds
/// only some of the files is reported, never overwritten.
pub fn first_run(
    auth_config: &Path,
    key_file: &Path,
    settings: &FirstRunSettings,
    rng: &dyn SecureRandom,
) -> Result<FirstRun, String> {
    let cli_token_file = auth_config.with_file_name(CLI_TOKEN_FILE_NAME);
    let found = (
        exists(auth_config)?,
        exists(key_file)?,
        exists(&cli_token_file)?,
    );
    match found {
        (true, true, _) => return Ok(FirstRun::AlreadyProvisioned),
        (false, false, false) => {}
        _ => {
            return Err(format!(
                "partial state: some of {}, {} and {} exist but not all. Restore the missing \
                 files from a backup, or remove the others to start over.",
                auth_config.display(),
                key_file.display(),
                cli_token_file.display()
            ));
        }
    }
    let Some(origin) = settings
        .origin
        .as_deref()
        .map(str::trim)
        .filter(|o| !o.is_empty())
    else {
        return Err(format!(
            "no auth config at {}. Set {ORIGIN_ENV} (for example https://routrix.example.com) \
             to provision it at the first start, or run provision_test_auth.",
            auth_config.display()
        ));
    };
    let (_, normalized) =
        dashboard_origin(origin).map_err(|error| format!("{ORIGIN_ENV}: {error}"))?;
    let (mut password, generated) = match &settings.initial_password_file {
        Some(path) => (read_password_file(path)?, false),
        None => (generate_password(rng)?.into_bytes(), true),
    };
    let paths = InstallPaths {
        auth_config: auth_config.to_path_buf(),
        key_file: key_file.to_path_buf(),
        cli_token_file: Some(cli_token_file),
    };
    let result = provision_install(
        &paths,
        &normalized,
        FIRST_RUN_SESSION_LIFETIME_SECS,
        &password,
        generated,
        rng,
    );
    let generated_password = if generated {
        String::from_utf8(password.clone()).ok()
    } else {
        None
    };
    password.fill(0);
    result?;
    Ok(FirstRun::Provisioned {
        origin: normalized,
        generated_password,
    })
}

/// Applies `ROUTRIX_ORIGIN` to an existing auth config at every start. When it
/// is set and differs from the stored origin, the file is rewritten (atomic,
/// 0600) and the rewritten config is returned with the old and new origin.
/// Unset, empty or equal: nothing changes and nothing is written. An invalid
/// origin or a failed write is an error and leaves the file untouched.
pub fn apply_env_origin(
    path: &Path,
    keys: &dyn crate::keys::ExternalKeyProvider,
    current: AuthConfig,
    env_origin: Option<&str>,
) -> Result<(AuthConfig, Option<(String, String)>), String> {
    let Some(raw) = env_origin.map(str::trim).filter(|o| !o.is_empty()) else {
        return Ok((current, None));
    };
    let (transport, normalized) =
        dashboard_origin(raw).map_err(|error| format!("{ORIGIN_ENV}: {error}"))?;
    if normalized == current.canonical_origin() && transport == current.cookie_transport() {
        return Ok((current, None));
    }
    let previous = current.canonical_origin().to_owned();
    let rewritten = AuthConfig::rewrite_origin(path, keys, transport, &normalized).map_err(
        |error| {
            format!(
                "cannot change the origin in {} to {normalized}: {error}",
                path.display()
            )
        },
    )?;
    Ok((rewritten, Some((previous, normalized))))
}

/// The address to probe for a server listening on `bind`: a wildcard bind is
/// reached over loopback of the same family.
pub fn health_check_address(bind: SocketAddr) -> SocketAddr {
    let ip = match bind.ip() {
        IpAddr::V4(ip) if ip.is_unspecified() => IpAddr::V4(Ipv4Addr::LOCALHOST),
        IpAddr::V6(ip) if ip.is_unspecified() => IpAddr::V6(Ipv6Addr::LOCALHOST),
        ip => ip,
    };
    SocketAddr::new(ip, bind.port())
}

/// Asks the server at `address` for `/health` and succeeds on `200`. Used as
/// the container health check, since the image has no shell or curl.
pub fn health_check(address: SocketAddr, timeout: Duration) -> Result<(), String> {
    let mut stream = TcpStream::connect_timeout(&address, timeout)
        .map_err(|error| format!("cannot connect to {address}: {error}"))?;
    stream
        .set_read_timeout(Some(timeout))
        .and_then(|()| stream.set_write_timeout(Some(timeout)))
        .map_err(|error| format!("cannot set timeouts: {error}"))?;
    stream
        .write_all(b"GET /health HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
        .map_err(|error| format!("cannot send the request: {error}"))?;
    let mut response = [0u8; 64];
    let mut read = 0;
    while read < 12 {
        match stream.read(&mut response[read..]) {
            Ok(0) => break,
            Ok(count) => read += count,
            Err(error) => return Err(format!("cannot read the response: {error}")),
        }
    }
    let status_line = String::from_utf8_lossy(&response[..read]);
    if status_line.starts_with("HTTP/1.1 200") || status_line.starts_with("HTTP/1.0 200") {
        Ok(())
    } else {
        let status = status_line.lines().next().unwrap_or("").trim();
        Err(format!("unhealthy: {status}"))
    }
}

fn zeroize_string(value: &mut String) {
    let mut bytes = std::mem::take(value).into_bytes();
    bytes.fill(0);
}

#[cfg(test)]
#[path = "bootstrap_tests.rs"]
mod tests;
