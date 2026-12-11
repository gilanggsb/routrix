use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    time::timeout,
};

use super::{OutboundClient, OutboundError, OutboundProxyConfig, PinnedTarget};

impl OutboundClient {
    /// Probes pinned TCP (+ TLS if `https://`) reachability to a validated proxy,
    /// and optionally verifies an HTTP `CONNECT` handshake when `connect_target` is supplied.
    pub async fn probe_proxy(
        &self,
        proxy: &OutboundProxyConfig,
        connect_target: Option<&PinnedTarget>,
    ) -> Result<(), OutboundError> {
        let tcp_stream = self.connect_pinned_tcp(&proxy.target).await?;
        if proxy.target.url.scheme() == "https" {
            let mut tls_stream = self.connect_tls(&proxy.target, tcp_stream).await?;
            self.maybe_connect_tunnel(
                &mut tls_stream,
                connect_target,
                proxy.auth_header.as_deref(),
            )
            .await?;
            let _ = tls_stream.shutdown().await;
        } else {
            let mut tcp_stream = tcp_stream;
            self.maybe_connect_tunnel(
                &mut tcp_stream,
                connect_target,
                proxy.auth_header.as_deref(),
            )
            .await?;
            let _ = tcp_stream.shutdown().await;
        }
        Ok(())
    }

    pub(super) async fn maybe_connect_tunnel<IO>(
        &self,
        stream: &mut IO,
        connect_target: Option<&PinnedTarget>,
        auth_header: Option<&str>,
    ) -> Result<(), OutboundError>
    where
        IO: AsyncRead + AsyncWrite + Unpin,
    {
        let Some(upstream) = connect_target else {
            return Ok(());
        };
        timeout(
            self.config.connect_timeout,
            perform_http_connect(stream, upstream, auth_header),
        )
        .await
        .map_err(|_| OutboundError::Timeout)?
    }
}

pub(super) async fn perform_http_connect<IO>(
    stream: &mut IO,
    upstream: &PinnedTarget,
    auth_header: Option<&str>,
) -> Result<(), OutboundError>
where
    IO: AsyncRead + AsyncWrite + Unpin,
{
    let raw = build_connect_request(upstream, auth_header)?;
    stream
        .write_all(raw.as_bytes())
        .await
        .map_err(|_| OutboundError::ConnectFailed)?;
    stream
        .flush()
        .await
        .map_err(|_| OutboundError::ConnectFailed)?;
    read_connect_response(stream).await
}

fn build_connect_request(
    upstream: &PinnedTarget,
    auth_header: Option<&str>,
) -> Result<String, OutboundError> {
    let host = upstream.url.host_str().ok_or(OutboundError::UnsafeUrl)?;
    let port = upstream
        .url
        .port_or_known_default()
        .ok_or(OutboundError::UnsafeUrl)?;
    if host.contains('\r') || host.contains('\n') {
        return Err(OutboundError::UnsafeUrl);
    }
    let authority = format!("{host}:{port}");
    let mut raw = format!("CONNECT {authority} HTTP/1.1\r\nHost: {authority}\r\n");
    if let Some(auth) = auth_header {
        if auth.contains('\r') || auth.contains('\n') {
            return Err(OutboundError::UnsafeUrl);
        }
        raw.push_str(&format!("Proxy-Authorization: {auth}\r\n"));
    }
    raw.push_str("\r\n");
    Ok(raw)
}

async fn read_connect_response<IO: AsyncRead + Unpin>(
    stream: &mut IO,
) -> Result<(), OutboundError> {
    let mut response_head = Vec::with_capacity(256);
    let mut byte = [0u8; 1];
    while response_head.len() < 8192 {
        let read = stream
            .read(&mut byte)
            .await
            .map_err(|_| OutboundError::ConnectFailed)?;
        if read == 0 {
            return Err(OutboundError::ConnectFailed);
        }
        response_head.push(byte[0]);
        if response_head.ends_with(b"\r\n\r\n") {
            let head_str =
                std::str::from_utf8(&response_head).map_err(|_| OutboundError::HttpFailed)?;
            let status_line = head_str.lines().next().ok_or(OutboundError::HttpFailed)?;
            let status_code = parse_connect_status(status_line).ok_or(OutboundError::HttpFailed)?;
            return (200..300)
                .contains(&status_code)
                .then_some(())
                .ok_or(OutboundError::ConnectFailed);
        }
    }
    Err(OutboundError::HttpFailed)
}

fn parse_connect_status(status_line: &str) -> Option<u16> {
    let rest = status_line
        .strip_prefix("HTTP/1.1 ")
        .or_else(|| status_line.strip_prefix("HTTP/1.0 "))?;
    rest.get(0..3)?.parse::<u16>().ok()
}

pub(super) fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as usize;
        let b1 = chunk.get(1).copied().unwrap_or(0) as usize;
        let b2 = chunk.get(2).copied().unwrap_or(0) as usize;
        out.push(TABLE[b0 >> 2] as char);
        out.push(TABLE[((b0 & 0x03) << 4) | (b1 >> 4)] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((b1 & 0x0f) << 2) | (b2 >> 6)] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[b2 & 0x3f] as char
        } else {
            '='
        });
    }
    out
}
