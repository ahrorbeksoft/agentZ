//! The network listener's connections, told apart by their first bytes: TLS (a handshake
//! record starts with 0x16), then within it HTTP ("GET " or "POST") or the framed protocol for
//! an app. HTTP at `/connect` is a browser's WebSocket; any other path is an artifact's page,
//! passed to the pages server (`pages.rs`), which checks its token. Plain HTTP is let in from
//! 127.0.0.1 only, where `tailscale serve` hands browsers over and `cloudflared` what comes
//! through Cloud Relay, connected apps' calls among it (`app_calls.rs`). Either way the device first proves who it is
//! ([`agentz_protocol::network::NetworkHello`]), then runs the protocol as on the socket. An app
//! may first ask which server this is, to check it before it sends its token.

use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::Duration;

use agentz_protocol::network::{DeviceId, DeviceRoute, NetworkHello, NetworkWelcome};
use agentz_protocol::{read_message_within, write_message};
use anyhow::{Context as _, Result, bail};
use tokio::io::{AsyncRead, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _, ReadBuf};
use tokio::net::{TcpListener, TcpStream};

use super::{Network, app_calls, pages_proxy, websocket};

/// How long a connection has to say who it is.
pub(super) const HELLO_TIMEOUT: Duration = Duration::from_secs(30);
/// How long a connection may be silent before the other side is asked whether it's still
/// there, and how long between the asks it doesn't answer.
const KEEPALIVE_TIME: Duration = Duration::from_secs(60);
const KEEPALIVE_INTERVAL: Duration = Duration::from_secs(15);
/// The first byte of a TLS handshake record.
const TLS_HANDSHAKE: u8 = 0x16;
/// The longest HTTP request line taken: a page's path and query are far shorter.
const MAX_REQUEST_LINE: usize = 8 * 1024;
/// The largest hello taken, a token or a name: the frames' limit is for devices let in.
const MAX_HELLO: usize = 64 * 1024;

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
    // A device that went away without a word is found out while nothing is sent to it, too.
    let keepalive = socket2::TcpKeepalive::new()
        .with_time(KEEPALIVE_TIME)
        .with_interval(KEEPALIVE_INTERVAL);
    if let Err(error) = socket2::SockRef::from(&stream).set_tcp_keepalive(&keepalive) {
        log::debug!("no keepalive for the connection from {peer}: {error}");
    }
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
        after_tls(network, stream, route, peer, local).await
    } else if loopback {
        match sniff(stream).await? {
            (stream, Incoming::WebSocket) => websocket::serve(network, stream, peer, local).await,
            (stream, Incoming::AppCall) => app_calls::serve(network, stream).await,
            (stream, Incoming::Page) => pages_proxy::serve(&network, stream).await,
            (_, Incoming::Framed) => {
                bail!("refused: plain connections are only HTTP, for `tailscale serve`")
            }
        }
    } else {
        bail!("refused: connections from {peer} must use TLS")
    }
}

async fn after_tls(
    network: Network,
    stream: impl AsyncRead + AsyncWrite + Unpin + Send + 'static,
    route: DeviceRoute,
    peer: SocketAddr,
    local: SocketAddr,
) -> Result<()> {
    match sniff(stream).await? {
        (stream, Incoming::WebSocket) => websocket::serve(network, stream, peer, local).await,
        // Connected apps come through Cloud Relay alone, which hands over on 127.0.0.1.
        (stream, Incoming::Page | Incoming::AppCall) => pages_proxy::serve(&network, stream).await,
        (stream, Incoming::Framed) => framed(network, stream, route, peer).await,
    }
}

/// What a connection turned out to be.
#[derive(Debug, PartialEq)]
enum Incoming {
    /// A browser's WebSocket at `/connect`.
    WebSocket,
    /// A connected app's call, at `/app/call`.
    AppCall,
    /// Any other HTTP request: an artifact's page or what it loads.
    Page,
    /// An app's framed protocol.
    Framed,
}

/// Reads enough to tell HTTP from a frame's length, and HTTP's request line for its path, and
/// gives it back.
async fn sniff<S: AsyncRead + Unpin>(mut stream: S) -> Result<(Rewind<S>, Incoming)> {
    let read = async {
        let mut prefix = vec![0; 4];
        stream
            .read_exact(&mut prefix)
            .await
            .context("reading its first bytes")?;
        // "GET " or "POST" read as a frame's length would be over 500 MB, far past the
        // frames' limit, so the two can't be mistaken for each other.
        if prefix != b"GET " && prefix != b"POST" {
            return Ok((prefix, Incoming::Framed));
        }
        let mut byte = [0; 1];
        while !prefix.ends_with(b"\n") {
            anyhow::ensure!(
                prefix.len() < MAX_REQUEST_LINE,
                "its request line is too long"
            );
            stream
                .read_exact(&mut byte)
                .await
                .context("reading its request")?;
            prefix.push(byte[0]);
        }
        let incoming = match request_path(&prefix) {
            Some(path) if path == websocket::CONNECT_PATH => Incoming::WebSocket,
            Some(path) if path == app_calls::CALL_PATH => Incoming::AppCall,
            _ => Incoming::Page,
        };
        anyhow::Ok((prefix, incoming))
    };
    let (prefix, incoming) = tokio::time::timeout(HELLO_TIMEOUT, read)
        .await
        .context("it said nothing")??;
    Ok((Rewind::new(prefix, stream), incoming))
}

/// The path of an HTTP request line, without its query.
fn request_path(line: &[u8]) -> Option<&str> {
    let line = std::str::from_utf8(line).ok()?;
    let target = line.split_whitespace().nth(1)?;
    target.split(['?', '#']).next()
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
        let hello = read_message_within::<NetworkHello>(&mut stream, MAX_HELLO);
        let hello = tokio::time::timeout(HELLO_TIMEOUT, hello)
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
    if let NetworkHello::SyncedLogin { token, pull } = hello {
        let answer = network.synced_login(token, pull).await;
        let refused = match &answer {
            NetworkWelcome::Refused(reason) => Some(reason.clone()),
            _ => None,
        };
        write_message(&mut stream, &answer).await?;
        if let Some(reason) = refused {
            bail!("refused a synced login: {reason}");
        }
        return Ok(());
    }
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
            drain(stream).await;
            bail!("refused: {reason}")
        }
    }
}

/// Ends a refused device's connection, reading what it sent behind its hello (its first
/// requests) until it closes too: closing with that unread would reset the connection, and
/// the refusal could be lost with it.
async fn drain(mut stream: impl AsyncRead + AsyncWrite + Unpin) {
    if let Err(error) = stream.shutdown().await {
        log::debug!("ending a refused device's connection: {error}");
        return;
    }
    let drained = tokio::time::timeout(
        websocket::DRAIN_TIMEOUT,
        tokio::io::copy(&mut stream, &mut tokio::io::sink()),
    )
    .await;
    if drained.is_err() {
        log::debug!("a refused device kept its connection open");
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
        .serve_client_until(stream, true, async move {
            // Revoking drops the sender.
            closed.await.ok();
        })
        .1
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
