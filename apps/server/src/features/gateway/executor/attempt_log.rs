//! Console log lines for failed and retried upstream attempts.

use axum::http::StatusCode;

use crate::{
    db::ExecutionCandidate,
    shared::console_log::{LogEntry, LogLevel, console_log},
};

use super::{super::executor_io::elapsed_ms, ExecutionContext};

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

pub(super) fn log_attempt_error(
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
pub(super) fn log_retry(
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
            headers: Default::default(),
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
