use std::sync::Arc;

use axum::http::{HeaderMap, HeaderValue};
use tokio::sync::Semaphore;

use crate::features::auth::{AuthConfig, LEGACY_SYNTHETIC_CLI_TOKEN, MAX_SECRET_BYTES};
use crate::shared::alloc::release_free_memory_blocking;

use super::{ApiError, Authenticated, CLI_TOKEN_HEADER, ProductionState, REAUTH_PASSWORD_HEADER};

/// Sensitive-operation re-authentication contract.
pub enum ReauthCredential {
    Password(Vec<u8>),
    CliToken(Vec<u8>),
}

pub fn strict_reauth_credential(
    password_values: &[&[u8]],
    cli_values: &[&[u8]],
) -> Result<ReauthCredential, ApiError> {
    match (password_values, cli_values) {
        ([password], []) if !password.is_empty() && password.len() <= MAX_SECRET_BYTES => {
            Ok(ReauthCredential::Password(password.to_vec()))
        }
        ([], [cli]) if !cli.is_empty() && cli.len() <= MAX_SECRET_BYTES => {
            Ok(ReauthCredential::CliToken(cli.to_vec()))
        }
        _ => Err(ApiError::Denied),
    }
}

pub(crate) async fn reauth_header_gate(
    state: &ProductionState,
    authenticated: &Authenticated,
    headers: &HeaderMap,
) -> Result<(), ApiError> {
    let password_values: Vec<&[u8]> = headers
        .get_all(REAUTH_PASSWORD_HEADER)
        .iter()
        .map(HeaderValue::as_bytes)
        .collect();
    let cli_values: Vec<&[u8]> = headers
        .get_all(CLI_TOKEN_HEADER)
        .iter()
        .map(HeaderValue::as_bytes)
        .collect();
    let credential = strict_reauth_credential(&password_values, &cli_values)?;
    verify_sensitive_reauth(state, authenticated, credential).await
}

pub(crate) async fn verify_sensitive_reauth(
    state: &ProductionState,
    _active_session: &Authenticated,
    credential: ReauthCredential,
) -> Result<(), ApiError> {
    verify_reauth_credential(state.config()?, state.blocking.clone(), credential).await
}

pub(crate) async fn verify_reauth_credential(
    config: Arc<AuthConfig>,
    semaphore: Arc<Semaphore>,
    credential: ReauthCredential,
) -> Result<(), ApiError> {
    let bytes = match &credential {
        ReauthCredential::Password(bytes) | ReauthCredential::CliToken(bytes) => bytes,
    };
    if bytes.is_empty() || bytes.len() > MAX_SECRET_BYTES {
        return Err(ApiError::Denied);
    }
    if matches!(&credential, ReauthCredential::CliToken(value) if value.as_slice() == LEGACY_SYNTHETIC_CLI_TOKEN.as_bytes())
    {
        return Err(ApiError::Denied);
    }
    let permit = semaphore
        .try_acquire_owned()
        .map_err(|_| ApiError::Limited)?;
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        let verified = match credential {
            ReauthCredential::Password(value) => config.verify_password(&value),
            ReauthCredential::CliToken(value) => config.verify_cli_token(&value),
        };
        release_free_memory_blocking();
        verified
    })
    .await
    .map_err(|_| ApiError::Unavailable)?
    .map_err(|_| ApiError::Denied)
}
