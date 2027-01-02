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
    send::{ProbeTarget, Protocol, SampleProgress, SampleState, SendError, fetch_custom_models},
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

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SampleDetail {
    pub round: usize,
    pub index: usize,
    pub prompt: String,
    pub text: String,
    pub text_truncated: bool,
    pub elapsed_ms: u64,
    pub first_reply_ms: Option<u64>,
}

#[derive(Debug, Clone)]
pub(crate) struct SampleDetailState {
    round: usize,
    index: usize,
    prompt: String,
    text: String,
    text_truncated: bool,
    started_at: Option<tokio::time::Instant>,
    first_reply_ms: Option<u64>,
    finished_elapsed_ms: Option<u64>,
}

impl SampleDetailState {
    fn new(round: usize, index: usize, prompt: String) -> Self {
        Self {
            round,
            index,
            prompt,
            text: String::new(),
            text_truncated: false,
            started_at: None,
            first_reply_ms: None,
            finished_elapsed_ms: None,
        }
    }

    fn freeze_elapsed(&mut self) {
        if self.finished_elapsed_ms.is_none() {
            self.finished_elapsed_ms = Some(
                self.started_at
                    .map(|t| t.elapsed().as_millis() as u64)
                    .unwrap_or(0),
            );
        }
    }

    fn to_response(&self) -> SampleDetail {
        let elapsed_ms = match (self.finished_elapsed_ms, self.started_at) {
            (Some(ms), _) => ms,
            (None, Some(started)) => started.elapsed().as_millis() as u64,
            (None, None) => 0,
        };
        SampleDetail {
            round: self.round,
            index: self.index,
            prompt: self.prompt.clone(),
            text: self.text.clone(),
            text_truncated: self.text_truncated,
            elapsed_ms,
            first_reply_ms: self.first_reply_ms,
        }
    }
}

struct ActiveRun {
    id: String,
    cancel_tx: watch::Sender<bool>,
    snapshot: Arc<RwLock<ProbeRunSnapshot>>,
    sample_details: Arc<RwLock<Vec<SampleDetailState>>>,
}

struct RecentRun {
    snapshot: ProbeRunSnapshot,
    sample_details: Vec<SampleDetailState>,
}

#[derive(Default)]
pub(crate) struct ProbeRunManager {
    active: Mutex<Option<ActiveRun>>,
    recent: Mutex<VecDeque<RecentRun>>,
}

pub(crate) type StartedProbeRun = (
    watch::Receiver<bool>,
    Arc<RwLock<ProbeRunSnapshot>>,
    Arc<RwLock<Vec<SampleDetailState>>>,
);

impl ProbeRunManager {
    pub(crate) fn try_start(&self, initial: ProbeRunSnapshot) -> Result<StartedProbeRun, String> {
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
        let sample_details = Arc::new(RwLock::new(Vec::new()));
        *guard = Some(ActiveRun {
            id,
            cancel_tx,
            snapshot: Arc::clone(&snapshot),
            sample_details: Arc::clone(&sample_details),
        });
        Ok((cancel_rx, snapshot, sample_details))
    }

    pub(crate) fn finish(&self, id: &str, final_snapshot: ProbeRunSnapshot) {
        let mut active_guard = self.active.lock().unwrap();
        let final_details = if active_guard.as_ref().is_some_and(|a| a.id == id) {
            let active = active_guard.take().unwrap();
            let mut details = active.sample_details.write().unwrap();
            for d in details.iter_mut() {
                d.freeze_elapsed();
            }
            details.clone()
        } else {
            Vec::new()
        };
        drop(active_guard);

        let mut recent = self.recent.lock().unwrap();
        recent.retain(|r| r.snapshot.id != id);
        recent.push_front(RecentRun {
            snapshot: final_snapshot,
            sample_details: final_details,
        });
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
            .find(|r| r.snapshot.id == id)
            .map(|r| r.snapshot.clone())
    }

    pub fn get_sample_detail(&self, id: &str, index: usize) -> Option<SampleDetail> {
        if let Some(active) = self.active.lock().unwrap().as_ref()
            && active.id == id
        {
            return active
                .sample_details
                .read()
                .unwrap()
                .get(index)
                .map(SampleDetailState::to_response);
        }
        self.recent
            .lock()
            .unwrap()
            .iter()
            .find(|r| r.snapshot.id == id)
            .and_then(|r| r.sample_details.get(index))
            .map(SampleDetailState::to_response)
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
        drop(snap);
        let mut details = active.sample_details.write().unwrap();
        for d in details.iter_mut() {
            d.freeze_elapsed();
        }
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

    let (cancel_rx, snapshot, sample_details) = match state.probe_runs.try_start(initial) {
        Ok(triple) => triple,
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
            sample_details,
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
            let conn = db
                .list_provider_connections_redacted()
                .await
                .map_err(|e| map_db_error(e).into_response())?
                .into_iter()
                .find(|c| c.id == provider_id)
                .ok_or_else(|| StatusCode::NOT_FOUND.into_response())?;
            let prefix = db
                .effective_prefix(&conn.provider)
                .await
                .map_err(|e| map_db_error(e).into_response())?;
            Ok(ProbeTarget::Provider {
                provider_id: conn.id,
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
    sample_details: Arc<RwLock<Vec<SampleDetailState>>>,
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
    let details_for_cb = Arc::clone(&sample_details);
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
        &move |event| apply_probe_run_event(&snap_for_cb, &details_for_cb, event),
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

pub(crate) fn apply_probe_run_event(
    snapshot: &RwLock<ProbeRunSnapshot>,
    sample_details: &RwLock<Vec<SampleDetailState>>,
    event: ProbeRunEvent,
) {
    match event {
        ProbeRunEvent::RoundStarted {
            round,
            samples,
            prompts,
        } => {
            {
                let mut guard = snapshot.write().unwrap();
                guard.current_round = round;
                guard.samples = samples;
            }
            let mut details = sample_details.write().unwrap();
            *details = prompts
                .into_iter()
                .enumerate()
                .map(|(index, prompt)| SampleDetailState::new(round, index, prompt))
                .collect();
        }
        ProbeRunEvent::SampleUpdated {
            round,
            sample,
            detail,
        } => {
            let is_current = {
                let mut guard = snapshot.write().unwrap();
                if guard.current_round == round {
                    if let Some(slot) = guard.samples.get_mut(sample.index) {
                        *slot = sample.clone();
                    } else {
                        guard.samples.push(sample.clone());
                    }
                    true
                } else {
                    false
                }
            };
            if is_current {
                let mut details = sample_details.write().unwrap();
                if let Some(slot) = details.get_mut(sample.index) {
                    if slot.started_at.is_none() {
                        slot.started_at = Some(tokio::time::Instant::now());
                    }
                    if sample.state != SampleState::Failed {
                        slot.text = detail.text;
                        slot.text_truncated = detail.text_truncated;
                        slot.first_reply_ms = detail.first_reply_ms;
                    }
                    if matches!(sample.state, SampleState::Complete | SampleState::Failed) {
                        slot.finished_elapsed_ms = Some(detail.elapsed_ms);
                    }
                }
            }
        }
        ProbeRunEvent::RoundCompleted { outcome, .. } => {
            let mut guard = snapshot.write().unwrap();
            guard.rounds.push(outcome);
        }
    }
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

pub(crate) async fn probe_run_sample_get_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
    Path((id, index)): Path<(String, usize)>,
) -> Response {
    if let Err(error) = authenticate_production(&state, &headers) {
        return clear_cookie_on_denied(&state, &headers, error);
    }
    if let Err(resp) = ensure_probe_enabled(&state).await {
        return resp;
    }
    match state.probe_runs.get_sample_detail(&id, index) {
        Some(detail) => (StatusCode::OK, Json(detail)).into_response(),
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

#[cfg(test)]
mod tests {
    use super::*;

    fn empty_snapshot(id: &str) -> ProbeRunSnapshot {
        ProbeRunSnapshot {
            id: id.to_owned(),
            status: RunStatus::Running,
            mode: "custom".to_owned(),
            target: "custom.example (gpt-4o)".to_owned(),
            protocol: Protocol::ChatCompletions,
            claim: "gpt-4o".to_owned(),
            current_round: 0,
            samples: Vec::new(),
            rounds: Vec::new(),
            verdict: None,
            reference_version: None,
            started_at: "2027-01-02T00:00:00Z".to_owned(),
            finished_at: None,
            error: None,
        }
    }

    #[tokio::test]
    async fn sample_detail_tracks_waiting_complete_failed_and_round_replacement() {
        use super::super::send::SampleDetailUpdate;

        let manager = ProbeRunManager::default();
        let (_cancel_rx, snap, details) = manager.try_start(empty_snapshot("run-1")).unwrap();

        let make_progress = |index, state, parsed_count, error: Option<&str>| SampleProgress {
            index,
            state,
            parsed_count,
            expected_count: 5,
            error: error.map(str::to_owned),
        };

        // Round 1 starts with 3 samples, no reply yet.
        apply_probe_run_event(
            &snap,
            &details,
            ProbeRunEvent::RoundStarted {
                round: 1,
                samples: vec![
                    make_progress(0, SampleState::Queued, 0, None),
                    make_progress(1, SampleState::Queued, 0, None),
                    make_progress(2, SampleState::Queued, 0, None),
                ],
                prompts: vec![
                    "prompt-r1-0".to_owned(),
                    "prompt-r1-1".to_owned(),
                    "prompt-r1-2".to_owned(),
                ],
            },
        );

        apply_probe_run_event(
            &snap,
            &details,
            ProbeRunEvent::SampleUpdated {
                round: 1,
                sample: make_progress(0, SampleState::Waiting, 0, None),
                detail: SampleDetailUpdate {
                    text: String::new(),
                    text_truncated: false,
                    first_reply_ms: None,
                    elapsed_ms: 0,
                },
            },
        );

        let waiting = manager.get_sample_detail("run-1", 0).unwrap();
        assert_eq!(waiting.round, 1);
        assert_eq!(waiting.index, 0);
        assert_eq!(waiting.prompt, "prompt-r1-0");
        assert_eq!(waiting.text, "");
        assert!(!waiting.text_truncated);
        assert_eq!(waiting.first_reply_ms, None);

        // Sample 0 streams then completes with frozen elapsedMs.
        apply_probe_run_event(
            &snap,
            &details,
            ProbeRunEvent::SampleUpdated {
                round: 1,
                sample: make_progress(0, SampleState::Complete, 3, None),
                detail: SampleDetailUpdate {
                    text: "1, 2, 3".to_owned(),
                    text_truncated: false,
                    first_reply_ms: Some(12),
                    elapsed_ms: 42,
                },
            },
        );

        // Sample 1 streams partial text, then fails (keeps partial text and freezes elapsedMs).
        apply_probe_run_event(
            &snap,
            &details,
            ProbeRunEvent::SampleUpdated {
                round: 1,
                sample: make_progress(1, SampleState::Streaming, 1, None),
                detail: SampleDetailUpdate {
                    text: "1, ".to_owned(),
                    text_truncated: false,
                    first_reply_ms: Some(8),
                    elapsed_ms: 10,
                },
            },
        );
        apply_probe_run_event(
            &snap,
            &details,
            ProbeRunEvent::SampleUpdated {
                round: 1,
                sample: make_progress(1, SampleState::Failed, 1, Some("upstream closed")),
                detail: SampleDetailUpdate {
                    text: String::new(),
                    text_truncated: false,
                    first_reply_ms: None,
                    elapsed_ms: 15,
                },
            },
        );

        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        let completed = manager.get_sample_detail("run-1", 0).unwrap();
        assert_eq!(completed.elapsed_ms, 42);
        assert_eq!(completed.first_reply_ms, Some(12));
        assert_eq!(completed.text, "1, 2, 3");

        let failed = manager.get_sample_detail("run-1", 1).unwrap();
        assert_eq!(failed.elapsed_ms, 15);
        assert_eq!(failed.first_reply_ms, Some(8));
        assert_eq!(failed.text, "1, ");

        // Out-of-bounds index -> None (404).
        assert!(manager.get_sample_detail("run-1", 3).is_none());
        assert!(manager.get_sample_detail("missing-run", 0).is_none());

        // Round 2 replaces round 1 details.
        apply_probe_run_event(
            &snap,
            &details,
            ProbeRunEvent::RoundStarted {
                round: 2,
                samples: vec![make_progress(0, SampleState::Queued, 0, None)],
                prompts: vec!["prompt-r2-0".to_owned()],
            },
        );
        let round2 = manager.get_sample_detail("run-1", 0).unwrap();
        assert_eq!(round2.round, 2);
        assert_eq!(round2.prompt, "prompt-r2-0");
        assert_eq!(round2.text, "");
        assert_eq!(round2.first_reply_ms, None);
    }

    #[test]
    fn snapshot_and_detail_json_shapes_exclude_secrets_and_headers() {
        use super::super::send::SampleDetailUpdate;

        let manager = ProbeRunManager::default();
        let (_cancel_rx, snap_arc, details) =
            manager.try_start(empty_snapshot("run-shape")).unwrap();

        apply_probe_run_event(
            &snap_arc,
            &details,
            ProbeRunEvent::RoundStarted {
                round: 1,
                samples: vec![SampleProgress {
                    index: 0,
                    state: SampleState::Queued,
                    parsed_count: 0,
                    expected_count: 5,
                    error: None,
                }],
                prompts: vec!["Output 5 numbers".to_owned()],
            },
        );
        apply_probe_run_event(
            &snap_arc,
            &details,
            ProbeRunEvent::SampleUpdated {
                round: 1,
                sample: SampleProgress {
                    index: 0,
                    state: SampleState::Complete,
                    parsed_count: 5,
                    expected_count: 5,
                    error: None,
                },
                detail: SampleDetailUpdate {
                    text: "1, 2, 3, 4, 5".to_owned(),
                    text_truncated: false,
                    first_reply_ms: Some(10),
                    elapsed_ms: 25,
                },
            },
        );

        // Snapshot JSON must keep the exact existing shape (no answer text or prompt).
        let snap_val = serde_json::to_value(manager.get("run-shape").unwrap()).unwrap();
        let sample_obj = snap_val["samples"][0].as_object().unwrap();
        assert!(!sample_obj.contains_key("text"));
        assert!(!sample_obj.contains_key("prompt"));
        assert!(!sample_obj.contains_key("textTruncated"));
        assert!(!sample_obj.contains_key("firstReplyMs"));
        assert!(!sample_obj.contains_key("elapsedMs"));

        // Detail JSON must contain only the expected fields and no API key or header keys.
        let detail_val =
            serde_json::to_value(manager.get_sample_detail("run-shape", 0).unwrap()).unwrap();
        let detail_obj = detail_val.as_object().unwrap();
        assert_eq!(detail_obj.len(), 7);
        assert_eq!(detail_obj["round"], 1);
        assert_eq!(detail_obj["index"], 0);
        assert_eq!(detail_obj["prompt"], "Output 5 numbers");
        assert_eq!(detail_obj["text"], "1, 2, 3, 4, 5");
        assert_eq!(detail_obj["textTruncated"], false);
        assert_eq!(detail_obj["elapsedMs"], 25);
        assert_eq!(detail_obj["firstReplyMs"], 10);
        assert!(!detail_obj.contains_key("headers"));
        assert!(!detail_obj.contains_key("apiKey"));
        assert!(!detail_obj.contains_key("authorization"));
    }
}
