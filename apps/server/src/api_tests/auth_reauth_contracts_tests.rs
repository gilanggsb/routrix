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
