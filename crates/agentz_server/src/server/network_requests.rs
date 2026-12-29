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
            NetworkRequest::CreatePairing {
                browsers,
                tailscale,
            } => network
                .create_pairing(browsers, tailscale)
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
            NetworkRequest::GrantExit { machine_id, name } => network
                .grant_exit(&machine_id, &name)
                .map(|grant| Response::Network(NetworkResponse::ExitGrant(grant))),
            NetworkRequest::RevokeExit(machine_id) => {
                network.revoke_exit(&machine_id).map(|()| Response::Ok)
            }
            NetworkRequest::PrepareRelay {
                base_url,
                account_username,
                automatic,
            } => {
                self.spawn_then(
                    async move {
                        network
                            .prepare_relay(base_url, account_username, automatic)
                            .await
                    },
                    move |server, outcome| {
                        let response = outcome.map(|prepared| {
                            Response::Network(NetworkResponse::RelayPrepared(prepared))
                        });
                        server.respond(client, id, response);
                    },
                );
                return;
            }
            NetworkRequest::LinkRelay { link, tunnel } => network
                .link_relay(link, tunnel)
                .map(|grant| Response::Network(NetworkResponse::RelayLinked(grant))),
            NetworkRequest::RenewAccess(credential) => network
                .renew_access(client, &credential)
                .map(|()| Response::Ok),
            NetworkRequest::DisableRelay => {
                self.spawn_then(
                    async move { network.disable_relay().await },
                    move |server, outcome| {
                        let response = outcome.map(|()| Response::Ok);
                        server.respond(client, id, response);
                    },
                );
                return;
            }
        };
        self.respond(client, id, result);
    }

    /// Sends the clients showing Settings › Sharing what changed there, and every client
    /// whether the Agent HTTPS exit listens, for other machines' Network exit.
    pub(super) fn send_network_changes(&mut self) {
        let exit_listens = self.network.exit_listens();
        if exit_listens != self.https_exit_sent {
            self.https_exit_sent = exit_listens;
            self.broadcast(Event::HttpsExit(exit_listens));
        }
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
