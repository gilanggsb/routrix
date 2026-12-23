//! Privacy scan, redaction, and the guard and block rejections.

use std::sync::Arc;

use axum::response::{IntoResponse, Response};

use crate::{
    db::Database,
    features::privacy::{
        self, PrivacyReport, RedactionMap, RedactionOutcome, RuleSet, known::KnownCredentials,
    },
    shared::console_log::{LogEntry, console_log},
    shared::http::{ActivePrivacy, ProductionState, map_db_error},
};

use super::{
    super::{
        executor_io::{record_privacy_block, record_privacy_guard_failure},
        translate::NormalizedChatRequest,
    },
    ExecutionContext,
};

/// What the privacy scan leaves for the execution context.
pub(super) struct PrivacyScan {
    pub(super) privacy: Option<PrivacyReport>,
    pub(super) redaction_map: Arc<RedactionMap>,
    pub(super) known: KnownCredentials,
    pub(super) rules: Arc<RuleSet>,
}

/// Scans and redacts the request in place, before the upstream body is rendered from it.
pub(super) async fn scan_request_privacy(
    state: &ProductionState,
    db: &Arc<Database>,
    normalized_request: &mut NormalizedChatRequest,
) -> Result<PrivacyScan, Response> {
    let active = match state.privacy_active().await {
        Ok(active) => active,
        Err(error) => return Err(map_db_error(error).into_response()),
    };
    // Provider secrets of every active connection, not only the candidates of this model.
    let known = match state.known_credentials().await {
        Ok(known) => known,
        Err(error) => return Err(map_db_error(error).into_response()),
    };
    let (privacy, redaction_map) =
        match scan_privacy(db, &active, normalized_request, known.clone()).await {
            Ok(Some(RedactionOutcome { report, map })) => (Some(report), Arc::new(map)),
            Ok(None) => (None, Arc::default()),
            Err(response) => return Err(response),
        };
    Ok(PrivacyScan {
        privacy,
        redaction_map,
        known,
        rules: active.rules.clone(),
    })
}

/// Logs the findings, then rejects the request on a guard failure or a block.
pub(super) async fn reject_on_privacy(ctx: &ExecutionContext<'_>) -> Option<Response> {
    let report = ctx.privacy.as_ref()?;
    log_privacy_findings(ctx, report);
    if report.guard_error.is_some() {
        return Some(record_privacy_guard_failure(ctx, report).await);
    }
    if report.blocked {
        return Some(record_privacy_block(ctx, report).await);
    }
    None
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
