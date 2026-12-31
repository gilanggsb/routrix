use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Mutex, RwLock},
};

use axum::{
    Json,
    extract::{Path, Query, Request, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::watch;

use crate::shared::http::{
    ApiError, ProductionState, authenticate_production, authorize_mutation, clear_cookie_on_denied,
    format_epoch_utc, map_db_error, request_json,
};

use super::{
    claim::{ClaimMapping, map_claim},
    history::{DEFAULT_HISTORY_PAGE_SIZE, ProbeHistoryQuery, ProbeRunRecord},
    reference::{ProbeReference, dubias::DubiasReference},
    run::{ProbeRunEvent, execute_probe_run},
    scheduler::ProbeReferenceCoordinator,
    send::{ProbeTarget, Protocol, SampleProgress, SendError, fetch_custom_models},
    settings::{extract_probe_model_settings, resolve_reference_source},
    verdict::{RoundOutcome, VerdictLevel, VerdictResult},
};

const MAX_RECENT_RUNS: usize = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunStatus {
    Preparing,
    Running,
    Completed,
    Cancelled,
    Failed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProbeRunSnapshot {
    pub id: String,
    pub status: RunStatus,
    pub mode: String,
    pub target: String,
    pub protocol: Protocol,
    pub claim: String,
    pub current_round: usize,
    pub samples: Vec<SampleProgress>,
    pub rounds: Vec<RoundOutcome>,
    pub verdict: Option<VerdictResult>,
    pub reference_version: Option<String>,
    pub started_at: String,
    pub finished_at: Option<String>,
    pub error: Option<String>,
}

struct ActiveRun {
    id: String,
    cancel_tx: watch::Sender<bool>,
    snapshot: Arc<RwLock<ProbeRunSnapshot>>,
}

#[derive(Default)]
pub(crate) struct ProbeRunManager {
    active: Mutex<Option<ActiveRun>>,
    recent: Mutex<VecDeque<ProbeRunSnapshot>>,
}

impl ProbeRunManager {
    fn try_start(
        &self,
        initial: ProbeRunSnapshot,
    ) -> Result<(watch::Receiver<bool>, Arc<RwLock<ProbeRunSnapshot>>), String> {
        let mut guard = self.active.lock().unwrap();
        if let Some(existing) = guard.as_ref() {
            let status = existing.snapshot.read().unwrap().status;
            if matches!(status, RunStatus::Preparing | RunStatus::Running) {
                return Err(existing.id.clone());
            }
        }
        let (cancel_tx, cancel_rx) = watch::channel(false);
        let id = initial.id.clone();
        let snapshot = Arc::new(RwLock::new(initial));
        *guard = Some(ActiveRun {
            id,
            cancel_tx,
            snapshot: Arc::clone(&snapshot),
        });
        Ok((cancel_rx, snapshot))
    }

    fn finish(&self, id: &str, final_snapshot: ProbeRunSnapshot) {
        let mut active_guard = self.active.lock().unwrap();
        if active_guard.as_ref().is_some_and(|a| a.id == id) {
            *active_guard = None;
        }
        drop(active_guard);

        let mut recent = self.recent.lock().unwrap();
        recent.retain(|s| s.id != id);
        recent.push_front(final_snapshot);
        while recent.len() > MAX_RECENT_RUNS {
            recent.pop_back();
        }
    }

    pub fn get(&self, id: &str) -> Option<ProbeRunSnapshot> {
        if let Some(active) = self.active.lock().unwrap().as_ref()
            && active.id == id
        {
            return Some(active.snapshot.read().unwrap().clone());
        }
        self.recent
            .lock()
            .unwrap()
            .iter()
            .find(|s| s.id == id)
            .cloned()
    }

    pub fn cancel(&self, id: &str) -> bool {
        let guard = self.active.lock().unwrap();
        let Some(active) = guard.as_ref() else {
            return false;
        };
        if active.id != id {
            return false;
        }
        let _ = active.cancel_tx.send(true);
        let mut snap = active.snapshot.write().unwrap();
        snap.status = RunStatus::Cancelled;
        true
    }
}

async fn ensure_probe_enabled(state: &ProductionState) -> Result<crate::db::Database, Response> {
    let (db, _) = match state.persistence() {
        Ok(pair) => pair,
        Err(error) => return Err(error.into_response()),
    };
    let settings = match db.get_settings_projected().await {
        Ok(s) => s,
        Err(error) => return Err(map_db_error(error).into_response()),
    };
    if !extract_probe_model_settings(&settings).enabled {
        return Err(StatusCode::NOT_FOUND.into_response());
    }
    Ok((*db).clone())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CustomModelsBody {
    base_url: String,
    api_key: String,
}

pub(crate) async fn probe_custom_models_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
    request: Request,
) -> Response {
    if let Err(error) = authorize_mutation(&state, &headers) {
        return error.into_response();
    }
    if let Err(resp) = ensure_probe_enabled(&state).await {
        return resp;
    }
    let body: CustomModelsBody = match request_json(request).await {
        Ok(val) => match serde_json::from_value(val) {
            Ok(parsed) => parsed,
            Err(_) => return ApiError::InvalidInput.into_response(),
        },
        Err(error) => return error.into_response(),
    };

    match fetch_custom_models(&state.outbound, &body.base_url, &body.api_key).await {
        Ok(models) => (StatusCode::OK, Json(json!({ "models": models }))).into_response(),
        Err(err) => map_send_error(err),
    }
}

fn map_send_error(err: SendError) -> Response {
    let status = match err {
        SendError::InvalidTarget(_) | SendError::SsrfBlocked => StatusCode::BAD_REQUEST,
        SendError::Unauthorized => StatusCode::UNAUTHORIZED,
        SendError::NotFound => StatusCode::NOT_FOUND,
        SendError::Timeout => StatusCode::GATEWAY_TIMEOUT,
        _ => StatusCode::BAD_GATEWAY,
    };
    (status, Json(json!({ "error": err.to_string() }))).into_response()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct StartProbeBody {
    mode: String,
    provider_id: Option<String>,
    model: String,
    #[serde(default)]
    protocol: Protocol,
    claim: Option<String>,
    base_url: Option<String>,
    api_key: Option<String>,
}

pub(crate) async fn probe_runs_post_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
    request: Request,
) -> Response {
    if let Err(error) = authorize_mutation(&state, &headers) {
        return error.into_response();
    }
    let db = match ensure_probe_enabled(&state).await {
        Ok(db) => db,
        Err(resp) => return resp,
    };
    let body: StartProbeBody = match request_json(request).await {
        Ok(val) => match serde_json::from_value(val) {
            Ok(parsed) => parsed,
            Err(_) => return ApiError::InvalidInput.into_response(),
        },
        Err(error) => return error.into_response(),
    };

    let target = match build_probe_target(&db, &body).await {
        Ok(t) => t,
        Err(resp) => return resp,
    };

    let run_id = match generate_run_id() {
        Ok(id) => id,
        Err(_) => return ApiError::Internal.into_response(),
    };
    let (_, started_at) = format_epoch_utc(state.clock.now());
    let claim_label = body
        .claim
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(body.model.trim())
        .to_owned();

    let initial = ProbeRunSnapshot {
        id: run_id.clone(),
        status: RunStatus::Preparing,
        mode: target.mode_str().to_owned(),
        target: target.safe_target_label(),
        protocol: body.protocol,
        claim: claim_label.clone(),
        current_round: 0,
        samples: Vec::new(),
        rounds: Vec::new(),
        verdict: None,
        reference_version: None,
        started_at: started_at.clone(),
        finished_at: None,
        error: None,
    };

    let (cancel_rx, snapshot) = match state.probe_runs.try_start(initial) {
        Ok(pair) => pair,
        Err(active_id) => {
            return (
                StatusCode::CONFLICT,
                Json(json!({
                    "error": "Another probe run is already in progress.",
                    "activeRunId": active_id,
                })),
            )
                .into_response();
        }
    };

    let state_bg = state.clone();
    let db_bg = db.clone();
    let run_id_bg = run_id.clone();
    let claim_override = body
        .claim
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let model_name = body.model.trim().to_owned();
    let protocol = body.protocol;

    tokio::spawn(async move {
        run_probe_background(
            state_bg,
            db_bg,
            run_id_bg,
            target,
            protocol,
            model_name,
            claim_override,
            cancel_rx,
            snapshot,
        )
        .await;
    });

    (StatusCode::ACCEPTED, Json(json!({ "id": run_id }))).into_response()
}

async fn build_probe_target(
    db: &crate::db::Database,
    body: &StartProbeBody,
) -> Result<ProbeTarget, Response> {
    let model = body.model.trim();
    if model.is_empty() {
        return Err(ApiError::InvalidInput.into_response());
    }
    match body.mode.trim() {
        "provider" => {
            let provider_id = body
                .provider_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| ApiError::InvalidInput.into_response())?;
            let data = db
                .get_provider_connection_raw_data(provider_id)
                .await
                .map_err(|e| map_db_error(e).into_response())?
                .ok_or_else(|| StatusCode::NOT_FOUND.into_response())?;
            let prefix = data
                .get("prefix")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(provider_id)
                .to_owned();
            Ok(ProbeTarget::Provider {
                provider_id: provider_id.to_owned(),
                prefix,
                model: model.to_owned(),
            })
        }
        "model" => Ok(ProbeTarget::Model {
            model: model.to_owned(),
        }),
        "custom" => {
            let base_url = body
                .base_url
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| ApiError::InvalidInput.into_response())?;
            let api_key = body
                .api_key
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| ApiError::InvalidInput.into_response())?;
            if crate::shared::security::validate_url_literal(base_url).is_err() {
                return Err(map_send_error(SendError::SsrfBlocked));
            }
            Ok(ProbeTarget::Custom {
                base_url: base_url.to_owned(),
                api_key: api_key.to_owned(),
                model: model.to_owned(),
            })
        }
        _ => Err(ApiError::InvalidInput.into_response()),
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_probe_background(
    state: ProductionState,
    db: crate::db::Database,
    run_id: String,
    target: ProbeTarget,
    protocol: Protocol,
    model_name: String,
    claim_override: Option<String>,
    cancel_rx: watch::Receiver<bool>,
    snapshot: Arc<RwLock<ProbeRunSnapshot>>,
) {
    let settings = db.get_settings_projected().await.unwrap_or(Value::Null);
    let cfg = extract_probe_model_settings(&settings);
    let ref_dir = ProbeReferenceCoordinator::reference_dir(&db);

    let ref_res = match resolve_reference_source(&cfg) {
        Ok(source) => DubiasReference::ensure(&state.outbound, &source, &ref_dir).await,
        Err(e) => Err(e),
    };

    let (reference, dl) = match ref_res {
        Ok(pair) => pair,
        Err(err) => {
            let (_, finished_at) = format_epoch_utc(state.clock.now());
            let final_snap = {
                let mut guard = snapshot.write().unwrap();
                guard.status = RunStatus::Failed;
                guard.error = Some(err.to_string());
                guard.finished_at = Some(finished_at);
                guard.verdict = Some(VerdictResult {
                    level: VerdictLevel::Failed,
                    confident: false,
                    detected_model: None,
                    detected_name: None,
                    detected_family: None,
                    confidence: None,
                    reason: err.to_string(),
                });
                guard.clone()
            };
            state.probe_runs.finish(&run_id, final_snap);
            return;
        }
    };

    let claim: Option<ClaimMapping> = match claim_override {
        Some(ref id) => map_claim(id, reference.library()),
        None => map_claim(&model_name, reference.library()),
    };

    {
        let mut guard = snapshot.write().unwrap();
        guard.status = RunStatus::Running;
        guard.reference_version = Some(reference.version().to_owned());
        if let Some(ref mapped) = claim {
            guard.claim = mapped.id.clone();
        }
    }

    let snap_for_cb = Arc::clone(&snapshot);
    let run_res = execute_probe_run(
        &state,
        &db,
        &state.outbound,
        &reference,
        &target,
        protocol,
        claim.as_ref(),
        state.clock.now(),
        cancel_rx,
        &move |event| {
            let mut guard = snap_for_cb.write().unwrap();
            match event {
                ProbeRunEvent::RoundStarted { round, samples } => {
                    guard.current_round = round;
                    guard.samples = samples;
                }
                ProbeRunEvent::SampleUpdated { round, sample } => {
                    if guard.current_round == round {
                        if let Some(slot) = guard.samples.get_mut(sample.index) {
                            *slot = sample;
                        } else {
                            guard.samples.push(sample);
                        }
                    }
                }
                ProbeRunEvent::RoundCompleted { outcome, .. } => {
                    guard.rounds.push(outcome);
                }
            }
        },
    )
    .await;

    let (_, finished_at) = format_epoch_utc(state.clock.now());
    let final_snap = match run_res {
        Ok(res) => {
            let valid_samples: u64 = res.rounds.iter().map(|r| r.valid_samples as u64).sum();
            let rounds_count = res.rounds.len() as u64;
            let status = if res.cancelled {
                RunStatus::Cancelled
            } else {
                RunStatus::Completed
            };
            let snap_clone = {
                let mut guard = snapshot.write().unwrap();
                guard.status = status;
                guard.verdict = Some(res.verdict.clone());
                guard.finished_at = Some(finished_at.clone());
                guard.clone()
            };

            if !res.cancelled {
                let rounds_detail = build_sanitized_rounds_json(&res.rounds);
                let _ = db
                    .insert_probe_run(&ProbeRunRecord {
                        id: run_id.clone(),
                        created_at: snap_clone.started_at.clone(),
                        mode: snap_clone.mode.clone(),
                        target: snap_clone.target.clone(),
                        protocol: protocol.as_str().to_owned(),
                        claim: snap_clone.claim.clone(),
                        verdict: res.verdict.level.as_str().to_owned(),
                        top_model: res.verdict.detected_model.clone(),
                        confidence: res.verdict.confidence,
                        rounds: rounds_count,
                        valid_samples,
                        reference_version: if dl.version.is_empty() {
                            reference.version().to_owned()
                        } else {
                            dl.version
                        },
                        rounds_detail: Some(rounds_detail),
                    })
                    .await;
            }
            snap_clone
        }
        Err(err) => {
            let mut guard = snapshot.write().unwrap();
            guard.status = RunStatus::Failed;
            guard.error = Some(err.to_string());
            guard.finished_at = Some(finished_at);
            guard.clone()
        }
    };

    state.probe_runs.finish(&run_id, final_snap);
}

fn build_sanitized_rounds_json(rounds: &[RoundOutcome]) -> Value {
    let items: Vec<Value> = rounds
        .iter()
        .map(|r| {
            let top3: Vec<Value> = r
                .analysis
                .as_ref()
                .map(|a| {
                    a.results
                        .iter()
                        .take(3)
                        .map(|c| {
                            json!({
                                "model": c.model,
                                "displayName": c.display_name,
                                "family": c.family,
                                "probability": c.probability,
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            json!({
                "round": r.round,
                "validSamples": r.valid_samples,
                "totalSamples": r.total_samples,
                "top3": top3,
                "error": r.error,
            })
        })
        .collect();
    Value::Array(items)
}

pub(crate) async fn probe_run_get_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    if let Err(error) = authenticate_production(&state, &headers) {
        return clear_cookie_on_denied(&state, &headers, error);
    }
    if let Err(resp) = ensure_probe_enabled(&state).await {
        return resp;
    }
    match state.probe_runs.get(&id) {
        Some(snap) => (StatusCode::OK, Json(snap)).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

pub(crate) async fn probe_run_delete_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    if let Err(error) = authorize_mutation(&state, &headers) {
        return error.into_response();
    }
    if let Err(resp) = ensure_probe_enabled(&state).await {
        return resp;
    }
    if state.probe_runs.cancel(&id) {
        (
            StatusCode::OK,
            Json(json!({ "ok": true, "cancelled": true })),
        )
            .into_response()
    } else {
        StatusCode::NOT_FOUND.into_response()
    }
}

pub(crate) async fn probe_history_get_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    if let Err(error) = authenticate_production(&state, &headers) {
        return clear_cookie_on_denied(&state, &headers, error);
    }
    let db = match ensure_probe_enabled(&state).await {
        Ok(db) => db,
        Err(resp) => return resp,
    };

    let page = params
        .get("page")
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(1)
        .max(1);
    let page_size = params
        .get("pageSize")
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(DEFAULT_HISTORY_PAGE_SIZE);

    let query = ProbeHistoryQuery {
        search: params.get("search").cloned(),
        mode: params.get("mode").cloned(),
        protocol: params.get("protocol").cloned(),
        verdict: params.get("verdict").cloned(),
        from_utc: params.get("from").cloned(),
        to_utc: params.get("to").cloned(),
        page,
        page_size,
    };

    match db.query_probe_history(&query).await {
        Ok(page) => (StatusCode::OK, Json(page)).into_response(),
        Err(error) => map_db_error(error).into_response(),
    }
}

pub(crate) async fn probe_history_delete_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
) -> Response {
    if let Err(error) = authorize_mutation(&state, &headers) {
        return error.into_response();
    }
    let db = match ensure_probe_enabled(&state).await {
        Ok(db) => db,
        Err(resp) => return resp,
    };
    match db.clear_probe_history().await {
        Ok(deleted) => (StatusCode::OK, Json(json!({ "deleted": deleted }))).into_response(),
        Err(error) => map_db_error(error).into_response(),
    }
}

pub(crate) async fn probe_reference_get_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
) -> Response {
    if let Err(error) = authenticate_production(&state, &headers) {
        return clear_cookie_on_denied(&state, &headers, error);
    }
    let (db, _) = match state.persistence() {
        Ok(pair) => pair,
        Err(error) => return error.into_response(),
    };
    match state.probe_ref.status(&db).await {
        Ok(status) => (StatusCode::OK, Json(status)).into_response(),
        Err(error) => map_db_error(error).into_response(),
    }
}

pub(crate) async fn probe_reference_refresh_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
) -> Response {
    if let Err(error) = authorize_mutation(&state, &headers) {
        return error.into_response();
    }
    let db = match ensure_probe_enabled(&state).await {
        Ok(db) => db,
        Err(resp) => return resp,
    };
    match state
        .probe_ref
        .refresh_now(&db, &state.outbound, state.clock.now())
        .await
    {
        Ok(status) => (StatusCode::OK, Json(status)).into_response(),
        Err(error) => map_db_error(error).into_response(),
    }
}

pub(crate) async fn probe_library_get_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
) -> Response {
    if let Err(error) = authenticate_production(&state, &headers) {
        return clear_cookie_on_denied(&state, &headers, error);
    }
    let db = match ensure_probe_enabled(&state).await {
        Ok(db) => db,
        Err(resp) => return resp,
    };
    let settings = match db.get_settings_projected().await {
        Ok(s) => s,
        Err(error) => return map_db_error(error).into_response(),
    };
    let cfg = extract_probe_model_settings(&settings);
    let ref_dir = match resolve_reference_source(&cfg) {
        Ok(super::reference::download::ReferenceSource::LocalDir(local)) => local,
        _ => ProbeReferenceCoordinator::reference_dir(&db),
    };
    match DubiasReference::load_from_dir(&ref_dir) {
        Ok(reference) => (
            StatusCode::OK,
            Json(json!({
                "ready": true,
                "version": reference.version(),
                "builtAt": reference.built_at(),
                "models": reference.library(),
            })),
        )
            .into_response(),
        Err(_) => (
            StatusCode::OK,
            Json(json!({
                "ready": false,
                "models": [],
            })),
        )
            .into_response(),
    }
}

fn generate_run_id() -> Result<String, ApiError> {
    let rng = SystemRandom::new();
    let mut bytes = [0u8; 8];
    rng.fill(&mut bytes).map_err(|_| ApiError::Internal)?;
    let mut out = String::from("probe-");
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    Ok(out)
}
