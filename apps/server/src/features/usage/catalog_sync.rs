use std::{
    collections::BTreeMap,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use axum::http::{Method, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::shared::{
    console_log::{LogEntry, console_log},
    db_core::{Database, DbError, PricingRate},
    http::{Clock, format_epoch_utc},
    outbound::{OutboundClient, OutboundRequest, SystemDnsResolver},
};

use super::{
    context_windows::parse_context_windows,
    pricing::{PRICING_CATALOG_KV_SCOPE, PRICING_CATALOG_RATES_KEY},
    pricing_catalog::strip_vendor_prefix,
};

pub(crate) const PRICING_CATALOG_META_KEY: &str = "meta";
pub const MODELS_DEV_CATALOG_URL: &str = "https://models.dev/api.json";
pub const DEFAULT_PRICING_SYNC_ENABLED: bool = true;
pub const DEFAULT_PRICING_SYNC_INTERVAL_HOURS: u64 = 24;
pub const ALLOWED_PRICING_SYNC_INTERVAL_HOURS: &[u64] = &[6, 12, 24, 168];

const CATALOG_FETCH_TIMEOUT: Duration = Duration::from_secs(30);
const CATALOG_MAX_RESPONSE_BYTES: usize = 16 * 1024 * 1024;
const BOOT_SYNC_DELAY: Duration = Duration::from_secs(60);
const SCHEDULER_POLL_INTERVAL: Duration = Duration::from_secs(15 * 60);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PricingSyncConfig {
    pub enabled: bool,
    pub interval_hours: u64,
}

impl Default for PricingSyncConfig {
    fn default() -> Self {
        Self {
            enabled: DEFAULT_PRICING_SYNC_ENABLED,
            interval_hours: DEFAULT_PRICING_SYNC_INTERVAL_HOURS,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PricingSyncStatus {
    pub enabled: bool,
    pub interval_hours: u64,
    pub last_synced_at: Option<String>,
    pub model_count: usize,
    pub last_error: Option<String>,
    pub running: bool,
    pub backfilled_rows: usize,
}

pub(crate) fn validate_pricing_sync_settings_patch(
    patch: &Map<String, Value>,
) -> Result<(), DbError> {
    if let Some(enabled) = patch.get("pricingSyncEnabled")
        && !enabled.is_boolean()
    {
        return Err(DbError::InvalidInput);
    }
    if let Some(hours) = patch.get("pricingSyncIntervalHours") {
        let valid = hours
            .as_u64()
            .is_some_and(|h| ALLOWED_PRICING_SYNC_INTERVAL_HOURS.contains(&h));
        if !valid {
            return Err(DbError::InvalidInput);
        }
    }
    Ok(())
}

pub(crate) fn extract_pricing_sync_config(settings: &Value) -> PricingSyncConfig {
    let enabled = settings
        .get("pricingSyncEnabled")
        .and_then(Value::as_bool)
        .unwrap_or(DEFAULT_PRICING_SYNC_ENABLED);
    let interval_hours = settings
        .get("pricingSyncIntervalHours")
        .and_then(Value::as_u64)
        .filter(|h| ALLOWED_PRICING_SYNC_INTERVAL_HOURS.contains(h))
        .unwrap_or(DEFAULT_PRICING_SYNC_INTERVAL_HOURS);
    PricingSyncConfig {
        enabled,
        interval_hours,
    }
}

pub(crate) struct PricingSyncCoordinator {
    in_flight: tokio::sync::Mutex<()>,
    running: AtomicBool,
    catalog_url: String,
}

impl Default for PricingSyncCoordinator {
    fn default() -> Self {
        Self::new(MODELS_DEV_CATALOG_URL.to_owned())
    }
}

impl PricingSyncCoordinator {
    pub(crate) fn new(catalog_url: String) -> Self {
        Self {
            in_flight: tokio::sync::Mutex::new(()),
            running: AtomicBool::new(false),
            catalog_url,
        }
    }

    pub(crate) fn is_running(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }

    pub(crate) async fn status(&self, db: &Database) -> Result<PricingSyncStatus, DbError> {
        let settings = db.get_settings_projected().await?;
        let config = extract_pricing_sync_config(&settings);
        let meta = db.load_pricing_catalog_meta().await?;
        Ok(PricingSyncStatus {
            enabled: config.enabled,
            interval_hours: config.interval_hours,
            last_synced_at: meta.last_synced_at,
            model_count: meta.model_count,
            last_error: meta.last_error,
            running: self.is_running(),
            backfilled_rows: 0,
        })
    }

    pub(crate) async fn sync_now(
        &self,
        db: &Database,
        outbound: &OutboundClient,
        now_secs: u64,
    ) -> Result<PricingSyncStatus, DbError> {
        let _guard = self.in_flight.lock().await;
        self.running.store(true, Ordering::SeqCst);
        let result = self.run_sync_inner(db, outbound, now_secs).await;
        self.running.store(false, Ordering::SeqCst);
        result
    }

    async fn run_sync_inner(
        &self,
        db: &Database,
        outbound: &OutboundClient,
        now_secs: u64,
    ) -> Result<PricingSyncStatus, DbError> {
        let settings = db.get_settings_projected().await?;
        let config = extract_pricing_sync_config(&settings);
        let mut meta = db.load_pricing_catalog_meta().await?;
        let (_, now_iso) = format_epoch_utc(now_secs);

        let mut headers = vec![
            ("accept".to_owned(), "application/json".to_owned()),
            ("user-agent".to_owned(), "routrix-pricing-sync".to_owned()),
        ];
        // A catalog stored before context windows existed needs one full fetch.
        if let Some(etag) = meta.etag.as_deref()
            && db.has_context_windows().await?
        {
            headers.push(("if-none-match".to_owned(), etag.to_owned()));
        }

        let request = OutboundRequest {
            method: Method::GET,
            url: self.catalog_url.clone(),
            headers,
            body: Vec::new(),
            proxy: None,
            timeout: Some(CATALOG_FETCH_TIMEOUT),
            max_response_bytes: Some(CATALOG_MAX_RESPONSE_BYTES),
        };

        let mut backfilled_rows = 0usize;
        match outbound.execute(request).await {
            Ok(resp) if resp.status == StatusCode::NOT_MODIFIED => {
                meta.last_synced_at = Some(now_iso);
                meta.last_error = None;
                db.save_pricing_catalog_meta(&meta).await?;
                backfilled_rows = db.backfill_zero_usage_costs().await.unwrap_or(0);
            }
            Ok(resp) if resp.status == StatusCode::OK => {
                match parse_models_dev_catalog(&resp.body) {
                    Ok(rates) => {
                        let next_etag = resp
                            .headers
                            .get("etag")
                            .and_then(|v| v.to_str().ok())
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(str::to_owned);
                        meta = PricingCatalogMeta {
                            etag: next_etag.or(meta.etag),
                            last_synced_at: Some(now_iso),
                            model_count: rates.len(),
                            last_error: None,
                        };
                        db.save_context_windows(&parse_context_windows(&resp.body))
                            .await?;
                        db.save_pricing_catalog(&rates, &meta).await?;
                        backfilled_rows = db.backfill_zero_usage_costs().await.unwrap_or(0);
                    }
                    Err(err) => {
                        meta.last_error = Some(err);
                        db.save_pricing_catalog_meta(&meta).await?;
                    }
                }
            }
            Ok(resp) => {
                meta.last_error = Some(format!("upstream returned HTTP {}", resp.status.as_u16()));
                db.save_pricing_catalog_meta(&meta).await?;
            }
            Err(err) => {
                meta.last_error = Some(err.to_string());
                db.save_pricing_catalog_meta(&meta).await?;
            }
        }

        Ok(PricingSyncStatus {
            enabled: config.enabled,
            interval_hours: config.interval_hours,
            last_synced_at: meta.last_synced_at,
            model_count: meta.model_count,
            last_error: meta.last_error,
            running: false,
            backfilled_rows,
        })
    }
}

/// Spawns the low-overhead background pricing sync & one-time backfill loop.
pub fn spawn_pricing_sync_scheduler(db: Arc<Database>, clock: Arc<dyn Clock>) {
    let Ok(outbound) = OutboundClient::new(Arc::new(SystemDnsResolver)) else {
        return;
    };
    let coordinator = PricingSyncCoordinator::default();
    tokio::spawn(async move {
        tokio::time::sleep(BOOT_SYNC_DELAY).await;
        if let Ok(updated) = db.backfill_zero_usage_costs().await
            && updated > 0
        {
            console_log().push(LogEntry::info(
                "pricing",
                format!("backfilled zero-cost usage rows: {updated}"),
            ));
        }
        let mut last_attempt_secs: Option<u64> = None;
        loop {
            if let Ok(settings) = db.get_settings_projected().await {
                let cfg = extract_pricing_sync_config(&settings);
                let now = clock.now();
                let interval_secs = cfg.interval_hours.saturating_mul(3600);
                let due = cfg.enabled
                    && last_attempt_secs
                        .is_none_or(|prev| now.saturating_sub(prev) >= interval_secs);
                if due {
                    last_attempt_secs = Some(now);
                    if let Ok(status) = coordinator.sync_now(&db, &outbound, now).await
                        && let Some(err) = status.last_error
                    {
                        console_log().push(LogEntry::warn(
                            "pricing",
                            format!("background pricing catalog sync failed: {err}"),
                        ));
                    }
                }
            }
            tokio::time::sleep(SCHEDULER_POLL_INTERVAL).await;
        }
    });
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PricingCatalogMeta {
    pub etag: Option<String>,
    pub last_synced_at: Option<String>,
    pub model_count: usize,
    pub last_error: Option<String>,
}

/// Parses a `models.dev/api.json` payload into a slim `{key -> PricingRate}` map.
/// Invalid or negative entries are skipped; a non-object root returns an error.
pub(crate) fn parse_models_dev_catalog(
    raw: &[u8],
) -> Result<BTreeMap<String, PricingRate>, String> {
    let parsed: Value =
        serde_json::from_slice(raw).map_err(|_| "catalog response is not valid JSON".to_owned())?;
    let Some(root) = parsed.as_object() else {
        return Err("catalog root must be a JSON object".to_owned());
    };
    let mut rates = BTreeMap::new();
    for (provider_id, provider_val) in root {
        let Some(models) = provider_val.get("models").and_then(Value::as_object) else {
            continue;
        };
        let prov_lower = provider_id.trim().to_ascii_lowercase();
        if prov_lower.is_empty() {
            continue;
        }
        for (model_id, model_val) in models {
            let Some(rate) = parse_models_dev_cost(model_val.get("cost")) else {
                continue;
            };
            let model_lower = model_id.trim().to_ascii_lowercase();
            if model_lower.is_empty() {
                continue;
            }
            rates.insert(format!("{prov_lower}/{model_lower}"), rate);
            let base_lower = strip_vendor_prefix(&model_lower).to_owned();
            if !base_lower.is_empty() {
                rates.entry(base_lower).or_insert(rate);
            }
        }
    }
    Ok(rates)
}

fn parse_models_dev_cost(cost: Option<&Value>) -> Option<PricingRate> {
    let obj = cost?.as_object()?;
    let input = obj
        .get("input")
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite() && *v >= 0.0)?;
    let output = obj
        .get("output")
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite() && *v >= 0.0)?;
    let cached = obj
        .get("cache_read")
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite() && *v >= 0.0);
    Some(PricingRate {
        input,
        output,
        cached,
    })
}

fn encode_slim_rates(rates: &BTreeMap<String, PricingRate>) -> Result<String, DbError> {
    let mut map = Map::with_capacity(rates.len());
    for (key, rate) in rates {
        let mut obj = Map::new();
        obj.insert("input".to_owned(), json!(rate.input));
        obj.insert("output".to_owned(), json!(rate.output));
        if let Some(cached) = rate.cached {
            obj.insert("cached".to_owned(), json!(cached));
        }
        map.insert(key.clone(), Value::Object(obj));
    }
    serde_json::to_string(&Value::Object(map)).map_err(|_| DbError::InvalidInput)
}

impl Database {
    pub(crate) async fn save_pricing_catalog(
        &self,
        rates: &BTreeMap<String, PricingRate>,
        meta: &PricingCatalogMeta,
    ) -> Result<(), DbError> {
        let encoded_rates = encode_slim_rates(rates)?;
        let encoded_meta = serde_json::to_string(meta).map_err(|_| DbError::InvalidInput)?;
        let mut tx = self.pool.begin().await?;
        sqlx::query("INSERT OR REPLACE INTO kv (scope, key, value) VALUES (?, ?, ?)")
            .bind(PRICING_CATALOG_KV_SCOPE)
            .bind(PRICING_CATALOG_RATES_KEY)
            .bind(encoded_rates)
            .execute(&mut *tx)
            .await?;
        sqlx::query("INSERT OR REPLACE INTO kv (scope, key, value) VALUES (?, ?, ?)")
            .bind(PRICING_CATALOG_KV_SCOPE)
            .bind(PRICING_CATALOG_META_KEY)
            .bind(encoded_meta)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        self.enforce_sidecar_modes()?;
        Ok(())
    }

    pub(crate) async fn save_pricing_catalog_meta(
        &self,
        meta: &PricingCatalogMeta,
    ) -> Result<(), DbError> {
        let encoded_meta = serde_json::to_string(meta).map_err(|_| DbError::InvalidInput)?;
        sqlx::query("INSERT OR REPLACE INTO kv (scope, key, value) VALUES (?, ?, ?)")
            .bind(PRICING_CATALOG_KV_SCOPE)
            .bind(PRICING_CATALOG_META_KEY)
            .bind(encoded_meta)
            .execute(&self.pool)
            .await?;
        self.enforce_sidecar_modes()?;
        Ok(())
    }

    pub(crate) async fn load_pricing_catalog_meta(&self) -> Result<PricingCatalogMeta, DbError> {
        let raw: Option<String> =
            sqlx::query_scalar("SELECT value FROM kv WHERE scope = ? AND key = ?")
                .bind(PRICING_CATALOG_KV_SCOPE)
                .bind(PRICING_CATALOG_META_KEY)
                .fetch_optional(&self.pool)
                .await?;
        let Some(raw) = raw else {
            return Ok(PricingCatalogMeta::default());
        };
        Ok(serde_json::from_str(&raw).unwrap_or_default())
    }
}
