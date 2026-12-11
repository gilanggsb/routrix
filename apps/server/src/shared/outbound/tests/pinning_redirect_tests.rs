use std::{
    net::{IpAddr, Ipv4Addr, SocketAddr},
    sync::Arc,
    time::Duration,
};

use axum::http::StatusCode;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};

use super::{
    super::{
        OutboundClient, OutboundClientConfig, OutboundError, OutboundRequest, SequenceDnsResolver,
        StaticDnsResolver, request_builder::build_tls_client_config, validate_and_resolve,
    },
    public_ip, spawn_http_once_server,
};

#[tokio::test]
async fn validate_and_resolve_pins_public_ip_and_rejects_mixed_or_private() {
    let resolver = StaticDnsResolver::new(vec![
        ("good.example".to_owned(), vec![public_ip()]),
        (
            "mixed.example".to_owned(),
            vec![public_ip(), IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1))],
        ),
    ]);

    let pinned = validate_and_resolve("https://good.example/v1/models?x=1", &resolver)
        .await
        .unwrap();
    assert_eq!(pinned.pinned_addr, SocketAddr::new(public_ip(), 443));
    assert_eq!(pinned.host_header, "good.example");
    assert_eq!(pinned.server_name, "good.example");

    assert_eq!(
        validate_and_resolve("https://mixed.example/v1", &resolver)
            .await
            .unwrap_err(),
        OutboundError::UnsafeUrl
    );
    assert_eq!(
        validate_and_resolve("https://unknown.example/v1", &resolver)
            .await
            .unwrap_err(),
        OutboundError::UnsafeUrl
    );
    assert_eq!(
        validate_and_resolve("https://user:pass@good.example/v1", &resolver)
            .await
            .unwrap_err(),
        OutboundError::UnsafeUrl
    );
}

#[tokio::test]
async fn tls_client_config_loads_webpki_roots() {
    let config = build_tls_client_config().unwrap();
    assert!(config.alpn_protocols.is_empty());
}

#[tokio::test]
async fn single_hop_pins_dns_result_even_if_resolver_later_rebinds() {
    let (port, captured, handle) = spawn_http_once_server(vec![
        "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok".to_owned(),
    ])
    .await;

    let resolver = Arc::new(SequenceDnsResolver::new(vec![(
        "rebind.example".to_owned(),
        vec![
            vec![IpAddr::V4(Ipv4Addr::LOCALHOST)],
            vec![IpAddr::V4(Ipv4Addr::new(10, 0, 0, 9))],
        ],
    )]));

    let client = OutboundClient::for_test_loopback_ports(
        resolver.clone(),
        OutboundClientConfig::default(),
        vec![port],
    );

    let response = client
        .execute(OutboundRequest::get(format!(
            "http://rebind.example:{port}/health"
        )))
        .await
        .unwrap();
    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(response.body, b"ok");
    assert_eq!(resolver.call_count("rebind.example"), 1);

    let recorded = captured.lock().unwrap();
    assert_eq!(recorded.len(), 1);
    assert!(recorded[0].contains(&format!("host: rebind.example:{port}")));
    handle.abort();
}

#[tokio::test]
async fn redirect_to_disallowed_target_and_rebinding_hop_fail_closed() {
    let (good_port, _captured, good_handle) = spawn_http_once_server(vec![
        "HTTP/1.1 302 Found\r\nLocation: http://10.0.0.1/metadata\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_owned(),
        "HTTP/1.1 302 Found\r\nLocation: http://rebind-hop.example:80/next\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_owned(),
    ])
    .await;

    let resolver = Arc::new(SequenceDnsResolver::new(vec![
        (
            "start.example".to_owned(),
            vec![vec![IpAddr::V4(Ipv4Addr::LOCALHOST)]],
        ),
        (
            "rebind-hop.example".to_owned(),
            vec![vec![IpAddr::V4(Ipv4Addr::new(169, 254, 169, 254))]],
        ),
    ]));
    let client = OutboundClient::for_test_loopback_ports(
        resolver,
        OutboundClientConfig::default(),
        vec![good_port],
    );

    assert_eq!(
        client
            .execute(OutboundRequest::get(format!(
                "http://start.example:{good_port}/a"
            )))
            .await
            .unwrap_err(),
        OutboundError::UnsafeUrl
    );
    assert_eq!(
        client
            .execute(OutboundRequest::get(format!(
                "http://start.example:{good_port}/b"
            )))
            .await
            .unwrap_err(),
        OutboundError::UnsafeUrl
    );
    good_handle.abort();
}

#[tokio::test]
async fn cross_origin_redirect_strips_sensitive_headers_and_enforces_max_hops() {
    let (port_b, captured_b, handle_b) = spawn_http_once_server(vec![
        "HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\ndone".to_owned(),
    ])
    .await;
    let (port_a, captured_a, handle_a) = spawn_http_once_server(vec![format!(
        "HTTP/1.1 302 Found\r\nLocation: http://b.example:{port_b}/final\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
    )])
    .await;

    let resolver = Arc::new(SequenceDnsResolver::new(vec![
        (
            "a.example".to_owned(),
            vec![vec![IpAddr::V4(Ipv4Addr::LOCALHOST)]],
        ),
        (
            "b.example".to_owned(),
            vec![vec![IpAddr::V4(Ipv4Addr::LOCALHOST)]],
        ),
    ]));
    let client = OutboundClient::for_test_loopback_ports(
        resolver.clone(),
        OutboundClientConfig::default(),
        vec![port_a, port_b],
    );

    let request =
        OutboundRequest::get(format!("http://a.example:{port_a}/start")).with_headers(vec![
            ("Authorization".to_owned(), "Bearer secret-token".to_owned()),
            ("Cookie".to_owned(), "session=abc".to_owned()),
            ("X-Api-Key".to_owned(), "top-secret".to_owned()),
            ("X-Routrix-Custom".to_owned(), "internal".to_owned()),
            ("X-Safe-Header".to_owned(), "keep-me".to_owned()),
        ]);
    let req_debug = format!("{request:?}");
    assert!(!req_debug.contains("secret-token"));
    assert!(!req_debug.contains("session=abc"));
    assert!(!req_debug.contains("top-secret"));

    let response = client.execute(request).await.unwrap();
    assert!(!format!("{response:?}").contains("done"));
    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(response.body, b"done");
    assert_eq!(resolver.call_count("a.example"), 1);
    assert_eq!(resolver.call_count("b.example"), 1);

    let req_a = &captured_a.lock().unwrap()[0].to_ascii_lowercase();
    assert!(req_a.contains("authorization: bearer secret-token"));
    let req_b = &captured_b.lock().unwrap()[0].to_ascii_lowercase();
    assert!(!req_b.contains("authorization:"));
    assert!(!req_b.contains("cookie:"));
    assert!(!req_b.contains("x-api-key:"));
    assert!(!req_b.contains("x-routrix-custom:"));
    assert!(req_b.contains("x-safe-header: keep-me"));

    handle_a.abort();
    handle_b.abort();
}

#[tokio::test]
async fn redirect_loop_exceeding_max_hops_is_rejected() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let handle = tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                break;
            };
            let mut buf = [0u8; 2048];
            let _ = socket.read(&mut buf).await;
            let resp = format!(
                "HTTP/1.1 302 Found\r\nLocation: http://loop.example:{port}/next\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            );
            let _ = socket.write_all(resp.as_bytes()).await;
            let _ = socket.shutdown().await;
        }
    });

    let resolver = Arc::new(StaticDnsResolver::new(vec![(
        "loop.example".to_owned(),
        vec![IpAddr::V4(Ipv4Addr::LOCALHOST)],
    )]));
    let client = OutboundClient::for_test_loopback_ports(
        resolver,
        OutboundClientConfig::default(),
        vec![port],
    );

    assert_eq!(
        client
            .execute(OutboundRequest::get(format!(
                "http://loop.example:{port}/start"
            )))
            .await
            .unwrap_err(),
        OutboundError::UnsafeUrl
    );
    handle.abort();
}

#[tokio::test]
async fn response_size_limit_and_request_timeout_fail_closed() {
    let (oversize_port, _cap1, h1) = spawn_http_once_server(vec![
        "HTTP/1.1 200 OK\r\nContent-Length: 100\r\nConnection: close\r\n\r\n01234567890123456789"
            .to_owned(),
    ])
    .await;

    let slow_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let slow_port = slow_listener.local_addr().unwrap().port();
    let h2 = tokio::spawn(async move {
        let Ok((_socket, _)) = slow_listener.accept().await else {
            return;
        };
        tokio::time::sleep(Duration::from_secs(2)).await;
    });

    let resolver = Arc::new(StaticDnsResolver::new(vec![(
        "wire.example".to_owned(),
        vec![IpAddr::V4(Ipv4Addr::LOCALHOST)],
    )]));
    let client = OutboundClient::for_test_loopback_ports(
        resolver,
        OutboundClientConfig::default(),
        vec![oversize_port, slow_port],
    );

    assert_eq!(
        client
            .execute(
                OutboundRequest::get(format!("http://wire.example:{oversize_port}/big"))
                    .with_max_response_bytes(16),
            )
            .await
            .unwrap_err(),
        OutboundError::ResponseTooLarge
    );
    assert_eq!(
        client
            .execute(
                OutboundRequest::get(format!("http://wire.example:{slow_port}/slow"))
                    .with_timeout(Duration::from_millis(50)),
            )
            .await
            .unwrap_err(),
        OutboundError::Timeout
    );

    h1.abort();
    h2.abort();
}
