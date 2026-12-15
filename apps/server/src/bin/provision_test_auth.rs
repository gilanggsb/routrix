use std::{fs, path::PathBuf};

use ring::rand::{SecureRandom, SystemRandom};
use server::{
    auth::{AuthConfig, CookieTransport, MIN_PBKDF2_ITERATIONS, MIN_SESSION_LIFETIME_SECS},
    keys::{FileExternalKeyProvider, KEY_LEN},
    security::create_new_private_file,
};

const SYNTHETIC_PASSWORD: &[u8] = b"routrix-owned-production-test-password";
const CLI_TOKEN_BYTES: usize = 32;
const ORIGIN: &str = "http://127.0.0.1:20127";

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let mut positional = Vec::new();
    let mut key_file: Option<PathBuf> = None;
    let mut cli_token_file: Option<PathBuf> = None;
    let mut session_lifetime_secs: Option<u64> = None;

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
        CookieTransport::LoopbackHttp,
        ORIGIN,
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
    }
    Ok(())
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
}
