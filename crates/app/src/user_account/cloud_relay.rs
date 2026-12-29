//! Cloud Relay turned on by itself (the user's decision of December 16, 2026): while the app
//! is signed in to an agentZ account, every machine it connects to whose relay is off, and
//! wasn't turned off in Settings › Sharing, gets it turned on, and its route is published to
//! the account, so browsers and other devices reach every machine with no setup, each with
//! the account's short-lived access. Once a connection: a relay that's on, connecting or
//! failing is left as it is, and the server answers an enable for the account it's linked to
//! with the link it has. A browser signed in without Remember me turns on nothing.

use std::collections::HashMap;
use std::time::Duration;

use agentz_protocol::network::{
    NetworkRequest, NetworkResponse, NetworkStatus, RelayLinkGrant, RelayPreparation, RelayState,
};
use anyhow::{Result, anyhow};
use gpui::{App, AppContext as _, Context, Entity, Global, Subscription, Task};

use super::UserAccountStore;
use crate::machines::{MachineId, Machines};
use crate::server_client::ServerClient;

/// The first wait after a failed attempt, doubled after each to [`MAX_RETRY_DELAY`].
const FIRST_RETRY_DELAY: Duration = Duration::from_secs(5);
const MAX_RETRY_DELAY: Duration = Duration::from_secs(5 * 60);

/// Links `client`'s machine to the signed-in account's Cloud Relay and publishes its route
/// to the account, as the switch and [`CloudRelays`] both do. `automatic` is the
/// app doing it by itself, which the server refuses where someone turned it off.
pub(crate) fn enable_cloud_relay(
    client: &Entity<ServerClient>,
    automatic: bool,
    cx: &mut App,
) -> Task<Result<RelayLinkGrant>> {
    let Some(account_store) = UserAccountStore::try_global(cx) else {
        return Task::ready(Err(anyhow!("Account service is not initialized.")));
    };
    let account = account_store.read(cx);
    let (Some((api, session_token)), Some(username)) = (account.relay_access(), account.username())
    else {
        return Task::ready(Err(anyhow!("Sign in to your agentZ account first.")));
    };
    // The machine the app is connected to, whatever it says later: the tunnel's credentials
    // are that machine's.
    let Some(machine_id) = client.read(cx).machine_id() else {
        return Task::ready(Err(anyhow!("The machine isn't connected.")));
    };
    let request = client.read(cx).network_request(
        NetworkRequest::PrepareRelay {
            base_url: api.base_url().to_string(),
            account_username: username.to_string(),
            automatic,
        },
        cx,
    );
    let client = client.clone();
    cx.spawn(async move |cx| {
        let grant = match request.await? {
            NetworkResponse::RelayPrepared(RelayPreparation::Linked(grant)) => grant,
            NetworkResponse::RelayPrepared(RelayPreparation::NeedsTunnel {
                link,
                name,
                port,
                apps,
            }) => {
                // Asked here: the session opens every machine of the account, so none gets it.
                let tunnel = api
                    .ensure_relay_tunnel(&session_token, &machine_id, &name, port, apps)
                    .await
                    .map_err(|error| format!("{error:#}"));
                let request = cx.update(|cx| {
                    client
                        .read(cx)
                        .network_request(NetworkRequest::LinkRelay { link, tunnel }, cx)
                });
                match request.await? {
                    NetworkResponse::RelayLinked(grant) => grant,
                    response => return Err(anyhow!("unexpected response: {response:?}")),
                }
            }
            response => return Err(anyhow!("unexpected response: {response:?}")),
        };
        cx.update(|cx| {
            account_store.update(cx, |store, cx| {
                store.publish_relay_machine(grant.clone(), cx)
            })
        });
        Ok(grant)
    })
}

/// Whether a machine's relay is one the app turns on by itself.
fn turns_on_by_itself(status: &NetworkStatus) -> bool {
    let relay = &status.relay;
    !relay.enabled && relay.state == RelayState::Off && !relay.turned_off_by_user
}

/// Turns Cloud Relay on for each machine connected while the app is signed in.
pub(crate) struct CloudRelays {
    /// The account it acts for (its base URL and username), while signed in.
    account: Option<(String, String)>,
    /// Each connected machine's attempt, this connection; a finished one stays, so it's
    /// tried once a connection.
    machines: HashMap<MachineId, Attempt>,
    _subscriptions: Vec<Subscription>,
}

struct Attempt {
    connection: u64,
    _task: Task<()>,
}

/// Holds it for as long as the app runs.
struct GlobalCloudRelays {
    _relays: Entity<CloudRelays>,
}

impl Global for GlobalCloudRelays {}

/// Starts it once the machines and the account are; without either, it does nothing.
pub(crate) fn init(cx: &mut App) {
    let (Some(machines), Some(account)) =
        (Machines::try_global(cx), UserAccountStore::try_global(cx))
    else {
        return;
    };
    let relays = cx.new(|cx: &mut Context<CloudRelays>| {
        let mut this = CloudRelays {
            account: None,
            machines: HashMap::new(),
            _subscriptions: vec![
                cx.observe(&machines, |this, _, cx| this.sync(cx)),
                cx.observe(&account, |this, _, cx| this.sync(cx)),
            ],
        };
        this.sync(cx);
        this
    });
    cx.set_global(GlobalCloudRelays { _relays: relays });
}

impl CloudRelays {
    fn sync(&mut self, cx: &mut Context<Self>) {
        let account = UserAccountStore::try_global(cx).and_then(|store| {
            let store = store.read(cx);
            // A browser that may be anyone's changes nothing of the account by itself.
            if store.is_read_only() {
                return None;
            }
            let username = store.username()?.to_string();
            Some((store.base_url().to_string(), username))
        });
        if account != self.account {
            // Signed in, out or as someone else: every machine is looked at again.
            self.machines.clear();
            self.account = account;
        }
        if self.account.is_none() {
            return;
        }
        let Some(machines) = Machines::try_global(cx) else {
            return;
        };
        let clients = machines.read(cx).clients().to_vec();
        let online: Vec<(MachineId, u64, Entity<ServerClient>)> = clients
            .into_iter()
            .filter(|client| client.read(cx).is_online())
            .map(|client| {
                let client_state = client.read(cx);
                (
                    client_state.machine(),
                    client_state.connection_number(),
                    client,
                )
            })
            .collect();
        self.machines.retain(|machine, attempt| {
            online.iter().any(|(online_machine, connection, _)| {
                online_machine == machine && *connection == attempt.connection
            })
        });
        for (machine, connection, client) in online {
            if self.machines.contains_key(&machine) {
                continue;
            }
            let task = Self::attempt(client, cx);
            self.machines.insert(
                machine,
                Attempt {
                    connection,
                    _task: task,
                },
            );
        }
    }

    /// Asks the machine how its relay is, and turns it on if it's off and wasn't turned off;
    /// tries again, with longer waits, while that fails. Asked again before each try, so a
    /// relay another app turned on meanwhile is left alone. Dropping the task (the machine
    /// went, or the account changed) stops it.
    fn attempt(client: Entity<ServerClient>, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |_, cx| {
            let mut delay = FIRST_RETRY_DELAY;
            // The first look shares what the connection asked as it opened; later ones ask
            // again, as another app may have turned it on meanwhile.
            let mut status_this_connection = Some(
                cx.update(|cx| client.update(cx, |client, _| client.status_this_connection())),
            );
            loop {
                let status = match status_this_connection.take() {
                    Some(status) => match status.await {
                        Some(status) => Ok(NetworkResponse::Status(status)),
                        None => Err(anyhow!("the machine didn't say how its network is")),
                    },
                    None => {
                        cx.update(|cx| client.read(cx).network_request(NetworkRequest::Status, cx))
                            .await
                    }
                };
                let outcome = match status {
                    Ok(NetworkResponse::Status(status)) if !turns_on_by_itself(&status) => {
                        return;
                    }
                    Ok(NetworkResponse::Status(_)) => {
                        let enable = cx.update(|cx| enable_cloud_relay(&client, true, cx));
                        enable.await.map(|_| ())
                    }
                    Ok(response) => Err(anyhow!("unexpected response: {response:?}")),
                    Err(error) => Err(error),
                };
                match outcome {
                    Ok(()) => return,
                    Err(error) => {
                        let label = cx.update(|cx| client.read(cx).label().clone());
                        log::warn!("turning Cloud Relay on for {label} failed: {error:#}");
                    }
                }
                cx.background_executor().timer(delay).await;
                delay = (delay * 2).min(MAX_RETRY_DELAY);
            }
        })
    }
}

#[cfg(test)]
mod tests;
