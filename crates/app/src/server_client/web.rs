//! A browser's connection to a machine (design/network-access, "The browser"): a WebSocket to
//! the machine's address, over Cloud Relay with the signed-in account's short-lived access
//! (`relay_access.rs`), elsewhere with the device token it gave this browser when it paired,
//! kept in the page's storage (`web_storage.rs`). Pairing itself is [`pair`].

use agentz_client::routes::{Route, RouteKind};
use agentz_client::web::{Refused, WebBareConnection, WebConnection};
use agentz_client::{Connection, ProtocolMismatch};
use agentz_protocol::Request;
use agentz_protocol::bare::{BareResponse, BareResult, UpdateStep};
use agentz_protocol::network::{DeviceKind, NetworkHello};
use anyhow::{Context as _, Result, anyhow};
use futures::channel::mpsc;
use futures::future::{Fuse, LocalBoxFuture};
use futures::{FutureExt as _, select_biased};
use gpui::{AsyncApp, WeakEntity};
use ui::SharedString;

use super::connection::{Connected, Probe, ProbeNote};
use super::routes::ConnectionPlan;
use super::{MachineStatus, PING_TIMEOUT, ServerClient, ServerUpdate, VERSION};
use crate::web_storage::{self, DeviceToken};

/// A browser installs no server, so there's never one to install over.
pub(super) enum InstallOver {}

const PAIR_AGAIN: &str = "Remove it in Settings › Machines and add it again with a new code \
                          from `agentz-server pair` or its Settings › Sharing.";

/// Connects a browser's machines: over the route it paired at, with the token it was given.
pub(super) struct Connector;

impl Connector {
    pub(super) fn new(_: &mut AsyncApp) -> Self {
        Self
    }

    /// A browser installs nothing, so there's no progress to show.
    pub(super) fn show_upload_progress(&self, _: &WeakEntity<ServerClient>, _: &mut AsyncApp) {}

    /// Nothing once the client is gone.
    pub(super) async fn connect(
        &self,
        this: &WeakEntity<ServerClient>,
        _: &(),
        cx: &mut AsyncApp,
    ) -> Option<Result<Connected, MachineStatus>> {
        let plan = this
            .update(cx, |this, cx| this.connection_plan().with_relay_access(cx))
            .ok()?;
        let network: Vec<Route> = plan
            .routes
            .iter()
            .filter(|route| route.kind.is_network())
            .cloned()
            .collect();
        if network.is_empty() {
            return Some(Err(MachineStatus::Attention {
                error: "A browser reaches only the machines it's paired with.".into(),
                hint: Some(PAIR_AGAIN.into()),
            }));
        }
        // Each route in priority order (e.g. Tailscale first, then Cloud Relay): over the
        // relay with the account's access, elsewhere with the token it paired with there.
        let has_relay = network.iter().any(|route| route.kind == RouteKind::Relay);
        let candidates: Vec<(Route, Option<String>)> = network
            .into_iter()
            .filter_map(|route| {
                if route.kind == RouteKind::Relay {
                    return plan.relay_access.is_some().then_some((route, None));
                }
                let token = web_storage::token_for(&route.address)?;
                Some((route, Some(token.token)))
            })
            .collect();
        if candidates.is_empty() && has_relay {
            return Some(Err(MachineStatus::Attention {
                error: "Sign in to your agentZ account to reach it over Cloud Relay.".into(),
                hint: None,
            }));
        }
        if candidates.is_empty() {
            return Some(Err(MachineStatus::Attention {
                error: "This browser isn't paired with it.".into(),
                hint: Some(PAIR_AGAIN.into()),
            }));
        }
        let mut last_error = None;
        for (route, token) in candidates {
            let connected = match plan.websocket_hello(&route, token).await {
                Ok(hello) => {
                    agentz_client::web::connect(
                        &route.address,
                        hello,
                        VERSION.to_string(),
                        Some(web_storage::browser_name()),
                    )
                    .await
                }
                Err(error) => Err(error),
            };
            match connected {
                Ok(WebConnection {
                    connection, events, ..
                }) => {
                    return Some(Ok(Connected {
                        connection,
                        events,
                        // A browser never sees the binary installed there.
                        is_outdated: false,
                        route,
                        install_over: None,
                    }));
                }
                Err(error) => {
                    let failure = super::routes::RouteFailure {
                        reason: format!("{error:#}"),
                        needs_pairing: error.downcast_ref::<Refused>().is_some(),
                    };
                    this.update(cx, |this, cx| {
                        this.note_route(&route, false, None, Some(failure), cx)
                    })
                    .ok()?;
                    last_error = Some(error);
                }
            }
        }
        Some(Err(status_after(
            &last_error.unwrap_or_else(|| anyhow!("No network route connected.")),
        )))
    }

    /// Measures the round trip of the route in use with a ping. A browser tries no other
    /// route while connected: it connects only over the routes it's paired at.
    pub(super) fn probe(
        &self,
        _: &WeakEntity<ServerClient>,
        connection: &Connection,
        route: &Route,
        _: bool,
        cx: &mut AsyncApp,
    ) -> Fuse<LocalBoxFuture<'static, Probe>> {
        let started = web_time::Instant::now();
        let answer = connection.request(Request::Ping);
        let timeout = cx.background_executor().timer(PING_TIMEOUT);
        let route = route.clone();
        async move {
            let answered = select_biased! {
                answer = answer.fuse() => answer.is_ok(),
                _ = timeout.fuse() => false,
            };
            Probe {
                notes: vec![ProbeNote {
                    route,
                    answers: answered,
                    round_trip: answered.then(|| started.elapsed()),
                    failure: None,
                }],
                moved: None,
            }
        }
        .boxed_local()
        .fuse()
    }

    pub(super) fn install_over(
        &self,
        _: &WeakEntity<ServerClient>,
        install_over: InstallOver,
        _: &Connection,
        _: (),
        _: &mut AsyncApp,
    ) {
        match install_over {}
    }
}

fn status_after(error: &anyhow::Error) -> MachineStatus {
    let message = SharedString::from(format!("{error:#}"));
    if let Some(mismatch) = error
        .downcast_ref::<ProtocolMismatch>()
        .filter(|mismatch| mismatch.server_is_older())
    {
        MachineStatus::NeedsUpdate {
            server_version: mismatch.server_version.clone().into(),
        }
    } else if error.downcast_ref::<Refused>().is_some() {
        MachineStatus::Attention {
            error: message,
            hint: Some(PAIR_AGAIN.into()),
        }
    } else {
        MachineStatus::Reconnecting(message)
    }
}

/// Has a server too old to connect to hand off to the binary installed at its path, over a
/// bare connection of its own (round topic 9 A in `design/updates/`).
pub(super) async fn hand_off(
    plan: ConnectionPlan,
    stop_running_turns: bool,
) -> Result<ServerUpdate> {
    let mut connection = connect_bare(plan).await?;
    match connection.hand_off(stop_running_turns).await? {
        Ok(BareResponse::HandedOff | BareResponse::Restarting) => Ok(ServerUpdate::Started),
        Ok(BareResponse::TurnsRunning(threads)) => Ok(ServerUpdate::TurnsRunning(threads)),
        Ok(BareResponse::WouldRestart { turns, terminals }) => {
            Ok(ServerUpdate::WouldRestart { turns, terminals })
        }
        Ok(response) => Err(anyhow!("unexpected response: {response:?}")),
        Err(failure) => Err(failure.into()),
    }
}

/// Has the server download `version` itself, check it and hand off to it, over a bare
/// connection, so a server too old to connect to takes it too (`design/updates/` topic 7 A).
/// A browser has no copy of a server to send when it can't reach the release. Its steps go
/// to `steps`.
pub(super) async fn update_to(
    plan: ConnectionPlan,
    version: String,
    stop_running_turns: bool,
    steps: mpsc::UnboundedSender<UpdateStep>,
) -> Result<BareResult> {
    let mut connection = connect_bare(plan).await?;
    connection
        .update_to(Some(version), stop_running_turns, &mut |step| {
            steps.unbounded_send(step).ok();
        })
        .await
}

/// A bare connection over the first route this browser gets in at: the relay with the
/// account's access, or one it holds a token for.
async fn connect_bare(plan: ConnectionPlan) -> Result<WebBareConnection> {
    let (route, token) = plan
        .routes
        .iter()
        .filter(|route| route.kind.is_network())
        .find_map(|route| {
            if route.kind == RouteKind::Relay {
                return plan.relay_access.is_some().then_some((route, None));
            }
            let token = web_storage::token_for(&route.address)?;
            Some((route, Some(token.token)))
        })
        .context("this browser isn't paired with it")?;
    agentz_client::web::connect_bare(
        &route.address,
        plan.websocket_hello(route, token).await?,
        VERSION.to_string(),
        Some(web_storage::browser_name()),
    )
    .await
}

/// A machine this browser just paired with.
pub(crate) struct Paired {
    /// What the machine calls itself, for its label.
    pub hostname: String,
    /// The id its server reports, which matches it to what's found on the tailnet.
    pub machine_id: String,
}

/// Pairs with the machine at `address` by its code or link secret, and keeps the token it
/// gives for connecting from now on. Its server may be older than the page: it's paired all
/// the same, and then shows as needing an update.
pub(crate) async fn pair(address: String, code: String) -> Result<Paired> {
    let paired = agentz_client::web::pair(
        &address,
        NetworkHello::Pair {
            code,
            name: web_storage::browser_name(),
            kind: DeviceKind::Browser,
        },
        VERSION.to_string(),
        Some(web_storage::browser_name()),
    )
    .await?;
    let token = paired
        .token
        .context("the machine let this browser in without a token")?;
    web_storage::keep_token(
        &address,
        DeviceToken {
            device: paired.device.0,
            token,
            issued_at: chrono::Utc::now().timestamp(),
        },
    )?;
    Ok(Paired {
        hostname: paired.welcome.machine.hostname,
        machine_id: paired.welcome.machine.id,
    })
}
