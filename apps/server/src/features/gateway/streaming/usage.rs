//! Usage record and privacy detail of a finished stream.

use serde_json::{Value, json};

use crate::{
    db::{DbError, UsageRecordInput},
    shared::http::next_detail_id,
};

use super::{
    super::{
        executor_io::{build_usage_meta, with_privacy, with_restore_detail},
        response_meta::response_detail,
    },
    StreamResponseContext,
    relay::StreamRelayState,
};

/// The `privacy` detail of the stream, with the restore counts. The response headers went
/// out before the first frame, so these counts exist only here.
fn stream_privacy_detail(ctx: &StreamResponseContext, relay: &StreamRelayState) -> Option<Value> {
    let mut privacy = with_restore_detail(
        ctx.privacy_detail.clone(),
        relay.restorer.stats(),
        &ctx.redaction_map,
    );
    let unparsed = relay.restorer.unparsed_frames();
    if let Some(restore) = privacy
        .as_mut()
        .and_then(|p| p.get_mut("restore"))
        .and_then(Value::as_object_mut)
    {
        restore.insert("unparsedFrames".to_owned(), json!(unparsed));
    }
    privacy
}

pub(super) async fn record_stream_usage(
    ctx: &StreamResponseContext,
    relay: &StreamRelayState,
) -> Result<(), DbError> {
    let final_status = match relay.failure {
        Some(failure) => failure.status(),
        None if relay.disconnected => 499,
        None => 200,
    };
    let cost = ctx
        .db
        .calculate_usage_cost(
            &ctx.provider,
            &ctx.upstream_model,
            relay.prompt_tokens,
            relay.completion_tokens,
            relay.cached_tokens,
        )
        .await
        .unwrap_or(0.0);
    let detail_id = next_detail_id("stream", ctx.now_secs);
    ctx.db
        .record_usage_and_detail(&UsageRecordInput {
            timestamp: ctx.timestamp.clone(),
            date_key: ctx.date_key.clone(),
            provider: Some(ctx.provider.clone()),
            model: Some(ctx.upstream_model.clone()),
            connection_id: Some(ctx.connection_id.clone()),
            api_key_id: ctx.api_key_id.clone(),
            endpoint: Some(ctx.endpoint.to_owned()),
            prompt_tokens: relay.prompt_tokens,
            completion_tokens: relay.completion_tokens,
            cached_tokens: relay.cached_tokens,
            cost,
            meta: build_usage_meta(&ctx.requested_model, &ctx.upstream_model),
            detail_id,
            status: final_status,
            detail_data: stream_detail_data(ctx, relay, final_status),
        })
        .await
}

fn stream_detail_data(
    ctx: &StreamResponseContext,
    relay: &StreamRelayState,
    final_status: i64,
) -> Value {
    with_privacy(
        json!({
            "request": {
                "requestedModel": ctx.requested_model,
                "resolvedModel": ctx.upstream_model,
                "headers": ctx.req_headers_json
            },
            "provider": { "response": { "headers": ctx.resp_headers_json, "disconnected": relay.disconnected } },
            "response": response_detail(
                u16::try_from(final_status).unwrap_or(500),
                true,
                relay.finish_reason.as_deref(),
                (relay.prompt_tokens, relay.completion_tokens, relay.cached_tokens),
                ctx.started,
                relay.first_byte_ms,
            )
        }),
        stream_privacy_detail(ctx, relay),
    )
}
