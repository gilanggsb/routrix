//! A stored provider secret may only move to another origin when the caller
//! proves the dashboard password (or the CLI token) again. A `{{NAME}}` header
//! reference counts as a stored secret.

use std::{collections::HashSet, future::Future};

use axum::http::HeaderMap;
use serde_json::Value;
use tokio::sync::MutexGuard;
use url::Url;

use super::custom_headers::header_refs;
use crate::{
    features::models::candidate_repo::resolve_connection_base_url,
    shared::{
        db_core::{ProviderConnectionRecord, ProviderNodeRecord},
        http::{
            ApiError, Authenticated, CLI_TOKEN_HEADER, ProductionState, REAUTH_PASSWORD_HEADER,
            reauth_header_gate,
        },
        storage::for_each_sensitive_string,
    },
};

/// Scheme, host, and effective port. `None` when the URL does not parse.
fn origin(url: &str) -> Option<(String, String, Option<u16>)> {
    let url = Url::parse(url).ok()?;
    let host = url.host_str()?.to_owned();
    Some((url.scheme().to_owned(), host, url.port_or_known_default()))
}

/// Losing the destination is safe; gaining or changing it is not. A URL that
/// does not parse counts as a change.
fn destination_moves(before: Option<&str>, after: Option<&str>) -> bool {
    match (before, after) {
        (_, None) => false,
        (None, Some(_)) => true,
        (Some(before), Some(after)) => match (origin(before), origin(after)) {
            (Some(before), Some(after)) => before != after,
            _ => true,
        },
    }
}

fn sensitive_strings(data: &Value) -> HashSet<String> {
    let mut found = HashSet::new();
    for_each_sensitive_string(data, &mut |text| {
        found.insert(text.to_owned());
    });
    found
}

fn base_url(provider: &str, data: &Value, nodes: &[ProviderNodeRecord]) -> Option<String> {
    resolve_connection_base_url(provider, data.as_object(), nodes)
}

/// Each side is `(provider, data)`; `next` data already holds the preserved
/// secrets. True when a stored secret is kept and its destination moves, or when
/// a header reference is added or its destination moves.
pub(crate) fn connection_update_moves_secret(
    stored: (&str, &Value),
    next: (&str, &Value),
    nodes: &[ProviderNodeRecord],
) -> bool {
    let moves = destination_moves(
        base_url(stored.0, stored.1, nodes).as_deref(),
        base_url(next.0, next.1, nodes).as_deref(),
    );
    let refs = header_refs(&next.1["headers"]);
    let adds_ref = !refs.is_subset(&header_refs(&stored.1["headers"]));
    let keeps_secret = !sensitive_strings(stored.1).is_disjoint(&sensitive_strings(next.1));
    adds_ref || (moves && (keeps_secret || !refs.is_empty()))
}

/// True when changing the node set from `before` to `after` moves the secret of
/// any connection, active or not.
pub(crate) fn node_change_moves_secret(
    connections: &[ProviderConnectionRecord],
    before: &[ProviderNodeRecord],
    after: &[ProviderNodeRecord],
) -> bool {
    connections.iter().any(|conn| {
        (!sensitive_strings(&conn.data).is_empty()
            || !header_refs(&conn.data["headers"]).is_empty())
            && destination_moves(
                base_url(&conn.provider, &conn.data, before).as_deref(),
                base_url(&conn.provider, &conn.data, after).as_deref(),
            )
    })
}

pub(crate) async fn require_reauth(
    state: &ProductionState,
    authenticated: &Authenticated,
    headers: &HeaderMap,
) -> Result<(), ApiError> {
    if !headers.contains_key(REAUTH_PASSWORD_HEADER) && !headers.contains_key(CLI_TOKEN_HEADER) {
        return Err(ApiError::ReauthRequired);
    }
    reauth_header_gate(state, authenticated, headers).await
}

/// Returns the destination lock once the write is allowed. `moves_secret` runs
/// under the lock. The password hash runs without it: a caller who proves the
/// password may move the secret, so nothing needs a second check afterwards.
pub(crate) async fn lock_destination<'a, F, Fut>(
    state: &'a ProductionState,
    authenticated: &Authenticated,
    headers: &HeaderMap,
    moves_secret: F,
) -> Result<MutexGuard<'a, ()>, ApiError>
where
    F: FnOnce() -> Fut,
    Fut: Future<Output = Result<bool, ApiError>>,
{
    let guard = state.credential_destination_lock.lock().await;
    if !moves_secret().await? {
        return Ok(guard);
    }
    drop(guard);
    require_reauth(state, authenticated, headers).await?;
    Ok(state.credential_destination_lock.lock().await)
}

#[cfg(test)]
mod tests {
    use super::destination_moves;

    #[test]
    fn only_a_new_or_unreadable_origin_moves() {
        let home = Some("https://home.example.test/v1");
        assert!(!destination_moves(
            home,
            Some("HTTPS://Home.Example.Test:443/v2")
        ));
        assert!(!destination_moves(home, None));
        assert!(!destination_moves(None, None));
        assert!(destination_moves(None, home));
        assert!(destination_moves(
            home,
            Some("https://home.example.test.evil.test/v1")
        ));
        assert!(destination_moves(Some("not a url"), home));
        assert!(destination_moves(
            Some("localhost:11434"),
            Some("localhost:11434")
        ));
    }
}
