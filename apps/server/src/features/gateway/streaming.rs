//! SSE upstream-to-client streaming relay and asynchronous usage logging.

mod emit;
mod fail;
mod json_body;
mod relay;
mod run;
mod send;
mod terminal;
#[cfg(test)]
mod test_support;
#[cfg(test)]
mod tests_errors;
#[cfg(test)]
mod tests_finish;
#[cfg(test)]
mod tests_lifecycle;
#[cfg(test)]
mod tests_monitoring;
#[cfg(test)]
mod tests_privacy;
mod usage;

pub(super) use json_body::read_json_body;
pub(super) use terminal::is_upstream_terminal;

use std::{convert::Infallible, sync::Arc, time::Instant};

use axum::{
    body::Body,
    http::{
        HeaderName, HeaderValue, StatusCode,
        header::{CACHE_CONTROL, CONNECTION, CONTENT_TYPE},
    },
    response::Response,
};
use bytes::Bytes;
use serde_json::Value;
use tokio::sync::mpsc::Receiver;
use tokio_stream::wrappers::ReceiverStream;

use crate::{
    db::Database,
    features::privacy::RedactionMap,
    outbound::OutboundByteStream,
    shared::http::{ActiveRequestGuard, UsageLiveTracker, monitoring::MonitoringGuard},
};

use super::{
    admission::{self, Ownership},
    executor_io::PRIVACY_HEADER,
    stream_peek::Replay,
    translate::FormatLabel,
};

pub(crate) struct StreamResponseContext {
    pub(crate) db: Arc<Database>,
    pub(crate) live_usage: Arc<UsageLiveTracker>,
    pub(crate) active_guard: Option<ActiveRequestGuard>,
    pub(super) monitoring: Option<MonitoringGuard>,
    pub(crate) client_format: FormatLabel,
    pub(crate) upstream_format: FormatLabel,
    pub(crate) provider: String,
    pub(crate) provider_name: String,
    pub(crate) upstream_model: String,
    pub(crate) connection_id: String,
    pub(crate) requested_model: String,
    pub(crate) api_key_id: Option<String>,
    pub(crate) api_key_name: Option<String>,
    pub(crate) endpoint: &'static str,
    pub(crate) now_secs: u64,
    pub(crate) timestamp: String,
    pub(crate) date_key: String,
    pub(crate) req_headers_json: Value,
    pub(crate) privacy_detail: Option<Value>,
    /// Value of `X-Routrix-Privacy`, set when the firewall scanned the request.
    pub(crate) privacy_header: Option<String>,
    /// Original values of the placeholders sent upstream. The stream restorer reads it.
    pub(crate) redaction_map: Arc<RedactionMap>,
    pub(crate) resp_headers_json: Value,
    pub(crate) upstream_is_sse: bool,
    pub(crate) max_event_bytes: usize,
    pub(crate) request_id: String,
    pub(crate) started: Instant,
}

pub(super) fn stream_gateway_response(
    upstream_stream: OutboundByteStream,
    owner: Option<Ownership>,
    mut ctx: StreamResponseContext,
    replay: Replay,
) -> Response {
    let (tx, rx) = tokio::sync::mpsc::channel::<Result<Bytes, Infallible>>(32);
    let relay_owner = owner.clone();
    let privacy_header = ctx.privacy_header.take();
    tokio::spawn(run::run_stream_relay(
        upstream_stream,
        relay_owner,
        ctx,
        replay,
        tx,
    ));
    build_stream_response(rx, privacy_header, owner)
}

fn build_stream_response(
    rx: Receiver<Result<Bytes, Infallible>>,
    privacy_header: Option<String>,
    owner: Option<Ownership>,
) -> Response {
    let body = Body::from_stream(ReceiverStream::new(rx));
    let mut resp = Response::new(body);
    *resp.status_mut() = StatusCode::OK;
    resp.headers_mut().insert(
        CONTENT_TYPE,
        HeaderValue::from_static("text/event-stream; charset=utf-8"),
    );
    resp.headers_mut()
        .insert(CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    resp.headers_mut()
        .insert(CONNECTION, HeaderValue::from_static("keep-alive"));
    if let Some(value) = privacy_header.and_then(|text| HeaderValue::from_str(&text).ok()) {
        resp.headers_mut()
            .insert(HeaderName::from_static(PRIVACY_HEADER), value);
    }
    match owner {
        Some(owner) => admission::attach(resp, owner),
        None => resp,
    }
}
