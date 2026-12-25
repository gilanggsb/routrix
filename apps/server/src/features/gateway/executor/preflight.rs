//! Request validation, candidate resolution, and admission before any upstream call.

use std::sync::Arc;

use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};

use crate::{
    db::{ApiKeyAccessRecord, Database, ExecutionCandidate},
    features::keys::check_key_token_quota,
    keys::ExternalKeyProvider,
    shared::{
        console_log::{LogEntry, console_log},
        http::{ApiError, map_db_error},
    },
};

use super::{
    super::{admission, translate::NormalizedChatRequest},
    ExecutionContext,
};

pub(super) fn validate_chat_request(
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

pub(super) fn validate_chat_error(
    api_key: Option<&ApiKeyAccessRecord>,
    request_body: &Value,
) -> Response {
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

/// Resolves the provider candidates of the model. An empty list is a 404.
pub(super) async fn resolve_candidates(
    db: &Arc<Database>,
    keys: &dyn ExternalKeyProvider,
    requested_model: &str,
) -> Result<Vec<ExecutionCandidate>, Response> {
    let (candidates, _) = match db
        .resolve_execution_candidates_with_connections(keys, requested_model)
        .await
    {
        Ok(pair) => pair,
        Err(error) => return Err(map_db_error(error).into_response()),
    };
    if candidates.is_empty() {
        return Err((
            StatusCode::NOT_FOUND,
            Json(json!({"error": "no active provider credentials"})),
        )
            .into_response());
    }
    Ok(candidates)
}

/// Token quota check, then the concurrency permit. Both only apply to API-key requests.
pub(super) async fn admit_request(
    ctx: &ExecutionContext<'_>,
    api_key: Option<&ApiKeyAccessRecord>,
) -> Result<Option<admission::Ownership>, Response> {
    let Some(key) = api_key else {
        return Ok(None);
    };
    let admitted = match check_key_token_quota(ctx.db, key, ctx.now_secs, &ctx.date_key).await {
        Ok(()) => admission::admit(ctx.state, key).await,
        Err(response) => Err(response),
    };
    match admitted {
        Ok(permit) => Ok(Some(admission::ownership(permit))),
        Err(response) => {
            log_local_rejection(ctx, &key.name, &response);
            Err(response)
        }
    }
}

/// Local limit/quota rejections never reach the candidate loop, so log them here
/// or they stay invisible in the console.
fn log_local_rejection(ctx: &ExecutionContext<'_>, key_name: &str, response: &Response) {
    let status = response.status().as_u16();
    console_log().push(
        LogEntry::warn("gateway", format!("ditolak limit lokal ({status})"))
            .request_id(ctx.request_id.clone())
            .status(status)
            .api_key_name(key_name),
    );
}
