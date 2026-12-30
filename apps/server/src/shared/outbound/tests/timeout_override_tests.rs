use std::{
    net::{IpAddr, Ipv4Addr},
    sync::Arc,
    time::Duration,
};

use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    sync::{Notify, mpsc, oneshot},
};

use super::super::{
    OutboundClient, OutboundClientConfig, OutboundError, OutboundRequest, StaticDnsResolver,
};

#[tokio::test]
async fn buffered_request_timeout_override_exceeds_client_default() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let (release_tx, mut release_rx) = mpsc::channel(2);
    let release = Arc::new(Notify::new());
    let release_for_server = Arc::clone(&release);
    let server = tokio::spawn(async move {
        for _ in 0..2 {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut request = [0; 1024];
            let _bytes_read = socket.read(&mut request).await.unwrap();
            release_tx.send(()).await.unwrap();
            release_for_server.notified().await;
            socket
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok")
                .await
                .unwrap();
        }
    });
    let resolver = Arc::new(StaticDnsResolver::new(vec![(
        "timeout.example".to_owned(),
        vec![IpAddr::V4(Ipv4Addr::LOCALHOST)],
    )]));
    let config = OutboundClientConfig {
        request_timeout: Duration::from_millis(50),
        ..OutboundClientConfig::default()
    };
    let client = OutboundClient::for_test_loopback_ports(resolver, config, vec![port]);
    let url = format!("http://timeout.example:{port}/");

    let mut first = tokio::spawn({
        let client = client.clone();
        let url = url.clone();
        async move {
            client
                .execute(OutboundRequest::get(&url).with_timeout(Duration::from_secs(3)))
                .await
        }
    });
    assert!(release_rx.recv().await.is_some());
    assert!(
        tokio::time::timeout(Duration::from_millis(100), &mut first)
            .await
            .is_err()
    );
    release.notify_one();
    let response = first.await.unwrap().unwrap();
    assert_eq!(response.body, b"ok");

    let target = client.validate_target(&url).await.unwrap();
    let mut second = tokio::spawn({
        let client = client.clone();
        let url = url.clone();
        async move {
            client
                .execute_pinned(
                    target,
                    OutboundRequest::get(&url).with_timeout(Duration::from_secs(3)),
                )
                .await
        }
    });
    assert!(release_rx.recv().await.is_some());
    assert!(
        tokio::time::timeout(Duration::from_millis(100), &mut second)
            .await
            .is_err()
    );
    release.notify_one();
    let response = second.await.unwrap().unwrap();
    assert_eq!(response.body, b"ok");
    server.await.unwrap();
}

#[tokio::test]
async fn buffered_request_default_timeout_expires_while_response_is_held() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let (seen_tx, seen_rx) = oneshot::channel();
    let release = Arc::new(Notify::new());
    let release_for_server = Arc::clone(&release);
    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut request = [0; 1024];
        let _bytes_read = socket.read(&mut request).await.unwrap();
        seen_tx.send(()).unwrap();
        release_for_server.notified().await;
    });
    let resolver = Arc::new(StaticDnsResolver::new(vec![(
        "timeout.example".to_owned(),
        vec![IpAddr::V4(Ipv4Addr::LOCALHOST)],
    )]));
    let config = OutboundClientConfig {
        request_timeout: Duration::from_millis(50),
        ..OutboundClientConfig::default()
    };
    let client = OutboundClient::for_test_loopback_ports(resolver, config, vec![port]);
    let request = OutboundRequest::get(format!("http://timeout.example:{port}/"));
    let request_task = tokio::spawn(async move { client.execute(request).await });

    seen_rx.await.unwrap();
    let result = request_task.await.unwrap();
    assert_eq!(result.unwrap_err(), OutboundError::Timeout);
    release.notify_one();
    server.await.unwrap();
}
