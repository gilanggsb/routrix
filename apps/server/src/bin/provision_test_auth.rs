use std::{fs, path::PathBuf};

use ring::rand::{SecureRandom, SystemRandom};
use server::{
    auth::{AuthConfig, CookieTransport, MIN_PBKDF2_ITERATIONS, MIN_SESSION_LIFETIME_SECS},
    keys::{FileExternalKeyProvider, KEY_LEN},
    security::create_new_private_file,
};

const SYNTHETIC_PASSWORD: &[u8] = b"routrix-owned-production-test-password";
const CLI_TOKEN_BYTES: usize = 32;
/// Origin used when `--origin` is not given: the local loopback server.
const DEFAULT_ORIGIN: &str = "http://127.0.0.1:20127";

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let mut positional = Vec::new();
    let mut key_file: Option<PathBuf> = None;
    let mut cli_token_file: Option<PathBuf> = None;
    let mut session_lifetime_secs: Option<u64> = None;
    let mut origin: Option<String> = None;

    while let Some(arg) = args.next() {
        if arg == "--key-file" {
            if key_file.is_some() {
                return Err("duplicate --key-file".into());
            }
            key_file = Some(
                args.next()
                    .map(PathBuf::from)
                    .ok_or("missing --key-file path")?,
            );
        } else if arg == "--cli-token-file" {
            if cli_token_file.is_some() {
                return Err("duplicate --cli-token-file".into());
            }
            cli_token_file = Some(
                args.next()
                    .map(PathBuf::from)
                    .ok_or("missing --cli-token-file path")?,
            );
        } else if arg == "--origin" {
            if origin.is_some() {
                return Err("duplicate --origin".into());
            }
            let raw = args.next().ok_or("missing --origin value")?;
            origin = Some(raw.into_string().map_err(|_| "invalid --origin value")?);
        } else if arg == "--session-lifetime" {
            if session_lifetime_secs.is_some() {
                return Err("duplicate --session-lifetime".into());
            }
            let raw = args.next().ok_or("missing --session-lifetime value")?;
            let parsed = raw
                .to_str()
                .ok_or("invalid --session-lifetime value")?
                .parse::<u64>()
                .map_err(|_| "invalid --session-lifetime integer")?;
            session_lifetime_secs = Some(parsed);
        } else {
            positional.push(PathBuf::from(arg));
        }
    }

    let path = positional.first().cloned().ok_or("missing output path")?;
    let input_path = positional.get(1).cloned();
    if positional.len() > 2 {
        return Err("unexpected argument".into());
    }

    let (transport, origin) = dashboard_origin(origin.as_deref().unwrap_or(DEFAULT_ORIGIN))?;

    let rng = SystemRandom::new();
    let mut password = match input_path {
        Some(input) => fs::read(input).map_err(|_| "credential input unavailable")?,
        None => SYNTHETIC_PASSWORD.to_vec(),
    };
    // Every install gets its own random CLI token. It is written to a private
    // file only when asked for; otherwise it is discarded and unusable.
    let mut cli_token = generate_cli_token(&rng)?;
    if let Some(token_path) = &cli_token_file {
        create_new_private_file(token_path, cli_token.as_bytes())
            .map_err(|_| "cli token output unavailable")?;
    }
    let provisioned = AuthConfig::provision(
        &path,
        &password,
        cli_token.as_bytes(),
        transport,
        &origin,
        MIN_PBKDF2_ITERATIONS,
        session_lifetime_secs.unwrap_or(MIN_SESSION_LIFETIME_SECS),
        &rng,
    );
    password.fill(0);
    zeroize_string(&mut cli_token);
    if let Err(error) = provisioned {
        if let Some(token_path) = &cli_token_file {
            let _ = fs::remove_file(token_path);
        }
        return Err(error.into());
    }

    if let Some(kf) = key_file {
        let mut key_bytes = [0u8; KEY_LEN];
        rng.fill(&mut key_bytes).map_err(|_| "csprng failed")?;
        FileExternalKeyProvider::provision(&kf, &key_bytes, 1)?;
        key_bytes.fill(0);
        // Seal the session key in auth.json with the new master key right away.
        let keys = FileExternalKeyProvider::load(&kf)?;
        AuthConfig::load_with_keys(&path, &keys)?;
    }
    Ok(())
}

/// Normalizes the dashboard origin and picks the cookie transport for it:
/// `https://` origins get `Secure` cookies for a server behind a TLS proxy,
/// and `http://` is allowed only for a loopback host.
fn dashboard_origin(raw: &str) -> Result<(CookieTransport, String), String> {
    const HINT: &str =
        "use https://<your-host> for a server, or an http:// loopback origin for local use";
    let parsed = url::Url::parse(raw.trim()).map_err(|_| format!("invalid --origin {raw:?}"))?;
    if !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.query().is_some()
        || parsed.fragment().is_some()
        || parsed.path() != "/"
    {
        return Err(format!(
            "--origin must be scheme, host and optional port only, got {raw:?}"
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
                    "--origin {raw:?} is plain http on a public host; {HINT}"
                ));
            }
            CookieTransport::LoopbackHttp
        }
        _ => {
            return Err(format!(
                "--origin {raw:?} has an unsupported scheme; {HINT}"
            ));
        }
    };
    Ok((transport, parsed.origin().ascii_serialization()))
}

/// Hex-encoded random CLI token from the system CSPRNG.
fn generate_cli_token(rng: &dyn SecureRandom) -> Result<String, &'static str> {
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

fn zeroize_string(value: &mut String) {
    let mut bytes = std::mem::take(value).into_bytes();
    bytes.fill(0);
}

#[cfg(test)]
mod tests {
    use super::*;
    use server::auth::LEGACY_SYNTHETIC_CLI_TOKEN;

    #[test]
    fn generated_cli_tokens_are_random_hex_and_never_the_legacy_constant() {
        let rng = SystemRandom::new();
        let first = generate_cli_token(&rng).unwrap();
        let second = generate_cli_token(&rng).unwrap();
        assert_eq!(first.len(), CLI_TOKEN_BYTES * 2);
        assert!(first.bytes().all(|b| b.is_ascii_hexdigit()));
        assert_ne!(first, second);
        assert_ne!(first, LEGACY_SYNTHETIC_CLI_TOKEN);
    }

    #[test]
    fn default_origin_stays_loopback_http() {
        assert_eq!(
            dashboard_origin(DEFAULT_ORIGIN).unwrap(),
            (CookieTransport::LoopbackHttp, DEFAULT_ORIGIN.to_owned())
        );
    }

    #[test]
    fn https_origin_selects_secure_cookies_and_is_normalized() {
        assert_eq!(
            dashboard_origin("https://Routrix.Example.com/").unwrap(),
            (
                CookieTransport::Https,
                "https://routrix.example.com".to_owned()
            )
        );
        assert_eq!(
            dashboard_origin("https://gw.example.com:8443").unwrap(),
            (
                CookieTransport::Https,
                "https://gw.example.com:8443".to_owned()
            )
        );
    }

    #[test]
    fn unsafe_or_malformed_origins_are_rejected() {
        for origin in [
            "http://routrix.example.com",
            "http://10.0.0.5:20127",
            "ftp://routrix.example.com",
            "https://routrix.example.com/dashboard",
            "https://user@routrix.example.com",
            "https://routrix.example.com/?x=1",
            "not a url",
        ] {
            assert!(
                dashboard_origin(origin).is_err(),
                "{origin} must be rejected"
            );
        }
    }

    #[test]
    fn provisioned_https_origin_round_trips_through_auth_config() {
        // Canonicalize: private-path checks reject symlinked ancestors, and the
        // macOS temp dir (/var/folders) is a symlink to /private/var.
        let dir = fs::canonicalize(std::env::temp_dir())
            .unwrap()
            .join(format!("routrix-provision-origin-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("auth.json");
        let (transport, origin) = dashboard_origin("https://routrix.example.com").unwrap();
        AuthConfig::provision(
            &path,
            b"server-password-0001",
            b"server-cli-token-0001",
            transport,
            &origin,
            MIN_PBKDF2_ITERATIONS,
            MIN_SESSION_LIFETIME_SECS,
            &SystemRandom::new(),
        )
        .unwrap();
        let loaded = AuthConfig::load(&path).unwrap();
        assert_eq!(loaded.cookie_transport(), CookieTransport::Https);
        assert_eq!(loaded.canonical_origin(), "https://routrix.example.com");
        let _ = fs::remove_dir_all(&dir);
    }
}
