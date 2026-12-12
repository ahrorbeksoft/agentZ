//! Connecting to a server's network listener (design/network-access): TLS that trusts the
//! server's own certificate by its pinned SHA-256 rather than a certificate authority, then
//! the device's hello ([`NetworkHello`]) before the ordinary handshake. Pairing learns the
//! fingerprint as it connects; later connections check it.

use std::sync::Arc;
use std::time::Duration;

use agentz_protocol::network::{DeviceId, NetworkHello, NetworkWelcome};
use agentz_protocol::{ClientKind, read_message, write_message};
use anyhow::{Context as _, Result, anyhow, bail};
use parking_lot::Mutex;
use rustls::DigitallySignedStruct;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::CryptoProvider;
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use sha2::{Digest as _, Sha256};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpStream;

use crate::{Connection, Events};

/// How long connecting and the TLS handshake may take.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// A connection to a server's listener, let in as a device.
pub struct NetworkConnection {
    pub connection: Connection,
    pub events: Events,
    pub device: DeviceId,
    /// The new device's token, after pairing.
    pub token: Option<String>,
    /// The server's certificate's fingerprint, to pin from now on.
    pub fingerprint: String,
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
    let (mut stream, fingerprint) = connect_tls(address, fingerprint).await?;
    let (device, token) = say_hello(&mut stream, &hello).await?;
    let (connection, events) = Connection::new(
        runtime,
        stream,
        client_kind,
        client_version,
        crate::REMOTE_WELCOME_TIMEOUT,
    )
    .await?;
    Ok(NetworkConnection {
        connection,
        events,
        device,
        token,
        fingerprint,
    })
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
        let tcp = TcpStream::connect(address)
            .await
            .with_context(|| format!("connecting to {address}"))?;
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
    }
}

/// The SHA-256 of a certificate, in hex, as servers report theirs.
pub fn fingerprint(certificate: &[u8]) -> String {
    Sha256::digest(certificate)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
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
