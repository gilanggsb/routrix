mod config_tests;
mod cookie_tests;
mod session_tests;

use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

use super::{
    AuthConfig, AuthError, CookieTransport, MIN_PBKDF2_ITERATIONS, MIN_SESSION_LIFETIME_SECS,
    RandomSource,
};

pub(super) struct DeterministicRandom(AtomicU64);

impl DeterministicRandom {
    pub(super) fn new(seed: u64) -> Self {
        Self(AtomicU64::new(seed))
    }
}

impl RandomSource for DeterministicRandom {
    fn fill_bytes(&self, destination: &mut [u8]) -> Result<(), AuthError> {
        let start = self
            .0
            .fetch_add(destination.len() as u64, Ordering::Relaxed);
        for (offset, byte) in destination.iter_mut().enumerate() {
            *byte = start.wrapping_add(offset as u64) as u8;
        }
        Ok(())
    }
}

pub(super) fn test_path(name: &str) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    fs::canonicalize(std::env::temp_dir())
        .unwrap()
        .join(format!(
            "routrix-auth-{name}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ))
}

pub(super) fn default_origin(mode: CookieTransport) -> &'static str {
    match mode {
        CookieTransport::LoopbackHttp => "http://localhost:8080",
        CookieTransport::Https => "https://localhost:8443",
    }
}

pub(super) fn provisioned(mode: CookieTransport) -> AuthConfig {
    provisioned_with_origin(mode, default_origin(mode))
}

pub(super) fn provisioned_with_origin(mode: CookieTransport, origin: &str) -> AuthConfig {
    let path = test_path("config");
    AuthConfig::provision_with_random(
        &path,
        b"synthetic password",
        b"synthetic cli token",
        mode,
        origin,
        MIN_PBKDF2_ITERATIONS,
        MIN_SESSION_LIFETIME_SECS,
        &DeterministicRandom::new(1),
    )
    .unwrap();
    let config = AuthConfig::load(&path).unwrap();
    fs::remove_file(path).unwrap();
    config
}
