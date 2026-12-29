//! The agentZ servers on this machine's tailnet that serve browsers, for a browser connected
//! here (decision 13 B): a browser can't run `tailscale status`, but its machines can. Each
//! online peer is asked who it is at its `tailscale serve` name, as a browser would reach it
//! (`wss://<name>/connect` from agent.1lc.uz's origin), so only servers a browser can pair
//! with are listed, by the name it pairs at (decisions 11 D and 12 A): never an address on
//! this network.

use std::time::Duration;

use agentz_client::network_ws::identify;
use agentz_protocol::network::BrowserServer;

use super::Network;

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
