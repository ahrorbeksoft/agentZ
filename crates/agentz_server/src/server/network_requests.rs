//! [`Request::Network`]: Settings › Sharing's switches, pairing and devices, and tokens for
//! apps asking over SSH, each answered from [`crate::network`].

use agentz_protocol::network::{NetworkRequest, NetworkResponse};
use agentz_protocol::{Event, Response, ServerMessage};
use anyhow::Result;

use super::{ClientId, Server};
// Only the docs link to it.
#[cfg(doc)]
use agentz_protocol::Request;

impl Server {
    pub(super) fn network_request(&mut self, client: ClientId, id: u64, request: NetworkRequest) {
        let network = self.network.clone();
        let result: Result<Response> = match request {
            NetworkRequest::Status => {
                Ok(Response::Network(NetworkResponse::Status(network.status())))
            }
            NetworkRequest::Watch(watches) => {
                network.watch(client, watches);
                if watches {
                    let status = network.status();
                    self.send(client, ServerMessage::Event(Event::Network(status)));
                }
                Ok(Response::Ok)
            }
            NetworkRequest::Set(settings) => match network.set_settings(settings) {
                // Answered once the listener has started or stopped, with how that went.
                Ok(()) => {
                    self.spawn_then(
                        async move {
                            network.refresh_tailscale().await;
                            network.apply(false).await
                        },
                        move |server, ()| {
                            let status = server.network.status();
                            server.respond(
                                client,
                                id,
                                Ok(Response::Network(NetworkResponse::Status(status))),
                            );
                        },
                    );
                    return;
                }
                Err(error) => Err(error),
            },
            NetworkRequest::BrowserServers => {
                self.spawn_then(
                    async move { network.browser_servers().await },
                    move |server, servers| {
                        server.respond(
                            client,
                            id,
                            Ok(Response::Network(NetworkResponse::BrowserServers(servers))),
                        );
                    },
                );
                return;
            }
            NetworkRequest::CreatePairing { browsers } => network
                .create_pairing(browsers)
                .map(|offer| Response::Network(NetworkResponse::Pairing(offer))),
            NetworkRequest::WaitForPairing(offer) => {
                match network.wait_for_pairing(offer, client, id) {
                    Ok(()) => return,
                    Err(error) => Err(error),
                }
            }
            NetworkRequest::CancelPairing(offer) => {
                network.cancel_pairing(offer);
                Ok(Response::Ok)
            }
            NetworkRequest::Revoke(device) => network.revoke(&device).map(|()| Response::Ok),
            NetworkRequest::IssueDeviceToken { name, current } => network
                .issue_token(&name, current.as_deref())
                .map(|grant| Response::Network(NetworkResponse::Granted(grant))),
        };
        self.respond(client, id, result);
    }

    /// Sends the clients showing Settings › Sharing what changed there.
    pub(super) fn send_network_changes(&mut self) {
        if let Some((watchers, status)) = self.network.take_changes() {
            for client in watchers {
                self.send(client, ServerMessage::Event(Event::Network(status.clone())));
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn network_for_test(&self) -> &crate::network::Network {
        &self.network
    }
}
