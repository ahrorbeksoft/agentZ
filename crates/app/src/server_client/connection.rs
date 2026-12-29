//! Keeping the connection up: connecting to this Mac's server, or to another machine over its
//! routes (this network, Tailscale, SSH, in that order), taking in the session and the
//! server's events, moving up to a better route as one answers, and reconnecting with
//! herdr's backoff when it drops. How a machine is reached is [`native`]'s, or in a browser,
//! `server_client/web.rs`'s: a WebSocket to the address it paired with.

#[cfg(not(target_family = "wasm"))]
mod native;

use std::time::Duration;

use agentz_client::Connection;
use agentz_client::routes::{Route, RouteKind};
use agentz_protocol::agents::RegistrySnapshot;
use agentz_protocol::artifacts::{Artifact, ArtifactId};
use agentz_protocol::{Event, ProjectsRevision, Request, Response, SessionSnapshot};
use anyhow::{Context as _, Result};
use futures::channel::{mpsc, oneshot};
use futures::future::{Fuse, FusedFuture as _};
use futures::{FutureExt as _, StreamExt as _};
use gpui::{AsyncApp, Context, WeakEntity};
use projects::ProjectsUpdate;
use web_time::Instant;

use util::ResultExt as _;

use crate::agent_icons::AgentIconStore;
use crate::thread_entity::unsent;

use super::first_flight::{FirstAnswers, FirstRequests};
use super::liveness::{CHECK_INTERVAL, Liveness, Verdict};
use super::relay_access;
#[cfg(target_family = "wasm")]
use super::web::{Connector, InstallOver};
use super::{
    ATTENTION_RETRY_DELAY, CheckConnection, MAX_RETRY_DELAY, MIN_RETRY_DELAY, MachineStatus,
    REMOTE_MAX_RETRY_DELAY, REMOTE_MIN_RETRY_DELAY, Retry, STABLE_CONNECTION_PERIOD, ServerClient,
    ServerClientEvent, Transport, WAKE_RECOVERY_PERIOD, WAKE_RETRY_DELAY,
};
#[cfg(not(target_family = "wasm"))]
use native::{Connector, InstallOver};
#[cfg(not(target_family = "wasm"))]
pub(super) use native::{runs_elsewhere, with_token};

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
        self.shared_general_applied = None;
        self.shared_auto_archive_applied = None;
        self.shared_subthreads_applied = None;
        self.shared_design_defaults_applied = None;
        self.shared_titles_sent = None;
        self.shared_cleanup_sent = None;
        self.shared_instructions_sent = None;
        self.page_theme_sent = None;
        self.watches_storage_sent = false;
        self.session_loaded = false;
        self.is_outdated = is_outdated;
        self.newer_server = None;
        self.status = MachineStatus::Online;
        self.is_trying = false;
        self.routes.checking = false;
        #[cfg(not(target_family = "wasm"))]
        {
            self.upload_progress = None;
        }
        self.queued_session_events = Some(Vec::new());
        self.send_storage_watch(cx);
        self.network.reconnected();
        self.send_network_watch(cx);
        self.ask_for_device_token(cx);
        self.learn_routes(cx);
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

    pub(super) fn disconnected(&mut self, status: MachineStatus, cx: &mut Context<Self>) {
        #[cfg(not(target_family = "wasm"))]
        let uploading = self.upload_progress.take().is_some();
        #[cfg(target_family = "wasm")]
        let uploading = false;
        let was_trying = std::mem::take(&mut self.is_trying);
        let changed = self.connection.is_some() || self.status != status || was_trying || uploading;
        self.connection = None;
        self.check_connection = None;
        self.routes.checking = false;
        self.drop_prefetched();
        self.status = status;
        self.queued_session_events = None;
        self.session_loaded = false;
        self.last_machine_load = None;
        if let Some(feed) = self.machine_load.as_ref().and_then(|feed| feed.upgrade()) {
            feed.update(cx, |feed, cx| feed.disconnected(cx));
        }
        if changed {
            cx.notify();
        }
    }

    fn apply_session(&mut self, response: Result<Response>, cx: &mut Context<Self>) {
        let session = match response {
            Ok(Response::Session(mut session)) => {
                // Told once: neither kept with the machine's copy, nor sent again.
                let unreadable = std::mem::take(&mut session.unreadable_files);
                if !unreadable.is_empty() {
                    cx.emit(ServerClientEvent::UnreadableFiles(unreadable));
                    self.send(agentz_protocol::Request::UnreadableFilesSeen, cx);
                }
                session
            }
            Ok(response) => {
                log::error!(
                    "expected {}'s session snapshot, got {response:?}",
                    self.label
                );
                return;
            }
            Err(error) => {
                log::error!("failed to subscribe to {}'s session: {error:#}", self.label);
                return;
            }
        };
        self.keep_session(&session, cx);
        self.take_session(session, false, cx);
        for event in self.queued_session_events.take().unwrap_or_default() {
            self.handle_event(event, cx);
        }
        self.session_loaded = true;
        self.make_removed_drafts_again(cx);
        cx.notify();
    }

    /// Makes the new threads again that the server removed before their first message got there,
    /// each a draft with it.
    pub(crate) fn make_removed_drafts_again(&self, cx: &mut Context<Self>) {
        let drafts = unsent::removed_drafts(self, cx);
        if drafts.is_empty() {
            return;
        }
        let store = self.projects.clone();
        cx.spawn(async move |_, cx| {
            for draft in drafts {
                draft
                    .make_again(&store, cx)
                    .await
                    .context("making a draft again for its message")
                    .log_err();
            }
        })
        .detach();
    }

    /// Draws the session kept in the machine's local copy until the server's comes.
    pub(super) fn restore_session(&mut self, session: SessionSnapshot, cx: &mut Context<Self>) {
        self.take_session(session, true, cx);
    }

    /// Takes in a session snapshot: the server's, or with `kept`, the one kept from before.
    fn take_session(&mut self, session: SessionSnapshot, kept: bool, cx: &mut Context<Self>) {
        self.note_projects_revision(session.projects_revision);
        let projects_revision = session.projects_revision.revision;
        self.projects.update(cx, |store, cx| {
            match session.projects_thread_ids {
                // What changed since the copy this client resumed from.
                Some(thread_ids) => store.apply_update(
                    ProjectsUpdate {
                        changed: session.projects,
                        thread_ids,
                        revision: projects_revision,
                    },
                    cx,
                ),
                None if kept => store.set_kept_snapshot(session.projects, cx),
                None => store.set_snapshot(session.projects, cx),
            }
        });
        // Left out when it's the copy this client has.
        if let Some(registry) = session.registry {
            self.set_registry(registry, cx);
        }
        self.set_agent_settings(session.agent_settings, cx);
        self.set_accounts(session.accounts, cx);
        self.set_skills(session.skills, cx);
        self.set_instructions(session.instructions, session.instructions_warnings, cx);
        self.set_mcp_servers(session.mcp_servers, cx);
        self.set_machine_icon_state(session.machine_icon, cx);
        self.set_https_exit(session.https_exit, cx);
        self.set_title_generation(session.title_generation, cx);
        self.set_storage(session.storage, cx);
        self.set_artifacts(session.artifacts, cx);
        self.set_model_preferences_state(session.model_preferences, cx);
        self.set_acp_v2_state(session.acp_v2, cx);
        self.set_prompt_suggestions_state(session.prompt_suggestions, cx);
        self.set_continue_after_restarts_state(session.continue_after_restarts, cx);
        self.set_approve_in_bypass_state(session.approve_in_bypass, cx);
        self.set_native_subagents_state(session.native_subagents, cx);
        self.set_subthread_limit_state(session.subthread_limit, cx);
        self.set_auto_archive_state(session.auto_archive_days, cx);
        self.set_design_settings_state(session.design_settings, cx);
        self.set_always_allowed_tools_state(session.always_allowed_tools, cx);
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
                    | Event::Instructions { .. }
                    | Event::McpServers(_)
                    | Event::MachineIcon(_)
                    | Event::HttpsExit(_)
                    | Event::TitleGeneration(_)
                    | Event::Storage(_)
                    | Event::Artifacts(_)
                    | Event::ModelPreferences(_)
                    | Event::AcpV2(_)
                    | Event::PromptSuggestions(_)
                    | Event::ContinueAfterRestarts(_)
                    | Event::ApproveInBypass(_)
                    | Event::NativeSubagents(_)
                    | Event::SubthreadLimit(_)
                    | Event::AutoArchive(_)
                    | Event::DesignSettings(_)
                    | Event::AlwaysAllowedTools(_)
            )
        {
            queued.push(event);
            return;
        }
        match event {
            Event::Projects(update) => {
                if let Some(revision) = self.projects_revision() {
                    self.note_projects_revision(ProjectsRevision {
                        revision: update.revision,
                        ..revision
                    });
                }
                self.projects
                    .update(cx, |store, cx| store.apply_update(update, cx));
                self.local_copy_changed(cx);
            }
            Event::Registry(registry) => self.set_registry(registry, cx),
            Event::AgentSettings(agent_settings) => self.set_agent_settings(agent_settings, cx),
            Event::Accounts(update) => self.update_accounts(update, cx),
            Event::Skills(skills) => self.set_skills(skills, cx),
            Event::Instructions { settings, warnings } => {
                self.set_instructions(settings, warnings, cx)
            }
            Event::McpServers(mcp_servers) => self.set_mcp_servers(mcp_servers, cx),
            Event::MachineIcon(icon) => self.set_machine_icon_state(icon, cx),
            Event::HttpsExit(on) => self.set_https_exit(on, cx),
            Event::ModelPreferences(preferences) => {
                self.set_model_preferences_state(preferences, cx)
            }
            Event::AcpV2(acp_v2) => self.set_acp_v2_state(acp_v2, cx),
            Event::PromptSuggestions(enabled) => self.set_prompt_suggestions_state(enabled, cx),
            Event::ContinueAfterRestarts(enabled) => {
                self.set_continue_after_restarts_state(enabled, cx)
            }
            Event::ApproveInBypass(enabled) => self.set_approve_in_bypass_state(enabled, cx),
            Event::NativeSubagents(enabled) => self.set_native_subagents_state(enabled, cx),
            Event::SubthreadLimit(limit) => self.set_subthread_limit_state(limit, cx),
            Event::AutoArchive(days) => self.set_auto_archive_state(days, cx),
            Event::DesignSettings(settings) => self.set_design_settings_state(settings, cx),
            Event::AlwaysAllowedTools(tools) => self.set_always_allowed_tools_state(tools, cx),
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
                // A design's picks count too, which only its page shows.
                let before = &self.artifacts.artifacts;
                let changed: Vec<ArtifactId> = artifacts
                    .artifacts
                    .iter()
                    .filter(|artifact| !before.contains(artifact))
                    .map(|artifact| artifact.id.clone())
                    .collect();
                let deleted: Vec<ArtifactId> = before
                    .iter()
                    .filter(|known| artifacts.artifacts.iter().all(|now| now.id != known.id))
                    .map(|artifact| artifact.id.clone())
                    .collect();
                self.set_artifacts(artifacts, cx);
                if !changed.is_empty() || !deleted.is_empty() {
                    cx.emit(ServerClientEvent::ArtifactsChanged { changed, deleted });
                }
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
                let Some(update) = self.keep_prefetched_update(connection, update) else {
                    return;
                };
                if let Some(thread) = self.threads.get(&connection).and_then(|t| t.upgrade()) {
                    thread.update(cx, |thread, cx| thread.apply_update(update, cx));
                    self.local_copy_changed(cx);
                }
            }
            Event::ConnectionClosed(connection) => {
                self.forget_local_copy(connection, cx);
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
                self.last_machine_load = Some(load.clone());
                if let Some(feed) = self.machine_load.as_ref().and_then(|feed| feed.upgrade()) {
                    feed.update(cx, |feed, cx| feed.apply(load, cx));
                }
            }
            Event::RelayToolCall(call) => cx.emit(ServerClientEvent::RelayToolCall(call)),
            Event::StopRelayedCommand { machine, command } => {
                cx.emit(ServerClientEvent::StopRelayedCommand { machine, command })
            }
            Event::AppCall { call_id, call } => {
                cx.emit(ServerClientEvent::AppCall { call_id, call })
            }
            Event::ActivityChanged => cx.emit(ServerClientEvent::ActivityChanged),
        }
    }
}

/// How often, while connected, the round trip is measured and the routes above the one in
/// use are tried (t3code moves back up as a route answers).
/// A browser does so more seldom, for a phone's battery: each try opens a connection over every
/// route above, and it tries at once anyway when its network changes or its page shows again.
const PROBE_INTERVAL: Duration = if cfg!(target_family = "wasm") {
    Duration::from_secs(180)
} else {
    Duration::from_secs(30)
};

/// Which of the routes below the one in use a probe checks, besides trying those above it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum ProbeDepth {
    /// Every [`PROBE_INTERVAL`]: those that say who answers there without being connected to.
    Regular,
    /// Once connected, as the routes change and as Settings shows them, for how each stands:
    /// also those that take a whole connection to ask, a Cloud Relay's, which goes through the
    /// user's account and is one more client on the machine's server each time.
    Network,
    /// Check Now: SSH too.
    Full,
}

impl ProbeDepth {
    /// Whether it checks `route`, one below the route in use.
    #[cfg(not(target_family = "wasm"))]
    pub(super) fn checks(self, route: &Route) -> bool {
        if route.kind.is_network() {
            !route.is_websocket() || self >= ProbeDepth::Network
        } else {
            route.kind == RouteKind::Ssh && self == ProbeDepth::Full
        }
    }
}

/// How long a connection left for a better route may take to answer what was asked over it
/// before it's closed all the same.
const ANSWERS_AFTER_MOVING: Duration = Duration::from_secs(60);

/// Closes a connection left for a better route once what was asked over it is answered (a
/// prompt, an upload, a file read), so moving up fails none of it; what's asked from now on
/// goes over the new one, which subscribed again.
fn answer_waiting_then_close(
    connection: Connection,
    mut events: agentz_client::Events,
    cx: &mut AsyncApp,
) {
    let limit = cx.background_executor().timer(ANSWERS_AFTER_MOVING);
    cx.spawn(async move |_| {
        futures::select_biased! {
            () = events.answer_waiting().fuse() => {}
            _ = limit.fuse() => log::info!("closing the route left with requests unanswered"),
        }
        connection.close();
    })
    .detach();
}

/// A connection over one of the machine's routes.
pub(super) struct Connected {
    pub(super) connection: Connection,
    pub(super) events: agentz_client::Events,
    pub(super) is_outdated: bool,
    pub(super) route: Route,
    /// On a network route of a machine with SSH: where its server is installed, as SSH
    /// connecting would, which then tells whether the one running is outdated.
    pub(super) install_over: Option<InstallOver>,
    /// The answers to what was asked as it opened.
    pub(super) first: FirstAnswers,
}

/// What one route did when tried while connected.
pub(super) struct ProbeNote {
    pub(super) route: Route,
    pub(super) answers: bool,
    pub(super) round_trip: Option<Duration>,
    pub(super) failure: Option<super::routes::RouteFailure>,
}

/// What trying the routes again while connected found.
pub(super) struct Probe {
    pub(super) notes: Vec<ProbeNote>,
    /// A higher route that connected, to move to.
    pub(super) moved: Option<Connected>,
}

pub(super) async fn maintain_connection(
    this: WeakEntity<ServerClient>,
    transport: Transport,
    cx: &mut AsyncApp,
) {
    // The copy kept from before is drawn first, and the first flight resumes from it.
    ServerClient::load_local_copy(&this, cx).await;
    let connector = Connector::new(cx);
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
        let upload_progress = connector.show_upload_progress(&this, cx);
        let moved_up = moved.is_some();
        let connected = match moved.take() {
            Some(connected) => Ok(connected),
            None => {
                let shown = this.update(cx, |this, cx| {
                    if !this.is_connecting() {
                        this.is_trying = true;
                        cx.notify();
                    }
                });
                if shown.is_err() {
                    return;
                }
                let Some(connected) = connector.connect(&this, &upload_progress, cx).await else {
                    return;
                };
                connected
            }
        };
        let status = match connected {
            Ok(Connected {
                connection,
                mut events,
                is_outdated,
                route,
                install_over,
                first,
            }) => {
                let connected_at = Instant::now();
                let FirstAnswers { session, threads } = first;
                let session = match session {
                    Some(session) => session,
                    None => {
                        let Ok((registry_hash, projects)) = this.read_with(cx, |this, cx| {
                            (
                                this.registry.read(cx).known_hash(),
                                this.resumed_projects_revision(),
                            )
                        }) else {
                            return;
                        };
                        connection
                            .request(FirstRequests::session_request(registry_hash, projects))
                            .boxed()
                    }
                };
                let (check_connection, mut check_requests) = mpsc::unbounded();
                if this
                    .update(cx, |this, cx| {
                        this.check_connection = Some(check_connection);
                        let before = this.routes.in_use.replace(route.clone());
                        this.routes.prefer_answered = false;
                        this.routes.dropped_at = None;
                        this.note_route(&route, true, None, None, cx);
                        if before.as_ref() != Some(&route) && route.kind != RouteKind::Local {
                            let text = this.connected_over_text(&route);
                            this.note_route_change(text, cx);
                        }
                        this.connected(connection.clone(), is_outdated, cx);
                        this.keep_prefetched(threads, cx);
                        this.remember_route(&route, cx);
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
                if let Some(install_over) = install_over {
                    connector.install_over(&this, install_over, &connection, upload_progress, cx);
                }
                let mut liveness = Liveness::new(route.kind);
                // This computer's own socket has no route above it and shows no round trip, so
                // it's probed only when asked.
                let is_probed = route.kind != RouteKind::Local;
                // The first measures the round trip at once.
                let mut depth = ProbeDepth::Network;
                let mut probing = if is_probed {
                    connector.probe(&this, &connection, &route, depth, cx)
                } else {
                    Fuse::terminated()
                };
                let mut probe_timer = if is_probed {
                    cx.background_executor().timer(PROBE_INTERVAL).fuse()
                } else {
                    Fuse::terminated()
                };
                let mut health_timer = cx.background_executor().timer(CHECK_INTERVAL).fuse();
                // Over Cloud Relay the account's access lasts minutes: it's renewed while
                // connected, and the server closes the connection once it isn't.
                let mut renew_timer = if route.kind == RouteKind::Relay {
                    cx.background_executor()
                        .timer(relay_access::RENEW_INTERVAL)
                        .fuse()
                } else {
                    Fuse::terminated()
                };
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
                        _ = health_timer => {
                            health_timer = cx.background_executor().timer(CHECK_INTERVAL).fuse();
                            // Any frame shows it's alive; a ping goes only after a quiet spell.
                            match liveness.check(connection.since_last_frame(), Instant::now()) {
                                Verdict::Fine => {}
                                Verdict::Ping => drop(connection.request(Request::Ping)),
                                Verdict::Dead => {
                                    connection.close();
                                    break "agentz-server stopped answering";
                                }
                            }
                        }
                        _ = renew_timer => {
                            renew_timer = cx
                                .background_executor()
                                .timer(relay_access::RENEW_INTERVAL)
                                .fuse();
                            let (this, route) = (this.clone(), route.clone());
                            cx.spawn(async move |cx| {
                                relay_access::renew(&this, &route, cx)
                                    .await
                                    .context("renewing Cloud Relay access")
                                    .log_err();
                            })
                            .detach();
                        }
                        check = check_requests.next() => {
                            let now = Instant::now();
                            let pings = match check {
                                Some(CheckConnection::AnswerDue) => liveness.answer_is_due(now),
                                Some(CheckConnection::Woke) | None => liveness.ping_now(now),
                            };
                            if pings {
                                drop(connection.request(Request::Ping));
                            }
                        }
                        full = probe_requests.next() => {
                            // Asked for now (Check Now, the routes changed, a route found):
                            // a probe in flight tries the routes as they were, so it's
                            // started again, or a route switched on waited for the next one.
                            // Check Now's stays one.
                            let was_full = depth == ProbeDepth::Full && !probing.is_terminated();
                            depth = if full.unwrap_or(false) || was_full {
                                ProbeDepth::Full
                            } else {
                                ProbeDepth::Network
                            };
                            probing = connector.probe(&this, &connection, &route, depth, cx);
                        }
                        _ = probe_timer => {
                            probe_timer = cx.background_executor().timer(PROBE_INTERVAL).fuse();
                            if probing.is_terminated() {
                                depth = ProbeDepth::Regular;
                                probing = connector.probe(&this, &connection, &route, depth, cx);
                            }
                        }
                        probe = probing => {
                            let left = route.clone();
                            let mut probe = probe;
                            // A route switched off as it connected isn't moved to.
                            let applied = this.update(cx, |this, cx| {
                                if depth == ProbeDepth::Full {
                                    this.routes.checking = false;
                                    cx.notify();
                                }
                                if probe
                                    .moved
                                    .as_ref()
                                    .is_some_and(|better| this.is_left_behind(&better.route))
                                {
                                    probe.moved = None;
                                }
                                for note in probe.notes {
                                    this.note_route(
                                        &note.route,
                                        note.answers,
                                        note.round_trip,
                                        note.failure,
                                        cx,
                                    );
                                }
                                if let Some(better) = &probe.moved {
                                    this.note_route_change(
                                        format!(
                                            "moved to {} {} from {}",
                                            better.route.kind.label(),
                                            better.route.shown,
                                            left.kind.label()
                                        ),
                                        cx,
                                    );
                                }
                                this.is_left_behind(&left)
                            });
                            let Ok(left_behind) = applied else {
                                return;
                            };
                            if let Some(better) = probe.moved {
                                moved = Some(better);
                                break "moved to a better route";
                            }
                            // Switched off, or another held, and no route to try answered:
                            // it's left all the same, and the next attempt tries the rest.
                            if left_behind {
                                connection.close();
                                break "its route was switched off";
                            }
                        }
                    }
                };
                if moved.is_some() {
                    answer_waiting_then_close(connection, events, cx);
                    continue;
                }
                // The server said why it won't go on, which connecting again at once wouldn't
                // change.
                let refused = events.closing_reason().map(str::to_string);
                let connected_for = connected_at.elapsed();
                // Brief connections don't reset the backoff, so a server that keeps dropping
                // isn't hammered.
                if connected_for >= STABLE_CONNECTION_PERIOD || transport == Transport::Local {
                    delay = min_delay;
                }
                // A drop is tried again at once, over the routes that answered the last
                // check first (`design/connections`, topic 5 A); Reconnect starts from the
                // top of the order.
                let asked = this
                    .update(cx, |this, cx| this.dropped(&route, status, cx))
                    .unwrap_or(true);
                let status = match refused.clone() {
                    Some(reason) => MachineStatus::Attention {
                        error: reason.into(),
                        hint: None,
                    },
                    None => MachineStatus::Reconnecting(status.into()),
                };
                // A route that flapped is tried last for a while, so the next attempt goes to
                // the next route; one that keeps flapping with nowhere else to go waits out
                // the backoff.
                let at_once = !asked
                    && refused.is_none()
                    && this
                        .update(cx, |this, cx| {
                            this.note_flap(&route, connected_for, moved_up, cx).at_once
                        })
                        .unwrap_or(false);
                if at_once {
                    // No backoff: the quiet while it switches covers this attempt.
                    if this
                        .update(cx, |this, cx| {
                            this.disconnected(status.clone(), cx);
                            this.status = MachineStatus::Connecting;
                        })
                        .is_err()
                    {
                        return;
                    }
                    continue;
                }
                status
            }
            Err(status) => status,
        };
        let (retry_now, retry_requested) = oneshot::channel();
        let Ok((label, woke_recently)) = this.update(cx, |this, cx| {
            this.retry_now = Some(retry_now);
            this.disconnected(status.clone(), cx);
            let woke_recently = this
                .woke_at
                .is_some_and(|woke_at| woke_at.elapsed() < WAKE_RECOVERY_PERIOD);
            (this.label.clone(), woke_recently)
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
        log::warn!("{label}: {status:?}; retrying in {wait:?}");
        let mut asked = false;
        futures::select_biased! {
            retry = retry_requested.fuse() => {
                asked = retry == Ok(Retry::Asked);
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
                match asked {
                    true => this.status = MachineStatus::Connecting,
                    false => this.is_trying = true,
                }
                cx.notify();
            })
            .is_err()
        {
            return;
        }
    }
}
