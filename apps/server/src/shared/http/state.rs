use std::{
    collections::{HashMap, HashSet},
    net::IpAddr,
    path::PathBuf,
    sync::{Arc, Mutex, RwLock, Weak},
};

use tokio::sync::Semaphore;

use crate::{
    features::{
        auth::{AuthConfig, DEFAULT_PASSWORD, SessionClaims},
        keys::limiter::{Limiter, MemoryLimiter},
    },
    shared::{
        db_core::Database,
        keys::ExternalKeyProvider,
        outbound::{OutboundClient, SystemDnsResolver},
    },
};

use super::{
    AliasService, ApiError, Clock, LOGIN_FAILURE_THRESHOLD, LOGIN_FAILURE_WINDOW_SECS,
    LOGIN_LOCKOUT_SECS, PBKDF2_MAX_CONCURRENCY, UsageLiveTracker,
};

#[derive(Clone, Copy)]
pub(crate) struct RefreshEntry {
    pub(crate) family_id: [u8; 16],
    pub(crate) expires_at: u64,
}

#[derive(Default)]
pub(crate) struct RefreshState {
    pub(crate) active_refresh: HashMap<[u8; 16], RefreshEntry>,
    pub(crate) session_families: HashMap<[u8; 16], [u8; 16]>,
    /// Families revoked by a password change. A late refresh from one of them
    /// must not clear the cookies that the change just issued.
    pub(crate) superseded_families: HashSet<[u8; 16]>,
}

#[derive(Clone, Copy)]
pub(crate) struct LoginBucket {
    pub(crate) failures: u32,
    pub(crate) window_started: u64,
    pub(crate) locked_until: u64,
}

pub(crate) struct Authenticated {
    pub(crate) claims: SessionClaims,
}

pub(crate) struct AuthRuntimeConfig {
    pub(crate) config: Option<Arc<AuthConfig>>,
    pub(crate) default_password: bool,
}

#[derive(Clone)]
pub(crate) struct ProductionState {
    pub(crate) auth: Arc<RwLock<AuthRuntimeConfig>>,
    pub(crate) auth_config_path: Option<PathBuf>,
    pub(crate) password_change_lock: Arc<tokio::sync::Mutex<()>>,
    pub(crate) db: Option<Arc<Database>>,
    pub(crate) keys: Option<Arc<dyn ExternalKeyProvider>>,
    pub(crate) outbound: Arc<OutboundClient>,
    pub(crate) aliases: AliasService,
    pub(crate) clock: Arc<dyn Clock>,
    pub(crate) active: Arc<Mutex<HashMap<[u8; 16], u64>>>,
    pub(crate) refresh_state: Arc<Mutex<RefreshState>>,
    pub(crate) limiter: Arc<Mutex<HashMap<IpAddr, LoginBucket>>>,
    pub(crate) key_limiter: Arc<dyn Limiter>,
    pub(crate) peer_login_locks: Arc<Mutex<HashMap<IpAddr, Weak<tokio::sync::Mutex<()>>>>>,
    pub(crate) blocking: Arc<Semaphore>,
    pub(crate) live_usage: Arc<UsageLiveTracker>,
    /// Opt-in: take the client IP from `CF-Connecting-IP` when the TCP peer is loopback.
    pub(crate) trust_cf_connecting_ip: bool,
}

/// Resolves a bare relative auth config filename against the current working
/// directory because atomic private-file replacement requires a parent path.
pub fn resolve_auth_config_path(path: PathBuf) -> PathBuf {
    if path.is_relative()
        && path.file_name().is_some()
        && path
            .parent()
            .is_none_or(|parent| parent.as_os_str().is_empty())
    {
        if let Ok(cwd) = std::env::current_dir() {
            return cwd.join(path);
        }
    }
    path
}

impl ProductionState {
    pub(crate) fn with_auth_config_path(mut self, path: PathBuf) -> Self {
        self.auth_config_path = Some(resolve_auth_config_path(path));
        self
    }

    pub(crate) fn with_trust_cf_connecting_ip(mut self, trust: bool) -> Self {
        self.trust_cf_connecting_ip = trust;
        self
    }

    /// Per-client throttling key. The `CF-Connecting-IP` header counts only when
    /// the operator opted in and the TCP peer is loopback (a local tunnel such
    /// as cloudflared); otherwise the peer address is used and the header is
    /// ignored. A missing or invalid header falls back to the peer.
    pub(crate) fn client_ip(&self, peer: IpAddr, headers: &axum::http::HeaderMap) -> IpAddr {
        resolve_client_ip(self.trust_cf_connecting_ip, peer, headers)
    }

    pub(crate) fn config(&self) -> Result<Arc<AuthConfig>, ApiError> {
        self.optional_config().ok_or(ApiError::Unavailable)
    }

    pub(crate) fn optional_config(&self) -> Option<Arc<AuthConfig>> {
        self.auth.read().ok().and_then(|guard| guard.config.clone())
    }

    pub(crate) fn is_default_password(&self) -> Result<bool, ApiError> {
        self.auth
            .read()
            .map(|guard| guard.default_password)
            .map_err(|_| ApiError::Unavailable)
    }

    pub(crate) fn swap_auth_config(
        &self,
        config: AuthConfig,
        default_password: bool,
    ) -> Result<(), ApiError> {
        let mut guard = self.auth.write().map_err(|_| ApiError::Unavailable)?;
        guard.config = Some(Arc::new(config));
        guard.default_password = default_password;
        Ok(())
    }

    pub(crate) fn auth_config_path(&self) -> Result<PathBuf, ApiError> {
        self.auth_config_path.clone().ok_or(ApiError::Unavailable)
    }

    pub(crate) fn persistence(
        &self,
    ) -> Result<(Arc<Database>, Arc<dyn ExternalKeyProvider>), ApiError> {
        match (self.db.as_ref(), self.keys.as_ref()) {
            (Some(db), Some(keys)) => Ok((db.clone(), keys.clone())),
            _ => Err(ApiError::Unavailable),
        }
    }

    pub(crate) fn precheck_login(&self, peer: IpAddr, now: u64) -> Result<(), ApiError> {
        let mut limiter = self.limiter.lock().map_err(|_| ApiError::Unavailable)?;
        if let Some(bucket) = limiter.get_mut(&peer) {
            if bucket.locked_until > now {
                return Err(ApiError::Limited);
            }
            if now.saturating_sub(bucket.window_started) >= LOGIN_FAILURE_WINDOW_SECS {
                limiter.remove(&peer);
            }
        }
        Ok(())
    }

    pub(crate) fn record_login_failure(&self, peer: IpAddr, now: u64) -> Result<bool, ApiError> {
        let mut limiter = self.limiter.lock().map_err(|_| ApiError::Unavailable)?;
        let bucket = limiter.entry(peer).or_insert(LoginBucket {
            failures: 0,
            window_started: now,
            locked_until: 0,
        });
        if now.saturating_sub(bucket.window_started) >= LOGIN_FAILURE_WINDOW_SECS {
            *bucket = LoginBucket {
                failures: 0,
                window_started: now,
                locked_until: 0,
            };
        }
        bucket.failures = bucket.failures.saturating_add(1);
        if bucket.failures >= LOGIN_FAILURE_THRESHOLD {
            bucket.locked_until = now.saturating_add(LOGIN_LOCKOUT_SECS);
        }
        Ok(bucket.locked_until > now)
    }

    pub(crate) fn clear_login_failures(&self, peer: IpAddr) -> Result<(), ApiError> {
        self.limiter
            .lock()
            .map_err(|_| ApiError::Unavailable)?
            .remove(&peer);
        Ok(())
    }

    pub(crate) fn peer_login_lock(
        &self,
        peer: IpAddr,
    ) -> Result<Arc<tokio::sync::Mutex<()>>, ApiError> {
        let mut locks = self
            .peer_login_locks
            .lock()
            .map_err(|_| ApiError::Unavailable)?;
        if let Some(existing) = locks.get(&peer).and_then(Weak::upgrade) {
            return Ok(existing);
        }
        let peer_lock = Arc::new(tokio::sync::Mutex::new(()));
        locks.insert(peer, Arc::downgrade(&peer_lock));
        Ok(peer_lock)
    }
}

pub(crate) fn resolve_client_ip(
    trust_cf_connecting_ip: bool,
    peer: IpAddr,
    headers: &axum::http::HeaderMap,
) -> IpAddr {
    if !trust_cf_connecting_ip || !peer.to_canonical().is_loopback() {
        return peer;
    }
    headers
        .get("cf-connecting-ip")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse::<IpAddr>().ok())
        .map(|ip| ip.to_canonical())
        .unwrap_or(peer)
}

#[cfg(test)]
pub(crate) fn production_state(
    config: Option<AuthConfig>,
    clock: Arc<dyn Clock>,
) -> ProductionState {
    production_state_with_persistence(config, None, None, clock)
}

pub(crate) fn production_state_with_persistence(
    config: Option<AuthConfig>,
    db: Option<Arc<Database>>,
    keys: Option<Arc<dyn ExternalKeyProvider>>,
    clock: Arc<dyn Clock>,
) -> ProductionState {
    let outbound = Arc::new(
        OutboundClient::new(Arc::new(SystemDnsResolver)).expect("valid TLS client configuration"),
    );
    production_state_with_outbound(config, db, keys, outbound, clock)
}

pub(crate) fn production_state_with_outbound(
    config: Option<AuthConfig>,
    db: Option<Arc<Database>>,
    keys: Option<Arc<dyn ExternalKeyProvider>>,
    outbound: Arc<OutboundClient>,
    clock: Arc<dyn Clock>,
) -> ProductionState {
    production_state_with_outbound_and_limiter(
        config,
        db,
        keys,
        outbound,
        clock,
        Arc::new(MemoryLimiter::default()),
    )
}

pub(crate) fn production_state_with_outbound_and_limiter(
    config: Option<AuthConfig>,
    db: Option<Arc<Database>>,
    keys: Option<Arc<dyn ExternalKeyProvider>>,
    outbound: Arc<OutboundClient>,
    clock: Arc<dyn Clock>,
    key_limiter: Arc<dyn Limiter>,
) -> ProductionState {
    let default_password = config
        .as_ref()
        .is_some_and(|cfg| cfg.verify_password(DEFAULT_PASSWORD.as_bytes()).is_ok());
    ProductionState {
        auth: Arc::new(RwLock::new(AuthRuntimeConfig {
            config: config.map(Arc::new),
            default_password,
        })),
        auth_config_path: None,
        password_change_lock: Arc::new(tokio::sync::Mutex::new(())),
        db,
        keys,
        outbound,
        aliases: AliasService::new(),
        clock,
        active: Arc::new(Mutex::new(HashMap::new())),
        refresh_state: Arc::new(Mutex::new(RefreshState::default())),
        limiter: Arc::new(Mutex::new(HashMap::new())),
        key_limiter,
        peer_login_locks: Arc::new(Mutex::new(HashMap::new())),
        blocking: Arc::new(Semaphore::new(PBKDF2_MAX_CONCURRENCY)),
        live_usage: Arc::new(UsageLiveTracker::new()),
        trust_cf_connecting_ip: false,
    }
}
