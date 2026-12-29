//! A browser's connection to a machine (design/network-access, "The browser"): a WebSocket to
//! the machine's address, over Cloud Relay with the signed-in account's short-lived access
//! (`relay_access.rs`), elsewhere with the device token it gave this browser when it paired,
//! kept in the page's storage (`web_storage.rs`). Pairing itself is [`pair`].

use agentz_client::Connection;
use agentz_client::routes::{Route, RouteKind};
use agentz_client::web::{Refused, WebBareConnection, WebConnection};
use agentz_protocol::Request;
use agentz_protocol::bare::{BareResponse, BareResult, UpdateStep};
use agentz_protocol::network::{DeviceKind, NetworkHello};
use anyhow::{Context as _, Result, anyhow};
use futures::channel::mpsc;
use futures::future::{Fuse, LocalBoxFuture};
use futures::{FutureExt as _, select_biased};
use gpui::{AsyncApp, WeakEntity};
use ui::SharedString;

use super::browser_routes::{Usable, check_note, probe_steps, usable_routes};
use super::connection::{Connected, Probe, ProbeDepth, ProbeNote};
use super::first_flight::FirstRequests;
use super::routes::{ConnectionPlan, RouteFailure};
use super::{MachineStatus, PING_TIMEOUT, ServerClient, ServerUpdate, VERSION};
use crate::web_storage::{self, DeviceToken};

/// A browser installs no server, so there's never one to install over.
pub(super) enum InstallOver {}

const PAIR_AGAIN: &str = "Remove it in Settings › Machines and add it again with a new code \
                          from `agentz-server pair` or its Settings › Sharing.";

/// Connects a browser's machines: over the routes it can get in at, moving up as the app does.
pub(super) struct Connector;

impl Connector {
    pub(super) fn new(_: &mut AsyncApp) -> Self {
        Self
    }

    /// A browser installs nothing, so there's no progress to show.
    pub(super) fn show_upload_progress(&self, _: &WeakEntity<ServerClient>, _: &mut AsyncApp) {}

    /// Nothing once the client is gone. Tries the routes this browser can get in at (the
    /// relay with the account's access, elsewhere with the token it paired with there) in
    /// order, the one last used starting at once beside those above it
    /// (`agentz_client::routes::connect_first`).
    pub(super) async fn connect(
        &self,
        this: &WeakEntity<ServerClient>,
        _: &(),
        cx: &mut AsyncApp,
    ) -> Option<Result<Connected, MachineStatus>> {
        let (plan, first) = this
            .update(cx, |this, cx| {
                (
                    this.plan_for_attempt().with_relay_access(cx),
                    this.first_requests(cx),
                )
            })
            .ok()?;
        let first_route = plan.first.and_then(|index| plan.routes.get(index).cloned());
        let has_network = plan.routes.iter().any(|route| route.kind.is_network());
        if !has_network {
            return Some(Err(MachineStatus::Attention {
                error: "A browser reaches only the machines it's paired with.".into(),
                hint: Some(PAIR_AGAIN.into()),
            }));
        }
        let has_relay = plan
            .routes
            .iter()
            .any(|route| route.kind == RouteKind::Relay);
        let usable = usable(&plan);
        if usable.is_empty() && has_relay {
            return Some(Err(MachineStatus::Attention {
                error: "Sign in to your agentZ account to reach it over Cloud Relay.".into(),
                hint: None,
            }));
        }
        if usable.is_empty() {
            return Some(Err(MachineStatus::Attention {
                error: "This browser isn't paired with it.".into(),
                hint: Some(PAIR_AGAIN.into()),
            }));
        }
        let routes: Vec<Route> = usable.iter().map(|usable| usable.route.clone()).collect();
        let first_index =
            first_route.and_then(|first| routes.iter().position(|route| *route == first));
        let executor = cx.background_executor().clone();
        let attempt = agentz_client::routes::connect_first(
            &routes,
            first_index,
            |index, _| connect_over(&plan, &usable[index], first.requests()),
            |duration| executor.timer(duration),
        )
        .await;
        for (index, error) in &attempt.failures {
            this.update(cx, |this, cx| {
                this.note_route(&routes[*index], false, None, Some(failure_of(error)), cx)
            })
            .ok()?;
        }
        match attempt.connected {
            Some((index, web)) => Some(Ok(connected(web, routes[index].clone(), &first))),
            None => Some(Err(status_after(
                attempt
                    .error()
                    .unwrap_or(&anyhow!("No network route connected.")),
            ))),
        }
    }

    /// Measures the round trip of the route in use with a ping, and meanwhile tries the
    /// routes above it this browser can get in at: the first that connects is moved to, as
    /// the app moves up. At [`ProbeDepth::Full`] (Check Now), the routes below it are checked
    /// too, each with a connection and a ping, and left. Over the relay, the account's
    /// credential is reused while it has a while left (`relay_access.rs`).
    pub(super) fn probe(
        &self,
        this: &WeakEntity<ServerClient>,
        connection: &Connection,
        route: &Route,
        depth: ProbeDepth,
        cx: &mut AsyncApp,
    ) -> Fuse<LocalBoxFuture<'static, Probe>> {
        let ping = ping_note(connection, route.clone(), cx);
        let tries = this
            .update(cx, |this, cx| {
                (
                    this.connection_plan().with_relay_access(cx),
                    this.first_requests(cx),
                )
            })
            .ok();
        let executor = cx.background_executor().clone();
        let in_use = route.clone();
        let tried = async move {
            let Some((plan, first)) = tries else {
                return (None, Vec::new());
            };
            let usable = usable(&plan);
            let steps = probe_steps(&usable, &in_use, depth == ProbeDepth::Full);
            let routes: Vec<Route> = usable.iter().map(|usable| usable.route.clone()).collect();
            let attempt = agentz_client::routes::move_up(
                &routes,
                steps.above,
                |index, _| connect_over(&plan, &usable[index], first.requests()),
                |duration| executor.timer(duration),
            )
            .await;
            let mut notes: Vec<ProbeNote> = attempt
                .failures
                .iter()
                .map(|(index, error)| check_note(routes[*index].clone(), Err(failure_of(error))))
                .collect();
            for index in steps.checked {
                let checked = check_route(&plan, &usable[index], &executor).await;
                notes.push(check_note(routes[index].clone(), checked));
            }
            let moved = attempt
                .connected
                .map(|(index, web)| connected(web, routes[index].clone(), &first));
            (moved, notes)
        };
        async move {
            let (ping, (moved, more_notes)) = futures::join!(ping, tried);
            let mut notes = vec![ping];
            notes.extend(more_notes);
            Probe { notes, moved }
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

/// The routes in `plan` this browser can get in at.
fn usable(plan: &ConnectionPlan) -> Vec<Usable> {
    usable_routes(&plan.routes, plan.relay_access.is_some(), |address| {
        web_storage::token_for(address).map(|token| token.token)
    })
}

/// Connects over a route this browser can get in at, asking for `first_requests` as it opens.
async fn connect_over(
    plan: &ConnectionPlan,
    usable: &Usable,
    first_requests: Vec<Request>,
) -> Result<WebConnection> {
    agentz_client::connect_asking_first(first_requests, |first_requests| {
        agentz_client::web::connect(
            &usable.route.address,
            plan.machine_id.as_deref(),
            plan.websocket_hello(&usable.route, usable.token.clone()),
            VERSION.to_string(),
            Some(web_storage::browser_name()),
            first_requests,
        )
    })
    .await
}

fn connected(web: WebConnection, route: Route, first: &FirstRequests) -> Connected {
    let WebConnection {
        connection,
        events,
        first_responses,
        ..
    } = web;
    Connected {
        connection,
        events,
        // A browser never sees the binary installed there.
        is_outdated: false,
        route,
        install_over: None,
        first: first.answers(first_responses),
    }
}

fn failure_of(error: &anyhow::Error) -> RouteFailure {
    RouteFailure {
        reason: format!("{error:#}"),
        needs_pairing: error.downcast_ref::<Refused>().is_some(),
    }
}

/// The route in use's round trip, by a ping over it.
fn ping_note(
    connection: &Connection,
    route: Route,
    cx: &mut AsyncApp,
) -> impl std::future::Future<Output = ProbeNote> + 'static {
    let started = web_time::Instant::now();
    let answer = connection.request(Request::Ping);
    let timeout = cx.background_executor().timer(PING_TIMEOUT);
    async move {
        let answered = select_biased! {
            answer = answer.fuse() => answer.is_ok(),
            _ = timeout.fuse() => false,
        };
        let checked = if answered {
            Ok(started.elapsed())
        } else {
            Err(RouteFailure {
                reason: format!(
                    "didn't answer a ping within {} seconds",
                    PING_TIMEOUT.as_secs()
                ),
                needs_pairing: false,
            })
        };
        check_note(route, checked)
    }
}

/// Connects over a route below the one in use and pings it, for its round trip, then leaves.
async fn check_route(
    plan: &ConnectionPlan,
    usable: &Usable,
    executor: &gpui::BackgroundExecutor,
) -> Result<std::time::Duration, RouteFailure> {
    let deadline = usable.route.kind.deadline().unwrap_or(PING_TIMEOUT);
    let connecting = connect_over(plan, usable, Vec::new());
    let web = select_biased! {
        connected = connecting.fuse() => connected.map_err(|error| failure_of(&error))?,
        _ = executor.timer(deadline).fuse() => {
            return Err(RouteFailure {
                reason: format!("didn't answer within {} seconds", deadline.as_secs()),
                needs_pairing: false,
            });
        }
    };
    let WebConnection {
        connection,
        mut events,
        ..
    } = web;
    let started = web_time::Instant::now();
    let answer = connection.request(Request::Ping);
    // Its answer comes in with the events.
    let draining = async move {
        while events.next().await.is_some() {}
        std::future::pending::<()>().await
    };
    let answered = select_biased! {
        answer = answer.fuse() => answer.is_ok(),
        () = draining.fuse() => false,
        _ = executor.timer(PING_TIMEOUT).fuse() => false,
    };
    let round_trip = started.elapsed();
    connection.close();
    if answered {
        Ok(round_trip)
    } else {
        Err(RouteFailure {
            reason: format!(
                "didn't answer a ping within {} seconds",
                PING_TIMEOUT.as_secs()
            ),
            needs_pairing: false,
        })
    }
}

fn status_after(error: &anyhow::Error) -> MachineStatus {
    let message = SharedString::from(format!("{error:#}"));
    if let Some(mismatch) =
        agentz_client::protocol_mismatch(error).filter(|mismatch| mismatch.server_is_older())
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
    let Usable { route, token } = usable(&plan)
        .into_iter()
        .next()
        .context("this browser isn't paired with it")?;
    agentz_client::web::connect_bare(
        &route.address,
        plan.websocket_hello(&route, token).await?,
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
