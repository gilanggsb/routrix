//! Generic Server-Sent Events (SSE) response helper for broadcast-backed streams.

use std::{convert::Infallible, future::Future, time::Duration};

use axum::{
    body::Body,
    http::{
        HeaderValue, StatusCode,
        header::{CACHE_CONTROL, CONNECTION, CONTENT_TYPE},
    },
    response::Response,
};
use bytes::Bytes;
use tokio::sync::{
    broadcast::{self, error::RecvError},
    mpsc,
};
use tokio_stream::wrappers::ReceiverStream;

const KEEPALIVE_INTERVAL: Duration = Duration::from_secs(25);
const SSE_CHANNEL_CAPACITY: usize = 32;

/// An outbound Server-Sent Event frame with an optional event name and data payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SseEvent {
    pub event: Option<&'static str>,
    pub data: String,
}

impl SseEvent {
    /// Creates an unnamed SSE event (`data: <payload>\n\n`).
    pub(crate) fn data(data: impl Into<String>) -> Self {
        Self {
            event: None,
            data: data.into(),
        }
    }

    /// Creates a named SSE event (`event: <name>\ndata: <payload>\n\n`).
    pub(crate) fn named(event: &'static str, data: impl Into<String>) -> Self {
        Self {
            event: Some(event),
            data: data.into(),
        }
    }

    fn into_bytes(self) -> Bytes {
        let mut frame = String::new();
        if let Some(event) = self.event {
            frame.push_str("event: ");
            frame.push_str(event);
            frame.push('\n');
        }
        for line in self.data.split('\n') {
            frame.push_str("data: ");
            frame.push_str(line);
            frame.push('\n');
        }
        frame.push('\n');
        Bytes::from(frame)
    }
}

/// An event received from a `tokio::sync::broadcast::Receiver`, preserving lag counts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SseBroadcast<T> {
    Item(T),
    Lagged(u64),
}

/// Builds an SSE HTTP response backed by a broadcast receiver, optional initial event,
/// 25-second `: ping` keepalives, and client-disconnect / channel-close shutdown.
pub(crate) fn sse_broadcast_response<T, F, Fut>(
    mut rx: broadcast::Receiver<T>,
    initial: Option<SseEvent>,
    mut map_event: F,
) -> Response
where
    T: Clone + Send + 'static,
    F: FnMut(SseBroadcast<T>) -> Fut + Send + 'static,
    Fut: Future<Output = Option<SseEvent>> + Send,
{
    let (tx, stream_rx) = mpsc::channel::<Result<Bytes, Infallible>>(SSE_CHANNEL_CAPACITY);

    tokio::spawn(async move {
        if let Some(snapshot) = initial
            && tx.send(Ok(snapshot.into_bytes())).await.is_err()
        {
            return;
        }

        let mut keepalive = tokio::time::interval(KEEPALIVE_INTERVAL);
        keepalive.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        keepalive.tick().await;

        loop {
            tokio::select! {
                _ = tx.closed() => break,
                _ = keepalive.tick() => {
                    if tx.send(Ok(Bytes::from_static(b": ping\n\n"))).await.is_err() {
                        break;
                    }
                }
                event = rx.recv() => {
                    let mapped = match event {
                        Ok(item) => map_event(SseBroadcast::Item(item)).await,
                        Err(RecvError::Lagged(dropped)) => map_event(SseBroadcast::Lagged(dropped)).await,
                        Err(RecvError::Closed) => break,
                    };
                    if let Some(sse_event) = mapped
                        && tx.send(Ok(sse_event.into_bytes())).await.is_err()
                    {
                        break;
                    }
                }
            }
        }
    });

    sse_response(stream_rx)
}

/// Broadcasts fresh snapshots rather than replaying individual notifications. A
/// pending notification survives the cooldown; lag is also a notification.
pub(crate) fn sse_coalesced_response<T, F>(
    mut rx: broadcast::Receiver<T>,
    mut shutdown: tokio::sync::watch::Receiver<bool>,
    initial: SseEvent,
    min_interval: Duration,
    refresh_interval: Duration,
    mut snapshot: F,
) -> Response
where
    T: Clone + Send + 'static,
    F: FnMut() -> Option<SseEvent> + Send + 'static,
{
    use tokio::time::{Instant, MissedTickBehavior, interval_at, sleep_until};

    // A slow reader has room for just one pending frame; don't enqueue stale snapshots.
    let (tx, stream_rx) = mpsc::channel(1);
    tokio::spawn(async move {
        if *shutdown.borrow() || tx.send(Ok(initial.into_bytes())).await.is_err() {
            return;
        }
        let now = Instant::now();
        let mut next_update = now + min_interval;
        let mut dirty = false;
        let mut refresh = interval_at(now + refresh_interval, refresh_interval);
        let mut keepalive = interval_at(now + KEEPALIVE_INTERVAL, KEEPALIVE_INTERVAL);
        refresh.set_missed_tick_behavior(MissedTickBehavior::Delay);
        keepalive.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                biased;
                _ = tx.closed() => break,
                changed = shutdown.changed() => {
                    if changed.is_err() || *shutdown.borrow() {
                        break;
                    }
                }
                _ = keepalive.tick() => {
                    if tx.send(Ok(Bytes::from_static(b": ping\n\n"))).await.is_err() {
                        break;
                    }
                }
                _ = refresh.tick() => dirty = true,
                _ = sleep_until(next_update), if dirty => {
                    let Ok(slot) = tx.reserve().await else { break };
                    // Skip obsolete signals, but subscribe again *before* reading state.
                    rx = rx.resubscribe();
                    let Some(event) = snapshot() else { break };
                    slot.send(Ok(event.into_bytes()));
                    next_update = Instant::now() + min_interval;
                    dirty = false;
                }
                event = rx.recv(), if !dirty => match event {
                    Ok(_) | Err(RecvError::Lagged(_)) => dirty = true,
                    Err(RecvError::Closed) => break,
                }
            }
        }
    });
    sse_response(stream_rx)
}

fn sse_response(stream_rx: mpsc::Receiver<Result<Bytes, Infallible>>) -> Response {
    let mut resp = Response::new(Body::from_stream(ReceiverStream::new(stream_rx)));
    *resp.status_mut() = StatusCode::OK;
    resp.headers_mut().insert(
        CONTENT_TYPE,
        HeaderValue::from_static("text/event-stream; charset=utf-8"),
    );
    resp.headers_mut()
        .insert(CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    resp.headers_mut()
        .insert(CONNECTION, HeaderValue::from_static("keep-alive"));
    resp
}

#[cfg(test)]
mod tests {
    use std::future::ready;

    use axum::http::{
        StatusCode,
        header::{CACHE_CONTROL, CONNECTION, CONTENT_TYPE},
    };
    use http_body_util::BodyExt;
    use tokio::sync::broadcast;

    use super::{SseBroadcast, SseEvent, sse_broadcast_response};

    async fn read_next_frame(body: &mut axum::body::Body) -> Option<String> {
        let mut collected = String::new();
        while let Some(frame) = body.frame().await {
            if let Ok(data) = frame.ok()?.into_data() {
                collected.push_str(&String::from_utf8_lossy(&data));
                if collected.ends_with("\n\n") {
                    return Some(collected);
                }
            }
        }
        (!collected.is_empty()).then_some(collected)
    }

    #[test]
    fn sse_event_formats_unnamed_named_and_multiline_frames() {
        assert_eq!(
            SseEvent::data("{\"ok\":true}").into_bytes().as_ref(),
            b"data: {\"ok\":true}\n\n"
        );
        assert_eq!(
            SseEvent::named("dropped", "5").into_bytes().as_ref(),
            b"event: dropped\ndata: 5\n\n"
        );
        assert_eq!(
            SseEvent::data("line1\nline2").into_bytes().as_ref(),
            b"data: line1\ndata: line2\n\n"
        );
    }

    #[tokio::test]
    async fn sse_broadcast_response_emits_initial_items_lag_and_headers() {
        let (tx, rx) = broadcast::channel::<String>(2);
        let mut response =
            sse_broadcast_response(rx, Some(SseEvent::data("{\"snapshot\":true}")), |event| {
                ready(match event {
                    SseBroadcast::Item(item) if item == "skip" => None,
                    SseBroadcast::Item(item) => Some(SseEvent::data(item)),
                    SseBroadcast::Lagged(count) => {
                        Some(SseEvent::named("dropped", format!("dropped {count}")))
                    }
                })
            });

        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers().get(CONTENT_TYPE).unwrap(),
            "text/event-stream; charset=utf-8"
        );
        assert_eq!(response.headers().get(CACHE_CONTROL).unwrap(), "no-cache");
        assert_eq!(response.headers().get(CONNECTION).unwrap(), "keep-alive");

        let body = response.body_mut();
        assert_eq!(
            read_next_frame(body).await.as_deref(),
            Some("data: {\"snapshot\":true}\n\n")
        );

        // Overflow the capacity-2 channel before polling so the receiver observes Lagged(2).
        tx.send("one".to_owned()).unwrap();
        tx.send("two".to_owned()).unwrap();
        tx.send("skip".to_owned()).unwrap();
        tx.send("four".to_owned()).unwrap();

        assert_eq!(
            read_next_frame(body).await.as_deref(),
            Some("event: dropped\ndata: dropped 2\n\n")
        );
        assert_eq!(
            read_next_frame(body).await.as_deref(),
            Some("data: four\n\n")
        );

        drop(tx);
        assert_eq!(read_next_frame(body).await, None);
    }
}
