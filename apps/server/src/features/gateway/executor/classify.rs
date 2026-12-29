//! Maps the upstream status to retry, respond, or continue.

use axum::{Json, http::StatusCode, response::IntoResponse};
use serde_json::json;

use crate::{
    db::ExecutionCandidate, outbound::OutboundByteStream, shared::http::ActiveRequestGuard,
};

use super::{
    super::executor_io::record_client_error_detail, AttemptControl, ExecutionContext,
    attempt_log::log_attempt_error,
};

pub(super) async fn classify_upstream_status(
    ctx: &ExecutionContext<'_>,
    candidate: &ExecutionCandidate,
    secrets: &[String],
    byte_stream: OutboundByteStream,
    guard: ActiveRequestGuard,
    saw_rate_limit: &mut bool,
    last_upstream_rejection: &mut Option<StatusCode>,
) -> AttemptControl {
    let status = byte_stream.status;
    if status == StatusCode::TOO_MANY_REQUESTS {
        *saw_rate_limit = true;
        return retry_after_upstream_failure(status, byte_stream, guard).await;
    }
    if status.is_server_error() {
        return retry_after_upstream_failure(status, byte_stream, guard).await;
    }
    if status.is_client_error() {
        *last_upstream_rejection = Some(status);
        return handle_client_error(ctx, candidate, secrets, byte_stream, guard).await;
    }
    if !status.is_success() {
        return retry_after_upstream_failure(status, byte_stream, guard).await;
    }
    AttemptControl::Ready(byte_stream, guard)
}

/// Ends the guard, drains the stream, and moves on to the next candidate.
async fn retry_after_upstream_failure(
    status: StatusCode,
    byte_stream: OutboundByteStream,
    guard: ActiveRequestGuard,
) -> AttemptControl {
    guard.finish_error();
    byte_stream.finish_cleanup().await;
    retry_next(
        Some(status),
        Some(format!("upstream returned HTTP {status}")),
    )
}

/// Records the 4xx detail, then retries on credential errors or answers with the status.
async fn handle_client_error(
    ctx: &ExecutionContext<'_>,
    candidate: &ExecutionCandidate,
    secrets: &[String],
    byte_stream: OutboundByteStream,
    guard: ActiveRequestGuard,
) -> AttemptControl {
    let status = byte_stream.status;
    let body_detail = record_client_error_detail(ctx, candidate, secrets, byte_stream).await;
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
    AttemptControl::Respond(
        (status, Json(json!({"error": "upstream request rejected"}))).into_response(),
    )
}

/// Fallback point: the loop logs the attempt, then moves on to the next candidate.
pub(super) fn retry_next(status: Option<StatusCode>, detail: Option<String>) -> AttemptControl {
    AttemptControl::RetryNext(status, detail)
}
