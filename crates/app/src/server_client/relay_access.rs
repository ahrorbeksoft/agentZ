//! Cloud Relay's way in (Cloud Relay in `docs/architecture.md`): over the relay, a device
//! holds no token of the machine's, which anyone who copied it could use from anywhere. It's
//! let in with a credential the signed-in agentZ account signs for the machine and this
//! device's session, good for a few minutes, and renews it over the open connection every
//! [`RENEW_INTERVAL`] for as long as the session lasts. Ending the session (End in Settings ›
//! Account, signing out, a password change) leaves the connection to close as its last
//! credential expires, and the account's other devices keep theirs.

use std::collections::HashMap;
use std::fmt;
use std::sync::{LazyLock, Mutex};
use std::time::Duration;

use agentz_client::routes::{Route, RouteKind};
use agentz_protocol::network::{ACCESS_RENEW_INTERVAL_SECS, NetworkHello, NetworkRequest};
use agentz_protocol::{Request, Response};
use anyhow::{Result, anyhow};
use gpui::{App, AsyncApp, WeakEntity};

use super::ServerClient;
use super::routes::{ConnectionPlan, address_host};
use crate::user_account::UserAccountStore;
use crate::user_account::api::AccountApi;

/// How often a connection over the relay renews its access.
pub(super) const RENEW_INTERVAL: Duration = Duration::from_secs(ACCESS_RENEW_INTERVAL_SECS);

/// How long a credential has left for a new connection to use it rather than ask for
/// another: checking routes every half a minute would otherwise ask the account each time.
const REUSED_WHILE_LEFT_SECS: i64 = 3 * 60;

/// The last credential for each machine, by the session and the relay's hostname.
static CREDENTIALS: LazyLock<Mutex<HashMap<(String, String), (String, i64)>>> =
    LazyLock::new(Mutex::default);

const SIGN_IN: &str = "Sign in to your agentZ account to reach it over Cloud Relay.";

/// The signed-in account, which signs this device's access to its machines.
#[derive(Clone)]
pub(crate) struct RelayAccess {
    api: AccountApi,
    session_token: String,
}

impl fmt::Debug for RelayAccess {
    // Never the session's token, which a plan's log would carry.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("RelayAccess")
            .field("account", &self.api.base_url())
            .finish_non_exhaustive()
    }
}

impl RelayAccess {
    /// The signed-in account's, while it is.
    pub(crate) fn of_account(cx: &App) -> Option<Self> {
        let store = UserAccountStore::try_global(cx)?;
        let (api, session_token) = store.read(cx).relay_access()?;
        Some(Self { api, session_token })
    }

    /// A credential that lets this device in over the relay at `route` for a few minutes:
    /// the last one while it has a while left, unless `fresh`, which renewing takes.
    async fn credential(&self, route: &Route, fresh: bool) -> Result<String> {
        let hostname = address_host(&route.address).to_ascii_lowercase();
        let key = (self.session_token.clone(), hostname);
        let now = chrono::Utc::now().timestamp();
        if !fresh
            && let Some((credential, expires_at)) = credentials().get(&key)
            && expires_at - now >= REUSED_WHILE_LEFT_SECS
        {
            return Ok(credential.clone());
        }
        let access = self.api.relay_access(&self.session_token, &key.1).await?;
        let mut credentials = credentials();
        credentials.retain(|_, (_, expires_at)| *expires_at > now);
        credentials.insert(key, (access.credential.clone(), access.expires_at));
        Ok(access.credential)
    }
}

impl ConnectionPlan {
    /// The plan with the account that lets it in over its relay routes, if it has any.
    pub(super) fn with_relay_access(mut self, cx: &App) -> Self {
        if self
            .routes
            .iter()
            .any(|route| route.kind == RouteKind::Relay)
        {
            self.relay_access = RelayAccess::of_account(cx);
        }
        self
    }

    /// The hello for `route`: the account's access over the relay, and `token`, the device's
    /// own, over a route that isn't one (a `tailscale serve` name).
    pub(super) async fn websocket_hello(
        &self,
        route: &Route,
        token: Option<String>,
    ) -> Result<NetworkHello> {
        if route.kind != RouteKind::Relay {
            return token
                .map(NetworkHello::Token)
                .ok_or_else(|| anyhow!("this device isn't paired with it"));
        }
        let access = self.relay_access.as_ref().ok_or_else(|| anyhow!(SIGN_IN))?;
        Ok(NetworkHello::AccountAccess(
            access.credential(route, false).await?,
        ))
    }
}

/// Renews the access the connection over `route` was let in with, so it stays open past the
/// credential's few minutes. Signed out, or with the session ended, there's none, and the
/// connection closes as the last one expires.
pub(super) async fn renew(
    this: &WeakEntity<ServerClient>,
    route: &Route,
    cx: &mut AsyncApp,
) -> Result<()> {
    let access = this
        .update(cx, |_, cx| RelayAccess::of_account(cx))?
        .ok_or_else(|| anyhow!(SIGN_IN))?;
    let credential = access.credential(route, true).await?;
    let request = this.update(cx, |this, _| {
        this.request(Request::Network(NetworkRequest::RenewAccess(credential)))
    })?;
    match request.await? {
        Response::Ok => Ok(()),
        response => Err(anyhow!("unexpected response: {response:?}")),
    }
}

fn credentials() -> std::sync::MutexGuard<'static, HashMap<(String, String), (String, i64)>> {
    // Only whole entries are ever written, so one a panic left is still sound.
    CREDENTIALS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[cfg(test)]
mod tests;
