//! Candidate resolution, failover loop, and status classification.

mod attempt_log;
mod candidates;
mod classify;
mod preflight;
mod privacy_gate;

use std::{sync::Arc, time::Instant};

use axum::{
    body::HttpBody,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use serde_json::Value;

use crate::{
    db::{ApiKeyAccessRecord, Database, ExecutionCandidate},
    features::{
        privacy::{PrivacyReport, RedactionMap, RuleSet, known::KnownCredentials},
        settings::repo::resolve_stream_limits_from_settings,
    },
    keys::ExternalKeyProvider,
    outbound::OutboundByteStream,
    shared::http::{
        ActiveRequestGuard, ApiError, ConsoleRequestId, ProductionState, format_epoch_utc,
        headers_to_json,
        monitoring::{
            ApiKeyLabel, IngressMetadata, MonitoringGuard, MonitoringRequest, RequestOutcome,
        },
        next_detail_id,
    },
    shared::stream::StreamLimits,
};

use self::{
    candidates::run_candidate_loop,
    preflight::{admit_request, resolve_candidates, validate_chat_error, validate_chat_request},
    privacy_gate::{PrivacyScan, reject_on_privacy, scan_request_privacy},
};
use super::{
    admission,
    translate::{FormatLabel, NormalizedChatRequest, parse_request},
};

pub(super) struct ExecutionContext<'a> {
    pub(super) state: &'a ProductionState,
    pub(super) db: &'a Arc<Database>,
    pub(super) api_key_id: Option<String>,
    pub(super) api_key_name: Option<String>,
    pub(super) client_format: FormatLabel,
    pub(super) requested_model: String,
    pub(super) normalized_request: NormalizedChatRequest,
    pub(super) endpoint: &'static str,
    pub(super) now_secs: u64,
    pub(super) timestamp: String,
    pub(super) date_key: String,
    pub(super) req_headers_json: Value,
    pub(super) request_id: String,
    pub(super) started: Instant,
    pub(super) privacy: Option<PrivacyReport>,
    /// Original values of the placeholders in `normalized_request`. Empty unless redacted.
    pub(super) redaction_map: Arc<RedactionMap>,
    pub(super) guard_failed_open: bool,
    /// Credentials known to Routrix, used to mask stored provider error previews.
    pub(super) known: KnownCredentials,
    /// The rule set of the policy that scanned this request, used to mask stored text.
    pub(super) rules: Arc<RuleSet>,
    pub(super) stream_limits: StreamLimits,
}

impl<'a> ExecutionContext<'a> {
    #[allow(clippy::too_many_arguments)]
    fn new(
        state: &'a ProductionState,
        db: &'a Arc<Database>,
        api_key: Option<&ApiKeyAccessRecord>,
        client_format: FormatLabel,
        client_headers: &HeaderMap,
        endpoint: &'static str,
        requested_model: String,
        normalized_request: NormalizedChatRequest,
        scan: PrivacyScan,
        stream_limits: StreamLimits,
    ) -> Self {
        let now_secs = state.clock.now();
        let (date_key, timestamp) = format_epoch_utc(now_secs);
        Self {
            state,
            db,
            api_key_id: api_key.map(|k| k.id.clone()),
            api_key_name: api_key.map(|k| k.name.clone()),
            client_format,
            requested_model,
            normalized_request,
            endpoint,
            now_secs,
            timestamp,
            date_key,
            req_headers_json: headers_to_json(client_headers),
            request_id: next_detail_id("gw", now_secs),
            started: Instant::now(),
            privacy: scan.privacy,
            redaction_map: scan.redaction_map,
            known: scan.known,
            rules: scan.rules,
            guard_failed_open: scan.guard_failed_open,
            stream_limits,
        }
    }

    /// The `privacy` object for request details, when the firewall scanned this request.
    pub(super) fn privacy_detail(&self) -> Option<Value> {
        self.privacy.as_ref().map(PrivacyReport::to_detail_json)
    }
}

enum AttemptControl {
    RetryNext(Option<StatusCode>, Option<String>),
    /// The upstream did not answer in time. Moves on like `RetryNext`.
    TimedOut,
    Respond(Response),
    Ready(OutboundByteStream, ActiveRequestGuard),
}

/// Parses and validates the client body into the model, stream flag and normalized request.
fn parse_and_validate(
    api_key: Option<&ApiKeyAccessRecord>,
    client_format: FormatLabel,
    request_body: &Value,
) -> Result<(String, bool, NormalizedChatRequest), Response> {
    let parsed = parse_request(client_format, request_body).ok();
    let Some((requested_model, client_wants_stream)) =
        validate_chat_request(api_key, request_body, parsed.as_ref())
    else {
        return Err(validate_chat_error(api_key, request_body));
    };
    let Some(normalized_request) = parsed else {
        return Err(ApiError::InvalidInput.into_response());
    };
    Ok((requested_model, client_wants_stream, normalized_request))
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn execute_gateway_chat(
    state: &ProductionState,
    db: &Arc<Database>,
    keys: &dyn ExternalKeyProvider,
    api_key: Option<&ApiKeyAccessRecord>,
    client_format: FormatLabel,
    client_headers: &HeaderMap,
    ingress: IngressMetadata,
    request_body: Value,
    endpoint: &'static str,
) -> Response {
    let label = ApiKeyLabel::from_authenticated_key(api_key);
    let model = request_body
        .get("model")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim();
    let guard = state.monitoring.begin(
        MonitoringRequest::new(label.clone())
            .with_model(model)
            .with_ingress(ingress),
    );
    guard.describe_request(&label, &request_body);
    let mut monitoring = Some(guard);
    let response = execute_monitored_chat(
        state,
        db,
        keys,
        api_key,
        client_format,
        client_headers,
        request_body,
        endpoint,
        &mut monitoring,
    )
    .await;
    if let Some(guard) = monitoring {
        guard.response_size(response.body().size_hint().exact());
        guard.failure(response.status().as_u16(), None);
        guard.complete(if response.status().is_success() {
            RequestOutcome::Completed
        } else {
            RequestOutcome::Error
        });
    }
    response
}

#[allow(clippy::too_many_arguments)]
async fn execute_monitored_chat(
    state: &ProductionState,
    db: &Arc<Database>,
    keys: &dyn ExternalKeyProvider,
    api_key: Option<&ApiKeyAccessRecord>,
    client_format: FormatLabel,
    client_headers: &HeaderMap,
    request_body: Value,
    endpoint: &'static str,
    monitoring: &mut Option<MonitoringGuard>,
) -> Response {
    let (requested_model, client_wants_stream, mut normalized_request) =
        match parse_and_validate(api_key, client_format, &request_body) {
            Ok(parts) => parts,
            Err(response) => return response,
        };

    if let Some(guard) = monitoring.as_ref() {
        guard.routing();
    }
    let candidates = match resolve_candidates(db, keys, &requested_model).await {
        Ok(candidates) => candidates,
        Err(response) => return response,
    };
    let scan = match scan_request_privacy(state, db, api_key, &mut normalized_request).await {
        Ok(scan) => scan,
        Err(response) => return response,
    };
    let stream_limits = match db.get_settings_projected().await {
        Ok(settings) => resolve_stream_limits_from_settings(state.stream_limits, &settings),
        Err(_) => state.stream_limits,
    };
    let ctx = ExecutionContext::new(
        state,
        db,
        api_key,
        client_format,
        client_headers,
        endpoint,
        requested_model,
        normalized_request,
        scan,
        stream_limits,
    );
    if let Some(response) = reject_on_privacy(&ctx).await {
        return response;
    }
    let mut response = admit_and_run(
        &ctx,
        api_key,
        candidates,
        &request_body,
        client_wants_stream,
        monitoring,
    )
    .await;
    response
        .extensions_mut()
        .insert(ConsoleRequestId(ctx.request_id.clone()));
    response
}

/// Admits the request, runs the candidate loop and ties the permit to the response.
async fn admit_and_run(
    ctx: &ExecutionContext<'_>,
    api_key: Option<&ApiKeyAccessRecord>,
    candidates: Vec<ExecutionCandidate>,
    request_body: &Value,
    client_wants_stream: bool,
    monitoring: &mut Option<MonitoringGuard>,
) -> Response {
    let permit = match admit_request(ctx, api_key).await {
        Ok(permit) => permit,
        Err(response) => return response,
    };

    let response = run_candidate_loop(
        ctx,
        candidates,
        request_body,
        client_wants_stream,
        permit.clone(),
        monitoring,
    )
    .await;
    match permit {
        Some(owner) => admission::attach(response, owner),
        None => response,
    }
}
