use std::sync::Arc;

use tokio::sync::Semaphore;

use crate::{
    api::{ApiError, ManualClock, ReauthCredential, strict_reauth_credential},
    auth::{CookieTransport, MAX_SECRET_BYTES},
    shared::http::{
        Authenticated, production_state, verify_reauth_credential, verify_sensitive_reauth,
    },
};

use super::helpers::{CLI_TOKEN, PASSWORD, auth_config};

#[tokio::test]
async fn bounded_blocking_and_reauth_contracts() {
    let raw_config = auth_config(CookieTransport::LoopbackHttp);
    let config = Arc::new(raw_config.clone());
    let semaphore = Arc::new(Semaphore::new(1));
    let held = semaphore.clone().try_acquire_owned().unwrap();
    assert_eq!(
        verify_reauth_credential(
            config.clone(),
            semaphore.clone(),
            ReauthCredential::Password(PASSWORD.as_bytes().to_vec())
        )
        .await,
        Err(ApiError::Limited)
    );
    drop(held);
    assert!(
        verify_reauth_credential(
            config.clone(),
            semaphore.clone(),
            ReauthCredential::Password(PASSWORD.as_bytes().to_vec())
        )
        .await
        .is_ok()
    );
    assert!(
        verify_reauth_credential(
            config.clone(),
            semaphore.clone(),
            ReauthCredential::CliToken(CLI_TOKEN.as_bytes().to_vec())
        )
        .await
        .is_ok()
    );
    for credential in [
        ReauthCredential::Password(Vec::new()),
        ReauthCredential::Password(b"invalid".to_vec()),
        ReauthCredential::CliToken(b"invalid".to_vec()),
        ReauthCredential::CliToken(vec![b'x'; MAX_SECRET_BYTES + 1]),
    ] {
        assert!(
            verify_reauth_credential(config.clone(), semaphore.clone(), credential)
                .await
                .is_err()
        );
    }
    assert!(strict_reauth_credential(&[], &[]).is_err());
    assert!(strict_reauth_credential(&[PASSWORD.as_bytes()], &[CLI_TOKEN.as_bytes()]).is_err());
    assert!(strict_reauth_credential(&[PASSWORD.as_bytes(), PASSWORD.as_bytes()], &[]).is_err());
    assert!(strict_reauth_credential(&[], &[CLI_TOKEN.as_bytes(), CLI_TOKEN.as_bytes()]).is_err());
    let oversized = vec![b'x'; MAX_SECRET_BYTES + 1];
    assert!(strict_reauth_credential(&[&oversized], &[]).is_err());

    let clock = Arc::new(ManualClock::new(9_000));
    let state = production_state(Some(raw_config), clock);
    let token = state
        .config()
        .unwrap()
        .session_codec()
        .issue(9_000)
        .unwrap();
    let claims = state
        .config()
        .unwrap()
        .session_codec()
        .verify(&token, 9_000)
        .unwrap();
    state
        .active
        .lock()
        .unwrap()
        .insert(claims.id(), claims.expires_at());
    let active = Authenticated { claims };
    assert!(
        verify_sensitive_reauth(
            &state,
            &active,
            ReauthCredential::Password(PASSWORD.as_bytes().to_vec())
        )
        .await
        .is_ok()
    );
}

#[tokio::test]
async fn legacy_public_cli_token_is_never_accepted_for_reauth() {
    use ring::rand::SystemRandom;

    use crate::auth::{
        AuthConfig, LEGACY_SYNTHETIC_CLI_TOKEN, MIN_PBKDF2_ITERATIONS, MIN_SESSION_LIFETIME_SECS,
    };

    // An auth config provisioned by older tooling still verifies the public
    // token; the re-auth gate must refuse it anyway.
    let path = super::helpers::temp_test_dir("legacy-cli-token");
    AuthConfig::provision(
        &path,
        PASSWORD.as_bytes(),
        LEGACY_SYNTHETIC_CLI_TOKEN.as_bytes(),
        CookieTransport::LoopbackHttp,
        "http://localhost:20127",
        MIN_PBKDF2_ITERATIONS,
        MIN_SESSION_LIFETIME_SECS,
        &SystemRandom::new(),
    )
    .unwrap();
    let raw_config = AuthConfig::load(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    assert!(
        raw_config
            .verify_cli_token(LEGACY_SYNTHETIC_CLI_TOKEN.as_bytes())
            .is_ok()
    );

    let config = Arc::new(raw_config);
    let semaphore = Arc::new(Semaphore::new(1));
    assert_eq!(
        verify_reauth_credential(
            config.clone(),
            semaphore.clone(),
            ReauthCredential::CliToken(LEGACY_SYNTHETIC_CLI_TOKEN.as_bytes().to_vec())
        )
        .await,
        Err(ApiError::Denied)
    );
    assert!(
        verify_reauth_credential(
            config,
            semaphore,
            ReauthCredential::Password(PASSWORD.as_bytes().to_vec())
        )
        .await
        .is_ok()
    );
}
