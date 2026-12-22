//! The spawned relay task: relay, tail, cleanup, usage record, final log line.

use std::convert::Infallible;

use bytes::Bytes;
use tokio::sync::mpsc::Sender;

use crate::{
    outbound::OutboundByteStream,
    shared::{
        console_log::{LogEntry, console_log, format_duration_ms},
        http::ActiveRequestGuard,
    },
};

use super::{
    super::{admission::Ownership, executor_io::elapsed_ms},
    StreamResponseContext,
    relay::{StreamRelayState, finalize_stream_tail, relay_upstream_chunks},
    send::flush_restorer,
    usage::record_stream_usage,
};

pub(super) async fn run_stream_relay(
    mut upstream_stream: OutboundByteStream,
    relay_owner: Option<Ownership>,
    mut ctx: StreamResponseContext,
    tx: Sender<Result<Bytes, Infallible>>,
) {
    let guard = ctx.active_guard.take();
    let mut relay = StreamRelayState::for_context(&ctx);
    relay_upstream_chunks(&mut upstream_stream, &tx, &ctx, &mut relay).await;
    if !relay.disconnected && relay.stream_error_status.is_none() {
        finalize_stream_tail(&tx, &ctx, &mut relay).await;
    } else if !relay.disconnected {
        // The upstream broke: the text already received still goes out in full.
        flush_restorer(&tx, &mut relay).await;
    }
    if let Some(acc) = relay.tool_schema_trace.take() {
        acc.finish_and_emit();
    }
    upstream_stream.finish_cleanup().await;
    drop(relay_owner);
    let usage_result = record_stream_usage(&ctx, &relay).await;
    if let Err(error) = &usage_result {
        report_usage_failure(&tx, &ctx, &relay, error).await;
    }
    let stream_ok =
        usage_result.is_ok() && !relay.disconnected && relay.stream_error_status.is_none();
    let duration_ms = elapsed_ms(ctx.started);
    let entry = final_log_entry(stream_ok, usage_result.is_ok(), &relay, duration_ms);
    console_log().push(
        entry
            .request_id(ctx.request_id.clone())
            .api_key_name_opt(ctx.api_key_name.as_deref())
            .provider(ctx.provider.clone())
            .provider_name(ctx.provider_name.clone())
            .model(ctx.upstream_model.clone())
            .requested_model(ctx.requested_model.clone())
            .duration_ms(duration_ms),
    );
    settle_guard(guard, stream_ok, &ctx);
}

async fn report_usage_failure(
    tx: &Sender<Result<Bytes, Infallible>>,
    ctx: &StreamResponseContext,
    relay: &StreamRelayState,
    error: &crate::db::DbError,
) {
    console_log().push_stderr(
        LogEntry::error(
            "gateway",
            format!("stream usage accounting persistence failed: {error}"),
        )
        .request_id(ctx.request_id.clone())
        .api_key_name_opt(ctx.api_key_name.as_deref())
        .provider(ctx.provider.clone())
        .provider_name(ctx.provider_name.clone())
        .model(ctx.upstream_model.clone())
        .requested_model(ctx.requested_model.clone())
        .duration_ms(elapsed_ms(ctx.started)),
    );
    if !relay.disconnected {
        let _ = tx
            .send(Ok(Bytes::from_static(
                b"event: error\ndata: {\"error\":\"usage accounting persistence failed\",\"code\":\"usage_persistence_failed\"}\n\n",
            )))
            .await;
    }
}

fn final_log_entry(
    stream_ok: bool,
    usage_ok: bool,
    relay: &StreamRelayState,
    duration_ms: u64,
) -> LogEntry {
    if stream_ok {
        LogEntry::info(
            "gateway",
            format!("200 · {}", format_duration_ms(duration_ms)),
        )
        .status(200)
    } else if relay.disconnected && relay.stream_error_status.is_none() && usage_ok {
        LogEntry::warn("gateway", "client disconnected before completion").status(499)
    } else {
        let reason = if relay.disconnected {
            "client disconnected"
        } else {
            "stream failed"
        };
        let entry = LogEntry::error("gateway", reason);
        match relay
            .stream_error_status
            .and_then(|s| u16::try_from(s).ok())
        {
            Some(status) => entry
                .status(status)
                .detail(format!("upstream stream error with HTTP {status}")),
            None => entry,
        }
    }
}

fn settle_guard(guard: Option<ActiveRequestGuard>, stream_ok: bool, ctx: &StreamResponseContext) {
    if let Some(guard) = guard {
        if stream_ok {
            guard.finish_success();
        } else {
            guard.finish_error();
        }
    } else {
        ctx.live_usage.notify_update();
    }
}
