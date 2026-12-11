use std::{
    net::{IpAddr, Ipv4Addr},
    sync::Arc,
    time::Duration,
};

use axum::http::StatusCode;
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
};

use super::{
    super::{
        OutboundClient, OutboundClientConfig, OutboundError, OutboundProxyConfig, OutboundRequest,
        StaticDnsResolver,
    },
    spawn_http_once_server,
};

#[tokio::test]
async fn outbound_stream_enforces_pinning_idle_timeout_size_cap_and_disconnect_abort() {
    let (ok_port, _cap_ok, h_ok) = spawn_http_once_server(vec![
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n14\r\ndata: {\"delta\":\"a\"}\n\r\n1\r\n\n\r\n0\r\n\r\n"
            .to_owned(),
    ])
    .await;

    let idle_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let idle_port = idle_listener.local_addr().unwrap().port();
    let h_idle = tokio::spawn(async move {
        let Ok((mut socket, _)) = idle_listener.accept().await else {
            return;
        };
        let mut buf = [0u8; 1024];
        let _ = socket.read(&mut buf).await;
        let _ = socket
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\n\r\n6\r\nhello\n\r\n")
            .await;
        tokio::time::sleep(Duration::from_secs(2)).await;
    });

    let disc_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let disc_port = disc_listener.local_addr().unwrap().port();
    let (closed_tx, closed_rx) = tokio::sync::oneshot::channel::<()>();
    let h_disc = tokio::spawn(async move {
        let Ok((mut socket, _)) = disc_listener.accept().await else {
            return;
        };
        let mut buf = [0u8; 1024];
        let _ = socket.read(&mut buf).await;
        let _ = socket
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\ndata: start\n\n")
            .await;
        let mut drain = [0u8; 64];
        while let Ok(n) = socket.read(&mut drain).await {
            if n == 0 {
                break;
            }
        }
        let _ = closed_tx.send(());
    });

    let (big_port, _cap_big, h_big) = spawn_http_once_server(vec![
        "HTTP/1.1 200 OK\r\nContent-Length: 32\r\nConnection: close\r\n\r\n01234567890123456789012345678901"
            .to_owned(),
    ])
    .await;

    let resolver = Arc::new(StaticDnsResolver::new(vec![(
        "stream.example".to_owned(),
        vec![IpAddr::V4(Ipv4Addr::LOCALHOST)],
    )]));
    let client = OutboundClient::for_test_loopback_ports(
        resolver,
        OutboundClientConfig::default(),
        vec![ok_port, idle_port, disc_port, big_port],
    );

    let mut ok_stream = client
        .execute_stream(
            OutboundRequest::post(
                format!("http://stream.example:{ok_port}/v1/chat/completions"),
                br#"{"stream":true}"#.to_vec(),
            )
            .with_headers(vec![(
                "Authorization".to_owned(),
                "Bearer top-secret".to_owned(),
            )]),
            Some(Duration::from_secs(1)),
        )
        .await
        .unwrap();
    assert!(!format!("{ok_stream:?}").contains("top-secret"));
    let mut collected = Vec::new();
    while let Some(chunk) = ok_stream.rx.recv().await {
        collected.extend_from_slice(&chunk.unwrap());
    }
    assert_eq!(
        String::from_utf8(collected).unwrap(),
        "data: {\"delta\":\"a\"}\n\n"
    );

    let mut idle_stream = client
        .execute_stream(
            OutboundRequest::get(format!("http://stream.example:{idle_port}/idle")),
            Some(Duration::from_millis(60)),
        )
        .await
        .unwrap();
    assert_eq!(
        idle_stream.rx.recv().await.unwrap().unwrap().as_ref(),
        b"hello\n"
    );
    assert_eq!(
        idle_stream.rx.recv().await.unwrap(),
        Err(OutboundError::Timeout)
    );

    let mut disc_stream = client
        .execute_stream(
            OutboundRequest::get(format!("http://stream.example:{disc_port}/disc")),
            Some(Duration::from_secs(5)),
        )
        .await
        .unwrap();
    let _ = disc_stream.rx.recv().await.unwrap().unwrap();
    drop(disc_stream);
    tokio::time::timeout(Duration::from_millis(400), closed_rx)
        .await
        .expect("dropping stream should close upstream socket")
        .unwrap();

    let big_res = client
        .execute_stream(
            OutboundRequest::get(format!("http://stream.example:{big_port}/big"))
                .with_max_response_bytes(16),
            None,
        )
        .await;
    assert!(matches!(big_res, Err(OutboundError::ResponseTooLarge)));

    assert_eq!(
        client
            .execute_stream(OutboundRequest::get("http://127.0.0.1:9/blocked"), None)
            .await
            .unwrap_err(),
        OutboundError::UnsafeUrl
    );

    h_ok.abort();
    h_idle.abort();
    h_disc.abort();
    h_big.abort();
}

#[tokio::test]
async fn http_connect_proxy_tunnel_forwards_request_redacts_auth_and_enforces_ssrf() {
    let upstream_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let upstream_port = upstream_listener.local_addr().unwrap().port();
    let (seen_upstream_tx, seen_upstream_rx) = tokio::sync::oneshot::channel::<String>();
    let h_up = tokio::spawn(async move {
        let (mut sock, _) = upstream_listener.accept().await.unwrap();
        let mut buf = [0u8; 2048];
        let n = sock.read(&mut buf).await.unwrap();
        let _ = seen_upstream_tx.send(String::from_utf8_lossy(&buf[..n]).into_owned());
        sock.write_all(
            b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 11\r\nConnection: close\r\n\r\n{\"ok\":true}",
        )
        .await
        .unwrap();
        let _ = sock.shutdown().await;
    });

    let proxy_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let proxy_port = proxy_listener.local_addr().unwrap().port();
    let (seen_proxy_auth_tx, seen_proxy_auth_rx) =
        tokio::sync::oneshot::channel::<Option<String>>();
    let h_proxy = tokio::spawn(async move {
        let (sock, _) = proxy_listener.accept().await.unwrap();
        let mut reader = BufReader::new(sock);
        let mut request_line = String::new();
        reader.read_line(&mut request_line).await.unwrap();
        assert!(request_line.starts_with(&format!("CONNECT upstream.example:{upstream_port}")));

        let mut proxy_auth = None;
        loop {
            let mut line = String::new();
            reader.read_line(&mut line).await.unwrap();
            if line == "\r\n" || line.is_empty() {
                break;
            }
            if let Some((k, v)) = line.split_once(':')
                && k.trim().eq_ignore_ascii_case("proxy-authorization")
            {
                proxy_auth = Some(v.trim().to_owned());
            }
        }
        let _ = seen_proxy_auth_tx.send(proxy_auth);

        let mut client_sock = reader.into_inner();
        client_sock
            .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
            .await
            .unwrap();
        let mut target_sock = TcpStream::connect(("127.0.0.1", upstream_port))
            .await
            .unwrap();
        let _ = tokio::io::copy_bidirectional(&mut client_sock, &mut target_sock).await;
    });

    let resolver = Arc::new(StaticDnsResolver::new(vec![
        (
            "upstream.example".to_owned(),
            vec![IpAddr::V4(Ipv4Addr::LOCALHOST)],
        ),
        (
            "proxy.example".to_owned(),
            vec![IpAddr::V4(Ipv4Addr::LOCALHOST)],
        ),
    ]));
    let client = OutboundClient::for_test_loopback_ports(
        resolver,
        OutboundClientConfig::default(),
        vec![upstream_port, proxy_port],
    );

    let proxy_target = client
        .validate_target(&format!("http://proxy.example:{proxy_port}"))
        .await
        .unwrap();
    let proxy_cfg = OutboundProxyConfig::with_basic_auth(
        proxy_target,
        Some("proxy-user"),
        Some("proxy-secret-pass"),
    )
    .unwrap();
    assert!(!format!("{proxy_cfg:?}").contains("proxy-secret-pass"));
    assert!(!format!("{proxy_cfg:?}").contains("cHJveHktdXNlcjpwcm94eS1zZWNyZXQtcGFzcw=="));

    let req = OutboundRequest::post(
        format!("http://upstream.example:{upstream_port}/v1/chat/completions"),
        b"{\"hello\":1}".to_vec(),
    )
    .with_proxy(proxy_cfg.clone());
    let resp = client.execute(req).await.unwrap();
    assert_eq!(resp.status, StatusCode::OK);
    assert_eq!(resp.body, b"{\"ok\":true}");

    let proxy_auth_seen = seen_proxy_auth_rx.await.unwrap().unwrap();
    assert_eq!(
        proxy_auth_seen,
        "Basic cHJveHktdXNlcjpwcm94eS1zZWNyZXQtcGFzcw=="
    );
    assert!(
        !seen_upstream_rx
            .await
            .unwrap()
            .to_ascii_lowercase()
            .contains("proxy-authorization")
    );

    let ssrf_via_proxy =
        OutboundRequest::get("http://169.254.169.254/latest/meta-data").with_proxy(proxy_cfg);
    assert_eq!(
        client.execute(ssrf_via_proxy).await.unwrap_err(),
        OutboundError::UnsafeUrl
    );

    h_proxy.abort();
    h_up.abort();
}
