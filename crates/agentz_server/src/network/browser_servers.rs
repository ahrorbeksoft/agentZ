//! The agentZ servers on this machine's tailnet that serve browsers, for a browser connected
//! here (decision 13 B): a browser can't run `tailscale status`, but its machines can. Each
//! online peer is asked who it is at its `tailscale serve` name, as a browser would reach it
//! (`wss://<name>/connect` from agent.1lc.uz's origin), so only servers a browser can pair
//! with are listed, by the name it pairs at (decisions 11 D and 12 A): never an address on
//! this network.

use std::time::Duration;

use agentz_client::web_address::connect_url;
use agentz_protocol::network::{
    BrowserServer, NetworkHello, NetworkWelcome, ServerIdentity, WEB_APP_ORIGIN,
};
use anyhow::{Context as _, Result, bail};
use async_tungstenite::tungstenite::Message;
use async_tungstenite::tungstenite::client::IntoClientRequest as _;
use async_tungstenite::tungstenite::http::HeaderValue;
use tokio::io::{AsyncRead, AsyncWrite};

use super::Network;
use super::websocket::next_body;

/// How long a peer has to say who it is: one serving browsers answers at once.
const PROBE_TIMEOUT: Duration = Duration::from_secs(5);

impl Network {
    /// Nothing where Tailscale isn't running here.
    pub(crate) async fn browser_servers(&self) -> Vec<BrowserServer> {
        let Some(tailscale) = self.tailscale_cli() else {
            return Vec::new();
        };
        let status = match tailscale.status().await {
            Ok(status) if status.is_running() => status,
            Ok(_) => return Vec::new(),
            Err(error) => {
                log::debug!("tailscale status: {error:#}");
                return Vec::new();
            }
        };
        let own = self.server_identity().map(|identity| identity.machine_id);
        let probes = status
            .peers
            .into_iter()
            .filter(|peer| peer.online && !peer.dns_name.is_empty())
            .map(|peer| async move {
                let address = peer.dns_name;
                match tokio::time::timeout(PROBE_TIMEOUT, identify(&address)).await {
                    Ok(Ok(identity)) => Some(BrowserServer { identity, address }),
                    Ok(Err(error)) => {
                        log::debug!("{address} doesn't serve browsers: {error:#}");
                        None
                    }
                    Err(_) => None,
                }
            });
        futures::future::join_all(probes)
            .await
            .into_iter()
            .flatten()
            .filter(|server| Some(&server.identity.machine_id) != own.as_ref())
            .collect()
    }
}

/// Who serves browsers at `address`, asked as a browser at agent.1lc.uz would connect.
async fn identify(address: &str) -> Result<ServerIdentity> {
    let url = connect_url(address)?;
    let mut request = url.as_str().into_client_request()?;
    request
        .headers_mut()
        .insert("Origin", HeaderValue::from_static(WEB_APP_ORIGIN));
    let uri = request.uri().clone();
    let host = uri.host().context("no host")?.to_string();
    let secure = uri.scheme_str() == Some("wss");
    let port = uri.port_u16().unwrap_or(if secure { 443 } else { 80 });
    let tcp = tokio::net::TcpStream::connect((host.as_str(), port))
        .await
        .with_context(|| format!("connecting to {host}:{port}"))?;
    if secure {
        let connector =
            tokio_rustls::TlsConnector::from(std::sync::Arc::new(http_client_tls::tls_config()));
        let name = rustls::pki_types::ServerName::try_from(host.clone())?;
        let tls = connector.connect(name, tcp).await?;
        ask_identity(request, tls).await
    } else {
        ask_identity(request, tcp).await
    }
}

async fn ask_identity<S>(
    request: async_tungstenite::tungstenite::handshake::client::Request,
    stream: S,
) -> Result<ServerIdentity>
where
    S: AsyncRead + AsyncWrite + Unpin + Send,
{
    let (mut socket, _) = async_tungstenite::tokio::client_async(request, stream).await?;
    let hello = serde_json::to_string(&NetworkHello::Identify)?;
    socket.send(Message::text(hello)).await?;
    let answer = next_body(&mut socket)
        .await?
        .context("it closed the connection")?;
    socket.close(None).await.ok();
    match serde_json::from_slice(&answer).context("decoding its answer")? {
        NetworkWelcome::Server(identity) => Ok(identity),
        NetworkWelcome::Refused(reason) => bail!("{reason}"),
        NetworkWelcome::Accepted { .. }
        | NetworkWelcome::SyncedLogin(_)
        | NetworkWelcome::McpSignIn(_)
        | NetworkWelcome::SyncStopped => bail!("it let a probe in"),
    }
}
