use std::{fs, path::PathBuf};

use ring::rand::SystemRandom;
use server::auth::{AuthConfig, CookieTransport, MIN_PBKDF2_ITERATIONS, MIN_SESSION_LIFETIME_SECS};

const SYNTHETIC_PASSWORD: &[u8] = b"routrix-owned-production-test-password";
const SYNTHETIC_CLI_TOKEN: &[u8] = b"routrix-owned-production-test-cli-token";
const ORIGIN: &str = "http://127.0.0.1:20127";

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let path = args
        .next()
        .map(PathBuf::from)
        .ok_or("missing output path")?;
    let input_path = args.next().map(PathBuf::from);
    if args.next().is_some() {
        return Err("unexpected argument".into());
    }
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
        MIN_SESSION_LIFETIME_SECS,
        &SystemRandom::new(),
    )?;
    password.fill(0);
    Ok(())
}
