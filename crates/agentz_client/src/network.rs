//! Connecting to a server's network listener (design/network-access): TLS that trusts the
//! server's own certificate by its pinned SHA-256 rather than a certificate authority, then
//! the device's hello ([`NetworkHello`]) before the ordinary handshake. Pairing learns the
//! fingerprint as it connects; later connections check it. The pinned certificate is the
//! machine's own key, so the device's hello, the protocol's and the first requests go in one
//! flight, compressed after the welcome.

use std::sync::Arc;
use std::time::Duration;

use agentz_protocol::account_sync::{SyncPull, SyncedLogin};
use agentz_protocol::network::{
    DeviceId, DeviceKind, NetworkHello, NetworkWelcome, ServerIdentity,
};
use agentz_protocol::{ClientKind, Request, read_message, write_message};
use anyhow::{Context as _, Result, anyhow, bail};
use futures::StreamExt as _;
use futures::stream::FuturesUnordered;
use parking_lot::Mutex;
use rustls::DigitallySignedStruct;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::CryptoProvider;
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpStream;

use crate::{Connection, Events, Handshake, ResponseFuture, Started, tcp};

/// How long connecting and the TLS handshake may take.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// How long a source may take to answer a synced login: renewing Codex's runs Codex.
const PULL_TIMEOUT: Duration = Duration::from_secs(90);

/// A connection to a server's listener, let in as a device.
pub struct NetworkConnection {
    pub connection: Connection,
    pub events: Events,
    pub device: DeviceId,
    /// The new device's token, after pairing.
    pub token: Option<String>,
    /// The server's certificate's fingerprint, to pin from now on.
    pub fingerprint: String,
    /// The first requests' answers, in order.
    pub first_responses: Vec<ResponseFuture>,
}

/// Says `hello`, the protocol's hello and `first_requests` at once over `stream`.
async fn start_as_device(
    runtime: &tokio::runtime::Handle,
    stream: impl AsyncRead + AsyncWrite + Send + 'static,
    hello: NetworkHello,
    client_kind: ClientKind,
    client_version: String,
    first_requests: Vec<Request>,
    fingerprint: String,
) -> Result<NetworkConnection> {
    let Started {
        connection,
        events,
        first_responses,
        device,
    } = Connection::start(
        runtime,
        stream,
        Handshake {
            device: Some(hello),
            compress: true,
            first_requests,
            ..Handshake::new(client_kind, client_version, crate::REMOTE_WELCOME_TIMEOUT)
        },
    )
    .await?;
    let (device, token) = device.context("the server didn't let the device in")?;
    Ok(NetworkConnection {
        connection,
        events,
        device,
        token,
        fingerprint,
        first_responses,
    })
}

/// Connects to `address` (`host:port`) over TLS, checking the server's certificate against
/// `fingerprint` (or learning it, while pairing), says `hello`, and once let in, the
/// ordinary handshake.
pub async fn connect(
    runtime: &tokio::runtime::Handle,
    address: &str,
    fingerprint: Option<&str>,
    hello: NetworkHello,
    client_kind: ClientKind,
    client_version: String,
) -> Result<NetworkConnection> {
    let (stream, fingerprint) = connect_tls(address, fingerprint).await?;
    start_as_device(
        runtime,
        stream,
        hello,
        client_kind,
        client_version,
        Vec::new(),
        fingerprint,
    )
    .await
}

/// How a device that paired before is let in on a route.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Credential {
    Token(String),
    /// Over Tailscale with no token yet: the same Tailscale user as the server's machine is
    /// let in and given one (round topic 3 C).
    Tailnet {
        name: String,
    },
}

impl From<Credential> for NetworkHello {
    fn from(credential: Credential) -> Self {
        match credential {
            Credential::Token(token) => Self::Token(token),
            Credential::Tailnet { name } => Self::Tailnet {
                name,
                kind: DeviceKind::App,
            },
        }
    }
}

/// Connects over a network route to the machine `machine_id`, whose certificate is
/// `fingerprint`, sending `first_requests` with the hellos. A route is only a hint (t3code),
/// and another server may answer at that address: the pinned certificate is what keeps the
/// credential from any server but the machine's, checked in the TLS handshake before anything
/// is sent, and its welcome's machine id is checked too.
#[allow(clippy::too_many_arguments)]
pub async fn connect_route(
    runtime: &tokio::runtime::Handle,
    address: &str,
    machine_id: &str,
    fingerprint: &str,
    credential: Credential,
    client_kind: ClientKind,
    client_version: String,
    first_requests: Vec<Request>,
) -> Result<NetworkConnection> {
    let (stream, fingerprint) = connect_tls(address, Some(fingerprint)).await?;
    let hello = credential.into();
    let connected = start_as_device(
        runtime,
        stream,
        hello,
        client_kind,
        client_version,
        first_requests,
        fingerprint,
    )
    .await?;
    let welcome = &connected.connection.welcome().machine;
    if welcome.id != machine_id {
        connected.connection.close();
        bail!(
            "{address} is another machine's server ({})",
            welcome.hostname
        );
    }
    Ok(connected)
}

/// [`connect_route`] for the bare protocol, which updates a server whatever protocol it
/// speaks: for a machine reached over the network alone.
pub async fn connect_bare_route(
    address: &str,
    machine_id: &str,
    fingerprint: &str,
    credential: Credential,
    client_kind: ClientKind,
    client_version: String,
) -> Result<crate::bare::BareConnection> {
    let (mut stream, _) = connect_tls(address, Some(fingerprint)).await?;
    let identity = identify(&mut stream).await?;
    if identity.machine_id != machine_id {
        bail!("{address} is another machine's server ({})", identity.name);
    }
    say_hello(&mut stream, &credential.into()).await?;
    crate::bare::BareConnection::new(
        stream,
        client_kind,
        client_version,
        crate::REMOTE_WELCOME_TIMEOUT,
    )
    .await
}

/// Which server listens at `address`, and its certificate's fingerprint, checked against
/// `fingerprint` when one is given: how the app finds agentZ on its tailnet's machines.
pub async fn probe(address: &str, fingerprint: Option<&str>) -> Result<(ServerIdentity, String)> {
    let (mut stream, fingerprint) = connect_tls(address, fingerprint).await?;
    let identity = identify(&mut stream).await?;
    Ok((identity, fingerprint))
}

/// Asks the server who it is, before saying who this device is.
pub async fn identify(
    stream: &mut (impl AsyncRead + AsyncWrite + Unpin),
) -> Result<ServerIdentity> {
    write_message(stream, &NetworkHello::Identify).await?;
    let welcome: NetworkWelcome = tokio::time::timeout(CONNECT_TIMEOUT, read_message(stream))
        .await
        .map_err(|_| anyhow!("the server didn't answer"))??
        .context("the server closed the connection")?;
    match welcome {
        NetworkWelcome::Server(identity) => Ok(identity),
        NetworkWelcome::Refused(reason) => bail!("{reason}"),
        NetworkWelcome::Accepted { .. }
        | NetworkWelcome::SyncedLogin(_)
        | NetworkWelcome::SyncStopped => bail!("the server didn't say who it is"),
    }
}

/// Nothing took a connection to the address: what [`connect_tls`] failed on, over its reason.
#[derive(Debug)]
pub struct Unreachable(String);

impl std::fmt::Display for Unreachable {
    fn fmt(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(formatter, "connecting to {}", self.0)
    }
}

/// A TLS stream to the listener, and the fingerprint of the certificate it showed.
pub async fn connect_tls(
    address: &str,
    fingerprint: Option<&str>,
) -> Result<(tokio_rustls::client::TlsStream<TcpStream>, String)> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let verifier = Arc::new(PinnedCertificate {
        pinned: fingerprint.map(str::to_lowercase),
        seen: Mutex::new(None),
        provider: provider.clone(),
    });
    let config = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .context("setting up TLS")?
        .dangerous()
        .with_custom_certificate_verifier(verifier.clone())
        .with_no_client_auth();
    let host = address
        .rsplit_once(':')
        .map_or(address, |(host, _)| host)
        .trim_start_matches('[')
        .trim_end_matches(']');
    // Any name does: the certificate is checked by its fingerprint, not its name.
    let server_name = ServerName::try_from(host.to_string())
        .or_else(|_| ServerName::try_from("agentz".to_string()))
        .context("naming the server")?;
    let connected = async {
        let tcp = tcp::connect(address)
            .await
            .with_context(|| Unreachable(address.to_string()))?;
        tcp.set_nodelay(true).ok();
        tokio_rustls::TlsConnector::from(Arc::new(config))
            .connect(server_name, tcp)
            .await
            .with_context(|| format!("TLS with {address}"))
    };
    let stream = tokio::time::timeout(CONNECT_TIMEOUT, connected)
        .await
        .map_err(|_| anyhow!("{address} didn't answer"))??;
    let fingerprint = verifier
        .seen
        .lock()
        .clone()
        .context("the server showed no certificate")?;
    Ok((stream, fingerprint))
}

/// Says who this device is, and returns what the server let it in as.
pub async fn say_hello(
    stream: &mut (impl AsyncRead + AsyncWrite + Unpin),
    hello: &NetworkHello,
) -> Result<(DeviceId, Option<String>)> {
    write_message(stream, hello).await?;
    let welcome: NetworkWelcome = tokio::time::timeout(CONNECT_TIMEOUT, read_message(stream))
        .await
        .map_err(|_| anyhow!("the server didn't answer"))??
        .context("the server closed the connection")?;
    match welcome {
        NetworkWelcome::Accepted { device, token } => Ok((device, token)),
        NetworkWelcome::Refused(reason) => bail!("{reason}"),
        NetworkWelcome::Server(_)
        | NetworkWelcome::SyncedLogin(_)
        | NetworkWelcome::SyncStopped => {
            bail!("the server answered out of turn")
        }
    }
}

/// What a source's server answered a synced account's target.
#[derive(Debug)]
pub enum PulledLogin {
    Login(Box<SyncedLogin>),
    /// It no longer syncs the account here.
    Stopped,
}

/// A stream to the machine's server at the first of its `addresses` that answers as it, over
/// TLS pinned to `fingerprint`. They're tried all at once: an address of a network this
/// machine isn't on is often dropped without an answer, and would hold up the one that works.
async fn reach(
    addresses: &[String],
    machine_id: &str,
    fingerprint: &str,
) -> Result<tokio_rustls::client::TlsStream<TcpStream>> {
    let mut attempts: FuturesUnordered<_> = addresses
        .iter()
        .map(|address| async move {
            let (mut stream, _) = connect_tls(address, Some(fingerprint)).await?;
            let identity = identify(&mut stream).await?;
            if identity.machine_id != machine_id {
                bail!("{address} is another machine's server ({})", identity.name);
            }
            Ok(stream)
        })
        .collect();
    let mut errors = Vec::new();
    while let Some(attempt) = attempts.next().await {
        match attempt {
            Ok(stream) => return Ok(stream),
            Err(error) => errors.push(format!("{error:#}")),
        }
    }
    bail!("{}", errors.join("; "))
}

/// Asks the source's server (account sync) for an account's login with the target's `token`,
/// once, at the first of its `addresses` that answers ([`reach`]): the token never reaches
/// another server that took an address, nor is a renewal asked for twice.
pub async fn pull_synced_login(
    addresses: &[String],
    machine_id: &str,
    fingerprint: &str,
    token: &str,
    pull: SyncPull,
) -> Result<PulledLogin> {
    let mut stream = reach(addresses, machine_id, fingerprint).await?;
    let hello = NetworkHello::SyncedLogin {
        token: token.to_string(),
        pull,
    };
    write_message(&mut stream, &hello).await?;
    // A renewal runs Codex first.
    let welcome: NetworkWelcome = tokio::time::timeout(PULL_TIMEOUT, read_message(&mut stream))
        .await
        .map_err(|_| anyhow!("the server didn't answer"))??
        .context("the server closed the connection")?;
    match welcome {
        NetworkWelcome::SyncedLogin(login) => Ok(PulledLogin::Login(login)),
        NetworkWelcome::SyncStopped => Ok(PulledLogin::Stopped),
        NetworkWelcome::Refused(reason) => bail!("{reason}"),
        NetworkWelcome::Accepted { .. } | NetworkWelcome::Server(_) => {
            bail!("the server answered out of turn")
        }
    }
}

/// The SHA-256 of a certificate, in hex, as servers report theirs.
pub fn fingerprint(certificate: &[u8]) -> String {
    agentz_protocol::attachments::content_hash(certificate)
}

/// Trusts the certificate whose fingerprint was pinned, or, while pairing, the one shown,
/// noting it. The handshake's signatures are still checked against it.
#[derive(Debug)]
struct PinnedCertificate {
    pinned: Option<String>,
    seen: Mutex<Option<String>>,
    provider: Arc<CryptoProvider>,
}

impl ServerCertVerifier for PinnedCertificate {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        let seen = fingerprint(end_entity);
        if let Some(pinned) = &self.pinned
            && *pinned != seen
        {
            return Err(rustls::Error::General(format!(
                "the server's certificate changed: {seen}, where {pinned} was paired"
            )));
        }
        *self.seen.lock() = Some(seen);
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(
            message,
            certificate,
            signature,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(
            message,
            certificate,
            signature,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        self.provider
            .signature_verification_algorithms
            .supported_schemes()
    }
}
