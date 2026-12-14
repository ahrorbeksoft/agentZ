//! Settings › Sharing's Cloud Relay row: toggles the machine's managed Cloudflare Tunnel via
//! `agent.1lc.uz` and publishes its relay route + device token to the user's E2E vault.

use agentz_protocol::network::{NetworkRequest, NetworkResponse, NetworkStatus, RelayState};
use gpui::{AnyElement, Context, Entity};
use ui::{Switch, ToggleState, prelude::*};

use super::super::SettingsPage;
use super::super::rows::render_row_with_status;
use crate::server_client::ServerClient;
use crate::user_account::UserAccountStore;

impl SettingsPage {
    pub(super) fn render_cloud_relay_row(
        &self,
        client: &Entity<ServerClient>,
        status: &NetworkStatus,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let relay = &status.relay;
        let account_signed_in =
            UserAccountStore::try_global(cx).is_some_and(|store| store.read(cx).is_signed_in());

        let (description, badge): (String, Option<(SharedString, Color)>) = match relay.state {
            RelayState::Connected => {
                let host = relay.hostname.as_deref().unwrap_or("agent.1lc.uz");
                let account = relay
                    .account
                    .as_deref()
                    .map(|u| format!(" (@{u})"))
                    .unwrap_or_default();
                (
                    format!("Reachable from anywhere via {host}{account} without Tailscale."),
                    Some(("Connected".into(), Color::Success)),
                )
            }
            RelayState::Connecting => {
                let desc = match &relay.hostname {
                    Some(host) => format!("Starting Cloudflare Tunnel for {host}…"),
                    None => "Provisioning Cloudflare Tunnel on agent.1lc.uz…".to_string(),
                };
                let note = relay
                    .error
                    .clone()
                    .unwrap_or_else(|| "Connecting…".to_string());
                (desc, Some((note.into(), Color::Muted)))
            }
            RelayState::Error => (
                "Cloud Relay couldn't stay connected.".to_string(),
                relay
                    .error
                    .clone()
                    .map(|err| (SharedString::from(err), Color::Error)),
            ),
            RelayState::Off => {
                if account_signed_in {
                    (
                        "Connect to this machine from anywhere via agent.1lc.uz without Tailscale or port forwarding.".to_string(),
                        None,
                    )
                } else {
                    (
                        "Sign in to your agentZ account to connect from anywhere without Tailscale.".to_string(),
                        None,
                    )
                }
            }
        };

        let enabled = relay.enabled;
        let hostname = relay.hostname.clone();
        let machine_id = client.read(cx).machine_id();
        let toggle_client = client.clone();
        let toggle = Switch::new(
            "sharing-cloud-relay",
            if enabled {
                ToggleState::Selected
            } else {
                ToggleState::Unselected
            },
        )
        .disabled(!enabled && !account_signed_in)
        .on_click(cx.listener(move |this, next, _, cx| {
            let turn_on = *next == ToggleState::Selected;
            this.toggle_cloud_relay(
                toggle_client.clone(),
                turn_on,
                machine_id.clone(),
                hostname.clone(),
                cx,
            );
        }));

        render_row_with_status(
            "Cloud Relay",
            description,
            badge,
            toggle.into_any_element(),
            cx,
        )
    }

    fn toggle_cloud_relay(
        &mut self,
        client: Entity<ServerClient>,
        turn_on: bool,
        machine_id: Option<String>,
        hostname: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.sharing_page.error = None;
        if turn_on {
            let Some(account_store) = UserAccountStore::try_global(cx) else {
                self.sharing_page.error = Some("Account service is not initialized.".into());
                cx.notify();
                return;
            };
            let Some((base_url, session_token, account_username)) =
                account_store.read(cx).session_credentials()
            else {
                self.sharing_page.error = Some("Sign in to your agentZ account first.".into());
                cx.notify();
                return;
            };
            let request = client.read(cx).network_request(
                NetworkRequest::EnableRelay {
                    base_url,
                    session_token,
                    account_username,
                },
                cx,
            );
            cx.spawn(async move |this, cx| {
                let result = request.await;
                let _ = this.update(cx, |this, cx| {
                    match result {
                        Ok(NetworkResponse::RelayLinked(grant)) => {
                            account_store.update(cx, |store, cx| {
                                store.publish_relay_machine(grant, cx);
                            });
                        }
                        Ok(_) => {}
                        Err(error) => {
                            this.sharing_page.error = Some(format!("{error:#}").into());
                        }
                    }
                    cx.notify();
                });
            })
            .detach();
        } else {
            let account_store = UserAccountStore::try_global(cx);
            let request = client
                .read(cx)
                .network_request(NetworkRequest::DisableRelay, cx);
            cx.spawn(async move |this, cx| {
                let result = request.await;
                let _ = this.update(cx, |this, cx| {
                    match result {
                        Ok(_) => {
                            if let (Some(account_store), Some(machine_id)) =
                                (account_store, machine_id)
                            {
                                account_store.update(cx, |store, cx| {
                                    store.remove_relay_hostname(
                                        &machine_id,
                                        hostname.as_deref(),
                                        cx,
                                    );
                                });
                            }
                        }
                        Err(error) => {
                            this.sharing_page.error = Some(format!("{error:#}").into());
                        }
                    }
                    cx.notify();
                });
            })
            .detach();
        }
        cx.notify();
    }
}
