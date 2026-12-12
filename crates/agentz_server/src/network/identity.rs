//! The server's own TLS key (`network/identity.key`, made once, Ed25519) and its self-signed
//! certificate. Apps pin the certificate's SHA-256 when they pair, so no certificate authority
//! is involved and the certificate needs nothing but to parse: it's built from the key alone,
//! the same each time, so its fingerprint lasts as long as the key.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context as _, Result, anyhow};
use ring::signature::{Ed25519KeyPair, KeyPair as _};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use sha2::{Digest as _, Sha256};

/// 1.3.101.112, id-Ed25519 (RFC 8410).
const ED25519_OID: [u8; 3] = [0x2b, 0x65, 0x70];
/// 2.5.4.3, commonName.
const COMMON_NAME_OID: [u8; 3] = [0x55, 0x04, 0x03];

#[derive(Clone)]
pub(crate) struct Identity {
    pub(crate) certificate: CertificateDer<'static>,
    key: Arc<Vec<u8>>,
    /// The SHA-256 of `certificate`, in hex.
    pub(crate) fingerprint: String,
}

impl Identity {
    /// Reads the key in `folder`, making it the first time.
    pub(crate) fn load_or_create(folder: &Path) -> Result<Self> {
        let path = key_path(folder);
        let pkcs8 = match std::fs::read(&path) {
            Ok(pkcs8) => pkcs8,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                let pkcs8 = Ed25519KeyPair::generate_pkcs8(&ring::rand::SystemRandom::new())
                    .map_err(|_| anyhow!("making the server's key"))?;
                create_private(&path, pkcs8.as_ref())?;
                pkcs8.as_ref().to_vec()
            }
            Err(error) => {
                return Err(error).with_context(|| format!("reading {}", path.display()));
            }
        };
        let pair = Ed25519KeyPair::from_pkcs8_maybe_unchecked(&pkcs8)
            .map_err(|error| anyhow!("{} isn't a key: {error}", path.display()))?;
        let certificate = self_signed_certificate(&pair);
        let fingerprint = fingerprint(&certificate);
        Ok(Self {
            certificate: CertificateDer::from(certificate),
            key: Arc::new(pkcs8),
            fingerprint,
        })
    }

    /// TLS with this identity, for the network listener.
    pub(crate) fn server_config(&self) -> Result<Arc<rustls::ServerConfig>> {
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(self.key.as_ref().clone()));
        let config = rustls::ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .context("setting up TLS")?
            .with_no_client_auth()
            .with_single_cert(vec![self.certificate.clone()], key)
            .context("setting up TLS with the server's key")?;
        Ok(Arc::new(config))
    }
}

fn key_path(folder: &Path) -> PathBuf {
    folder.join("identity.key")
}

/// The SHA-256 of a certificate, in hex, as apps pin it.
fn fingerprint(certificate: &[u8]) -> String {
    Sha256::digest(certificate)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Makes a file only the user can read; it must not exist yet.
fn create_private(path: &Path, bytes: &[u8]) -> Result<()> {
    use std::io::Write as _;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("creating {}", parent.display()))?;
    }
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options
        .open(path)
        .with_context(|| format!("creating {}", path.display()))?;
    file.write_all(bytes)
        .with_context(|| format!("writing {}", path.display()))
}

/// An X.509 v3 certificate for the key, signed by itself, named "agentZ", valid from 2025 to
/// RFC 5280's "no expiry". Its serial comes from the key, so it's the same every time.
fn self_signed_certificate(pair: &Ed25519KeyPair) -> Vec<u8> {
    let public_key = pair.public_key().as_ref();
    let algorithm = der(0x30, &der(0x06, &ED25519_OID));
    let name = der(
        0x30,
        &der(
            0x31,
            &der(
                0x30,
                &[der(0x06, &COMMON_NAME_OID), der(0x0c, b"agentZ")].concat(),
            ),
        ),
    );
    let mut serial = Sha256::digest(public_key)[..16].to_vec();
    // A positive integer with no leading zero byte, as DER wants.
    serial[0] = (serial[0] & 0x7f) | 0x40;
    let validity = der(
        0x30,
        &[der(0x17, b"250101000000Z"), der(0x18, b"99991231235959Z")].concat(),
    );
    let mut key_bits = vec![0];
    key_bits.extend_from_slice(public_key);
    let public_key_info = der(0x30, &[algorithm.clone(), der(0x03, &key_bits)].concat());
    let to_be_signed = der(
        0x30,
        &[
            // [0] EXPLICIT version v3.
            der(0xa0, &der(0x02, &[2])),
            der(0x02, &serial),
            algorithm.clone(),
            name.clone(),
            validity,
            name,
            public_key_info,
        ]
        .concat(),
    );
    let mut signature = vec![0];
    signature.extend_from_slice(pair.sign(&to_be_signed).as_ref());
    der(
        0x30,
        &[to_be_signed, algorithm, der(0x03, &signature)].concat(),
    )
}

/// One DER element: its tag, its length and its contents.
fn der(tag: u8, contents: &[u8]) -> Vec<u8> {
    let mut element = vec![tag];
    let length = contents.len();
    if length < 0x80 {
        element.push(length as u8);
    } else {
        let bytes = length.to_be_bytes();
        let start = bytes
            .iter()
            .position(|byte| *byte != 0)
            .unwrap_or(bytes.len() - 1);
        element.push(0x80 | (bytes.len() - start) as u8);
        element.extend_from_slice(&bytes[start..]);
    }
    element.extend_from_slice(contents);
    element
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_key_is_made_once_and_the_fingerprint_lasts() {
        let folder = tempfile::tempdir().expect("temporary folder");
        let first = Identity::load_or_create(folder.path()).expect("made");
        let second = Identity::load_or_create(folder.path()).expect("read");
        assert_eq!(first.fingerprint, second.fingerprint);
        assert_eq!(first.fingerprint.len(), 64);
        first
            .server_config()
            .expect("TLS takes the key and certificate");
        // webpki, which checks the handshake's signature with it, parses it.
        rustls::server::ParsedCertificate::try_from(&first.certificate)
            .expect("the certificate parses");
    }

    #[test]
    fn long_lengths() {
        assert_eq!(der(0x04, &[0; 200])[..3], [0x04, 0x81, 200]);
        assert_eq!(der(0x04, &[0; 300])[..4], [0x04, 0x82, 0x01, 0x2c]);
    }
}
