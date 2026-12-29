use std::sync::Arc;

use axum::http::{HeaderName, HeaderValue, Method, StatusCode};
use http_body_util::Full;
use hyper::{Uri, body::Bytes};
use rustls::{ClientConfig, RootCertStore};
use tokio::io::{AsyncRead, AsyncWrite};

use super::{
    OutboundError, PinnedTarget,
    cleanup::{ConnectionTask, ConnectionTracker},
};

#[allow(deprecated)]
pub(super) fn build_tls_client_config() -> Result<ClientConfig, OutboundError> {
    let mut root_store = RootCertStore::empty();
    root_store.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .with_safe_default_protocol_versions()
        .map_err(|_| OutboundError::TlsFailed)
        .map(|builder| {
            builder
                .with_root_certificates(root_store)
                .with_no_client_auth()
        })
}

pub(super) fn build_hyper_request(
    target: &PinnedTarget,
    method: &Method,
    headers: &[(String, String)],
    body: &[u8],
) -> Result<hyper::Request<Full<Bytes>>, OutboundError> {
    let path_and_query = match target.url.query() {
        Some(query) => format!("{}?{query}", target.url.path()),
        None => target.url.path().to_owned(),
    };
    let uri: Uri = path_and_query
        .parse()
        .map_err(|_| OutboundError::UnsafeUrl)?;
    let mut builder = hyper::Request::builder().method(method.clone()).uri(uri);
    let host_value =
        HeaderValue::from_str(&target.host_header).map_err(|_| OutboundError::UnsafeUrl)?;
    builder = builder
        .header(axum::http::header::HOST, host_value)
        .header(axum::http::header::CONNECTION, "close");

    for (name, value) in headers {
        let header_name =
            HeaderName::from_bytes(name.as_bytes()).map_err(|_| OutboundError::HttpFailed)?;
        if header_name == axum::http::header::HOST
            || header_name == axum::http::header::CONNECTION
            || header_name == axum::http::header::CONTENT_LENGTH
        {
            continue;
        }
        let header_value = HeaderValue::from_str(value).map_err(|_| OutboundError::HttpFailed)?;
        builder = builder.header(header_name, header_value);
    }
    if !body.is_empty() {
        builder = builder.header(axum::http::header::CONTENT_LENGTH, body.len().to_string());
    }
    builder
        .body(Full::new(Bytes::copy_from_slice(body)))
        .map_err(|_| OutboundError::HttpFailed)
}

pub(super) async fn send_http1_raw<IO>(
    stream: IO,
    request: hyper::Request<Full<Bytes>>,
    tracker: &ConnectionTracker,
) -> Result<(hyper::Response<hyper::body::Incoming>, ConnectionTask), OutboundError>
where
    IO: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let io = hyper_util::rt::TokioIo::new(stream);
    let (mut sender, conn) = hyper::client::conn::http1::handshake(io)
        .await
        .map_err(|_| OutboundError::HttpFailed)?;
    let mut conn_handle = tracker.register(tokio::spawn(async move {
        let _ = conn.await;
    }));
    match sender.send_request(request).await {
        Ok(resp) => Ok((resp, conn_handle)),
        Err(_) => {
            conn_handle.abort_and_wait().await;
            Err(OutboundError::HttpFailed)
        }
    }
}

pub(super) fn is_redirect_status(status: StatusCode) -> bool {
    matches!(
        status,
        StatusCode::MOVED_PERMANENTLY
            | StatusCode::FOUND
            | StatusCode::SEE_OTHER
            | StatusCode::TEMPORARY_REDIRECT
            | StatusCode::PERMANENT_REDIRECT
    )
}

pub(super) fn strip_sensitive_headers(headers: &mut Vec<(String, String)>, private: &[String]) {
    headers.retain(|(name, _)| {
        if private.iter().any(|other| other.eq_ignore_ascii_case(name)) {
            return false;
        }
        let lower = name.to_ascii_lowercase();
        !matches!(
            lower.as_str(),
            "authorization"
                | "proxy-authorization"
                | "cookie"
                | "cookie2"
                | "x-api-key"
                | "api-key"
        ) && !lower.starts_with("x-routrix-")
    });
}

pub(super) fn strip_body_headers(headers: &mut Vec<(String, String)>) {
    headers.retain(|(name, _)| {
        let lower = name.to_ascii_lowercase();
        !matches!(lower.as_str(), "content-type" | "content-length")
    });
}
