//! Account access over Cloud Relay (the user's decision of December 16, 2026): a device
//! signed in to the agentZ account this machine's relay is linked to gets in with a
//! short-lived credential the account's Worker signed (`site/web/worker/relay_access.ts`),
//! never with a long-lived token of the machine's. A credential is `<claims>.<signature>`:
//! the claims' JSON (`{typ, v, acct, sess, mach, iat, exp}`) in URL-safe base64, and the
//! Ed25519 signature of that text, checked with the Worker's public key, which the machine
//! learned when it was linked ([`super::relay`]). It must name this machine and the linked
//! account, and not have expired.
//!
//! A connection let in this way closes once its credential expires, unless the device sends
//! a newer one of the same session over it ([`NetworkRequest::RenewAccess`]), which it can
//! get only while that session lives: ending the session (End, sign-out, expiry, a password
//! change) locks it out within minutes, and the account's other devices keep theirs.
//!
//! [`NetworkRequest::RenewAccess`]: agentz_protocol::network::NetworkRequest::RenewAccess

use std::collections::HashMap;
use std::time::Duration;

use agentz_protocol::network::{DeviceId, DeviceRoute};
use anyhow::{Context as _, Result, anyhow, bail};
use base64::Engine as _;
use futures::channel::oneshot;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::watch;

use super::Network;
use crate::server::ClientId;

/// What the Worker's credentials say they are.
const ACCESS_TYPE: &str = "agentz-relay-access";
/// How far this machine's clock may be behind the Worker's, which signs the expiry. None in
/// tests, which wait for credentials to expire.
const CLOCK_LEEWAY_SECS: u64 = if cfg!(test) { 0 } else { 30 };

/// The Worker's public key, which its access credentials are checked with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct AccessKey([u8; 32]);

impl AccessKey {
    /// From its raw 32 bytes in URL-safe base64, as the Worker sends it.
    pub(crate) fn parse(text: &str) -> Result<Self> {
        let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .decode(text.trim().trim_end_matches('='))
            .context("decoding Cloud Relay's access key")?;
        let bytes: [u8; 32] = bytes
            .try_into()
            .map_err(|_| anyhow!("Cloud Relay's access key isn't 32 bytes"))?;
        Ok(Self(bytes))
    }
}

/// What an access credential says.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub(crate) struct AccessClaims {
    typ: String,
    v: u32,
    /// The account's user id.
    pub(crate) acct: String,
    /// The session it was given to.
    pub(crate) sess: String,
    /// The machine it lets in.
    pub(crate) mach: String,
    /// Seconds since the Unix epoch.
    pub(crate) exp: u64,
}

/// What every credential the Worker signs says, whatever it's for. Each kind names its type,
/// so one never passes for another.
pub(super) trait SignedClaims: DeserializeOwned {
    const TYPE: &'static str;

    /// Its type and version.
    fn header(&self) -> (&str, u32);

    /// The machine and the account it's for, and when it expires.
    fn holder(&self) -> (&str, &str, u64);
}

impl SignedClaims for AccessClaims {
    const TYPE: &'static str = ACCESS_TYPE;

    fn header(&self) -> (&str, u32) {
        (&self.typ, self.v)
    }

    fn holder(&self) -> (&str, &str, u64) {
        (&self.mach, &self.acct, self.exp)
    }
}

/// Why a credential wasn't taken.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum AccessRefusal {
    Malformed,
    Forged,
    Expired,
    OtherMachine,
    OtherAccount,
    OtherSession,
    NotLinked,
}

impl AccessRefusal {
    pub(crate) fn message(&self) -> String {
        match self {
            AccessRefusal::Malformed => "That isn't an access credential.".into(),
            AccessRefusal::Forged => "That access credential isn't your account's.".into(),
            AccessRefusal::Expired => "That access credential expired. Sign in again.".into(),
            AccessRefusal::OtherMachine => "That access credential is for another machine.".into(),
            AccessRefusal::OtherAccount => {
                "Cloud Relay here is linked to another agentZ account.".into()
            }
            AccessRefusal::OtherSession => "That access credential is another sign-in's.".into(),
            AccessRefusal::NotLinked => "Cloud Relay isn't on for this machine.".into(),
        }
    }
}

/// Checks `credential` against the Worker's key, for this machine and the linked account, at
/// `now` (seconds since the Unix epoch).
pub(crate) fn verify(
    credential: &str,
    key: &AccessKey,
    machine_id: &str,
    account_id: &str,
    now: u64,
) -> Result<AccessClaims, AccessRefusal> {
    signed(credential, key, machine_id, account_id, now)
}

/// The claims of a credential of kind `C`, checked as [`verify`] says.
pub(super) fn signed<C: SignedClaims>(
    credential: &str,
    key: &AccessKey,
    machine_id: &str,
    account_id: &str,
    now: u64,
) -> Result<C, AccessRefusal> {
    let (payload, signature) = credential
        .trim()
        .split_once('.')
        .ok_or(AccessRefusal::Malformed)?;
    let engine = base64::engine::general_purpose::URL_SAFE_NO_PAD;
    let signature = engine
        .decode(signature)
        .map_err(|_| AccessRefusal::Malformed)?;
    ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, &key.0)
        .verify(payload.as_bytes(), &signature)
        .map_err(|_| AccessRefusal::Forged)?;
    let claims: C = engine
        .decode(payload)
        .ok()
        .and_then(|json| serde_json::from_slice(&json).ok())
        .ok_or(AccessRefusal::Malformed)?;
    if claims.header() != (C::TYPE, 1) {
        return Err(AccessRefusal::Malformed);
    }
    let (machine, account, expires) = claims.holder();
    if machine != machine_id {
        return Err(AccessRefusal::OtherMachine);
    }
    if account != account_id {
        return Err(AccessRefusal::OtherAccount);
    }
    if expires.saturating_add(CLOCK_LEEWAY_SECS) <= now {
        return Err(AccessRefusal::Expired);
    }
    Ok(claims)
}

/// The connections let in by account access, each closed once its credential expires.
#[derive(Default)]
pub(super) struct AccessConnections {
    next: u64,
    open: HashMap<u64, Open>,
}

struct Open {
    session: String,
    /// Which client it's served as, once it is: renewals come as its requests.
    client: Option<ClientId>,
    /// When its credential expires, in seconds since the Unix epoch.
    expires: watch::Sender<u64>,
    /// Dropping it closes the connection.
    _close: oneshot::Sender<()>,
}

impl Network {
    /// The claims of a credential that lets a device in here now.
    pub(super) fn verify_access(&self, credential: &str) -> Result<AccessClaims, AccessRefusal> {
        let (key, account) = self.relay_access_key().ok_or(AccessRefusal::NotLinked)?;
        let machine = self
            .server_identity()
            .ok_or(AccessRefusal::NotLinked)?
            .machine_id;
        verify(credential, &key, &machine, &account, now_secs())
    }

    /// Serves a device let in by `claims` until it closes, its credential expires without a
    /// newer one, or account access here ends (Cloud Relay turned off or linked anew).
    pub(super) async fn serve_access(
        &self,
        claims: AccessClaims,
        route: DeviceRoute,
        stream: impl AsyncRead + AsyncWrite + Send + 'static,
    ) {
        let Some(server) = self.server() else {
            return;
        };
        let (close, closed) = oneshot::channel();
        let (expires, expiry) = watch::channel(claims.exp);
        let id = {
            let mut access = self.inner.access.lock();
            access.next += 1;
            let id = access.next;
            access.open.insert(
                id,
                Open {
                    session: claims.sess.clone(),
                    client: None,
                    expires,
                    _close: close,
                },
            );
            id
        };
        log::info!(
            "let in a device of the account's over {} until {}",
            route.label(),
            claims.exp
        );
        let until = async move {
            tokio::select! {
                _ = closed => {}
                () = expired(expiry) => log::info!("a device's account access expired"),
            }
        };
        let (client, serving) = server.serve_client_until(stream, true, until);
        if let Some(open) = self.inner.access.lock().open.get_mut(&id) {
            open.client = Some(client);
        }
        serving.await;
        self.inner.access.lock().open.remove(&id);
    }

    /// Takes a newer credential for the connection `client` was let in with, which then stays
    /// open until that one expires.
    pub(crate) fn renew_access(&self, client: ClientId, credential: &str) -> Result<()> {
        let claims = self
            .verify_access(credential)
            .map_err(|refusal| anyhow!(refusal.message()))?;
        let access = self.inner.access.lock();
        let Some(open) = access
            .open
            .values()
            .find(|open| open.client == Some(client))
        else {
            bail!("This connection wasn't let in by your agentZ account.");
        };
        if open.session != claims.sess {
            bail!(AccessRefusal::OtherSession.message());
        }
        open.expires.send_if_modified(|expires| {
            let later = claims.exp > *expires;
            *expires = (*expires).max(claims.exp);
            later
        });
        Ok(())
    }

    /// Closes every connection let in by account access: Cloud Relay was turned off here, or
    /// linked to another account.
    pub(super) fn close_account_access(&self) {
        let closed = std::mem::take(&mut self.inner.access.lock().open);
        if !closed.is_empty() {
            log::info!("closed {} connections of the account's", closed.len());
        }
    }

    /// The id a device let in by account access is shown with: its session's.
    pub(super) fn access_device(claims: &AccessClaims) -> DeviceId {
        DeviceId(format!("account-session-{}", claims.sess))
    }
}

/// Resolves once the time `expiry` holds has passed with no later one sent.
async fn expired(mut expiry: watch::Receiver<u64>) {
    loop {
        let expires = *expiry.borrow_and_update();
        let remaining = expires
            .saturating_add(CLOCK_LEEWAY_SECS)
            .saturating_sub(now_secs());
        if remaining == 0 {
            return;
        }
        tokio::select! {
            () = tokio::time::sleep(Duration::from_secs(remaining)) => {}
            changed = expiry.changed() => {
                if changed.is_err() {
                    // The connection's entry went: it's being closed.
                    return;
                }
            }
        }
    }
}

/// Seconds since the Unix epoch.
pub(super) fn now_secs() -> u64 {
    super::now() / 1000
}

/// Signs credentials as the account's Worker does, for the tests.
#[cfg(test)]
pub(crate) struct TestSigner(ring::signature::Ed25519KeyPair);

#[cfg(test)]
impl TestSigner {
    pub(crate) fn new() -> Self {
        let rng = ring::rand::SystemRandom::new();
        let pkcs8 = ring::signature::Ed25519KeyPair::generate_pkcs8(&rng).expect("a key");
        Self(ring::signature::Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).expect("the key"))
    }

    /// Its public key as the Worker sends it.
    pub(crate) fn public_key(&self) -> String {
        use ring::signature::KeyPair as _;
        base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(self.0.public_key().as_ref())
    }

    /// A credential for `account`'s `session` on `machine`, expiring `expires_in` seconds
    /// from now (before now, when negative).
    pub(crate) fn sign(
        &self,
        account: &str,
        session: &str,
        machine: &str,
        expires_in: i64,
    ) -> String {
        let now = now_secs();
        self.sign_claims(&serde_json::json!({
            "typ": ACCESS_TYPE,
            "v": 1,
            "acct": account,
            "sess": session,
            "mach": machine,
            "iat": now,
            "exp": now.saturating_add_signed(expires_in),
        }))
    }

    pub(super) fn sign_claims(&self, claims: &serde_json::Value) -> String {
        let engine = base64::engine::general_purpose::URL_SAFE_NO_PAD;
        let payload = engine.encode(claims.to_string());
        let signature = engine.encode(self.0.sign(payload.as_bytes()).as_ref());
        format!("{payload}.{signature}")
    }
}

#[cfg(test)]
mod tests;
