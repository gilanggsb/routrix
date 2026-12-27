use std::{
    io,
    net::SocketAddr,
    pin::Pin,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    task::{Context, Poll},
};

use axum::serve::Listener;
use tokio::{
    io::{AsyncRead, AsyncWrite, ReadBuf},
    net::{TcpListener, TcpStream},
};

/// Wraps a `TcpListener` to count currently open TCP connections.
/// Works identically across Linux, macOS, and Windows.
pub(crate) struct CountingListener {
    inner: Arc<TcpListener>,
    active: Arc<AtomicUsize>,
}

impl CountingListener {
    /// Shares the socket, so dropping this listener does not close it.
    pub(crate) fn shared(inner: Arc<TcpListener>, active: Arc<AtomicUsize>) -> Self {
        Self { inner, active }
    }
}

pub(crate) struct CountingStream {
    inner: TcpStream,
    active: Arc<AtomicUsize>,
}

impl Drop for CountingStream {
    fn drop(&mut self) {
        self.active.fetch_sub(1, Ordering::Relaxed);
    }
}

impl AsyncRead for CountingStream {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_read(cx, buf)
    }
}

impl AsyncWrite for CountingStream {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.inner).poll_write(cx, buf)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}

impl Listener for CountingListener {
    type Io = CountingStream;
    type Addr = SocketAddr;

    async fn accept(&mut self) -> (Self::Io, Self::Addr) {
        loop {
            match self.inner.accept().await {
                Ok((stream, addr)) => {
                    self.active.fetch_add(1, Ordering::Relaxed);
                    return (
                        CountingStream {
                            inner: stream,
                            active: Arc::clone(&self.active),
                        },
                        addr,
                    );
                }
                Err(_) => {
                    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
                }
            }
        }
    }

    fn local_addr(&self) -> io::Result<Self::Addr> {
        self.inner.local_addr()
    }
}

/// Adapts `IntoMakeServiceWithConnectInfo<Router, SocketAddr>` for `CountingListener`.
#[derive(Clone)]
pub(crate) struct CountingMakeService {
    inner: axum::extract::connect_info::IntoMakeServiceWithConnectInfo<axum::Router, SocketAddr>,
}

impl CountingMakeService {
    pub(crate) fn new(app: axum::Router) -> Self {
        Self {
            inner: app.into_make_service_with_connect_info::<SocketAddr>(),
        }
    }
}

impl<'a> tower::Service<axum::serve::IncomingStream<'a, CountingListener>> for CountingMakeService {
    type Response = <axum::extract::connect_info::IntoMakeServiceWithConnectInfo<
        axum::Router,
        SocketAddr,
    > as tower::Service<SocketAddr>>::Response;
    type Error = std::convert::Infallible;
    type Future = <axum::extract::connect_info::IntoMakeServiceWithConnectInfo<
        axum::Router,
        SocketAddr,
    > as tower::Service<SocketAddr>>::Future;

    fn poll_ready(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        <axum::extract::connect_info::IntoMakeServiceWithConnectInfo<axum::Router, SocketAddr> as tower::Service<SocketAddr>>::poll_ready(&mut self.inner, cx)
    }

    fn call(
        &mut self,
        incoming: axum::serve::IncomingStream<'a, CountingListener>,
    ) -> Self::Future {
        self.inner.call(*incoming.remote_addr())
    }
}
