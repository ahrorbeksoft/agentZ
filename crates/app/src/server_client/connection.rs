//! Keeping the connection up: connecting to this Mac's server, or to another machine over its
//! routes (this network, Tailscale, SSH, in that order), taking in the session and the
//! server's events, moving up to a better route as one answers, and reconnecting with
//! herdr's backoff when it drops.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use agentz_client::Connection;
use agentz_client::network::Credential;
use agentz_client::routes::{Route, RouteKind};
use agentz_client::ssh::{Ssh, SshError, UploadProgress};
use agentz_protocol::agents::RegistrySnapshot;
use agentz_protocol::artifacts::Artifact;
use agentz_protocol::network::DeviceGrant;
use agentz_protocol::{ClientKind, Event, Request, Response};
use anyhow::{Context as _, Result};
use futures::channel::{mpsc, oneshot};
use futures::future::{Fuse, FusedFuture as _, LocalBoxFuture};
use futures::{FutureExt as _, StreamExt as _};
use gpui::{AsyncApp, Context, WeakEntity};
use http_client::HttpClient;
use ui::SharedString;
use util::ResultExt as _;

use crate::agent_icons::AgentIconStore;

use super::network::{keep_token, load_tokens};
use super::routes::ConnectionPlan;
use super::server_binary::{remote_server_binary, server_binary};
use super::{
    ATTENTION_RETRY_DELAY, MAX_RETRY_DELAY, MIN_RETRY_DELAY, MachineStatus, PING_TIMEOUT,
    REMOTE_MAX_RETRY_DELAY, REMOTE_MIN_RETRY_DELAY, Retry, STABLE_CONNECTION_PERIOD, ServerClient,
    ServerClientEvent, Transport, VERSION, WAKE_RECOVERY_PERIOD, WAKE_RETRY_DELAY,
};

impl ServerClient {
    fn connected(&mut self, connection: Connection, is_outdated: bool, cx: &mut Context<Self>) {
        log::info!(
            "connected to agentz-server {} on {} (pid {})",
            connection.welcome().server_version,
            self.label,
            connection.welcome().pid
        );
        self.connection = Some(connection);
        self.peers_sent = None;
        self.design_settings_sent = None;
        self.auto_archive_sent = None;
        self.subthread_limit_sent = None;
        self.model_preferences_sent = None;
        self.acp_v2_sent = None;
        self.prompt_suggestions_sent = None;
        self.continue_after_restarts_sent = None;
        self.native_subagents_sent = None;
        self.shared_titles_sent = None;
        self.shared_cleanup_sent = None;
        self.page_theme_sent = None;
        self.watches_storage_sent = false;
        self.session_loaded = false;
        self.is_outdated = is_outdated;
        self.status = MachineStatus::Online;
        self.upload_progress = None;
        self.queued_session_events = Some(Vec::new());
        self.send_storage_watch(cx);
        self.network.reconnected();
        self.send_network_watch(cx);
        self.ask_for_device_token(cx);
        self.refresh_editors(cx);
        let threads: Vec<_> = self
            .threads
            .values()
            .filter_map(|thread| thread.upgrade())
            .collect();
        let terminals: Vec<_> = self
            .terminals
            .values()
            .filter_map(|terminal| terminal.upgrade())
            .collect();
        let machine_load = self.machine_load.as_ref().and_then(|feed| feed.upgrade());
        // Deferred: the threads read this client, which is being updated.
        cx.defer(move |cx| {
            for thread in threads {
                thread.update(cx, |thread, cx| thread.reconnected(cx));
            }
            for terminal in terminals {
                terminal.update(cx, |terminal, cx| terminal.reconnected(cx));
            }
            if let Some(feed) = machine_load {
                feed.update(cx, |feed, cx| feed.reconnected(cx));
            }
        });
        cx.notify();
    }

    fn disconnected(&mut self, status: MachineStatus, cx: &mut Context<Self>) {
        let changed =
            self.connection.is_some() || self.status != status || self.upload_progress.is_some();
        self.connection = None;
        self.check_connection = None;
        self.status = status;
        self.upload_progress = None;
        self.queued_session_events = None;
        self.session_loaded = false;
        if let Some(feed) = self.machine_load.as_ref().and_then(|feed| feed.upgrade()) {
            feed.update(cx, |feed, cx| feed.disconnected(cx));
        }
        if changed {
            cx.notify();
        }
    }

    fn apply_session(&mut self, response: Result<Response>, cx: &mut Context<Self>) {
        let session = match response {
            Ok(Response::Session(session)) => session,
            Ok(response) => {
                log::error!("expected a session snapshot, got {response:?}");
                return;
            }
            Err(error) => {
                log::error!("failed to subscribe to the session: {error:#}");
                return;
            }
        };
        self.projects
            .update(cx, |store, cx| store.set_snapshot(session.projects, cx));
        self.set_registry(session.registry, cx);
        self.set_agent_settings(session.agent_settings, cx);
        self.set_accounts(session.accounts, cx);
        self.set_skills(session.skills, cx);
        self.set_mcp_servers(session.mcp_servers, cx);
        self.set_spaces(session.spaces, cx);
        self.set_machine_icon_state(session.machine_icon, cx);
        self.set_title_generation(session.title_generation, cx);
        self.set_storage(session.storage, cx);
        self.set_artifacts(session.artifacts, cx);
        for event in self.queued_session_events.take().unwrap_or_default() {
            self.handle_event(event, cx);
        }
        self.session_loaded = true;
        cx.notify();
    }

    fn set_registry(&mut self, registry: RegistrySnapshot, cx: &mut Context<Self>) {
        AgentIconStore::global(cx).update(cx, |icons, cx| {
            icons.learn(&registry, |request| self.request(request), cx)
        });
        self.registry
            .update(cx, |store, cx| store.set_snapshot(registry, cx));
    }

    pub(super) fn handle_event(&mut self, event: Event, cx: &mut Context<Self>) {
        if let Some(queued) = &mut self.queued_session_events
            && matches!(
                event,
                Event::Projects(_)
                    | Event::Registry(_)
                    | Event::AgentSettings(_)
                    | Event::Accounts(_)
                    | Event::Skills(_)
                    | Event::McpServers(_)
                    | Event::Spaces(_)
                    | Event::MachineIcon(_)
                    | Event::TitleGeneration(_)
                    | Event::Storage(_)
                    | Event::Artifacts(_)
            )
        {
            queued.push(event);
            return;
        }
        match event {
            Event::Projects(update) => self
                .projects
                .update(cx, |store, cx| store.apply_update(update, cx)),
            Event::Registry(registry) => self.set_registry(registry, cx),
            Event::AgentSettings(agent_settings) => self.set_agent_settings(agent_settings, cx),
            Event::Accounts(accounts) => self.set_accounts(accounts, cx),
            Event::Skills(skills) => self.set_skills(skills, cx),
            Event::McpServers(mcp_servers) => self.set_mcp_servers(mcp_servers, cx),
            Event::Spaces(spaces) => self.set_spaces(spaces, cx),
            Event::MachineIcon(icon) => self.set_machine_icon_state(icon, cx),
            Event::TitleGeneration(state) => self.set_title_generation(state, cx),
            Event::Storage(storage) => self.set_storage(storage, cx),
            Event::Network(status) => self.set_network(status, cx),
            Event::Artifacts(artifacts) => {
                // Only a change is a publish: the session's list is what was there before.
                let published: Vec<Artifact> = artifacts
                    .artifacts
                    .iter()
                    .filter(|artifact| {
                        let before = self
                            .artifacts
                            .artifacts
                            .iter()
                            .find(|known| known.id == artifact.id)
                            .map_or(0, Artifact::latest);
                        artifact.latest() > before
                    })
                    .cloned()
                    .collect();
                self.set_artifacts(artifacts, cx);
                for artifact in published {
                    cx.emit(ServerClientEvent::ArtifactPublished(artifact));
                }
            }
            Event::RelayArtifact {
                relay_id,
                machine,
                request,
            } => cx.emit(ServerClientEvent::RelayArtifact {
                relay_id,
                machine,
                request,
            }),
            Event::ShowThread { machine, thread_id } => {
                cx.emit(ServerClientEvent::ShowThread { machine, thread_id })
            }
            Event::Thread { connection, update } => {
                if let Some(thread) = self.threads.get(&connection).and_then(|t| t.upgrade()) {
                    thread.update(cx, |thread, cx| thread.apply_update(update, cx));
                }
            }
            Event::ConnectionClosed(connection) => {
                if let Some(thread) = self.threads.remove(&connection).and_then(|t| t.upgrade()) {
                    thread.update(cx, |thread, cx| thread.closed(cx));
                }
            }
            Event::TerminalFrame { terminal, frame } => {
                if let Some(terminal) = self.terminal(&terminal) {
                    terminal.update(cx, |terminal, cx| terminal.apply_frame(frame, cx));
                }
            }
            Event::TerminalClosed(key) => {
                if let Some(terminal) = self.terminal(&key) {
                    terminal.update(cx, |terminal, cx| terminal.closed(cx));
                }
            }
            Event::MachineLoad(load) => {
                if let Some(feed) = self.machine_load.as_ref().and_then(|feed| feed.upgrade()) {
                    feed.update(cx, |feed, cx| feed.apply(load, cx));
                }
            }
            Event::RelayToolCall(call) => cx.emit(ServerClientEvent::RelayToolCall(call)),
        }
    }
}

/// How often, while connected, the round trip is measured and the routes above the one in
/// use are tried (t3code moves back up as a route answers).
const PROBE_INTERVAL: Duration = Duration::from_secs(30);

/// A connection over one of the machine's routes.
pub(super) struct Connected {
    connection: Connection,
    events: agentz_client::Events,
    is_outdated: bool,
    route: Route,
    /// On a network route of a machine with SSH: where its server is installed, as SSH
    /// connecting would, which then tells whether the one running is outdated.
    install_over: Option<Ssh>,
}

/// What trying the routes again while connected found.
struct Probe {
    notes: Vec<(Route, bool, Option<Duration>)>,
    /// A higher route that connected, to move to.
    moved: Option<Connected>,
}

pub(super) async fn maintain_connection(
    this: WeakEntity<ServerClient>,
    transport: Transport,
    cx: &mut AsyncApp,
) {
    let runtime = reqwest_client::runtime().handle().clone();
    let http_client = cx.update(|cx| cx.http_client());
    let (min_delay, max_delay) = match transport {
        Transport::Local => (MIN_RETRY_DELAY, MAX_RETRY_DELAY),
        Transport::Ssh(_) | Transport::Network => (REMOTE_MIN_RETRY_DELAY, REMOTE_MAX_RETRY_DELAY),
    };
    let (probe_now, mut probe_requests) = mpsc::unbounded();
    if this
        .update(cx, |this, _| this.routes.probe_now = Some(probe_now))
        .is_err()
    {
        return;
    }
    let mut delay = min_delay;
    // A better route that connected, taken over without the user seeing a reconnect.
    let mut moved: Option<Connected> = None;
    loop {
        // Shown while installing the server on the machine takes a while.
        let (upload_progress, mut upload_updates) = mpsc::unbounded();
        let shows_progress = this.clone();
        cx.spawn(async move |cx| {
            while let Some(update) = upload_updates.next().await {
                let shown = shows_progress.update(cx, |this, cx| {
                    this.upload_progress = Some(update);
                    cx.notify();
                });
                if shown.is_err() {
                    break;
                }
            }
        })
        .detach();
        let connected = match moved.take() {
            Some(connected) => Ok(connected),
            None => {
                let Ok(plan) = this.update(cx, |this, cx| {
                    if this.status != MachineStatus::Connecting {
                        this.status = MachineStatus::Connecting;
                        cx.notify();
                    }
                    this.connection_plan()
                }) else {
                    return;
                };
                let routes = plan.routes.clone();
                let http_client = http_client.clone();
                let upload_progress = upload_progress.clone();
                let attempt = runtime
                    .spawn(async move {
                        let plan = with_token(plan);
                        agentz_client::routes::connect_first(&plan.routes, |_, route| {
                            connect_route(
                                plan.clone(),
                                route.clone(),
                                http_client.clone(),
                                upload_progress.clone(),
                            )
                        })
                        .await
                    })
                    .await;
                match attempt {
                    Ok(attempt) => {
                        let noted = this.update(cx, |this, cx| {
                            for (index, error) in &attempt.failures {
                                log::info!(
                                    "{} over {}: {error:#}",
                                    this.label,
                                    routes[*index].kind.label()
                                );
                                this.note_route(&routes[*index], false, None, cx);
                            }
                        });
                        if noted.is_err() {
                            return;
                        }
                        match attempt.connected {
                            Some((_, connected)) => Ok(connected),
                            None => Err(failure_status(attempt.error())),
                        }
                    }
                    Err(error) => Err(MachineStatus::Reconnecting(
                        format!("the connection task ended: {error}").into(),
                    )),
                }
            }
        };
        let status = match connected {
            Ok(Connected {
                connection,
                mut events,
                is_outdated,
                route,
                install_over,
            }) => {
                let connected_at = Instant::now();
                let session = connection.request(Request::SubscribeSession);
                let (check_connection, mut check_requests) = mpsc::unbounded();
                if this
                    .update(cx, |this, cx| {
                        this.check_connection = Some(check_connection);
                        this.routes.in_use = Some(route.clone());
                        this.note_route(&route, true, None, cx);
                        this.connected(connection.clone(), is_outdated, cx)
                    })
                    .is_err()
                {
                    return;
                }
                let session_applied = this.clone();
                cx.spawn(async move |cx| {
                    let response = session.await;
                    session_applied
                        .update(cx, |this, cx| this.apply_session(response, cx))
                        .ok();
                })
                .detach();
                if let Some(ssh) = install_over {
                    install_over_ssh(
                        &this,
                        &runtime,
                        ssh,
                        &connection,
                        &http_client,
                        upload_progress,
                        cx,
                    );
                }
                let mut ping: Fuse<LocalBoxFuture<'static, bool>> = Fuse::terminated();
                // The first measures the round trip at once.
                let mut probing =
                    start_probe(&this, &runtime, &connection, &route, &http_client, cx);
                let mut probe_timer = cx.background_executor().timer(PROBE_INTERVAL).fuse();
                let status = loop {
                    // The ping's answer arrives through the events, so they're taken meanwhile.
                    futures::select_biased! {
                        event = events.next().fuse() => {
                            let Some(event) = event else {
                                break "the connection to agentz-server closed";
                            };
                            if this
                                .update(cx, |this, cx| this.handle_event(event, cx))
                                .is_err()
                            {
                                return;
                            }
                        }
                        _ = check_requests.next() => {
                            let answer = connection.request(Request::Ping);
                            let timeout = cx.background_executor().timer(PING_TIMEOUT);
                            ping = async move {
                                futures::select_biased! {
                                    answer = answer.fuse() => answer.is_ok(),
                                    _ = timeout.fuse() => false,
                                }
                            }
                            .boxed_local()
                            .fuse();
                        }
                        answered = ping => {
                            if !answered {
                                connection.close();
                                break "agentz-server stopped answering";
                            }
                        }
                        _ = probe_requests.next() => {
                            if probing.is_terminated() {
                                probing = start_probe(&this, &runtime, &connection, &route, &http_client, cx);
                            }
                        }
                        _ = probe_timer => {
                            probe_timer = cx.background_executor().timer(PROBE_INTERVAL).fuse();
                            if probing.is_terminated() {
                                probing = start_probe(&this, &runtime, &connection, &route, &http_client, cx);
                            }
                        }
                        probe = probing => {
                            let applied = this.update(cx, |this, cx| {
                                for (route, answers, round_trip) in &probe.notes {
                                    this.note_route(route, *answers, *round_trip, cx);
                                }
                            });
                            if applied.is_err() {
                                return;
                            }
                            if let Some(better) = probe.moved {
                                log::info!("moving to {} {}", better.route.kind.label(), better.route.shown);
                                connection.close();
                                moved = Some(better);
                                break "moved to a better route";
                            }
                        }
                    }
                };
                if moved.is_some() {
                    continue;
                }
                // Brief connections don't reset the backoff, so a server that keeps dropping
                // isn't hammered.
                if connected_at.elapsed() >= STABLE_CONNECTION_PERIOD
                    || transport == Transport::Local
                {
                    delay = min_delay;
                }
                MachineStatus::Reconnecting(status.into())
            }
            Err(status) => status,
        };
        let (retry_now, retry_requested) = oneshot::channel();
        let Ok(woke_recently) = this.update(cx, |this, cx| {
            this.retry_now = Some(retry_now);
            this.disconnected(status.clone(), cx);
            this.woke_at
                .is_some_and(|woke_at| woke_at.elapsed() < WAKE_RECOVERY_PERIOD)
        }) else {
            return;
        };
        let wait = match &status {
            MachineStatus::Attention { .. } | MachineStatus::NeedsUpdate { .. } => {
                ATTENTION_RETRY_DELAY
            }
            _ if woke_recently => delay.min(WAKE_RETRY_DELAY),
            _ => delay,
        };
        log::warn!("{status:?}; retrying in {wait:?}");
        futures::select_biased! {
            retry = retry_requested.fuse() => {
                if retry != Ok(Retry::Woke) {
                    delay = min_delay;
                }
            }
            _ = cx.background_executor().timer(wait).fuse() => {
                delay = (delay * 2).min(max_delay);
            }
        }
        if this
            .update(cx, |this, cx| {
                this.status = MachineStatus::Connecting;
                cx.notify();
            })
            .is_err()
        {
            return;
        }
    }
}

/// The plan with the token kept for its machine, read from its file.
pub(super) fn with_token(mut plan: ConnectionPlan) -> ConnectionPlan {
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

/// How the machine stands when no route connected, by the last one's failure: SSH's sorts
/// itself as herdr's does.
fn failure_status(error: Option<&anyhow::Error>) -> MachineStatus {
    let Some(error) = error else {
        return MachineStatus::Reconnecting(
            "it wasn't found on this network or the tailnet".into(),
        );
    };
    let ssh = error.downcast_ref::<SshError>();
    let mismatch = ssh
        .and_then(|ssh| ssh.protocol_mismatch.as_ref())
        .or_else(|| error.downcast_ref::<agentz_client::ProtocolMismatch>())
        .filter(|mismatch| mismatch.server_is_older());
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

/// Connects over one route. Call it on the runtime.
async fn connect_route(
    plan: ConnectionPlan,
    route: Route,
    http_client: Arc<dyn HttpClient>,
    upload_progress: mpsc::UnboundedSender<UploadProgress>,
) -> Result<Connected> {
    let runtime = tokio::runtime::Handle::current();
    match route.kind {
        RouteKind::Local => {
            let (connection, events) = connect_local(&runtime).await.map_err(|error| {
                anyhow::Error::new(SshError {
                    message: format!("{error:#}"),
                    needs_attention: false,
                    hint: None,
                    protocol_mismatch: error
                        .downcast_ref::<agentz_client::ProtocolMismatch>()
                        .cloned(),
                })
            })?;
            let is_outdated = local_server_is_outdated(&connection);
            Ok(Connected {
                connection,
                events,
                is_outdated,
                route,
                install_over: None,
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
            )
            .await
            .map_err(anyhow::Error::new)?;
            Ok(Connected {
                connection: connected.connection,
                events: connected.events,
                is_outdated: connected.is_outdated,
                route,
                install_over: None,
            })
        }
        RouteKind::ThisNetwork | RouteKind::Tailscale => {
            let connected = connect_network(&runtime, &plan, &route).await?;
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
            })
        }
    }
}

/// A network route, with the token kept for the machine; over Tailscale without one, as this
/// Mac's Tailscale user, which keeps the token it's given.
async fn connect_network(
    runtime: &tokio::runtime::Handle,
    plan: &ConnectionPlan,
    route: &Route,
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
        (None, _) => anyhow::bail!("this Mac isn't paired with it"),
    };
    let connected = agentz_client::network::connect_route(
        runtime,
        &route.address,
        machine_id,
        &fingerprint,
        credential,
        ClientKind::App,
        VERSION.to_string(),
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
/// connects is moved to), and checks the network routes below it.
fn start_probe(
    this: &WeakEntity<ServerClient>,
    runtime: &tokio::runtime::Handle,
    connection: &Connection,
    in_use: &Route,
    http_client: &Arc<dyn HttpClient>,
    cx: &mut AsyncApp,
) -> Fuse<LocalBoxFuture<'static, Probe>> {
    let plan = this
        .update(cx, |this, _| this.connection_plan())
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
        let mut notes = vec![(
            in_use.clone(),
            answered,
            answered.then(|| started.elapsed()),
        )];
        let Some(current) = plan.routes.iter().position(|route| *route == in_use) else {
            return Probe { notes, moved: None };
        };
        let tried = runtime
            .spawn(async move {
                let plan = with_token(plan);
                // Nothing is installed over SSH while probing: it's the lowest route.
                let (upload_progress, _) = mpsc::unbounded();
                let attempt = agentz_client::routes::move_up(&plan.routes, current, |_, route| {
                    connect_route(
                        plan.clone(),
                        route.clone(),
                        http_client.clone(),
                        upload_progress.clone(),
                    )
                })
                .await;
                let mut notes: Vec<(Route, bool, Option<Duration>)> = attempt
                    .failures
                    .iter()
                    .map(|(index, _)| (plan.routes[*index].clone(), false, None))
                    .collect();
                for route in plan.routes[current + 1..]
                    .iter()
                    .filter(|route| route.kind.is_network())
                {
                    let fingerprint = plan.fingerprint(route);
                    let started = Instant::now();
                    let deadline = route.kind.deadline().unwrap_or(PING_TIMEOUT);
                    let answered = tokio::time::timeout(
                        deadline,
                        agentz_client::network::probe(&route.address, fingerprint.as_deref()),
                    )
                    .await
                    .is_ok_and(|probed| {
                        probed.is_ok_and(|(identity, _)| {
                            plan.machine_id.as_deref() == Some(identity.machine_id.as_str())
                        })
                    });
                    notes.push((route.clone(), answered, answered.then(|| started.elapsed())));
                }
                (attempt.connected.map(|(_, connected)| connected), notes)
            })
            .await;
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
                    this.note_route(&route, true, None, cx);
                    let is_outdated = running_build.as_deref() != Some(hash.as_str());
                    if this.is_outdated != is_outdated {
                        this.is_outdated = is_outdated;
                    }
                }
                Ok(Err(error)) => {
                    log::warn!("installing the server over SSH: {error}");
                    this.note_route(&route, false, None, cx);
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
pub(super) fn runs_elsewhere(welcome: &agentz_protocol::ServerWelcome) -> Option<PathBuf> {
    let executable = welcome.executable.clone()?;
    let own = server_binary().ok()?;
    let own = std::fs::canonicalize(&own).unwrap_or(own);
    (executable != own).then_some(executable)
}

/// Connects to this Mac's server, starting it first if nothing is listening.
async fn connect_local(
    runtime: &tokio::runtime::Handle,
) -> Result<(Connection, agentz_client::Events)> {
    let socket = paths::server_socket();
    let version = VERSION.to_string();
    match agentz_client::connect_local(runtime, &socket, ClientKind::App, version.clone()).await {
        Ok(connected) => return Ok(connected),
        Err(error) => log::info!("starting agentz-server ({error:#})"),
    }
    agentz_client::start_local_server(runtime, &server_binary()?).await?;
    agentz_client::connect_local(runtime, &socket, ClientKind::App, version).await
}
