//! A plain JSON answer to a stream request.

use std::convert::Infallible;

use bytes::Bytes;
use serde_json::Value;
use tokio::sync::mpsc::Sender;

use super::{
    super::{
        monitoring::{is_upstream_failure, output_tokens},
        response_meta::finish_reason,
        translate::{
            FormatLabel, StreamFailure, extract_usage_tokens_with_cached,
            render_json_as_sse_frames, translate_response,
        },
    },
    StreamResponseContext,
    fail::fail,
    relay::StreamRelayState,
    send::{flush_restorer, send_restored},
};

/// Reads the whole JSON body an upstream sent for a stream request: its own
/// JSON and the client's, or why it is no answer.
pub(in super::super) fn read_json_body(
    upstream_format: FormatLabel,
    client_format: FormatLabel,
    body: &[u8],
) -> Result<(Value, Value), StreamFailure> {
    let up_json =
        serde_json::from_slice::<Value>(body).map_err(|_| StreamFailure::InvalidStream)?;
    if is_upstream_failure(upstream_format, None, Some(&up_json)) {
        return Err(StreamFailure::UpstreamError);
    }
    let client_json = translate_response(upstream_format, client_format, &up_json)
        .map_err(|_| StreamFailure::InvalidStream)?;
    Ok((up_json, client_json))
}

/// Sends the buffered JSON answer to the client as a stream.
pub(super) async fn relay_json_body(
    tx: &Sender<Result<Bytes, Infallible>>,
    ctx: &StreamResponseContext,
    relay: &mut StreamRelayState,
) {
    let (up_json, client_json) =
        match read_json_body(ctx.upstream_format, ctx.client_format, &relay.raw_json_buf) {
            Ok(bodies) => bodies,
            Err(failure) => return fail(tx, ctx, relay, failure).await,
        };
    let (p, c, cached) = extract_usage_tokens_with_cached(ctx.client_format, &client_json);
    relay.prompt_tokens = p;
    relay.completion_tokens = c;
    relay.cached_tokens = cached;
    relay.finish_reason = finish_reason(&client_json);
    for frame in render_json_as_sse_frames(ctx.client_format, &client_json) {
        if !send_restored(tx, ctx, relay, frame).await {
            relay.disconnected = true;
            break;
        }
    }
    flush_restorer(tx, ctx, relay).await;
    // Relaying synthesized frames does not measure the upstream's generation time.
    if let (Some(monitoring), Some(tokens)) = (
        &ctx.monitoring,
        output_tokens(ctx.upstream_format, &up_json),
    ) {
        monitoring.stream_usage(tokens, None);
    }
    relay.upstream_finished = true;
}
