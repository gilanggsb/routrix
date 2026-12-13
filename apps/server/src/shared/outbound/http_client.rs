use axum::http::{Method, StatusCode};
use http_body_util::{BodyExt, Full, LengthLimitError};
use hyper::body::Bytes;
use tokio::{
    io::{AsyncRead, AsyncWrite},
    net::TcpStream,
    time::timeout,
};
use tokio_rustls::{TlsConnector, rustls::pki_types::ServerName};

use super::{
    OutboundClient, OutboundError, OutboundProxyConfig, OutboundRequest, OutboundResponse,
    PinnedTarget,
    request_builder::{
        build_hyper_request, is_redirect_status, send_http1_raw, strip_body_headers,
        strip_sensitive_headers,
    },
    stream_pump::declared_content_length,
};

impl OutboundClient {
    pub(super) async fn execute_pinned_inner(
        &self,
        initial_target: PinnedTarget,
        request: OutboundRequest,
        max_response_bytes: usize,
    ) -> Result<OutboundResponse, OutboundError> {
        let (response, conn_handle, final_url) =
            self.open_final_response(initial_target, request).await?;
        let status = response.status();
        let headers = response.headers().clone();

        if declared_content_length(&headers).is_some_and(|len| len > max_response_bytes) {
            conn_handle.abort();
            let _ = conn_handle.await;
            return Err(OutboundError::ResponseTooLarge);
        }

        let limited = http_body_util::Limited::new(response.into_body(), max_response_bytes);
        let collected = limited.collect().await;
        conn_handle.abort();
        let _ = conn_handle.await;
        let collected = collected.map_err(|err| {
            if err.is::<LengthLimitError>() {
                OutboundError::ResponseTooLarge
            } else {
                OutboundError::HttpFailed
            }
        })?;

        Ok(OutboundResponse {
            status,
            headers,
            body: collected.to_bytes().to_vec(),
            final_url,
        })
    }

    pub(super) async fn open_final_response(
        &self,
        initial_target: PinnedTarget,
        request: OutboundRequest,
    ) -> Result<
        (
            hyper::Response<hyper::body::Incoming>,
            tokio::task::JoinHandle<()>,
            String,
        ),
        OutboundError,
    > {
        let mut method = request.method;
        let mut target = initial_target;
        let mut headers = request.headers;
        let mut body = request.body;
        let mut redirects_followed = 0usize;
        let proxy = request.proxy;

        loop {
            let (response, conn_handle) = self
                .send_single_hop_raw(&target, &method, &headers, &body, proxy.as_ref())
                .await?;
            if !is_redirect_status(response.status()) {
                return Ok((response, conn_handle, target.url.to_string()));
            }
            if redirects_followed >= self.config.max_redirects {
                conn_handle.abort();
                let _ = conn_handle.await;
                return Err(OutboundError::UnsafeUrl);
            }
            redirects_followed += 1;
            target = self
                .advance_redirect(
                    response,
                    conn_handle,
                    &target,
                    &mut method,
                    &mut headers,
                    &mut body,
                )
                .await?;
        }
    }

    async fn advance_redirect(
        &self,
        response: hyper::Response<hyper::body::Incoming>,
        conn_handle: tokio::task::JoinHandle<()>,
        target: &PinnedTarget,
        method: &mut Method,
        headers: &mut Vec<(String, String)>,
        body: &mut Vec<u8>,
    ) -> Result<PinnedTarget, OutboundError> {
        let location = response
            .headers()
            .get(axum::http::header::LOCATION)
            .and_then(|value| value.to_str().ok())
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned);
        let status = response.status();
        drop(response);
        conn_handle.abort();
        let _ = conn_handle.await;

        let location = location.ok_or(OutboundError::HttpFailed)?;
        let next_url = target
            .url
            .join(&location)
            .map_err(|_| OutboundError::UnsafeUrl)?;
        let next_target = self.validate_target(next_url.as_str()).await?;
        if next_target.origin_key != target.origin_key {
            strip_sensitive_headers(headers);
        }
        if (status == StatusCode::SEE_OTHER && !matches!(*method, Method::GET | Method::HEAD))
            || (matches!(status, StatusCode::MOVED_PERMANENTLY | StatusCode::FOUND)
                && *method == Method::POST)
        {
            *method = Method::GET;
            body.clear();
            strip_body_headers(headers);
        }
        Ok(next_target)
    }

    pub(super) async fn connect_pinned_tcp(
        &self,
        target: &PinnedTarget,
    ) -> Result<TcpStream, OutboundError> {
        let tcp_stream = timeout(
            self.config.connect_timeout,
            TcpStream::connect(target.pinned_addr),
        )
        .await
        .map_err(|_| OutboundError::Timeout)?
        .map_err(|_| OutboundError::ConnectFailed)?;
        let peer = tcp_stream
            .peer_addr()
            .map_err(|_| OutboundError::ConnectFailed)?;
        if peer != target.pinned_addr {
            return Err(OutboundError::UnsafeUrl);
        }
        Ok(tcp_stream)
    }

    pub(super) async fn connect_tls<IO>(
        &self,
        target: &PinnedTarget,
        stream: IO,
    ) -> Result<tokio_rustls::client::TlsStream<IO>, OutboundError>
    where
        IO: AsyncRead + AsyncWrite + Unpin,
    {
        let server_name = ServerName::try_from(target.server_name.clone())
            .map_err(|_| OutboundError::UnsafeUrl)?;
        let connector = TlsConnector::from(self.tls_config.clone());
        timeout(
            self.config.connect_timeout,
            connector.connect(server_name, stream),
        )
        .await
        .map_err(|_| OutboundError::Timeout)?
        .map_err(|_| OutboundError::TlsFailed)
    }

    async fn finish_upstream_http1<IO>(
        &self,
        stream: IO,
        target: &PinnedTarget,
        request: hyper::Request<Full<Bytes>>,
    ) -> Result<
        (
            hyper::Response<hyper::body::Incoming>,
            tokio::task::JoinHandle<()>,
        ),
        OutboundError,
    >
    where
        IO: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        if target.url.scheme() == "https" {
            let tls_stream = self.connect_tls(target, stream).await?;
            send_http1_raw(tls_stream, request).await
        } else {
            send_http1_raw(stream, request).await
        }
    }

    async fn send_single_hop_raw(
        &self,
        target: &PinnedTarget,
        method: &Method,
        headers: &[(String, String)],
        body: &[u8],
        proxy: Option<&OutboundProxyConfig>,
    ) -> Result<
        (
            hyper::Response<hyper::body::Incoming>,
            tokio::task::JoinHandle<()>,
        ),
        OutboundError,
    > {
        let request = build_hyper_request(target, method, headers, body)?;
        let Some(proxy_cfg) = proxy else {
            let tcp_stream = self.connect_pinned_tcp(target).await?;
            return self
                .finish_upstream_http1(tcp_stream, target, request)
                .await;
        };
        let proxy_tcp = self.connect_pinned_tcp(&proxy_cfg.target).await?;
        if proxy_cfg.target.url.scheme() == "https" {
            let mut proxy_tls = self.connect_tls(&proxy_cfg.target, proxy_tcp).await?;
            self.maybe_connect_tunnel(
                &mut proxy_tls,
                Some(target),
                proxy_cfg.auth_header.as_deref(),
            )
            .await?;
            self.finish_upstream_http1(proxy_tls, target, request).await
        } else {
            let mut proxy_tcp = proxy_tcp;
            self.maybe_connect_tunnel(
                &mut proxy_tcp,
                Some(target),
                proxy_cfg.auth_header.as_deref(),
            )
            .await?;
            self.finish_upstream_http1(proxy_tcp, target, request).await
        }
    }
}
