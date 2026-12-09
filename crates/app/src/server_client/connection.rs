//! Keeping the connection up: connecting to this Mac's server or over SSH, taking in the
//! session and the server's events, and reconnecting with herdr's backoff when it drops.

use std::sync::Arc;
use std::time::Instant;

use agentz_client::Connection;
use agentz_client::ssh::{Ssh, SshError, UploadProgress};
use agentz_protocol::agents::RegistrySnapshot;
use agentz_protocol::artifacts::Artifact;
use agentz_protocol::{ClientKind, Event, Request, Response};
use anyhow::Result;
use futures::channel::{mpsc, oneshot};
use futures::future::{Fuse, LocalBoxFuture};
use futures::{FutureExt as _, StreamExt as _};
use gpui::{AsyncApp, Context, WeakEntity};
use http_client::HttpClient;
use ui::SharedString;

use crate::agent_icons::AgentIconStore;
use crate::app_settings::CloudLink;
use crate::machines::{MachineId, Machines};

use super::server_binary::{remote_server_binary, server_binary};
use super::{
    ATTENTION_RETRY_DELAY, CLOUD_RECHECK_DELAY, MAX_RETRY_DELAY, MIN_RETRY_DELAY, MachineStatus,
    PING_TIMEOUT, REMOTE_MAX_RETRY_DELAY, REMOTE_MIN_RETRY_DELAY, Retry, STABLE_CONNECTION_PERIOD,
    ServerClient, ServerClientEvent, Transport, VERSION, WAKE_RECOVERY_PERIOD, WAKE_RETRY_DELAY,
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
        self.subthread_roles_sent = None;
        self.model_preferences_sent = None;
        self.acp_v2_sent = None;
        self.cloud_activity_sent = None;
        self.shared_titles_sent = None;
        self.shared_cleanup_sent = None;
        self.session_loaded = false;
        self.is_outdated = is_outdated;
        self.status = MachineStatus::Online;
        self.upload_progress = None;
        self.queued_session_events = Some(Vec::new());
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
        // A cloud machine that isn't running is looked at again and again, unchanged.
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
        self.set_cloud(session.cloud, cx);
        for event in self.queued_session_events.take().unwrap_or_default() {
            self.handle_event(event, cx);
        }
        self.session_loaded = true;
        cx.notify();
        // The providers' CLIs are installed here, so only this Mac's server runs them, and it
        // watches them once an app asks.
        if self.machine == MachineId::Local {
            self.send(Request::CheckCloud, cx);
        }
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
                    | Event::Cloud(_)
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
            Event::Cloud(cloud) => self.set_cloud(cloud, cx),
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
            Event::Unknown(event) => log::warn!("unknown event from the server: {event}"),
        }
    }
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
        Transport::Ssh(_) | Transport::Cloud { .. } => {
            (REMOTE_MIN_RETRY_DELAY, REMOTE_MAX_RETRY_DELAY)
        }
    };
    let mut delay = min_delay;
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
        let connected = match prepare_connection(&this, &transport, cx).await {
            Ok(ssh) => {
                let shown = this.update(cx, |this, cx| {
                    if this.status != MachineStatus::Connecting {
                        this.status = MachineStatus::Connecting;
                        cx.notify();
                    }
                });
                if shown.is_err() {
                    return;
                }
                connect(&runtime, ssh, http_client.clone(), upload_progress)
                    .await
                    .map_err(|error| {
                        if error.needs_attention {
                            MachineStatus::Attention {
                                error: error.message.into(),
                                hint: error.hint.map(SharedString::from),
                            }
                        } else {
                            MachineStatus::Reconnecting(error.message.into())
                        }
                    })
            }
            Err(status) => Err(status),
        };
        let status = match connected {
            Ok((connection, mut events, is_outdated)) => {
                let connected_at = Instant::now();
                let session = connection.request(Request::SubscribeSession);
                let (check_connection, mut check_requests) = mpsc::unbounded();
                if this
                    .update(cx, |this, cx| {
                        this.check_connection = Some(check_connection);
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
                let mut ping: Fuse<LocalBoxFuture<'static, bool>> = Fuse::terminated();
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
                    }
                };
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
            MachineStatus::Attention { .. } => ATTENTION_RETRY_DELAY,
            MachineStatus::NotRunning(_) => CLOUD_RECHECK_DELAY,
            _ if woke_recently => delay.min(WAKE_RETRY_DELAY),
            _ => delay,
        };
        if !matches!(status, MachineStatus::NotRunning(_)) {
            log::warn!("{status:?}; retrying in {wait:?}");
        }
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
        // A machine that isn't running stays so until it's dialed.
        if !matches!(status, MachineStatus::NotRunning(_))
            && this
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

/// What reaches the machine: nothing for this Mac, `ssh` for another. A cloud machine is
/// dialed only while its provider says it runs.
async fn prepare_connection(
    this: &WeakEntity<ServerClient>,
    transport: &Transport,
    cx: &mut AsyncApp,
) -> Result<Option<Ssh>, MachineStatus> {
    let ssh = match transport {
        Transport::Local => return Ok(None),
        Transport::Ssh(target) => Ssh::new(target).map_err(|error| MachineStatus::Attention {
            error: format!("{error:#}").into(),
            hint: None,
        })?,
        Transport::Cloud { link, target } => cloud_ssh(link, target.as_deref(), cx).await?,
    };
    this.update(cx, |this, _| this.ssh = Some(ssh.clone())).ok();
    Ok(Some(ssh))
}

/// `ssh` to a provider's machine once this Mac's server lists it running: with its saved
/// target, or with the options its CLI gives.
async fn cloud_ssh(
    link: &CloudLink,
    target: Option<&str>,
    cx: &mut AsyncApp,
) -> Result<Ssh, MachineStatus> {
    let description = link.provider.description();
    let (machine, listed, options) = cx.update(|cx| {
        let local = Machines::local(cx);
        let local = local.read(cx);
        let state = local.cloud().provider(link.provider);
        let machine = state.and_then(|state| {
            state
                .machines
                .iter()
                .find(|machine| machine.id == link.machine)
                .cloned()
        });
        let listed = state.is_some_and(|state| state.listed_at.is_some());
        let options = machine
            .as_ref()
            .filter(|machine| machine.state.is_running() && target.is_none())
            .map(|_| {
                local.request(Request::CloudSshOptions {
                    provider: link.provider,
                    machine: link.machine.clone(),
                })
            });
        (machine, listed, options)
    });
    let machine = match machine {
        Some(machine) => machine,
        None if listed => {
            return Err(MachineStatus::Attention {
                error: format!("It isn't in your {} account anymore.", description.name).into(),
                hint: None,
            });
        }
        None => {
            return Err(MachineStatus::Reconnecting(
                format!("waiting for {} to list its machines", description.name).into(),
            ));
        }
    };
    if !machine.state.is_running() {
        return Err(MachineStatus::NotRunning(machine.state));
    }
    if let Some(target) = target {
        return Ssh::new(target).map_err(|error| MachineStatus::Attention {
            error: format!("{error:#}").into(),
            hint: None,
        });
    }
    let options = match options {
        Some(options) => match options.await {
            Ok(Response::SshOptions(options)) => options,
            Ok(response) => {
                return Err(MachineStatus::Reconnecting(
                    format!("expected SSH options, got {response:?}").into(),
                ));
            }
            Err(error) => {
                return Err(MachineStatus::Reconnecting(
                    format!(
                        "{} couldn't give its SSH options: {error:#}",
                        description.name
                    )
                    .into(),
                ));
            }
        },
        None => return Err(MachineStatus::NotRunning(machine.state)),
    };
    let name = format!("{}-{}", description.program, machine.name);
    let terminal_command = format!("{} ssh {}", description.program, machine.name);
    Ssh::with_options(&name, &options, &terminal_command).map_err(|error| {
        MachineStatus::Attention {
            error: format!("{error:#}").into(),
            hint: None,
        }
    })
}

/// The session, and whether the server is older than the one installed.
async fn connect(
    runtime: &tokio::runtime::Handle,
    ssh: Option<Ssh>,
    http_client: Arc<dyn HttpClient>,
    upload_progress: mpsc::UnboundedSender<UploadProgress>,
) -> Result<(Connection, agentz_client::Events, bool), SshError> {
    match ssh {
        None => connect_local(runtime)
            .await
            .map(|(connection, events)| {
                let is_outdated = local_server_is_outdated(&connection);
                (connection, events, is_outdated)
            })
            .map_err(|error| SshError {
                message: format!("{error:#}"),
                needs_attention: false,
                hint: None,
            }),
        Some(ssh) => runtime
            .spawn(async move {
                agentz_client::ssh::connect(
                    &ssh,
                    VERSION,
                    move |platform| remote_server_binary(http_client, platform),
                    ClientKind::App,
                    move |update| {
                        upload_progress.unbounded_send(update).ok();
                    },
                )
                .await
            })
            .await
            .map_err(|error| SshError {
                message: format!("the connection task ended: {error}"),
                needs_attention: false,
                hint: None,
            })?
            .map(|connected| {
                (
                    connected.connection,
                    connected.events,
                    connected.is_outdated,
                )
            }),
    }
}

/// Whether the binary next to the app changed since the server started from it, as after
/// `cargo build` or installing a new version.
fn local_server_is_outdated(connection: &Connection) -> bool {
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
