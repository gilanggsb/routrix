//! Details and responses of requests the firewall rejected, and privacy detail helpers.

use axum::{
    Json,
    http::{HeaderName, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};

use crate::{
    db::UsageRecordInput,
    features::privacy::{PrivacyReport, RedactionMap, RestoreStats},
    shared::{
        console_log::{LogEntry, console_log},
        http::next_detail_id,
    },
};

use super::{
    super::{executor::ExecutionContext, response_meta::response_detail},
    PRIVACY_HEADER, with_privacy,
};

/// Records the detail of a request the firewall blocked and builds the 400 response.
/// The body names categories only.
pub(crate) async fn record_privacy_block(
    ctx: &ExecutionContext<'_>,
    report: &PrivacyReport,
) -> Response {
    record_privacy_rejection(ctx, report, StatusCode::BAD_REQUEST).await;
    (
        StatusCode::BAD_REQUEST,
        Json(json!({
            "error": "sensitive data blocked",
            "code": "privacy_blocked",
            "types": report.blocked_types,
        })),
    )
        .into_response()
}

/// Records the detail of a request rejected because a privacy guard failed and builds the
/// 500 response. The body holds the request id so the client can quote it to the admin,
/// who finds the same id in the console log and `guardError` in the request detail.
pub(crate) async fn record_privacy_guard_failure(
    ctx: &ExecutionContext<'_>,
    report: &PrivacyReport,
) -> Response {
    record_privacy_rejection(ctx, report, StatusCode::INTERNAL_SERVER_ERROR).await;
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(json!({
            "error": "privacy check failed",
            "code": "privacy_internal_error",
            "requestId": ctx.request_id,
        })),
    )
        .into_response()
}

/// Stores the usage row and detail of a request that never reached a provider.
async fn record_privacy_rejection(
    ctx: &ExecutionContext<'_>,
    report: &PrivacyReport,
    status: StatusCode,
) {
    let input = rejection_usage_input(ctx, report, status);
    if let Err(error) = ctx.db.record_usage_and_detail(&input).await {
        console_log().push_stderr(
            LogEntry::error(
                "gateway",
                format!("privacy block detail persistence failed: {error}"),
            )
            .request_id(ctx.request_id.clone())
            .api_key_name_opt(ctx.api_key_name.as_deref()),
        );
    }
    ctx.state.live_usage.notify_update();
}

fn rejection_usage_input(
    ctx: &ExecutionContext<'_>,
    report: &PrivacyReport,
    status: StatusCode,
) -> UsageRecordInput {
    let detail_id = next_detail_id("req", ctx.now_secs);
    UsageRecordInput {
        timestamp: ctx.timestamp.clone(),
        date_key: ctx.date_key.clone(),
        provider: None,
        model: Some(ctx.requested_model.clone()),
        connection_id: None,
        api_key_id: ctx.api_key_id.clone(),
        endpoint: Some(ctx.endpoint.to_owned()),
        prompt_tokens: 0,
        completion_tokens: 0,
        cached_tokens: 0,
        cost: 0.0,
        meta: None,
        detail_id,
        status: i64::from(status.as_u16()),
        detail_data: with_privacy(
            json!({
                "request": {
                    "requestId": ctx.request_id,
                    "requestedModel": ctx.requested_model,
                    "headers": ctx.req_headers_json
                },
                "response": response_detail(
                    status.as_u16(),
                    ctx.normalized_request.stream,
                    None,
                    (0, 0, 0),
                    ctx.started,
                    None,
                )
            }),
            Some(report.to_detail_json()),
        ),
    }
}

/// Adds the `restore` counts to the `privacy` detail when this request was redacted.
pub(crate) fn with_restore_detail(
    privacy: Option<Value>,
    restore: RestoreStats,
    map: &RedactionMap,
) -> Option<Value> {
    let mut privacy = privacy?;
    if !map.is_empty()
        && let Some(object) = privacy.as_object_mut()
    {
        object.insert("restore".to_owned(), restore.to_detail_json());
    }
    Some(privacy)
}

/// Sets `X-Routrix-Privacy` when the firewall scanned the request.
pub(super) fn with_privacy_header(
    mut response: Response,
    report: Option<&PrivacyReport>,
    restore: RestoreStats,
) -> Response {
    if let Some(report) = report
        && let Ok(value) = HeaderValue::from_str(&report.header_value_with(restore))
    {
        response
            .headers_mut()
            .insert(HeaderName::from_static(PRIVACY_HEADER), value);
    }
    response
}
