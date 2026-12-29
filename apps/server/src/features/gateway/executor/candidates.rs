//! The failover loop and the dispatch of one candidate.

use std::sync::Arc;

use axum::{
    Json,
    http::{HeaderValue, StatusCode, header::RETRY_AFTER},
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};

use crate::{
    db::ExecutionCandidate,
    features::providers::custom_headers::redact_secrets,
    outbound::{OutboundByteStream, OutboundError, OutboundRequest, PinnedTarget},
    shared::console_log::{LogEntry, console_log, format_duration_ms},
    shared::http::{ActiveRequestGuard, ApiError, map_outbound_error, monitoring::MonitoringGuard},
    shared::security::REDACTED,
};

use super::{
    super::{
        admission,
        executor_io::{
            build_upstream_request, elapsed_ms, finish_successful_candidate, provider_endpoint_url,
        },
        stream_peek::{Replay, peek_stream},
    },
    AttemptControl, ExecutionContext,
    attempt_log::log_retry,
    classify::{classify_upstream_status, retry_next},
};

pub(super) async fn run_candidate_loop(
    ctx: &ExecutionContext<'_>,
    candidates: Vec<ExecutionCandidate>,
    request_body: &Value,
    client_wants_stream: bool,
    permit: Option<admission::Ownership>,
    monitoring: &mut Option<MonitoringGuard>,
) -> Response {
    let mut saw_rate_limit = false;
    let mut last_upstream_rejection: Option<StatusCode> = None;
    let mut timeouts = 0;

    let total = candidates.len();
    for (index, candidate) in candidates.into_iter().enumerate() {
        let has_next = index + 1 < total;
        if let Some(guard) = monitoring.as_ref() {
            guard.attempt(&candidate);
            // Monitoring only: a failed lookup must not fail the request.
            let window = ctx.db.model_context_window(&candidate.upstream_model).await;
            guard.context_window(&candidate.upstream_model, window.ok().flatten());
        }
        let (status, detail) = match dispatch_candidate(
            ctx,
            &candidate,
            request_body,
            client_wants_stream,
            permit.clone(),
            &mut saw_rate_limit,
            &mut last_upstream_rejection,
        )
        .await
        {
            AttemptControl::RetryNext(status, detail) => (status, detail),
            AttemptControl::TimedOut => {
                timeouts += 1;
                (None, Some(OutboundError::Timeout.to_string()))
            }
            AttemptControl::Respond(resp) => return resp,
            AttemptControl::Ready(mut byte_stream, guard) => {
                // Held back only while another candidate can still take over.
                let peeked = if client_wants_stream && has_next {
                    peek_stream(
                        &mut byte_stream,
                        candidate.format,
                        ctx.client_format,
                        ctx.state.stream_limits,
                    )
                    .await
                } else {
                    Ok(Replay::default())
                };
                let finished = match peeked {
                    Ok(replay) => {
                        finish_successful_candidate(
                            ctx,
                            &candidate,
                            byte_stream,
                            guard,
                            client_wants_stream,
                            permit.clone(),
                            monitoring,
                            replay,
                        )
                        .await
                    }
                    Err(detail) => {
                        guard.finish_error();
                        byte_stream.finish_cleanup().await;
                        Err(detail)
                    }
                };
                match finished {
                    Ok(response) => return response,
                    Err(detail) => (Some(StatusCode::BAD_GATEWAY), Some(detail.to_owned())),
                }
            }
        };
        if has_next && let Some(guard) = monitoring.as_ref() {
            guard.fallback(status);
        }
        log_retry(ctx, &candidate, status, has_next, detail);
    }

    let response = if total > 0 && timeouts == total {
        ApiError::GatewayTimeout.into_response()
    } else {
        exhausted_candidates_response(saw_rate_limit, last_upstream_rejection)
    };
    log_exhausted(ctx, &response);
    response
}

fn log_exhausted(ctx: &ExecutionContext<'_>, response: &Response) {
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
}

async fn dispatch_candidate(
    ctx: &ExecutionContext<'_>,
    candidate: &ExecutionCandidate,
    request_body: &Value,
    client_wants_stream: bool,
    permit: Option<admission::Ownership>,
    saw_rate_limit: &mut bool,
    last_upstream_rejection: &mut Option<StatusCode>,
) -> AttemptControl {
    let upstream_url = provider_endpoint_url(&candidate.base_url, candidate.format);
    let pinned = match ctx.state.outbound.validate_target(&upstream_url).await {
        Ok(target) => target,
        Err(error) => return AttemptControl::Respond(map_outbound_error(error).into_response()),
    };
    let (mut upstream_req, secrets) = match build_upstream_request(
        ctx,
        candidate,
        &ctx.normalized_request,
        request_body,
        upstream_url,
    )
    .await
    {
        Ok(built) => built,
        Err(resp) => return AttemptControl::Respond(resp),
    };
    let limits = ctx.state.stream_limits;
    upstream_req = upstream_req.with_timeout(limits.handshake_timeout);
    // A relayed stream is not held in memory. An aggregated response is, so it
    // keeps the outbound default total limit.
    if client_wants_stream {
        upstream_req =
            upstream_req.with_max_response_bytes(limits.max_total_bytes.unwrap_or(usize::MAX));
    }
    let guard = begin_attempt(ctx, candidate);
    let (mut byte_stream, guard) =
        match open_upstream(ctx, pinned, upstream_req, permit.clone(), guard).await {
            Ok(opened) => opened,
            Err(control) => return control,
        };
    if let Some(owner) = permit {
        byte_stream.hold_until_cleanup(owner);
    }
    // An upstream may echo a header back; response headers are logged.
    for value in byte_stream.headers.values_mut() {
        let echoed = value
            .to_str()
            .is_ok_and(|text| redact_secrets(text, &secrets) != text);
        if echoed {
            *value = HeaderValue::from_static(REDACTED);
        }
    }
    classify_upstream_status(
        ctx,
        candidate,
        &secrets,
        byte_stream,
        guard,
        saw_rate_limit,
        last_upstream_rejection,
    )
    .await
}

/// Logs the routing line, then starts the live-usage guard of this attempt.
fn begin_attempt(ctx: &ExecutionContext<'_>, candidate: &ExecutionCandidate) -> ActiveRequestGuard {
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
    ctx.state.live_usage.begin(
        candidate.provider.clone(),
        candidate.upstream_model.clone(),
        requested_alias,
        ctx.now_secs,
    )
}

/// Sends the request. A transport failure ends the guard and decides retry or response.
#[allow(clippy::result_large_err)]
async fn open_upstream(
    ctx: &ExecutionContext<'_>,
    pinned: PinnedTarget,
    upstream_req: OutboundRequest,
    permit: Option<admission::Ownership>,
    guard: ActiveRequestGuard,
) -> Result<(OutboundByteStream, ActiveRequestGuard), AttemptControl> {
    match ctx
        .state
        .outbound
        .execute_pinned_stream(
            pinned,
            upstream_req,
            Some(ctx.state.stream_limits.idle_timeout),
            permit.map(|owner| owner as Arc<dyn Send + Sync>),
        )
        .await
    {
        Ok(stream) => Ok((stream, guard)),
        Err(OutboundError::UnsafeUrl) => {
            guard.finish_error();
            Err(AttemptControl::Respond(
                ApiError::InvalidInput.into_response(),
            ))
        }
        Err(OutboundError::Timeout) => {
            guard.finish_error();
            Err(AttemptControl::TimedOut)
        }
        Err(error) => {
            guard.finish_error();
            Err(retry_next(None, Some(error.to_string())))
        }
    }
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
