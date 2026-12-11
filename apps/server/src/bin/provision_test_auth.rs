use std::{fs, path::PathBuf};

use ring::rand::{SecureRandom, SystemRandom};
use server::{
    auth::{AuthConfig, CookieTransport, MIN_PBKDF2_ITERATIONS, MIN_SESSION_LIFETIME_SECS},
    keys::{FileExternalKeyProvider, KEY_LEN},
};

const SYNTHETIC_PASSWORD: &[u8] = b"routrix-owned-production-test-password";
const SYNTHETIC_CLI_TOKEN: &[u8] = b"routrix-owned-production-test-cli-token";
const ORIGIN: &str = "http://127.0.0.1:20127";

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let mut positional = Vec::new();
    let mut key_file: Option<PathBuf> = None;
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
    AuthConfig::provision(
        &path,
        &password,
        SYNTHETIC_CLI_TOKEN,
        CookieTransport::LoopbackHttp,
        ORIGIN,
        MIN_PBKDF2_ITERATIONS,
        session_lifetime_secs.unwrap_or(MIN_SESSION_LIFETIME_SECS),
        &rng,
    )?;
    password.fill(0);

    if let Some(kf) = key_file {
        let mut key_bytes = [0u8; KEY_LEN];
        rng.fill(&mut key_bytes).map_err(|_| "csprng failed")?;
        FileExternalKeyProvider::provision(&kf, &key_bytes, 1)?;
        key_bytes.fill(0);
    }
    Ok(())
}
