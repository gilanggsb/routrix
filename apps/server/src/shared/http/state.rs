use std::{
    collections::HashMap,
    net::IpAddr,
    sync::{Arc, Mutex, Weak},
};

use tokio::sync::Semaphore;

use crate::{
    features::{
        auth::{AuthConfig, SessionClaims},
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

#[derive(Clone)]
pub(crate) struct ProductionState {
    pub(crate) config: Option<Arc<AuthConfig>>,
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
}

impl ProductionState {
    pub(crate) fn config(&self) -> Result<Arc<AuthConfig>, ApiError> {
        self.config.clone().ok_or(ApiError::Unavailable)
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
    ProductionState {
        config: config.map(Arc::new),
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
    }
}
