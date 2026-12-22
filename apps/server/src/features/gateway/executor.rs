//! Candidate resolution, failover loop, and status classification.

use std::{sync::Arc, time::Instant};

use axum::{
    Json,
    http::{HeaderMap, HeaderValue, StatusCode, header::RETRY_AFTER},
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};

use crate::{
    db::{ApiKeyAccessRecord, Database, ExecutionCandidate},
    features::keys::check_key_token_quota,
    features::privacy::{
        self, PrivacyReport, RedactionMap, RedactionOutcome, RuleSet, known::KnownCredentials,
    },
    keys::ExternalKeyProvider,
    outbound::{OutboundByteStream, OutboundError},
    shared::console_log::{LogEntry, LogLevel, console_log, format_duration_ms},
    shared::http::{
        ActivePrivacy, ActiveRequestGuard, ApiError, ProductionState, format_epoch_utc,
        headers_to_json, map_db_error, map_outbound_error, next_detail_id,
    },
};

use super::{
    admission,
    executor_io::{
        build_upstream_request, elapsed_ms, finish_successful_candidate, provider_endpoint_url,
        record_client_error_detail, record_privacy_block, record_privacy_guard_failure,
    },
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
    /// Credentials known to Routrix, used to mask stored provider error previews.
    pub(super) known: KnownCredentials,
    /// The rule set of the policy that scanned this request, used to mask stored text.
    pub(super) rules: Arc<RuleSet>,
}

impl ExecutionContext<'_> {
    /// The `privacy` object for request details, when the firewall scanned this request.
    pub(super) fn privacy_detail(&self) -> Option<Value> {
        self.privacy.as_ref().map(PrivacyReport::to_detail_json)
    }
}

enum AttemptControl {
    RetryNext(Option<StatusCode>, Option<String>),
    Respond(Response),
    Ready(OutboundByteStream, ActiveRequestGuard),
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn execute_gateway_chat(
    state: &ProductionState,
    db: &Arc<Database>,
    keys: &dyn ExternalKeyProvider,
    api_key: Option<&ApiKeyAccessRecord>,
    client_format: FormatLabel,
    client_headers: &HeaderMap,
    request_body: Value,
    endpoint: &'static str,
) -> Response {
    let parsed = parse_request(client_format, &request_body).ok();
    let Some((requested_model, client_wants_stream)) =
        validate_chat_request(api_key, &request_body, parsed.as_ref())
    else {
        return validate_chat_error(api_key, &request_body);
    };
    let Some(mut normalized_request) = parsed else {
        return ApiError::InvalidInput.into_response();
    };

    let (candidates, _) = match db
        .resolve_execution_candidates_with_connections(keys, &requested_model)
        .await
    {
        Ok(pair) => pair,
        Err(error) => return map_db_error(error).into_response(),
    };
    if candidates.is_empty() {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({"error": "no active provider credentials"})),
        )
            .into_response();
    }

    // The request is redacted in place here, before the upstream body is rendered from it.
    let active = state.privacy_active().await;
    // Provider secrets of every active connection, not only the candidates of this model.
    let known = match state.known_credentials().await {
        Ok(known) => known,
        Err(error) => return map_db_error(error).into_response(),
    };
    let (privacy, redaction_map) =
        match scan_privacy(db, &active, &mut normalized_request, known.clone()).await {
            Ok(Some(RedactionOutcome { report, map })) => (Some(report), Arc::new(map)),
            Ok(None) => (None, Arc::default()),
            Err(response) => return response,
        };

    let now_secs = state.clock.now();
    let (date_key, timestamp) = format_epoch_utc(now_secs);
    let ctx = ExecutionContext {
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
        privacy,
        redaction_map,
        known,
        rules: active.rules.clone(),
    };

    if let Some(report) = ctx.privacy.as_ref() {
        log_privacy_findings(&ctx, report);
        if report.guard_error.is_some() {
            return record_privacy_guard_failure(&ctx, report).await;
        }
        if report.blocked {
            return record_privacy_block(&ctx, report).await;
        }
    }

    let permit = match api_key {
        Some(key) => {
            if let Err(response) = check_key_token_quota(db, key, now_secs, &ctx.date_key).await {
                return response;
            }
            match admission::admit(state, key).await {
                Ok(permit) => Some(admission::ownership(permit)),
                Err(response) => return response,
            }
        }
        None => None,
    };

    let response = run_candidate_loop(
        &ctx,
        candidates,
        &request_body,
        client_wants_stream,
        permit.clone(),
    )
    .await;
    match permit {
        Some(owner) => admission::attach(response, owner),
        None => response,
    }
}

/// Scans the request under the global policy and redacts it in place when the policy
/// says so. `Ok(None)` means the firewall is off.
async fn scan_privacy(
    db: &Arc<Database>,
    active: &ActivePrivacy,
    normalized: &mut NormalizedChatRequest,
    mut known: KnownCredentials,
) -> Result<Option<RedactionOutcome>, Response> {
    let policy = &active.policy;
    if policy.mode == privacy::policy::Mode::Off {
        return Ok(None);
    }
    if let Err(error) = known.confirm_gateway_keys(db, normalized).await {
        return Err(map_db_error(error).into_response());
    }
    Ok(privacy::evaluate_request(policy, active.rules.clone(), known, normalized).await)
}

/// One console line per request with findings. Category counts only, never values.
fn log_privacy_findings(ctx: &ExecutionContext<'_>, report: &PrivacyReport) {
    log_privacy_warning(ctx, report);
    if !report.has_findings() {
        return;
    }
    let total: u32 = report.findings.values().sum();
    let kinds: Vec<&str> = report.findings.keys().map(String::as_str).collect();
    let outcome = if report.blocked { "blocked" } else { "logged" };
    console_log().push(
        LogEntry::warn(
            "privacy",
            format!(
                "{outcome} {total} sensitive finding(s): {}",
                kinds.join(", ")
            ),
        )
        .request_id(ctx.request_id.clone())
        .api_key_name_opt(ctx.api_key_name.as_deref())
        .requested_model(ctx.requested_model.clone()),
    );
}

/// A guard failure, or a failed shadow check, must be noticed by the admin. The line holds
/// the request id, stage, reason, field path, and category. Never a value.
fn log_privacy_warning(ctx: &ExecutionContext<'_>, report: &PrivacyReport) {
    let (label, error) = match (&report.guard_error, &report.shadow) {
        (Some(error), _) => ("request rejected, privacy check failed", error),
        (None, Some(shadow)) => match &shadow.error {
            Some(error) => ("shadow redaction check failed, original sent", error),
            None => return,
        },
        (None, None) => return,
    };
    console_log().push(
        LogEntry::warn("privacy", format!("{label}: {}", error.summary()))
            .request_id(ctx.request_id.clone())
            .api_key_name_opt(ctx.api_key_name.as_deref())
            .requested_model(ctx.requested_model.clone()),
    );
}

fn validate_chat_request(
    api_key: Option<&ApiKeyAccessRecord>,
    request_body: &Value,
    parsed: Option<&NormalizedChatRequest>,
) -> Option<(String, bool)> {
    let body_obj = request_body.as_object()?;
    let requested_model = body_obj
        .get("model")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|m| !m.is_empty())
        .map(str::to_owned)?;
    if let Some(record) = api_key
        && !record.allows_model(&requested_model)
    {
        return None;
    }
    let normalized = parsed?;
    Some((normalized.model.clone(), normalized.stream))
}

fn validate_chat_error(api_key: Option<&ApiKeyAccessRecord>, request_body: &Value) -> Response {
    let Some(body_obj) = request_body.as_object() else {
        return ApiError::InvalidInput.into_response();
    };
    let Some(requested_model) = body_obj
        .get("model")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|m| !m.is_empty())
    else {
        return ApiError::InvalidInput.into_response();
    };
    if let Some(record) = api_key
        && !record.allows_model(requested_model)
    {
        return ApiError::Forbidden.into_response();
    }
    ApiError::InvalidInput.into_response()
}

async fn run_candidate_loop(
    ctx: &ExecutionContext<'_>,
    candidates: Vec<ExecutionCandidate>,
    request_body: &Value,
    client_wants_stream: bool,
    permit: Option<admission::Ownership>,
) -> Response {
    let mut saw_rate_limit = false;
    let mut last_upstream_rejection: Option<StatusCode> = None;

    let total = candidates.len();
    for (index, candidate) in candidates.into_iter().enumerate() {
        match dispatch_candidate(
            ctx,
            &candidate,
            request_body,
            permit.clone(),
            &mut saw_rate_limit,
            &mut last_upstream_rejection,
        )
        .await
        {
            AttemptControl::RetryNext(status, detail) => {
                let has_next = index + 1 < total;
                log_retry(ctx, &candidate, status, has_next, detail);
                continue;
            }
            AttemptControl::Respond(resp) => return resp,
            AttemptControl::Ready(byte_stream, guard) => {
                return finish_successful_candidate(
                    ctx,
                    candidate,
                    byte_stream,
                    guard,
                    client_wants_stream,
                    permit,
                )
                .await;
            }
        }
    }

    let response = exhausted_candidates_response(saw_rate_limit, last_upstream_rejection);
    let mut exhausted = LogEntry::error(
        "gateway",
        format!(
            "semua kandidat gagal ({}, {})",
            response.status().as_u16(),
            format_duration_ms(elapsed_ms(ctx.started))
        ),
    )
    .request_id(ctx.request_id.clone())
    .status(response.status().as_u16())
    .duration_ms(elapsed_ms(ctx.started));
    if let Some(name) = ctx.api_key_name.as_deref() {
        exhausted = exhausted.api_key_name(name);
    }
    console_log().push(exhausted);
    response
}

async fn dispatch_candidate(
    ctx: &ExecutionContext<'_>,
    candidate: &ExecutionCandidate,
    request_body: &Value,
    permit: Option<admission::Ownership>,
    saw_rate_limit: &mut bool,
    last_upstream_rejection: &mut Option<StatusCode>,
) -> AttemptControl {
    let upstream_url = provider_endpoint_url(&candidate.base_url, candidate.format);
    let pinned = match ctx.state.outbound.validate_target(&upstream_url).await {
        Ok(target) => target,
        Err(error) => return AttemptControl::Respond(map_outbound_error(error).into_response()),
    };
    let upstream_req = match build_upstream_request(
        ctx,
        candidate,
        &ctx.normalized_request,
        request_body,
        upstream_url,
    )
    .await
    {
        Ok(req) => req,
        Err(resp) => return AttemptControl::Respond(resp),
    };
    let requested_alias =
        (ctx.requested_model != candidate.upstream_model).then(|| ctx.requested_model.clone());
    let mut routed = LogEntry::info(
        "gateway",
        format!(
            "{} -> {}/{}",
            ctx.requested_model,
            candidate.provider_display_name(),
            candidate.upstream_model
        ),
    )
    .request_id(ctx.request_id.clone())
    .provider(candidate.provider.clone())
    .provider_name(candidate.provider_display_name())
    .model(candidate.upstream_model.clone())
    .requested_model(ctx.requested_model.clone());
    if let Some(name) = ctx.api_key_name.as_deref() {
        routed = routed.api_key_name(name);
    }
    console_log().push(routed);
    let guard = ctx.state.live_usage.begin(
        candidate.provider.clone(),
        candidate.upstream_model.clone(),
        requested_alias,
        ctx.now_secs,
    );
    let byte_stream = match ctx
        .state
        .outbound
        .execute_pinned_stream(
            pinned,
            upstream_req,
            None,
            permit.clone().map(|owner| owner as Arc<dyn Send + Sync>),
        )
        .await
    {
        Ok(stream) => stream,
        Err(OutboundError::UnsafeUrl) => {
            guard.finish_error();
            return AttemptControl::Respond(ApiError::InvalidInput.into_response());
        }
        Err(error) => {
            guard.finish_error();
            return retry_next(None, Some(error.to_string()));
        }
    };

    let mut byte_stream = byte_stream;
    if let Some(owner) = permit {
        byte_stream.hold_until_cleanup(owner);
    }
    classify_upstream_status(
        ctx,
        candidate,
        byte_stream,
        guard,
        saw_rate_limit,
        last_upstream_rejection,
    )
    .await
}

async fn classify_upstream_status(
    ctx: &ExecutionContext<'_>,
    candidate: &ExecutionCandidate,
    byte_stream: OutboundByteStream,
    guard: ActiveRequestGuard,
    saw_rate_limit: &mut bool,
    last_upstream_rejection: &mut Option<StatusCode>,
) -> AttemptControl {
    let status = byte_stream.status;
    if status == StatusCode::TOO_MANY_REQUESTS {
        *saw_rate_limit = true;
        guard.finish_error();
        byte_stream.finish_cleanup().await;
        return retry_next(
            Some(status),
            Some(format!("upstream returned HTTP {status}")),
        );
    }
    if status.is_server_error() {
        guard.finish_error();
        byte_stream.finish_cleanup().await;
        return retry_next(
            Some(status),
            Some(format!("upstream returned HTTP {status}")),
        );
    }
    if status.is_client_error() {
        *last_upstream_rejection = Some(status);
        let body_detail = record_client_error_detail(ctx, candidate, byte_stream).await;
        let detail = match body_detail {
            Some(body) => format!("upstream returned HTTP {status}: {body}"),
            None => format!("upstream returned HTTP {status}"),
        };
        guard.finish_error();
        if matches!(
            status,
            StatusCode::UNAUTHORIZED | StatusCode::PAYMENT_REQUIRED | StatusCode::FORBIDDEN
        ) {
            return retry_next(Some(status), Some(detail));
        }
        log_attempt_error(
            ctx,
            candidate,
            Some(status),
            "upstream request rejected",
            detail,
        );
        return AttemptControl::Respond(
            (status, Json(json!({"error": "upstream request rejected"}))).into_response(),
        );
    }
    if !status.is_success() {
        guard.finish_error();
        byte_stream.finish_cleanup().await;
        return retry_next(
            Some(status),
            Some(format!("upstream returned HTTP {status}")),
        );
    }
    AttemptControl::Ready(byte_stream, guard)
}

fn attempt_entry(
    requested_model: &str,
    api_key_name: Option<&str>,
    level: LogLevel,
    candidate: &ExecutionCandidate,
    status: Option<StatusCode>,
    suffix: &str,
) -> LogEntry {
    let mut message = format!(
        "{} {}/{}",
        status.map_or_else(|| "-".to_owned(), |s| s.as_u16().to_string()),
        candidate.provider_display_name(),
        candidate.upstream_model
    );
    if !suffix.is_empty() {
        message.push_str(", ");
        message.push_str(suffix);
    }
    let mut entry = LogEntry::new(level, "gateway", message)
        .provider(candidate.provider.clone())
        .provider_name(candidate.provider_display_name())
        .model(candidate.upstream_model.clone())
        .requested_model(requested_model);
    if let Some(status) = status {
        entry = entry.status(status.as_u16());
    }
    if let Some(name) = api_key_name {
        entry = entry.api_key_name(name);
    }
    entry
}

fn log_attempt_error(
    ctx: &ExecutionContext<'_>,
    candidate: &ExecutionCandidate,
    status: Option<StatusCode>,
    message: &str,
    detail: String,
) {
    console_log().push(
        attempt_entry(
            &ctx.requested_model,
            ctx.api_key_name.as_deref(),
            LogLevel::Error,
            candidate,
            status,
            message,
        )
        .detail(detail)
        .request_id(ctx.request_id.clone())
        .duration_ms(elapsed_ms(ctx.started)),
    );
}

/// Failed attempt: WARN "trying next" only when another candidate remains.
fn log_retry(
    ctx: &ExecutionContext<'_>,
    candidate: &ExecutionCandidate,
    status: Option<StatusCode>,
    has_next: bool,
    detail: Option<String>,
) {
    let mut entry = if has_next {
        attempt_entry(
            &ctx.requested_model,
            ctx.api_key_name.as_deref(),
            LogLevel::Warn,
            candidate,
            status,
            "mencoba berikutnya",
        )
    } else {
        attempt_entry(
            &ctx.requested_model,
            ctx.api_key_name.as_deref(),
            LogLevel::Error,
            candidate,
            status,
            "",
        )
    };
    if let Some(detail) = detail {
        entry = entry.detail(detail);
    }
    console_log().push(
        entry
            .request_id(ctx.request_id.clone())
            .duration_ms(elapsed_ms(ctx.started)),
    );
}

/// Fallback point: the loop logs the attempt, then moves on to the next candidate.
fn retry_next(status: Option<StatusCode>, detail: Option<String>) -> AttemptControl {
    AttemptControl::RetryNext(status, detail)
}

fn exhausted_candidates_response(
    saw_rate_limit: bool,
    last_upstream_rejection: Option<StatusCode>,
) -> Response {
    if saw_rate_limit {
        let mut resp = (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({"error": "all provider accounts rate-limited"})),
        )
            .into_response();
        resp.headers_mut()
            .insert(RETRY_AFTER, HeaderValue::from_static("60"));
        resp
    } else if let Some(status) = last_upstream_rejection {
        upstream_rejection_response(status)
    } else {
        ApiError::BadGateway.into_response()
    }
}

fn upstream_rejection_response(status: StatusCode) -> Response {
    let message = match status {
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => {
            format!(
                "upstream provider rejected credentials ({})",
                status.as_u16()
            )
        }
        StatusCode::PAYMENT_REQUIRED => {
            "upstream provider returned quota/payment error (402)".to_owned()
        }
        _ => "upstream request failed".to_owned(),
    };
    (StatusCode::BAD_GATEWAY, Json(json!({"error": message}))).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::translate::FormatLabel;

    fn candidate() -> ExecutionCandidate {
        ExecutionCandidate {
            connection_id: "conn-1".to_owned(),
            provider: "openai-compatible-chat-6edf9186-aaaa-bbbb-cccc-111122223333".to_owned(),
            provider_name: Some("Node".to_owned()),
            upstream_model: "m".to_owned(),
            base_url: "https://example.test".to_owned(),
            api_key: None,
            format: FormatLabel::OpenAi,
            proxy: None,
        }
    }

    #[test]
    fn last_candidate_failure_has_no_trying_next_or_full_id() {
        let c = candidate();
        let entry = attempt_entry(
            "alias/x",
            None,
            LogLevel::Error,
            &c,
            Some(StatusCode::BAD_GATEWAY),
            "",
        );
        assert_eq!(entry.requested_model.as_deref(), Some("alias/x"));
        assert!(!entry.message.contains("mencoba berikutnya"));
        assert!(!entry.message.contains(&c.provider));
        assert_eq!(entry.message, "502 Node/m");
        assert_eq!(entry.provider_name.as_deref(), Some("Node"));
        assert_eq!(entry.provider.as_deref(), Some(c.provider.as_str()));
    }

    #[test]
    fn gateway_entry_has_api_key_name() {
        let c = candidate();
        let entry = attempt_entry("m", Some("mac-host"), LogLevel::Error, &c, None, "");
        assert_eq!(entry.api_key_name.as_deref(), Some("mac-host"));
        let stored = console_log().push(entry);
        assert_eq!(stored.api_key_name.as_deref(), Some("mac-host"));
    }

    #[test]
    fn no_key_entry_has_no_name() {
        let c = candidate();
        let entry = attempt_entry("m", None, LogLevel::Error, &c, None, "");
        assert!(entry.api_key_name.is_none());
    }

    #[test]
    fn non_last_candidate_failure_warns_trying_next() {
        let c = candidate();
        let entry = attempt_entry(
            "alias/x",
            None,
            LogLevel::Warn,
            &c,
            Some(StatusCode::BAD_GATEWAY),
            "mencoba berikutnya",
        );
        assert_eq!(entry.level, LogLevel::Warn);
        assert_eq!(entry.message, "502 Node/m, mencoba berikutnya");
        assert!(!entry.message.contains(&c.provider));
    }
}
