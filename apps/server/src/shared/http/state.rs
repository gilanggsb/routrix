use std::{
    collections::{HashMap, HashSet},
    net::IpAddr,
    path::PathBuf,
    sync::{Arc, Mutex, RwLock, Weak},
    time::Instant,
};

use tokio::sync::Semaphore;

use crate::{
    features::{
        auth::{AuthConfig, DEFAULT_PASSWORD, SessionClaims},
        keys::limiter::{Limiter, MemoryLimiter},
        monitoring::{HealthProbe, persistence::PersistenceCoordinator},
        privacy::ner_cleanup,
        probe::{handlers::ProbeRunManager, scheduler::ProbeReferenceCoordinator},
        system::{UpdateChecker, Updater},
        usage::PricingSyncCoordinator,
        usage::chat_approval::UsedApprovals,
    },
    shared::{
        db_core::Database,
        keys::ExternalKeyProvider,
        outbound::{OutboundClient, SystemDnsResolver},
        stream::StreamLimits,
    },
};

mod privacy;
mod privacy_key;

pub(crate) use privacy::{ActivePrivacy, PrivacyCache};

use super::{
    AliasService, ApiError, Clock, LOGIN_FAILURE_THRESHOLD, LOGIN_FAILURE_WINDOW_SECS,
    LOGIN_LOCKOUT_SECS, MonitoringTracker, PBKDF2_MAX_CONCURRENCY, TrustedProxies,
    UsageLiveTracker,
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
    /// True while the password must be changed before the dashboard opens: the
    /// public default password, or a config flagged as requiring a change.
    pub(crate) default_password: bool,
}

#[derive(Clone)]
pub(crate) struct ProductionState {
    pub(crate) auth: Arc<RwLock<AuthRuntimeConfig>>,
    pub(crate) auth_config_path: Option<PathBuf>,
    pub(crate) password_change_lock: Arc<tokio::sync::Mutex<()>>,
    /// Held across the check and the write of anything that decides where a
    /// stored provider secret is sent.
    pub(crate) credential_destination_lock: Arc<tokio::sync::Mutex<()>>,
    pub(crate) db: Option<Arc<Database>>,
    pub(crate) keys: Option<Arc<dyn ExternalKeyProvider>>,
    pub(crate) outbound: Arc<OutboundClient>,
    pub(crate) stream_limits: StreamLimits,
    pub(crate) aliases: AliasService,
    pub(crate) clock: Arc<dyn Clock>,
    pub(crate) active: Arc<Mutex<HashMap<[u8; 16], u64>>>,
    pub(crate) refresh_state: Arc<Mutex<RefreshState>>,
    pub(crate) limiter: Arc<Mutex<HashMap<IpAddr, LoginBucket>>>,
    pub(crate) key_limiter: Arc<dyn Limiter>,
    pub(crate) peer_login_locks: Arc<Mutex<HashMap<IpAddr, Weak<tokio::sync::Mutex<()>>>>>,
    pub(crate) blocking: Arc<Semaphore>,
    pub(crate) live_usage: Arc<UsageLiveTracker>,
    pub(crate) monitoring_started: Instant,
    pub(crate) monitoring: Arc<MonitoringTracker>,
    pub(crate) monitoring_sse_clients: Arc<std::sync::atomic::AtomicUsize>,
    pub(crate) monitoring_active_connections: Option<Arc<std::sync::atomic::AtomicUsize>>,
    pub(crate) monitoring_health_probe: Arc<HealthProbe>,
    pub(crate) monitoring_persistence: Option<Arc<dyn PersistenceCoordinator>>,
    pub(crate) pricing_sync: Arc<PricingSyncCoordinator>,
    pub(crate) probe_ref: Arc<ProbeReferenceCoordinator>,
    pub(crate) probe_runs: Arc<ProbeRunManager>,
    /// Latest release lookup behind the Settings "Updates" card.
    pub(crate) update_check: Arc<UpdateChecker>,
    /// The host update helper behind "Update now".
    pub(crate) updater: Arc<Updater>,
    /// Opt-in: take the client IP from `CF-Connecting-IP` when the TCP peer is loopback.
    pub(crate) trust_cf_connecting_ip: bool,
    /// Reverse proxies whose `X-Forwarded-For` names the client.
    pub(crate) trusted_proxies: Arc<TrustedProxies>,
    /// Cached global privacy policy and the invalidation generation it was loaded at.
    pub(crate) privacy_cache: Arc<PrivacyCache>,
    /// Answered error body approvals of the dashboard chat.
    pub(crate) used_approvals: Arc<UsedApprovals>,
    /// Set by the binary; `None` where nothing can restart the process.
    pub(crate) restart: Option<Arc<crate::features::system::RestartController>>,
}

/// Resolves a bare relative auth config filename against the current working
/// directory because atomic private-file replacement requires a parent path.
pub fn resolve_auth_config_path(path: PathBuf) -> PathBuf {
    if path.is_relative()
        && path.file_name().is_some()
        && path
            .parent()
            .is_none_or(|parent| parent.as_os_str().is_empty())
        && let Ok(cwd) = std::env::current_dir()
    {
        return cwd.join(path);
    }
    path
}

impl ProductionState {
    pub(crate) fn with_auth_config_path(mut self, path: PathBuf) -> Self {
        self.auth_config_path = Some(resolve_auth_config_path(path));
        self
    }

    #[cfg(test)]
    pub(crate) fn with_pricing_catalog_url_for_test(mut self, url: String) -> Self {
        self.pricing_sync = Arc::new(PricingSyncCoordinator::new(url));
        self
    }

    #[cfg(test)]
    pub(crate) fn with_release_url_for_test(mut self, url: String) -> Self {
        self.update_check = Arc::new(UpdateChecker::new(url));
        self
    }

    #[cfg(test)]
    pub(crate) fn with_updater_for_test(mut self, dir: Option<PathBuf>, release: bool) -> Self {
        self.updater = Arc::new(Updater::new(dir, release));
        self
    }

    pub(crate) fn with_stream_limits(mut self, limits: StreamLimits) -> Self {
        self.stream_limits = limits;
        self
    }

    pub(crate) fn with_trust_cf_connecting_ip(mut self, trust: bool) -> Self {
        self.trust_cf_connecting_ip = trust;
        self
    }

    pub(crate) fn with_trusted_proxies(mut self, proxies: TrustedProxies) -> Self {
        self.trusted_proxies = Arc::new(proxies);
        self
    }

    pub(crate) fn with_monitoring_persistence(
        mut self,
        coordinator: Arc<dyn PersistenceCoordinator>,
    ) -> Self {
        self.monitoring_persistence = Some(coordinator);
        self
    }

    pub(crate) fn with_restart(
        mut self,
        controller: Arc<crate::features::system::RestartController>,
    ) -> Self {
        self.restart = Some(controller);
        self
    }

    pub(crate) fn with_active_connections(
        mut self,
        counter: Arc<std::sync::atomic::AtomicUsize>,
    ) -> Self {
        self.monitoring_active_connections = Some(counter);
        self
    }

    /// Per-client throttling key. The `CF-Connecting-IP` header counts only when
    /// the operator opted in and the TCP peer is loopback (a local tunnel such
    /// as cloudflared). `X-Forwarded-For` counts only when the TCP peer is a
    /// configured trusted proxy. Otherwise the peer address is used and the
    /// headers are ignored. A missing or invalid header falls back to the peer.
    pub(crate) fn client_ip(&self, peer: IpAddr, headers: &axum::http::HeaderMap) -> IpAddr {
        resolve_client_ip_with_proxies(
            self.trust_cf_connecting_ip,
            &self.trusted_proxies,
            peer,
            headers,
        )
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

#[cfg(test)]
pub(crate) fn resolve_client_ip(
    trust_cf_connecting_ip: bool,
    peer: IpAddr,
    headers: &axum::http::HeaderMap,
) -> IpAddr {
    resolve_client_ip_with_proxies(
        trust_cf_connecting_ip,
        &TrustedProxies::default(),
        peer,
        headers,
    )
}

pub(crate) fn resolve_client_ip_with_proxies(
    trust_cf_connecting_ip: bool,
    trusted_proxies: &TrustedProxies,
    peer: IpAddr,
    headers: &axum::http::HeaderMap,
) -> IpAddr {
    if trust_cf_connecting_ip
        && peer.to_canonical().is_loopback()
        && let Some(client) = headers
            .get("cf-connecting-ip")
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.trim().parse::<IpAddr>().ok())
    {
        return client.to_canonical();
    }
    if trusted_proxies.contains(peer)
        && let Some(client) = trusted_proxies.forwarded_client(headers)
    {
        return client;
    }
    peer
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
    production_state_with_persistence_and_monitoring(config, db, keys, clock, None)
}

pub(crate) fn production_state_with_persistence_and_monitoring(
    config: Option<AuthConfig>,
    db: Option<Arc<Database>>,
    keys: Option<Arc<dyn ExternalKeyProvider>>,
    clock: Arc<dyn Clock>,
    monitoring: Option<(Arc<MonitoringTracker>, Arc<HealthProbe>)>,
) -> ProductionState {
    let outbound = Arc::new(
        OutboundClient::new(Arc::new(SystemDnsResolver)).expect("valid TLS client configuration"),
    );
    production_state_with_outbound_and_monitoring(config, db, keys, outbound, clock, monitoring)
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

pub(crate) fn production_state_with_outbound_and_monitoring(
    config: Option<AuthConfig>,
    db: Option<Arc<Database>>,
    keys: Option<Arc<dyn ExternalKeyProvider>>,
    outbound: Arc<OutboundClient>,
    clock: Arc<dyn Clock>,
    monitoring: Option<(Arc<MonitoringTracker>, Arc<HealthProbe>)>,
) -> ProductionState {
    production_state_with_outbound_and_limiter_and_monitoring(
        config,
        db,
        keys,
        outbound,
        clock,
        Arc::new(MemoryLimiter::default()),
        monitoring,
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
    production_state_with_outbound_and_limiter_and_monitoring(
        config,
        db,
        keys,
        outbound,
        clock,
        key_limiter,
        None,
    )
}

fn production_state_with_outbound_and_limiter_and_monitoring(
    config: Option<AuthConfig>,
    db: Option<Arc<Database>>,
    keys: Option<Arc<dyn ExternalKeyProvider>>,
    outbound: Arc<OutboundClient>,
    clock: Arc<dyn Clock>,
    key_limiter: Arc<dyn Limiter>,
    monitoring: Option<(Arc<MonitoringTracker>, Arc<HealthProbe>)>,
) -> ProductionState {
    let monitoring_started = Instant::now();
    let (monitoring, monitoring_health_probe) = monitoring.unwrap_or_else(|| {
        let probe = Arc::new(HealthProbe::default());
        probe.prime_baseline();
        (Arc::new(MonitoringTracker::new()), probe)
    });
    // The change-password gate: a flagged config (generated first-run password)
    // or one that still uses the public default password.
    let default_password = config.as_ref().is_some_and(|cfg| {
        cfg.password_change_required() || cfg.verify_password(DEFAULT_PASSWORD.as_bytes()).is_ok()
    });
    ner_cleanup::spawn(db.as_ref().map(|db| db.data_dir.as_path()));
    ProductionState {
        auth: Arc::new(RwLock::new(AuthRuntimeConfig {
            config: config.map(Arc::new),
            default_password,
        })),
        auth_config_path: None,
        password_change_lock: Arc::new(tokio::sync::Mutex::new(())),
        credential_destination_lock: Arc::new(tokio::sync::Mutex::new(())),
        db,
        keys,
        outbound,
        stream_limits: StreamLimits::default(),
        aliases: AliasService::new(),
        clock,
        active: Arc::new(Mutex::new(HashMap::new())),
        refresh_state: Arc::new(Mutex::new(RefreshState::default())),
        limiter: Arc::new(Mutex::new(HashMap::new())),
        key_limiter,
        peer_login_locks: Arc::new(Mutex::new(HashMap::new())),
        blocking: Arc::new(Semaphore::new(PBKDF2_MAX_CONCURRENCY)),
        live_usage: Arc::new(UsageLiveTracker::new()),
        monitoring_started,
        monitoring,
        monitoring_sse_clients: Arc::default(),
        monitoring_active_connections: None,
        monitoring_health_probe,
        monitoring_persistence: None,
        pricing_sync: Arc::new(PricingSyncCoordinator::default()),
        probe_ref: Arc::new(ProbeReferenceCoordinator::default()),
        probe_runs: Arc::new(ProbeRunManager::default()),
        update_check: Arc::default(),
        updater: Arc::default(),
        trust_cf_connecting_ip: false,
        trusted_proxies: Arc::new(TrustedProxies::default()),
        privacy_cache: Arc::new(PrivacyCache::default()),
        used_approvals: Arc::default(),
        restart: None,
    }
}
