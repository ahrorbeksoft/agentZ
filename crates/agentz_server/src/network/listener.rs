//! The network listener's connections, told apart by their first bytes: TLS (a handshake
//! record starts with 0x16), then within it HTTP for a browser's WebSocket ("GET ") or the
//! framed protocol for an app. Plain HTTP is let in from 127.0.0.1 only, where `tailscale
//! serve` hands browsers over. Either way the device first proves who it is
//! ([`agentz_protocol::network::NetworkHello`]), then runs the protocol as on the socket. An app
//! may first ask which server this is, to check it before it sends its token.

use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::Duration;

use agentz_protocol::network::{DeviceId, DeviceRoute, NetworkHello, NetworkWelcome};
use agentz_protocol::{read_message, write_message};
use anyhow::{Context as _, Result, bail};
use tokio::io::{AsyncRead, AsyncReadExt as _, AsyncWrite, ReadBuf};
use tokio::net::{TcpListener, TcpStream};

use super::{Network, websocket};

/// How long a connection has to say who it is.
pub(super) const HELLO_TIMEOUT: Duration = Duration::from_secs(30);
/// The first byte of a TLS handshake record.
const TLS_HANDSHAKE: u8 = 0x16;

pub(super) async fn accept(
    network: Network,
    listener: TcpListener,
    tls: Arc<rustls::ServerConfig>,
) {
    let acceptor = tokio_rustls::TlsAcceptor::from(tls);
    loop {
        match listener.accept().await {
            Ok((stream, peer)) => {
                let network = network.clone();
                let acceptor = acceptor.clone();
                tokio::spawn(async move {
                    if let Err(error) = connection(network, stream, peer, acceptor).await {
                        log::info!("device connection from {peer}: {error:#}");
                    }
                });
            }
            Err(error) => {
                log::error!("failed to accept a device's connection: {error}");
                // Out of descriptors, say: don't spin.
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        }
    }
}

async fn connection(
    network: Network,
    stream: TcpStream,
    peer: SocketAddr,
    acceptor: tokio_rustls::TlsAcceptor,
) -> Result<()> {
    let local = stream
        .local_addr()
        .context("reading the connection's address")?;
    let loopback = local.ip().is_loopback();
    let Some(route) = network.route_at(local.ip()) else {
        // An address whose switch is off: the tailnet's while Tailscale is, say.
        bail!("refused: it came in at {}", local.ip());
    };
    stream.set_nodelay(true).ok();
    let mut first = [0; 1];
    let peeked = tokio::time::timeout(HELLO_TIMEOUT, stream.peek(&mut first))
        .await
        .context("it said nothing")??;
    if peeked == 0 {
        return Ok(());
    }
    if first[0] == TLS_HANDSHAKE {
        let stream = tokio::time::timeout(HELLO_TIMEOUT, acceptor.accept(stream))
            .await
            .context("its TLS handshake timed out")?
            .context("its TLS handshake failed")?;
        after_tls(network, stream, route, peer, loopback).await
    } else if loopback {
        let (stream, is_http) = sniff_http(stream).await?;
        if !is_http {
            bail!("refused: plain connections are only HTTP, for `tailscale serve`");
        }
        websocket::serve(network, stream, true).await
    } else {
        bail!("refused: connections from {peer} must use TLS")
    }
}

async fn after_tls(
    network: Network,
    stream: impl AsyncRead + AsyncWrite + Unpin + Send + 'static,
    route: DeviceRoute,
    peer: SocketAddr,
    loopback: bool,
) -> Result<()> {
    let (stream, is_http) = sniff_http(stream).await?;
    if is_http {
        websocket::serve(network, stream, loopback).await
    } else {
        framed(network, stream, route, peer).await
    }
}

/// Reads enough to tell HTTP from a frame's length, and gives it back.
async fn sniff_http<S: AsyncRead + Unpin>(mut stream: S) -> Result<(Rewind<S>, bool)> {
    let mut prefix = [0; 4];
    tokio::time::timeout(HELLO_TIMEOUT, stream.read_exact(&mut prefix))
        .await
        .context("it said nothing")?
        .context("reading its first bytes")?;
    // "GET " read as a frame's length would be over 500 MB, far past the frames' limit, so
    // the two can't be mistaken for each other.
    let is_http = &prefix == b"GET ";
    Ok((Rewind::new(prefix.to_vec(), stream), is_http))
}

/// An app: the device's hello and the answer as frames, then the protocol. Asked which server
/// this is first, it says, and waits for the hello.
async fn framed(
    network: Network,
    mut stream: impl AsyncRead + AsyncWrite + Unpin + Send + 'static,
    route: DeviceRoute,
    peer: SocketAddr,
) -> Result<()> {
    let hello = loop {
        let hello: NetworkHello = tokio::time::timeout(HELLO_TIMEOUT, read_message(&mut stream))
            .await
            .context("it didn't say who it is")??
            .context("it closed the connection")?;
        if hello != NetworkHello::Identify {
            break hello;
        }
        let answer = match network.server_identity() {
            Some(identity) => NetworkWelcome::Server(identity),
            None => NetworkWelcome::Refused("The server is starting.".into()),
        };
        write_message(&mut stream, &answer).await?;
    };
    let admitted = match hello {
        NetworkHello::Tailnet { name, kind } if route == DeviceRoute::Tailscale => {
            network.admit_tailnet(peer.ip(), None, name, kind).await
        }
        hello => network.admit(hello),
    };
    match admitted {
        Ok((device, token)) => {
            write_message(
                &mut stream,
                &NetworkWelcome::Accepted {
                    device: device.clone(),
                    token,
                },
            )
            .await?;
            serve_device(&network, &device, route, stream).await;
            Ok(())
        }
        Err(reason) => {
            write_message(&mut stream, &NetworkWelcome::Refused(reason.clone())).await?;
            bail!("refused: {reason}")
        }
    }
}

/// Runs the protocol for a device let in, until either side closes it or the device is
/// revoked.
pub(super) async fn serve_device(
    network: &Network,
    device: &DeviceId,
    route: DeviceRoute,
    stream: impl AsyncRead + AsyncWrite + Send + 'static,
) {
    let Some(server) = network.server() else {
        return;
    };
    let Some((connection, closed)) = network.connected(device, route) else {
        return;
    };
    server
        .serve_until(stream, async move {
            // Revoking drops the sender.
            closed.await.ok();
        })
        .await;
    network.disconnected(device, connection);
}

/// A stream with bytes already read from it put back in front.
pub(super) struct Rewind<S> {
    prefix: Vec<u8>,
    position: usize,
    inner: S,
}

impl<S> Rewind<S> {
    fn new(prefix: Vec<u8>, inner: S) -> Self {
        Self {
            prefix,
            position: 0,
            inner,
        }
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for Rewind<S> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        let this = &mut *self;
        if this.position < this.prefix.len() {
            let rest = &this.prefix[this.position..];
            let count = rest.len().min(buffer.remaining());
            buffer.put_slice(&rest[..count]);
            this.position += count;
            return Poll::Ready(Ok(()));
        }
        Pin::new(&mut this.inner).poll_read(cx, buffer)
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for Rewind<S> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        Pin::new(&mut self.inner).poll_write(cx, bytes)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.inner).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}
