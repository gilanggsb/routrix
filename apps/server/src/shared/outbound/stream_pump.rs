use std::time::Duration;

use axum::http::HeaderMap;
use tokio::time::timeout;

use super::{
    OutboundByteStream, OutboundClient, OutboundError,
    cleanup::{ConnectionTask, ConnectionTracker},
};

impl OutboundClient {
    pub(super) async fn spawn_stream_pump(
        &self,
        response: hyper::Response<hyper::body::Incoming>,
        conn_handle: tokio::task::JoinHandle<()>,
        final_url: String,
        max_bytes: usize,
        chunk_idle: Duration,
        tracker: ConnectionTracker,
    ) -> Result<OutboundByteStream, OutboundError> {
        let status = response.status();
        let headers = response.headers().clone();
        if declared_content_length(&headers).is_some_and(|len| len > max_bytes) {
            conn_handle.abort();
            let _ = conn_handle.await;
            return Err(OutboundError::ResponseTooLarge);
        }

        let (tx, rx) = tokio::sync::mpsc::channel(16);
        let incoming = response.into_body();
        let cleanup = tokio::spawn(pump_incoming_frames(
            incoming,
            tracker.register(conn_handle),
            tx,
            max_bytes,
            chunk_idle,
        ));

        Ok(OutboundByteStream {
            status,
            headers,
            final_url,
            rx,
            cleanup: Some(cleanup),
            cleanup_owner: None,
        })
    }
}

async fn pump_incoming_frames(
    mut incoming: hyper::body::Incoming,
    mut conn_handle: ConnectionTask,
    tx: tokio::sync::mpsc::Sender<Result<hyper::body::Bytes, OutboundError>>,
    max_bytes: usize,
    chunk_idle: Duration,
) {
    use http_body_util::BodyExt;

    let mut total_bytes = 0usize;
    loop {
        let next_frame = tokio::select! {
            _ = tx.closed() => break,
            frame = timeout(chunk_idle, incoming.frame()) => frame,
        };
        if !forward_stream_frame(next_frame, &tx, &mut total_bytes, max_bytes).await {
            break;
        }
    }
    drop(incoming);
    conn_handle.abort_and_wait().await;
}

async fn forward_stream_frame(
    next_frame: Result<
        Option<Result<hyper::body::Frame<hyper::body::Bytes>, hyper::Error>>,
        tokio::time::error::Elapsed,
    >,
    tx: &tokio::sync::mpsc::Sender<Result<hyper::body::Bytes, OutboundError>>,
    total_bytes: &mut usize,
    max_bytes: usize,
) -> bool {
    match next_frame {
        Err(_) => {
            let _ = tx.send(Err(OutboundError::Timeout)).await;
            false
        }
        Ok(None) => false,
        Ok(Some(Err(_))) => {
            let _ = tx.send(Err(OutboundError::HttpFailed)).await;
            false
        }
        Ok(Some(Ok(frame))) => {
            let Some(bytes) = frame.data_ref() else {
                return true;
            };
            *total_bytes = total_bytes.saturating_add(bytes.len());
            if *total_bytes > max_bytes {
                let _ = tx.send(Err(OutboundError::ResponseTooLarge)).await;
                return false;
            }
            tx.send(Ok(bytes.clone())).await.is_ok()
        }
    }
}

pub(super) fn declared_content_length(headers: &HeaderMap) -> Option<usize> {
    headers
        .get(axum::http::header::CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse::<usize>().ok())
}
