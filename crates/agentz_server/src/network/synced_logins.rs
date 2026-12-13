//! Account sync over the listener (design/account-sync, topic 8 A): while the app is closed, a
//! target's server asks this one for an account's latest login, with the token it was given
//! ([`NetworkHello::SyncedLogin`]). It connects as an app does, over TLS pinned to this
//! server's certificate once it has checked the machine id, but no protocol follows: one
//! answer, then the connection closes.

use agentz_protocol::account_sync::SyncPull;
use agentz_protocol::network::NetworkWelcome;
use futures::channel::oneshot;

use super::{Network, addresses};
use crate::server::Input;

#[cfg(doc)]
use agentz_protocol::network::NetworkHello;

impl Network {
    /// The answer to a target's [`NetworkHello::SyncedLogin`], from the server's accounts.
    pub(super) async fn synced_login(&self, token: String, pull: SyncPull) -> NetworkWelcome {
        let (answer, answered) = oneshot::channel();
        let asked = self
            .inner
            .inputs
            .unbounded_send(Input::Run(Box::new(move |server| {
                server.answer_synced_login(token, pull, answer)
            })));
        if asked.is_err() {
            return NetworkWelcome::Refused("The server is stopping.".into());
        }
        answered
            .await
            .unwrap_or_else(|_| NetworkWelcome::Refused("The server stopped.".into()))
    }

    /// Where a target reaches this server for its logins (`host:port`): this network's
    /// addresses while This network is on, then the tailnet's while Tailscale is. Empty while
    /// it listens on neither.
    pub(crate) fn pull_addresses(&self) -> Vec<String> {
        let state = self.inner.state.lock();
        let Some(port) = state
            .listening
            .first()
            .map(|listening| listening.address.port())
        else {
            return Vec::new();
        };
        // Tests listen on 127.0.0.1 alone.
        if state.this_network_host.is_loopback() {
            return vec![format!("127.0.0.1:{port}")];
        }
        let mut found = Vec::new();
        if state.settings.switches.this_network {
            found.extend(
                addresses::this_network()
                    .into_iter()
                    .map(|address| format!("{address}:{port}")),
            );
        }
        if state.settings.switches.tailscale
            && let Some(address) = state.tailscale.address()
        {
            found.push(match address {
                std::net::IpAddr::V4(address) => format!("{address}:{port}"),
                std::net::IpAddr::V6(address) => format!("[{address}]:{port}"),
            });
        }
        found.dedup();
        found
    }

    /// The SHA-256 of this server's certificate, which targets pin.
    pub(crate) fn fingerprint(&self) -> Option<String> {
        self.identity().ok().map(|identity| identity.fingerprint)
    }
}
