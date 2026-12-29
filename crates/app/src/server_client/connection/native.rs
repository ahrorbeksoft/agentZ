//! Reaching a machine natively: this Mac's socket (starting its server), the network
//! listener with the machine's token, or SSH, over its routes in order, and probing the
//! routes above the one in use while connected.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use agentz_client::Connection;
use agentz_client::network::Credential;
use agentz_client::routes::{Route, RouteKind};
use agentz_client::ssh::{Ssh, SshError, UploadProgress};
use agentz_protocol::network::DeviceGrant;
use agentz_protocol::{ClientKind, Request};
use anyhow::{Context as _, Result};
use futures::channel::mpsc;
use futures::future::{Fuse, LocalBoxFuture};
use futures::{FutureExt as _, StreamExt as _};
use gpui::{AsyncApp, WeakEntity};
use http_client::HttpClient;
use ui::SharedString;
use util::ResultExt as _;

use crate::machines::LOCAL_MACHINE_IN_SENTENCE;

use super::super::first_flight::FirstRequests;
use super::super::network::{keep_token, load_tokens};
use super::super::routes::{ConnectionPlan, RouteFailure};
use super::super::server_binary::{remote_server_binary, server_binary};
use super::super::{MachineStatus, PING_TIMEOUT, ServerClient, VERSION};
use super::{Connected, Probe, ProbeDepth, ProbeNote};

/// A network route this Mac has no token for: Pair fixes it (`design/connections` 10 B).
#[derive(Debug)]
struct NotPaired;

impl std::fmt::Display for NotPaired {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "{LOCAL_MACHINE_IN_SENTENCE} isn't paired with it"
        )
    }
}

impl std::error::Error for NotPaired {}

/// What a route's line says of an error: the error itself, as the log has it.
pub(in crate::server_client) fn failure_of(error: &anyhow::Error) -> RouteFailure {
    RouteFailure {
        reason: format!("{error:#}"),
        needs_pairing: error.chain().any(|cause| cause.is::<NotPaired>()),
    }
}

/// How long checking SSH below the route in use may take (Check Now).
const SSH_CHECK_TIMEOUT: Duration = Duration::from_secs(15);

/// Where a network route's server is installed: its machine's SSH.
pub(in crate::server_client) type InstallOver = Ssh;

/// What connecting natively needs: the runtime the sockets run on, and the HTTP client a
/// machine's server is downloaded with.
pub(in crate::server_client) struct Connector {
    runtime: tokio::runtime::Handle,
    http_client: Arc<dyn HttpClient>,
}

impl Connector {
    pub(in crate::server_client) fn new(cx: &mut AsyncApp) -> Self {
        Self {
            runtime: reqwest_client::runtime().handle().clone(),
            http_client: cx.update(|cx| cx.http_client()),
        }
    }

    /// Where installing the server reports its progress, shown on the machine meanwhile.
    pub(in crate::server_client) fn show_upload_progress(
        &self,
        this: &WeakEntity<ServerClient>,
        cx: &mut AsyncApp,
    ) -> mpsc::UnboundedSender<UploadProgress> {
        let (upload_progress, mut upload_updates) = mpsc::unbounded();
        let shows_progress = this.clone();
        cx.spawn(async move |cx| {
            while let Some(update) = upload_updates.next().await {
                let shown = shows_progress.update(cx, |this, cx| {
                    this.upload_progress = Some(update);
                    // It answered: how far this is shows in place of why it didn't before.
                    if std::mem::take(&mut this.is_trying) {
                        this.status = MachineStatus::Connecting;
                    }
                    cx.notify();
                });
                if shown.is_err() {
                    break;
                }
            }
        })
        .detach();
        upload_progress
    }

    /// Tries the machine's routes in order; nothing once the client is gone.
    pub(in crate::server_client) async fn connect(
        &self,
        this: &WeakEntity<ServerClient>,
        upload_progress: &mpsc::UnboundedSender<UploadProgress>,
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
        let routes = plan.routes.clone();
        let http_client = self.http_client.clone();
        let upload_progress = upload_progress.clone();
        let attempt = self
            .runtime
            .spawn(async move {
                let plan = with_token(plan);
                agentz_client::routes::connect_first(
                    &plan.routes,
                    plan.first,
                    |_, route| {
                        connect_route(
                            plan.clone(),
                            route.clone(),
                            http_client.clone(),
                            upload_progress.clone(),
                            first.clone(),
                        )
                    },
                    tokio::time::sleep,
                )
                .await
            })
            .await;
        Some(match attempt {
            Ok(attempt) => {
                let newer_server = newer_server(attempt.error());
                this.update(cx, |this, cx| {
                    this.newer_server = newer_server;
                    for (index, error) in &attempt.failures {
                        log::info!(
                            "{} over {}: {error:#}",
                            this.label,
                            routes[*index].kind.label()
                        );
                        this.note_route(&routes[*index], false, None, Some(failure_of(error)), cx);
                    }
                })
                .ok()?;
                match attempt.connected {
                    Some((_, connected)) => Ok(connected),
                    None => Err(failure_status(attempt.error())),
                }
            }
            Err(error) => Err(MachineStatus::Reconnecting(
                format!("the connection task ended: {error}").into(),
            )),
        })
    }

    pub(in crate::server_client) fn probe(
        &self,
        this: &WeakEntity<ServerClient>,
        connection: &Connection,
        in_use: &Route,
        depth: ProbeDepth,
        cx: &mut AsyncApp,
    ) -> Fuse<LocalBoxFuture<'static, Probe>> {
        start_probe(
            this,
            &self.runtime,
            connection,
            in_use,
            &self.http_client,
            depth,
            cx,
        )
    }

    pub(in crate::server_client) fn install_over(
        &self,
        this: &WeakEntity<ServerClient>,
        ssh: Ssh,
        connection: &Connection,
        upload_progress: mpsc::UnboundedSender<UploadProgress>,
        cx: &mut AsyncApp,
    ) {
        install_over_ssh(
            this,
            &self.runtime,
            ssh,
            connection,
            &self.http_client,
            upload_progress,
            cx,
        );
    }
}

/// The plan with the token kept for its machine, read from its file.
pub(in crate::server_client) fn with_token(mut plan: ConnectionPlan) -> ConnectionPlan {
    if let Some(machine_id) = &plan.machine_id
        && plan.routes.iter().any(|route| route.kind.is_network())
    {
        plan.token = load_tokens()
            .map_err(|error| log::error!("{error:#}"))
            .ok()
            .and_then(|mut tokens| tokens.remove(machine_id));
    }
    plan
}

/// The version of a server that refused this app for speaking a newer protocol.
fn newer_server(error: Option<&anyhow::Error>) -> Option<String> {
    agentz_client::protocol_mismatch(error?)
        .filter(|mismatch| !mismatch.server_is_older())
        .map(|mismatch| mismatch.server_version.clone())
}

/// How the machine stands when no route connected, by [`Attempt::error`]: SSH's sorts itself
/// as herdr's does.
///
/// [`Attempt::error`]: agentz_client::routes::Attempt::error
fn failure_status(error: Option<&anyhow::Error>) -> MachineStatus {
    let Some(error) = error else {
        return MachineStatus::Reconnecting(
            "it wasn't found on this network or the tailnet".into(),
        );
    };
    let ssh = error.downcast_ref::<SshError>();
    let mismatch =
        agentz_client::protocol_mismatch(error).filter(|mismatch| mismatch.server_is_older());
    if let Some(mismatch) = mismatch {
        MachineStatus::NeedsUpdate {
            server_version: mismatch.server_version.clone().into(),
        }
    } else if let Some(ssh) = ssh.filter(|ssh| ssh.needs_attention) {
        MachineStatus::Attention {
            error: ssh.message.clone().into(),
            hint: ssh.hint.clone().map(SharedString::from),
        }
    } else {
        MachineStatus::Reconnecting(format!("{error:#}").into())
    }
}

/// Connects over one route, asking for `first` as it opens. Call it on the runtime.
async fn connect_route(
    plan: ConnectionPlan,
    route: Route,
    http_client: Arc<dyn HttpClient>,
    upload_progress: mpsc::UnboundedSender<UploadProgress>,
    first: FirstRequests,
) -> Result<Connected> {
    let runtime = tokio::runtime::Handle::current();
    let first_requests = first.requests();
    match route.kind {
        RouteKind::Local => {
            let started = connect_local(&runtime, first_requests)
                .await
                .map_err(|error| {
                    anyhow::Error::new(SshError {
                        message: format!("{error:#}"),
                        needs_attention: false,
                        hint: None,
                        protocol_mismatch: error
                            .downcast_ref::<agentz_client::ProtocolMismatch>()
                            .cloned(),
                    })
                })?;
            let is_outdated = local_server_is_outdated(&started.connection);
            Ok(Connected {
                connection: started.connection,
                events: started.events,
                is_outdated,
                route,
                install_over: None,
                first: first.answers(started.first_responses),
            })
        }
        RouteKind::Ssh => {
            let ssh = Ssh::new(&route.address)?;
            let connected = agentz_client::ssh::connect(
                &ssh,
                VERSION,
                move |platform| remote_server_binary(http_client, platform),
                ClientKind::App,
                move |update| {
                    upload_progress.unbounded_send(update).ok();
                },
                first_requests,
            )
            .await
            .map_err(anyhow::Error::new)?;
            let is_outdated = connected.is_outdated
                && !releases::is_newer(&connected.connection.welcome().server_version, VERSION);
            Ok(Connected {
                connection: connected.connection,
                events: connected.events,
                is_outdated,
                route,
                install_over: None,
                first: first.answers(connected.first_responses),
            })
        }
        RouteKind::ThisNetwork | RouteKind::Tailscale | RouteKind::Relay => {
            let connected =
                agentz_client::connect_asking_first(first_requests, async |first_requests| {
                    if route.is_websocket() {
                        connect_relay(&runtime, &plan, &route, first_requests).await
                    } else {
                        connect_network(&runtime, &plan, &route, first_requests).await
                    }
                })
                .await?;
            let install_over = plan
                .routes
                .iter()
                .find(|route| route.kind == RouteKind::Ssh)
                .and_then(|route| Ssh::new(&route.address).log_err());
            Ok(Connected {
                connection: connected.connection,
                events: connected.events,
                // Told once its server is installed over SSH, where there's SSH.
                is_outdated: false,
                route,
                install_over,
                first: first.answers(connected.first_responses),
            })
        }
    }
}

/// A WebSocket route: Cloud Relay's (`wss://t-<id>.1lc.uz/connect`), let in with the
/// account's short-lived access, or a `tailscale serve` name's, with the device token kept for
/// the machine. Its certificate is checked against the system's roots, not pinned.
async fn connect_relay(
    runtime: &tokio::runtime::Handle,
    plan: &ConnectionPlan,
    route: &Route,
    first_requests: Vec<Request>,
) -> Result<agentz_client::network::NetworkConnection> {
    let machine_id = plan
        .machine_id
        .as_deref()
        .context("it hasn't been connected to before")?;
    let token = plan.token.as_ref().map(|kept| kept.token.clone());
    if route.kind != RouteKind::Relay && token.is_none() {
        return Err(anyhow::Error::new(NotPaired));
    }
    agentz_client::network_ws::connect_relay(
        runtime,
        &route.address,
        machine_id,
        plan.websocket_hello(route, token),
        ClientKind::App,
        VERSION.to_string(),
        first_requests,
    )
    .await
}

/// A network route, with the token kept for the machine; over Tailscale without one, as this
/// Mac's Tailscale user, which keeps the token it's given.
async fn connect_network(
    runtime: &tokio::runtime::Handle,
    plan: &ConnectionPlan,
    route: &Route,
    first_requests: Vec<Request>,
) -> Result<agentz_client::network::NetworkConnection> {
    let machine_id = plan
        .machine_id
        .as_deref()
        .context("it hasn't been connected to before")?;
    let fingerprint = plan
        .fingerprint(route)
        .context("its certificate isn't known yet")?;
    let credential = match (&plan.token, route.kind) {
        (Some(kept), _) => Credential::Token(kept.token.clone()),
        (None, RouteKind::Tailscale) => Credential::Tailnet {
            name: plan.name.clone(),
        },
        (None, _) => return Err(anyhow::Error::new(NotPaired)),
    };
    let connected = agentz_client::network::connect_route(
        runtime,
        &route.address,
        machine_id,
        &fingerprint,
        credential,
        ClientKind::App,
        VERSION.to_string(),
        first_requests,
    )
    .await?;
    if let Some(token) = &connected.token {
        keep_token(
            machine_id,
            DeviceGrant {
                device: connected.device.clone(),
                token: Some(token.clone()),
                fingerprint: connected.fingerprint.clone(),
            },
            None,
        )
        .log_err();
    }
    Ok(connected)
}

/// Measures the round trip over the route in use, tries the routes above it (the first that
/// connects is moved to), and checks the routes below it that `depth` says.
/// A route in use that's no longer to be tried (switched off, or another held) has every
/// route tried, so the connection leaves it.
fn start_probe(
    this: &WeakEntity<ServerClient>,
    runtime: &tokio::runtime::Handle,
    connection: &Connection,
    in_use: &Route,
    http_client: &Arc<dyn HttpClient>,
    depth: ProbeDepth,
    cx: &mut AsyncApp,
) -> Fuse<LocalBoxFuture<'static, Probe>> {
    let (plan, first) = this
        .update(cx, |this, cx| {
            let plan = this.connection_plan().with_relay_access(cx);
            // Only a move to a route above needs them, and they're the whole registry hashed.
            let can_move_up = plan.routes.first().is_some_and(|route| route != in_use);
            let first = can_move_up.then(|| this.first_requests(cx));
            (plan, first.unwrap_or_default())
        })
        .unwrap_or_default();
    let ping = connection.request(Request::Ping);
    let timeout = cx.background_executor().timer(PING_TIMEOUT);
    let in_use = in_use.clone();
    let runtime = runtime.clone();
    let http_client = http_client.clone();
    async move {
        let started = Instant::now();
        let answered = futures::select_biased! {
            answer = ping.fuse() => answer.is_ok(),
            _ = timeout.fuse() => false,
        };
        let mut notes = vec![ProbeNote {
            route: in_use.clone(),
            answers: answered,
            round_trip: answered.then(|| started.elapsed()),
            failure: (!answered).then(|| RouteFailure {
                reason: format!(
                    "didn't answer a ping within {} seconds",
                    PING_TIMEOUT.as_secs()
                ),
                needs_pairing: false,
            }),
        }];
        let current = plan
            .routes
            .iter()
            .position(|route| *route == in_use)
            .unwrap_or(plan.routes.len());
        let probe_runtime = runtime.clone();
        let trying = runtime.spawn(async move {
            let plan = with_token(plan);
            // Nothing is installed over SSH while probing: it's the lowest route.
            let (upload_progress, _) = mpsc::unbounded();
            let attempt = agentz_client::routes::move_up(
                &plan.routes,
                current,
                |_, route| {
                    connect_route(
                        plan.clone(),
                        route.clone(),
                        http_client.clone(),
                        upload_progress.clone(),
                        first.clone(),
                    )
                },
                tokio::time::sleep,
            )
            .await;
            let mut notes: Vec<ProbeNote> = attempt
                .failures
                .iter()
                .map(|(index, error)| ProbeNote {
                    route: plan.routes[*index].clone(),
                    answers: false,
                    round_trip: None,
                    failure: Some(failure_of(error)),
                })
                .collect();
            let below = plan.routes.get(current + 1..).unwrap_or_default();
            for route in below.iter().filter(|route| depth.checks(route)) {
                notes.push(if route.kind == RouteKind::Ssh {
                    check_ssh_route(route).await
                } else {
                    check_network_route(&probe_runtime, &plan, route).await
                });
            }
            (attempt.connected.map(|(_, connected)| connected), notes)
        });
        // A probe started again in its place leaves this one's routes alone.
        let _abort_when_dropped = AbortOnDrop(trying.abort_handle());
        let tried = trying.await;
        match tried {
            Ok((moved, more_notes)) => {
                notes.extend(more_notes);
                Probe { notes, moved }
            }
            Err(error) => {
                log::error!("probing the routes ended: {error}");
                Probe { notes, moved: None }
            }
        }
    }
    .boxed_local()
    .fuse()
}

/// Stops a task on the runtime once what awaits it is dropped.
struct AbortOnDrop(tokio::task::AbortHandle);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Asks a network route who answers there, without connecting; a WebSocket route, which has
/// no such question, by connecting and leaving.
async fn check_network_route(
    runtime: &tokio::runtime::Handle,
    plan: &ConnectionPlan,
    route: &Route,
) -> ProbeNote {
    if route.is_websocket() {
        return check_websocket_route(runtime, plan, route).await;
    }
    let fingerprint = plan.fingerprint(route);
    let started = Instant::now();
    let deadline = route.kind.deadline().unwrap_or(PING_TIMEOUT);
    let probed = tokio::time::timeout(
        deadline,
        agentz_client::network::probe(&route.address, fingerprint.as_deref()),
    )
    .await;
    let failure = match probed {
        Err(_) => Some(format!(
            "didn't answer within {} seconds",
            deadline.as_secs()
        )),
        Ok(Err(error)) => Some(format!("{error:#}")),
        Ok(Ok((identity, _))) if plan.machine_id.as_deref() != Some(&identity.machine_id) => {
            Some("another machine answers there".to_string())
        }
        Ok(Ok(_)) => None,
    };
    // Answering isn't enough without a token: Pair fixes that.
    let needs_pairing = failure.is_none() && plan.token.is_none();
    ProbeNote {
        route: route.clone(),
        answers: failure.is_none() && !needs_pairing,
        round_trip: failure.is_none().then(|| started.elapsed()),
        failure: if needs_pairing {
            Some(failure_of(&anyhow::Error::new(NotPaired)))
        } else {
            failure.map(|reason| RouteFailure {
                reason,
                needs_pairing: false,
            })
        },
    }
}

/// Connects over a WebSocket route (a relay, or a `tailscale serve` name) and leaves.
async fn check_websocket_route(
    runtime: &tokio::runtime::Handle,
    plan: &ConnectionPlan,
    route: &Route,
) -> ProbeNote {
    let started = Instant::now();
    let deadline = route.kind.deadline().unwrap_or(PING_TIMEOUT);
    let connected = tokio::time::timeout(deadline, connect_relay(runtime, plan, route, Vec::new()))
        .await
        .unwrap_or_else(|_| {
            Err(anyhow::anyhow!(
                "didn't answer within {} seconds",
                deadline.as_secs()
            ))
        });
    let round_trip = started.elapsed();
    match connected {
        Ok(connected) => {
            connected.connection.close();
            ProbeNote {
                route: route.clone(),
                answers: true,
                round_trip: Some(round_trip),
                failure: None,
            }
        }
        Err(error) => ProbeNote {
            route: route.clone(),
            answers: false,
            round_trip: None,
            failure: Some(failure_of(&error)),
        },
    }
}

/// Logs in over SSH and back, without connecting.
async fn check_ssh_route(route: &Route) -> ProbeNote {
    let started = Instant::now();
    let checked = match Ssh::new(&route.address) {
        Ok(ssh) => tokio::time::timeout(SSH_CHECK_TIMEOUT, async move { ssh.run("true").await })
            .await
            .unwrap_or_else(|_| {
                Err(anyhow::anyhow!(
                    "didn't answer within {} seconds",
                    SSH_CHECK_TIMEOUT.as_secs()
                ))
            }),
        Err(error) => Err(error),
    };
    ProbeNote {
        route: route.clone(),
        answers: checked.is_ok(),
        round_trip: checked.is_ok().then(|| started.elapsed()),
        failure: checked.err().map(|error| failure_of(&error)),
    }
}

/// On a network route, installs the server over SSH as connecting over SSH would, then tells
/// whether the one running is older; SSH's line in the hover says whether it answered.
fn install_over_ssh(
    this: &WeakEntity<ServerClient>,
    runtime: &tokio::runtime::Handle,
    ssh: Ssh,
    connection: &Connection,
    http_client: &Arc<dyn HttpClient>,
    upload_progress: mpsc::UnboundedSender<UploadProgress>,
    cx: &mut AsyncApp,
) {
    // Never overwrite a newer remote server with this older app's binary, or mark it outdated.
    if releases::is_newer(&connection.welcome().server_version, VERSION) {
        return;
    }
    let running_build = connection.welcome().build.clone();
    let route = Route::new(RouteKind::Ssh, ssh.target(), ssh.target());
    let http_client = http_client.clone();
    let installing = runtime.spawn(async move {
        agentz_client::ssh::install(
            &ssh,
            VERSION,
            move |platform| remote_server_binary(http_client, platform),
            move |update| {
                upload_progress.unbounded_send(update).ok();
            },
        )
        .await
    });
    let this = this.clone();
    cx.spawn(async move |cx| {
        let installed = installing.await;
        this.update(cx, |this, cx| {
            this.upload_progress = None;
            match installed {
                Ok(Ok(hash)) => {
                    this.note_route(&route, true, None, None, cx);
                    let is_outdated = running_build.as_deref() != Some(hash.as_str());
                    if this.is_outdated != is_outdated {
                        this.is_outdated = is_outdated;
                    }
                }
                Ok(Err(error)) => {
                    log::warn!("installing the server over SSH: {error}");
                    let failure = RouteFailure {
                        reason: error.to_string(),
                        needs_pairing: false,
                    };
                    this.note_route(&route, false, None, Some(failure), cx);
                }
                Err(error) => log::error!("installing the server over SSH ended: {error}"),
            }
            cx.notify();
        })
        .ok();
    })
    .detach();
}

/// Whether the binary next to the app changed since the server started from it, as after
/// `cargo build` or installing a new version, or the server runs another binary.
fn local_server_is_outdated(connection: &Connection) -> bool {
    if runs_elsewhere(connection.welcome()).is_some() {
        return true;
    }
    let Some(started_from) = connection.welcome().binary_modified else {
        return false;
    };
    let installed = server_binary()
        .ok()
        .and_then(|path| std::fs::metadata(path).ok())
        .and_then(|metadata| metadata.modified().ok())
        .and_then(|modified| modified.duration_since(std::time::UNIX_EPOCH).ok())
        .and_then(|modified| u64::try_from(modified.as_millis()).ok());
    installed.is_some_and(|installed| installed != started_from)
}

/// The binary this Mac's server runs, when it isn't the app's own.
pub(in crate::server_client) fn runs_elsewhere(
    welcome: &agentz_protocol::ServerWelcome,
) -> Option<PathBuf> {
    let executable = welcome.executable.clone()?;
    let own = server_binary().ok()?;
    // As the server canonicalizes its own path (`ServerWelcome::executable`): on Windows std's
    // gives `\\?\C:\…`, which never matched, so the app always took its server for one
    // running elsewhere and offered to update it to its own version.
    let own = dunce::canonicalize(&own).unwrap_or(own);
    (executable != own).then_some(executable)
}

/// Connects to this Mac's server, starting it first if nothing is listening, asking for
/// `first_requests` as it opens.
async fn connect_local(
    runtime: &tokio::runtime::Handle,
    first_requests: Vec<Request>,
) -> Result<agentz_client::Started> {
    let socket = paths::server_socket();
    let handshake = || agentz_client::Handshake {
        first_requests: first_requests.clone(),
        ..agentz_client::Handshake::new(
            ClientKind::App,
            VERSION.to_string(),
            agentz_client::LOCAL_WELCOME_TIMEOUT,
        )
    };
    let connect = async |handshake| {
        let stream = agentz_client::connect_local_stream(&socket)
            .await
            .with_context(|| format!("connecting to {}", socket.display()))?;
        Connection::start(runtime, stream, handshake).await
    };
    match connect(handshake()).await {
        Ok(started) => return Ok(started),
        Err(error) => log::info!("starting agentz-server ({error:#})"),
    }
    agentz_client::start_local_server(runtime, &server_binary()?).await?;
    connect(handshake()).await
}
