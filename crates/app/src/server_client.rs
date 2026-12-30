//! The app's connection to one machine's `agentz-server`: this Mac's, started if it isn't
//! running, or another machine's over its routes (this network, Tailscale, SSH). It keeps the app's copies of that server's session
//! (projects, registry, agent settings) and of its open threads and terminals up to date, and
//! reconnects when the connection drops. While it's down, the copies stay as they were.

use std::collections::{BTreeMap, HashSet};
use std::time::Duration;
use web_time::Instant;

use agentz_client::Connection;
#[cfg(not(target_family = "wasm"))]
use agentz_client::ssh::{Ssh, UploadProgress};
use agentz_protocol::accounts::AgentAccount;
use agentz_protocol::agents::{AgentId, AgentSettings};
use agentz_protocol::artifacts::{
    Artifact, ArtifactId, ArtifactRequest, Artifacts, DesignDefaults, DesignSettings, PageTheme,
};
use agentz_protocol::instructions::Instructions;
use agentz_protocol::mcp_servers::McpServer;
use agentz_protocol::models::ModelPreferences;
use agentz_protocol::skills::Skill;
use agentz_protocol::storage::{CleanupRules, Storage};
use agentz_protocol::terminal::TerminalKey;
use agentz_protocol::title_generation::{TitleGeneration, TitleGenerationState};
use agentz_protocol::{
    CAPABILITY_HAND_OFF, ConnectionId, DirectoryListing, Event, MachineIcon, Peers, RelayToolCall,
    Request, Response,
};
use anyhow::{Result, anyhow};
use collections::HashMap;
use futures::FutureExt as _;
use futures::channel::{mpsc, oneshot};
use futures::future::BoxFuture;
use gpui::{App, AppContext as _, Context, Entity, EventEmitter, Task, WeakEntity};
use projects::ThreadId;
use ui::SharedString;
use util::ResultExt as _;

use crate::machines::MachineId;
use crate::project_store::ProjectStore;
use crate::registry_store::AgentRegistryStore;
use crate::shared_settings::{SharedAutoArchive, SharedGeneralSettings, SharedSubthreads};
use crate::terminal_entity::Terminal;
use crate::thread_entity::AgentThread;

mod agent_behavior;
#[cfg(not(target_family = "wasm"))]
mod bare_update;
#[cfg(any(target_family = "wasm", test))]
mod browser_routes;
mod connection;
mod cooldowns;
mod first_flight;
mod last_route;
mod liveness;
pub(crate) mod local_copy;
mod machine_load;
pub(crate) mod network;
mod relay_access;
mod route_control;
mod routes;
#[cfg(not(target_family = "wasm"))]
mod server_binary;
mod session_state;
mod settings_changes;
#[cfg(target_family = "wasm")]
pub(crate) mod web;

#[cfg(not(target_family = "wasm"))]
pub use bare_update::ServerFallback;
use connection::maintain_connection;
pub use machine_load::MachineLoadFeed;
#[cfg(not(target_family = "wasm"))]
pub(crate) use network::{keep_token, this_mac_name};
pub use routes::{FoundRoute, RouteSource, RouteStatus, route_icon, route_mark};
#[cfg(not(target_family = "wasm"))]
pub(crate) use server_binary::{release_server_binary, server_binary};
pub use session_state::SharedAccounts;

const MIN_RETRY_DELAY: Duration = Duration::from_millis(250);
const MAX_RETRY_DELAY: Duration = Duration::from_secs(5);
/// herdr's supervisor: remote machines back off from half a second to two minutes, retry every
/// 30 seconds while they need attention, and only reset the backoff after a minute connected.
const REMOTE_MIN_RETRY_DELAY: Duration = Duration::from_millis(500);
const REMOTE_MAX_RETRY_DELAY: Duration = Duration::from_secs(120);
const ATTENTION_RETRY_DELAY: Duration = Duration::from_secs(30);
const STABLE_CONNECTION_PERIOD: Duration = Duration::from_secs(60);
/// herdr's wake recovery: for a while after the Mac wakes, a machine that fails to connect is
/// tried again every couple of seconds, as Wi-Fi comes back.
const WAKE_RECOVERY_PERIOD: Duration = Duration::from_secs(30);
const WAKE_RETRY_DELAY: Duration = Duration::from_secs(2);
/// While a server takes over from the one before, connecting may still reach that one: for this
/// long after an update started, a machine too old to connect to is tried again right away.
const TAKEOVER_PERIOD: Duration = Duration::from_secs(20);
const TAKEOVER_RETRY_DELAY: Duration = Duration::from_millis(500);
/// How long a connection has to answer a ping after the Mac wakes (herdr's
/// `HEARTBEAT_TIMEOUT`).
const PING_TIMEOUT: Duration = Duration::from_secs(10);
#[cfg(not(target_family = "wasm"))]
const SERVER_BINARY_ENV_VAR: &str = "AGENTZ_SERVER_BIN";
#[cfg(not(target_family = "wasm"))]
/// A directory of `agentz-server-<rust target>` binaries for other machines.
const REMOTE_SERVERS_ENV_VAR: &str = "AGENTZ_REMOTE_SERVERS";
pub(crate) const VERSION: &str = env!("CARGO_PKG_VERSION");
#[cfg(not(target_family = "wasm"))]
/// The release this app was published as (`v0.4.0`), set by `.github/workflows/release.yml`.
/// Other machines' servers are downloaded from it. A development build has none, and carries
/// the servers it was built with instead.
pub(crate) const RELEASE_TAG: Option<&str> = option_env!("AGENTZ_RELEASE_TAG");

/// How the server is reached.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Transport {
    Local,
    /// An SSH target, and the routes found on the network for the machine.
    Ssh(String),
    /// Only the routes found on the network, or where it was paired: a machine added from
    /// Found.
    Network,
}

#[derive(Clone, Debug, PartialEq)]
pub enum MachineStatus {
    /// With no failure yet: at first, just after a drop, or when asked to connect again.
    Connecting,
    Online,
    /// Retrying after the error.
    Reconnecting(SharedString),
    /// Retrying won't help until the user does something (herdr's Attention).
    Attention {
        error: SharedString,
        hint: Option<SharedString>,
    },
    /// Its server speaks an older protocol, so the app can only update it, over the bare
    /// connection (round topic 9 A in `design/updates/`); its threads stay closed meanwhile.
    NeedsUpdate {
        server_version: SharedString,
    },
}

/// Why the wait before reconnecting was cut short.
#[derive(Debug, PartialEq)]
pub(crate) enum Retry {
    /// The user fixed what needed attention: the backoff starts over.
    Asked,
    /// The Mac woke: the network may need a moment, and the backoff stays.
    Woke,
    /// A way to the machine showed up: the backoff starts over, and until it connects it says
    /// why it's away, as nobody asked.
    Found,
}

/// Why a connection is asked to show it's alive.
#[derive(Debug, PartialEq)]
enum CheckConnection {
    /// The computer or the page woke, or the network changed.
    Woke,
    /// A message sent over it still waits for the server's answer.
    AnswerDue,
}

/// What came of asking a server to update.
#[derive(Debug, PartialEq)]
pub enum ServerUpdate {
    /// The server installed now is taking over; the connection drops and comes back to it.
    Started,
    /// These threads' turns are running, and would stop.
    TurnsRunning(Vec<String>),
    /// The server can't hand off, so updating restarts it, stopping these threads' turns
    /// (continued after) and this many terminals; nothing was done.
    WouldRestart { turns: Vec<String>, terminals: u32 },
}

pub enum ServerClientEvent {
    /// An agent on this machine wants a tool run on another.
    RelayToolCall(RelayToolCall),
    /// The agent's call that runs a command on another machine is gone, so it stops there.
    StopRelayedCommand { machine: String, command: String },
    /// Another machine's pages server needs this machine's artifacts answered.
    RelayArtifact {
        relay_id: u64,
        machine: String,
        request: ArtifactRequest,
    },
    /// A page asks agentZ to show its thread: on this machine, or on the one named.
    ShowThread {
        machine: Option<String>,
        thread_id: ThreadId,
    },
    /// An agent published an artifact or a new version of one while the app was connected.
    ArtifactPublished(Artifact),
    /// Artifacts were published again or picked in, or deleted, while the app was connected.
    ArtifactsChanged {
        changed: Vec<ArtifactId>,
        deleted: Vec<ArtifactId>,
    },
    /// A catalog tool needs what only the app can do (`design/agent-control-everything`).
    AppCall {
        call_id: u64,
        call: agentz_protocol::setup::AppCall,
    },
    /// The title the user asked for didn't come, and why.
    TitleFailed(String),
    /// The server's activity log changed ([`Event::ActivityChanged`]).
    ActivityChanged,
    /// Where the machine's server said it listens, to keep as its routes
    /// (`design/connections`, topic 7 D).
    LearnedAddresses(Vec<String>),
    /// The server's files that couldn't be read whole as it started, to tell the user of.
    UnreadableFiles(Vec<projects::UnreadableFile>),
}

pub struct ServerClient {
    machine: MachineId,
    label: SharedString,
    transport: Transport,
    connection: Option<Connection>,
    status: MachineStatus,
    /// Connecting again after a failure, which `status` goes on telling: the machine is as
    /// unreachable while it's tried as while the next try is waited for.
    is_trying: bool,
    /// The machine's server is older than the one installed there now, and keeps running
    /// until the user restarts it.
    is_outdated: bool,
    /// The version the machine's server runs when it speaks a newer protocol than this app,
    /// which refuses it: on This Mac, a server updated from elsewhere, whose app is installed
    /// with it, and this app then relaunches into that (`updates/catch_up.rs`).
    newer_server: Option<String>,
    /// The copies of the server's session.
    projects: Entity<ProjectStore>,
    registry: Entity<AgentRegistryStore>,
    agent_settings: BTreeMap<AgentId, AgentSettings>,
    /// Each agent's accounts, for those that have any, with `settings_changes` over the
    /// server's.
    accounts: SharedAccounts,
    settings_changes: settings_changes::SettingsChanges,
    /// Raised whenever `agent_settings` or `accounts` change, so views that derive from them
    /// (the model picker) redo their work only then, not on every notification.
    settings_revision: u64,
    /// agentZ's skills on this machine.
    skills: Vec<Skill>,
    /// The machine's instructions (Settings › Instructions), and the accounts whose own
    /// instructions file isn't the server's to write.
    instructions: Instructions,
    instructions_warnings: Vec<AgentAccount>,
    /// agentZ's MCP servers on this machine.
    mcp_servers: Vec<McpServer>,
    /// What kind of machine the server says it's on, and the kind chosen for it.
    machine_icon: MachineIcon,
    /// Whether the machine's Agent HTTPS exit listens, for other machines' Network exit.
    https_exit: bool,
    /// How the machine titles threads whose agent doesn't, and the CLIs it found for it.
    title_generation: TitleGenerationState,
    /// Threads whose title was asked to be regenerated, till the server answers.
    regenerating_titles: HashSet<ThreadId>,
    /// What agentZ keeps on the machine, as its server last measured it.
    storage: Storage,
    /// The machine's published artifacts, and where its pages server is.
    artifacts: Artifacts,
    /// The ids of the editors installed on the machine
    /// ([`agentz_protocol::editors::EDITORS`]), asked for of this Mac's server only.
    editors: Vec<String>,
    /// Open threads and login sessions, which get the server's updates.
    threads: HashMap<ConnectionId, WeakEntity<AgentThread>>,
    /// Terminals a view shows, which get the server's frames.
    terminals: HashMap<TerminalKey, WeakEntity<Terminal>>,
    /// The machine's load, while a view shows it.
    machine_load: Option<WeakEntity<MachineLoadFeed>>,
    /// The load last sampled this connection, for the next feed to start with.
    last_machine_load: Option<agentz_protocol::machine_load::MachineLoad>,
    /// Session events that arrived while the session snapshot was on its way.
    queued_session_events: Option<Vec<Event>>,
    /// The session snapshot arrived this connection, so what's kept reads as the server has it.
    session_loaded: bool,
    /// How far installing the server on the machine is, while connecting.
    #[cfg(not(target_family = "wasm"))]
    upload_progress: Option<UploadProgress>,
    /// Cuts the wait before the next attempt short.
    retry_now: Option<oneshot::Sender<Retry>>,
    /// Asks the connection to show it still works.
    check_connection: Option<mpsc::UnboundedSender<CheckConnection>>,
    /// When the Mac last woke from sleep.
    woke_at: Option<Instant>,
    /// When its server last started to hand over to a new one.
    update_started_at: Option<Instant>,
    /// What the server was last told of the other machines, this connection.
    peers_sent: Option<Peers>,
    /// Server-owned agent-behavior settings as last reported by this machine's server.
    model_preferences: BTreeMap<AgentId, ModelPreferences>,
    prompt_suggestions: bool,
    continue_after_restarts: bool,
    approve_in_bypass: bool,
    native_subagents: bool,
    subthread_limit: Option<u32>,
    auto_archive_days: Option<u32>,
    design_settings: DesignSettings,
    /// The catalog tools that change without asking on this machine.
    always_allowed_tools: Vec<String>,
    /// Shared values last reconciled on this connection, so another client's change isn't
    /// overwritten back while Shared itself hasn't changed.
    shared_general_applied: Option<SharedGeneralSettings>,
    shared_auto_archive_applied: Option<SharedAutoArchive>,
    shared_subthreads_applied: Option<SharedSubthreads>,
    shared_design_defaults_applied: Option<DesignDefaults>,
    /// Shared's thread titles and cleanup rules as last given, this connection, while the
    /// machine follows Shared.
    shared_titles_sent: Option<TitleGeneration>,
    shared_cleanup_sent: Option<CleanupRules>,
    /// Shared's instructions as last given, this connection, while the machine follows
    /// Shared for them.
    shared_instructions_sent: Option<Instructions>,
    /// The theme the server's pages were last given, this connection.
    page_theme_sent: Option<PageTheme>,
    /// Settings › Storage shows this machine, so its server measures what agentZ keeps.
    watches_storage: bool,
    /// What the server was last told of it, this connection.
    watches_storage_sent: bool,
    /// The machine's network access, for Settings › Sharing.
    network: network::NetworkState,
    /// The threads the connection subscribed to as it opened, until they take their answers.
    prefetched: first_flight::Prefetched,
    /// The machine's session and threads as last held, drawn at once and resumed from.
    local_copy: local_copy::LocalCopy,
    /// Where the threads' unsent messages are kept (`thread_entity/unsent.rs`). `None` in a
    /// test that keeps none.
    unsent_messages_folder: Option<std::path::PathBuf>,
    /// The ways the machine is reached, and how each did when last tried.
    routes: routes::RouteState,
    #[cfg(test)]
    sent_for_test: std::cell::RefCell<Vec<Request>>,
    /// Answers requests as the server would, for a test client.
    #[cfg(test)]
    answer_for_test: Option<Box<dyn Fn(&Request) -> Option<Response>>>,
    /// Leaves the requests `answer_for_test` doesn't know unanswered, as a slow server would.
    #[cfg(test)]
    holds_unanswered_for_test: bool,
    /// Has `answer_for_test`'s answers come after a time, as over a line, which other changes
    /// come before.
    #[cfg(test)]
    answers_after_for_test: Option<(gpui::BackgroundExecutor, std::time::Duration)>,
    /// The features a test client's server says it has, as a connection's welcome would.
    #[cfg(test)]
    capabilities_for_test: Vec<String>,
    /// The version a test client's server says it runs, as a connection's welcome would.
    #[cfg(test)]
    server_version_for_test: Option<String>,
    /// The hostname a test client's server says it has, as a connection's welcome would.
    #[cfg(test)]
    hostname_for_test: Option<String>,
    _maintain_connection: Task<()>,
}

impl EventEmitter<ServerClientEvent> for ServerClient {}

impl ServerClient {
    pub fn new(
        machine: MachineId,
        label: SharedString,
        transport: Transport,
        cx: &mut App,
    ) -> Entity<Self> {
        cx.new(|cx| {
            let this = cx.weak_entity();
            let projects = cx.new(|_| ProjectStore::new(machine, this.clone()));
            let registry = cx.new(|_| AgentRegistryStore::new(this));
            let connect_transport = transport.clone();
            Self {
                machine,
                label,
                transport,
                connection: None,
                status: MachineStatus::Connecting,
                is_trying: false,
                is_outdated: false,
                newer_server: None,
                projects,
                registry,
                agent_settings: BTreeMap::new(),
                accounts: BTreeMap::new(),
                settings_changes: Default::default(),
                settings_revision: 0,
                skills: Vec::new(),
                instructions: Instructions::default(),
                instructions_warnings: Vec::new(),
                mcp_servers: Vec::new(),
                machine_icon: MachineIcon::default(),
                https_exit: false,
                title_generation: TitleGenerationState::default(),
                regenerating_titles: HashSet::default(),
                storage: Storage::default(),
                artifacts: Artifacts::default(),
                editors: Vec::new(),
                threads: HashMap::default(),
                terminals: HashMap::default(),
                machine_load: None,
                last_machine_load: None,
                queued_session_events: None,
                session_loaded: false,
                #[cfg(not(target_family = "wasm"))]
                upload_progress: None,
                retry_now: None,
                check_connection: None,
                woke_at: None,
                update_started_at: None,
                peers_sent: None,
                model_preferences: BTreeMap::new(),
                prompt_suggestions: false,
                continue_after_restarts: true,
                approve_in_bypass: false,
                native_subagents: true,
                subthread_limit: Some(agentz_protocol::DEFAULT_SUBTHREAD_LIMIT),
                auto_archive_days: None,
                design_settings: DesignSettings::default(),
                always_allowed_tools: Vec::new(),
                shared_general_applied: None,
                shared_auto_archive_applied: None,
                shared_subthreads_applied: None,
                shared_design_defaults_applied: None,
                shared_titles_sent: None,
                shared_cleanup_sent: None,
                shared_instructions_sent: None,
                page_theme_sent: None,
                watches_storage: false,
                watches_storage_sent: false,
                network: Default::default(),
                prefetched: Default::default(),
                local_copy: Default::default(),
                unsent_messages_folder: crate::thread_entity::unsent::folder(),
                routes: Default::default(),
                #[cfg(test)]
                sent_for_test: Default::default(),
                #[cfg(test)]
                answer_for_test: None,
                #[cfg(test)]
                holds_unanswered_for_test: false,
                #[cfg(test)]
                answers_after_for_test: None,
                #[cfg(test)]
                capabilities_for_test: Vec::new(),
                #[cfg(test)]
                server_version_for_test: None,
                #[cfg(test)]
                hostname_for_test: None,
                _maintain_connection: cx.spawn(async move |this, cx| {
                    maintain_connection(this, connect_transport, cx).await
                }),
            }
        })
    }

    pub fn machine(&self) -> MachineId {
        self.machine
    }

    pub fn label(&self) -> &SharedString {
        &self.label
    }

    pub(crate) fn set_label(&mut self, label: SharedString, cx: &mut Context<Self>) {
        if self.label != label {
            self.label = label;
            cx.notify();
        }
    }

    #[cfg(not(target_family = "wasm"))]
    /// `ssh` to the machine, for forwarding its ports.
    pub fn ssh(&self) -> Option<Ssh> {
        match &self.transport {
            Transport::Local | Transport::Network => None,
            Transport::Ssh(target) => Ssh::new(target).log_err(),
        }
    }

    pub fn transport(&self) -> &Transport {
        &self.transport
    }

    pub fn projects(&self) -> &Entity<ProjectStore> {
        &self.projects
    }

    pub fn registry(&self) -> &Entity<AgentRegistryStore> {
        &self.registry
    }

    pub fn status(&self) -> &MachineStatus {
        &self.status
    }

    pub fn is_online(&self) -> bool {
        self.status == MachineStatus::Online
    }

    /// Whether it's being connected to now, rather than waiting to try again.
    pub fn is_connecting(&self) -> bool {
        self.status == MachineStatus::Connecting || self.is_trying
    }

    /// Whether what's kept of the machine's settings is the server's, this connection.
    pub fn is_session_loaded(&self) -> bool {
        self.is_online() && self.session_loaded
    }

    pub fn is_installed(&self, agent_id: &AgentId, cx: &App) -> bool {
        self.registry
            .read(cx)
            .install_state(agent_id)
            .is_installed()
    }

    /// The agent a new draft on this machine starts with: that of its newest thread, as t3code
    /// carries the user's last choice, or else the first installed.
    pub fn default_agent(&self, cx: &App) -> Option<AgentId> {
        let last_used = self
            .projects
            .read(cx)
            .threads()
            .iter()
            .filter(|thread| thread.terminal.is_none() && thread.task.is_none())
            .filter_map(|thread| {
                let agent_id = AgentId::new(thread.agent_id.clone()?);
                self.is_installed(&agent_id, cx)
                    .then_some((thread.created_at, thread.id, agent_id))
            })
            .max_by_key(|(created_at, thread_id, _)| (*created_at, *thread_id))
            .map(|(_, _, agent_id)| agent_id);
        last_used.or_else(|| {
            self.registry
                .read(cx)
                .agents()
                .iter()
                .find(|agent| {
                    agent.supports_current_platform() && self.is_installed(agent.id(), cx)
                })
                .map(|agent| agent.id().clone())
        })
    }

    /// The editors installed on this Mac (or this computer, for a browser), as last asked ([`Self::refresh_editors`]).
    pub fn editors(&self) -> &[String] {
        &self.editors
    }

    /// Asks this Mac's server which editors are installed, which Open in Editor lists, or in a
    /// browser, a machine's it reaches on this computer. An editor installed later shows up the
    /// next time it's asked.
    pub fn refresh_editors(&mut self, cx: &mut Context<Self>) {
        let on_this_computer = cfg!(target_family = "wasm")
            && self
                .routes
                .in_use
                .as_ref()
                .is_some_and(|route| crate::machine_files::is_loopback(&route.address));
        if self.transport != Transport::Local && !on_this_computer {
            return;
        }
        let response = self.request(Request::ListEditors);
        cx.spawn(async move |this, cx| {
            let editors = match response.await {
                Ok(Response::Editors(editors)) => editors,
                Ok(response) => {
                    log::error!("expected the editors, got {response:?}");
                    return;
                }
                Err(error) => {
                    log::error!("couldn't list the editors: {error:#}");
                    return;
                }
            };
            this.update(cx, |this, cx| {
                if this.editors != editors {
                    this.editors = editors;
                    cx.notify();
                }
            })
            .log_err();
        })
        .detach();
    }

    pub fn connection(&self) -> Option<&Connection> {
        self.connection.as_ref()
    }

    #[cfg(not(target_family = "wasm"))]
    /// How far installing the server on the machine is, while connecting to it.
    pub fn upload_progress(&self) -> Option<UploadProgress> {
        self.upload_progress.filter(|_| self.is_connecting())
    }

    pub fn is_outdated(&self) -> bool {
        self.is_outdated && self.is_online()
    }

    /// The version of agentZ the machine's server runs, when it speaks a newer protocol than
    /// this app and so refused it.
    #[cfg_attr(
        target_family = "wasm",
        allow(dead_code, reason = "a browser has no own server")
    )]
    pub fn newer_server(&self) -> Option<&str> {
        self.newer_server.as_deref()
    }

    /// Whether Update Server has something to do: the server is older than the one installed,
    /// or too old to connect to.
    pub fn needs_update(&self) -> bool {
        self.is_outdated() || matches!(self.status, MachineStatus::NeedsUpdate { .. })
    }

    /// Whether the machine's server runs under its boot service's launcher.
    pub fn runs_as_service(&self) -> bool {
        self.connection
            .as_ref()
            .is_some_and(|connection| connection.welcome().service)
    }

    /// This Mac's server when it runs from another binary than the app's (one the install
    /// script or a shell started), with its version: Update Server hands it over to the app's.
    pub fn runs_elsewhere(&self) -> Option<(std::path::PathBuf, String)> {
        if self.transport != Transport::Local {
            return None;
        }
        #[cfg(target_family = "wasm")]
        return None;
        #[cfg(not(target_family = "wasm"))]
        let welcome = self.connection.as_ref()?.welcome();
        #[cfg(not(target_family = "wasm"))]
        connection::runs_elsewhere(welcome)
            .map(|executable| (executable, welcome.server_version.clone()))
    }

    /// The turns in progress, by their threads.
    pub fn running_turns(&self, cx: &App) -> Vec<String> {
        let store = self.projects.read(cx);
        store
            .threads()
            .iter()
            .filter(|thread| store.is_thread_working(thread.id))
            .map(|thread| format!("the turn in {}", thread.title))
            .collect()
    }

    /// The programs running in terminals: in front of a thread's terminal or drawer's shell.
    pub fn running_terminals(&self, cx: &App) -> Vec<String> {
        let store = self.projects.read(cx);
        let mut running = Vec::new();
        for thread in store.threads() {
            running.extend(store.terminal_command(thread.id).map(str::to_string));
            running.extend(
                store
                    .drawer_commands(thread.id)
                    .map(|(_, command)| command.to_string()),
            );
        }
        running
    }

    /// The version of agentZ the machine's server runs.
    pub fn server_version(&self) -> Option<&str> {
        #[cfg(test)]
        if let Some(version) = &self.server_version_for_test {
            return Some(version);
        }
        if let MachineStatus::NeedsUpdate { server_version } = &self.status {
            return Some(server_version);
        }
        self.connection
            .as_ref()
            .map(|connection| connection.welcome().server_version.as_str())
    }

    /// The hostname of the machine the server runs on, which its setup cards name.
    pub fn hostname(&self) -> Option<&str> {
        #[cfg(test)]
        if let Some(hostname) = &self.hostname_for_test {
            return Some(hostname);
        }
        self.connection
            .as_ref()
            .map(|connection| connection.welcome().machine.hostname.as_str())
    }

    /// Stops the machine's server. The connection drops, and reconnecting starts the server
    /// installed now.
    pub fn restart_server(&self, cx: &App) {
        self.send(Request::Shutdown, cx);
    }

    /// Whether Update Server can reach the server: connected, or too old to connect to,
    /// which takes it over the bare connection.
    pub fn can_update_server(&self) -> bool {
        matches!(self.status, MachineStatus::NeedsUpdate { .. }) || self.is_online()
    }

    /// Whether updating the server restarts it rather than handing its terminals and agents
    /// over live: a server that can't hand off (Windows', round topic 8 A in
    /// `design/windows/`). Its turns continue after, and its terminals start again.
    pub fn restarts_to_update(&self) -> bool {
        self.is_online() && !self.has_capability(CAPABILITY_HAND_OFF)
    }

    /// Has the server hand its terminals to the binary installed now and exit, as herdr's
    /// server handoff does. Agents start again in the new server and load their sessions. A
    /// turn that's running stops only with `stop_running_turns`. A server too old to connect
    /// to is asked over a bare connection of its own. One that can't hand off restarts into
    /// the binary instead ([`Self::restarts_to_update`]), only with `stop_running_turns`.
    pub fn update_server(&self, stop_running_turns: bool, cx: &App) -> Task<Result<ServerUpdate>> {
        self.update_server_to(None, stop_running_turns, cx)
    }

    /// [`Self::update_server`], this Mac's server handing off to `executable` in place of the
    /// app's own: the server of an update installed in the app's place.
    #[cfg_attr(target_family = "wasm", allow(unused_variables))]
    pub fn update_server_to(
        &self,
        executable: Option<std::path::PathBuf>,
        stop_running_turns: bool,
        cx: &App,
    ) -> Task<Result<ServerUpdate>> {
        if matches!(self.status, MachineStatus::NeedsUpdate { .. }) {
            // A server too old to connect to is updated over a bare connection.
            #[cfg(target_family = "wasm")]
            {
                let plan = self.connection_plan().with_relay_access(cx);
                return cx.spawn(async move |_| web::hand_off(plan, stop_running_turns).await);
            }
            #[cfg(not(target_family = "wasm"))]
            {
                let transport = self.transport.clone();
                let plan = self.connection_plan().with_relay_access(cx);
                return cx.background_spawn(bare_update::hand_off(
                    transport,
                    plan,
                    stop_running_turns,
                ));
            }
        }
        // This Mac's server goes over to the app's binary, wherever it runs from now.
        let executable = match self.transport {
            #[cfg(not(target_family = "wasm"))]
            Transport::Local => executable.or_else(|| server_binary().log_err()),
            _ => None,
        };
        let response = self.request(Request::HandOff {
            stop_running_turns,
            executable,
        });
        cx.background_spawn(async move {
            match response.await? {
                Response::Ok => Ok(ServerUpdate::Started),
                Response::TurnsRunning(threads) => Ok(ServerUpdate::TurnsRunning(threads)),
                Response::WouldRestart { turns, terminals } => {
                    Ok(ServerUpdate::WouldRestart { turns, terminals })
                }
                response => Err(anyhow!("unexpected response: {response:?}")),
            }
        })
    }

    /// The browser's [`Self::update_server_from_release`]: it has no copy of a server to send
    /// when the machine can't reach the release.
    #[cfg(target_family = "wasm")]
    pub fn update_server_from_release(
        &self,
        version: String,
        stop_running_turns: bool,
        steps: mpsc::UnboundedSender<agentz_protocol::bare::UpdateStep>,
        cx: &App,
    ) -> Task<Result<agentz_protocol::bare::BareResult>> {
        let plan = self.connection_plan().with_relay_access(cx);
        cx.spawn(async move |_| web::update_to(plan, version, stop_running_turns, steps).await)
    }

    #[cfg(not(target_family = "wasm"))]
    /// Has the server download `version` itself and hand off to it, over a bare connection
    /// of its own, so a server too old to connect to takes it too (`design/updates/` topic 7
    /// A); `fallback` gives the app's copy when it can't reach the release. Steps go to
    /// `steps`.
    pub fn update_server_from_release(
        &self,
        version: String,
        stop_running_turns: bool,
        fallback: ServerFallback,
        steps: mpsc::UnboundedSender<agentz_protocol::bare::UpdateStep>,
        cx: &App,
    ) -> Task<Result<agentz_client::bare::BareResult>> {
        let transport = self.transport.clone();
        let plan = self.connection_plan().with_relay_access(cx);
        cx.background_spawn(bare_update::update_to(
            transport,
            plan,
            version,
            stop_running_turns,
            fallback,
            steps,
        ))
    }

    /// Which server is running: its process and version. It changes once a hand-off is done.
    pub fn running_server(&self) -> (Option<u32>, Option<String>) {
        (
            self.connection
                .as_ref()
                .map(|connection| connection.welcome().pid),
            self.server_version().map(str::to_string),
        )
    }

    /// Tries again now instead of waiting out the backoff, as after fixing what needed
    /// attention.
    pub fn retry(&mut self) {
        self.stop_waiting(Retry::Asked);
    }

    /// Connects to the server that's taking over from the one an update was asked of. A
    /// machine too old to connect to waits to retry otherwise.
    pub fn retry_after_update(&mut self) {
        self.update_started_at = Some(Instant::now());
        self.retry();
    }

    /// How long to wait before connecting again once it failed, or was refused, as `status`
    /// says, with `backoff` for one that's only gone.
    fn retry_wait(&self, status: &MachineStatus, backoff: Duration) -> Duration {
        let since = |at: Option<Instant>, period| at.is_some_and(|at| at.elapsed() < period);
        match status {
            MachineStatus::NeedsUpdate { .. } if since(self.update_started_at, TAKEOVER_PERIOD) => {
                TAKEOVER_RETRY_DELAY
            }
            MachineStatus::Attention { .. } | MachineStatus::NeedsUpdate { .. } => {
                ATTENTION_RETRY_DELAY
            }
            _ if since(self.woke_at, WAKE_RECOVERY_PERIOD) => backoff.min(WAKE_RETRY_DELAY),
            _ => backoff,
        }
    }

    fn stop_waiting(&mut self, why: Retry) {
        if let Some(retry_now) = self.retry_now.take() {
            retry_now.send(why).ok();
        }
    }

    /// herdr's wake recovery. An SSH connection may have died while the Mac slept, which ssh's
    /// keepalives notice only a minute later, so a connection is asked to answer now, and a
    /// machine waiting to reconnect is tried now. A socket on this Mac doesn't go stale.
    pub fn system_woke(&mut self) {
        self.recover();
    }

    /// A message sent has waited a while for the server's answer: the connection may be dead
    /// without either side having heard of it.
    pub fn answer_is_due(&self) {
        if self.transport != Transport::Local
            && let Some(check_connection) = &self.check_connection
        {
            check_connection
                .unbounded_send(CheckConnection::AnswerDue)
                .ok();
        }
    }

    /// The Mac joined another network or left one (`machines/network_change.rs`; t3code's
    /// `NetworkChanged`): as on wake, the connection may be dead, a route above it may answer
    /// now (home again), and a machine waiting to reconnect may be reached. A browser has
    /// its page's `online` event, which GPUI's web platform reports as a wake.
    #[cfg(not(target_family = "wasm"))]
    pub fn network_changed(&mut self) {
        self.recover();
    }

    fn recover(&mut self) {
        if self.transport == Transport::Local {
            return;
        }
        self.woke_at = Some(Instant::now());
        if let Some(check_connection) = &self.check_connection {
            check_connection.unbounded_send(CheckConnection::Woke).ok();
        }
        // Home again after the Mac slept elsewhere: a better route may answer now.
        if let Some(probe_now) = &self.routes.probe_now {
            probe_now.unbounded_send(false).ok();
        }
        self.stop_waiting(Retry::Woke);
    }

    /// Whether the connected server has the feature. One can lack what its platform does.
    pub fn has_capability(&self, capability: &str) -> bool {
        #[cfg(test)]
        if self
            .capabilities_for_test
            .iter()
            .any(|known| known == capability)
        {
            return true;
        }
        self.connection.as_ref().is_some_and(|connection| {
            connection
                .welcome()
                .capabilities
                .iter()
                .any(|known| known == capability)
        })
    }

    /// Sends a request now; the future waits for the answer. It fails at once while
    /// disconnected.
    pub fn request(&self, request: Request) -> BoxFuture<'static, Result<Response>> {
        #[cfg(test)]
        self.sent_for_test.borrow_mut().push(request.clone());
        #[cfg(test)]
        if let Some(response) = self
            .answer_for_test
            .as_ref()
            .and_then(|answer| answer(&request))
        {
            if let Some((executor, time)) = &self.answers_after_for_test {
                let timer = executor.timer(*time);
                return async move {
                    timer.await;
                    Ok(response)
                }
                .boxed();
            }
            return futures::future::ready(Ok(response)).boxed();
        }
        #[cfg(test)]
        if self.holds_unanswered_for_test {
            return futures::future::pending().boxed();
        }
        match &self.connection {
            Some(connection) => connection.request(request).boxed(),
            None => {
                let error = anyhow!("not connected to {}", self.label);
                futures::future::ready(Err(error)).boxed()
            }
        }
    }

    /// Sends a request whose answer only matters if it's an error.
    pub fn send(&self, request: Request, cx: &App) {
        let description = request_name(&request);
        let response = self.request(request);
        cx.background_spawn(async move {
            if let Err(error) = response.await {
                log::error!("{description} failed: {error:#}");
            }
        })
        .detach();
    }

    /// [`Self::send`] for a change the app's copy of the projects shows already: if it fails,
    /// the copy is put right as the next session starts.
    pub fn send_change(client: &Entity<Self>, request: Request, cx: &mut App) {
        let description = request_name(&request);
        let response = client.update(cx, |client, _| {
            client.change_sent();
            client.request(request)
        });
        let client = client.downgrade();
        cx.spawn(async move |cx| {
            let failed = match response.await {
                Ok(_) => false,
                Err(error) => {
                    log::error!("{description} failed: {error:#}");
                    true
                }
            };
            client
                .update(cx, |client, _| client.change_answered(failed))
                .ok();
        })
        .detach();
    }

    /// The machine's folders that complete `partial_path`, for adding a project there.
    pub fn browse_directories(
        &self,
        partial_path: String,
        cx: &App,
    ) -> Task<Result<DirectoryListing>> {
        let response = self.request(Request::BrowseDirectories { partial_path });
        cx.background_spawn(async move {
            match response.await? {
                Response::Directories(listing) => Ok(listing),
                response => Err(anyhow!("unexpected response: {response:?}")),
            }
        })
    }

    /// Tells the server about the other machines, when that's changed.
    pub(crate) fn set_peers(&mut self, peers: Peers, cx: &App) {
        if !self.is_online() || self.peers_sent.as_ref() == Some(&peers) {
            return;
        }
        self.send(Request::SetPeers(peers.clone()), cx);
        self.peers_sent = Some(peers);
    }

    /// The server was told of this checkout, so its agents may work there. Without one, the
    /// call reaches only what needs no project there, which that machine's server enforces.
    pub(crate) fn may_relay_to(&self, machine: &str, path: Option<&std::path::Path>) -> bool {
        self.peers_sent.as_ref().is_some_and(|peers| match path {
            Some(path) => peers
                .checkouts
                .iter()
                .flat_map(|checkouts| &checkouts.checkouts)
                .any(|checkout| checkout.machine == machine && checkout.path == path),
            None => peers.machines.iter().any(|known| known.name == machine),
        })
    }

    /// A browser's stand-in for this Mac while it's paired with no machine: it never
    /// connects, so what defaults to this Mac finds nothing there.
    #[cfg(target_family = "wasm")]
    pub fn new_unconnected(label: SharedString, cx: &mut App) -> Entity<Self> {
        let client = Self::new(MachineId::Local, label, Transport::Local, cx);
        client.update(cx, |client, _| {
            client._maintain_connection = Task::ready(())
        });
        client
    }

    /// A client that never connects, for the views' tests.
    #[cfg(test)]
    pub fn new_for_test(machine: MachineId, label: SharedString, cx: &mut App) -> Entity<Self> {
        let client = Self::new(machine, label, Transport::Local, cx);
        client.update(cx, |client, _| {
            client._maintain_connection = Task::ready(());
        });
        client
    }

    /// Holds `copy` as if it was read as the client started.
    #[cfg(test)]
    pub fn set_local_copy_for_test(
        &mut self,
        copy: local_copy::MachineCopy,
        cx: &mut Context<Self>,
    ) {
        self.restore_local_copy(copy, cx);
    }

    /// Whether the thread is open here, shown or kept.
    pub(crate) fn has_open_thread(&self, connection: ConnectionId) -> bool {
        self.threads
            .get(&connection)
            .is_some_and(|thread| thread.upgrade().is_some())
    }

    pub(crate) fn unsent_messages_folder(&self) -> Option<&std::path::Path> {
        self.unsent_messages_folder.as_deref()
    }

    /// Has the threads' unsent messages kept in `folder`.
    #[cfg(test)]
    pub fn keep_unsent_messages_for_test(&mut self, folder: std::path::PathBuf) {
        self.unsent_messages_folder = Some(folder);
    }

    /// How the machine is reached, for a test that needs it to be over SSH.
    #[cfg(test)]
    pub fn set_transport_for_test(&mut self, transport: Transport) {
        self.transport = transport;
    }

    /// The editors this Mac's server would say are installed.
    #[cfg(test)]
    pub fn set_editors_for_test(&mut self, editors: &[&str], cx: &mut Context<Self>) {
        self.editors = editors.iter().map(|editor| editor.to_string()).collect();
        cx.notify();
    }

    /// The requests it was given, oldest first.
    #[cfg(test)]
    pub fn sent_for_test(&self) -> Vec<Request> {
        self.sent_for_test.borrow().clone()
    }

    /// Answers the requests `answer` knows, as the server would; the rest fail as unconnected.
    #[cfg(test)]
    pub fn answer_for_test(&mut self, answer: impl Fn(&Request) -> Option<Response> + 'static) {
        self.answer_for_test = Some(Box::new(answer));
    }

    /// Leaves the requests it doesn't answer waiting, as a slow server would, in place of
    /// failing them as unconnected.
    #[cfg(test)]
    pub fn hold_unanswered_for_test(&mut self) {
        self.holds_unanswered_for_test = true;
    }

    /// Fails them again, as unconnected.
    #[cfg(test)]
    pub fn fail_unanswered_for_test(&mut self) {
        self.holds_unanswered_for_test = false;
    }

    /// Fails every request from now on, as unconnected.
    #[cfg(test)]
    pub fn fail_requests_for_test(&mut self) {
        self.answer_for_test = None;
        self.holds_unanswered_for_test = false;
    }

    /// Answers after `time` from now on.
    #[cfg(test)]
    pub fn answer_after_for_test(&mut self, time: std::time::Duration, cx: &App) {
        self.answers_after_for_test = Some((cx.background_executor().clone(), time));
    }

    /// Gives a test client's server a feature, as its welcome would.
    #[cfg(test)]
    pub fn add_capability_for_test(&mut self, capability: &str) {
        self.capabilities_for_test.push(capability.to_string());
    }

    #[cfg(test)]
    pub fn set_server_version_for_test(&mut self, version: &str) {
        self.server_version_for_test = Some(version.to_string());
    }

    #[cfg(test)]
    pub fn set_hostname_for_test(&mut self, hostname: &str) {
        self.hostname_for_test = Some(hostname.to_string());
    }

    /// Reads as older than the server installed there, as a connection would tell.
    #[cfg(test)]
    pub fn set_outdated_for_test(&mut self, cx: &mut Context<Self>) {
        self.is_outdated = true;
        cx.notify();
    }

    #[cfg(test)]
    pub fn set_current_for_test(&mut self, cx: &mut Context<Self>) {
        self.is_outdated = false;
        cx.notify();
    }

    /// Refused by a server of a newer protocol running `version`, as a connection would be.
    #[cfg(test)]
    pub fn set_newer_server_for_test(&mut self, version: &str, cx: &mut Context<Self>) {
        self.newer_server = Some(version.to_string());
        self.status = MachineStatus::Reconnecting("the server runs a newer agentZ".into());
        cx.notify();
    }

    #[cfg(test)]
    pub fn set_status_for_test(&mut self, status: MachineStatus, cx: &mut Context<Self>) {
        self.status = status;
        cx.notify();
    }

    /// Takes in what the server would send.
    #[cfg(test)]
    pub fn receive_for_test(&mut self, event: Event, cx: &mut Context<Self>) {
        self.handle_event(event, cx);
    }

    /// Reads as connected, though a test client has no connection.
    #[cfg(test)]
    pub fn set_online_for_test(&mut self, cx: &mut Context<Self>) {
        self.status = MachineStatus::Online;
        cx.notify();
    }

    /// Reads as disconnected, for the reason given.
    #[cfg(test)]
    pub fn set_offline_for_test(&mut self, reason: &str, cx: &mut Context<Self>) {
        self.status = MachineStatus::Reconnecting(reason.to_string().into());
        cx.notify();
    }

    /// Reads as connected with the server's session, as Shared's settings wait for.
    #[cfg(test)]
    pub fn set_session_loaded_for_test(&mut self, cx: &mut Context<Self>) {
        self.status = MachineStatus::Online;
        self.session_loaded = true;
        cx.notify();
    }
}

/// The request's variant, for logs. Every terminal keystroke is sent as a request, so this
/// stops formatting at the end of the variant's name rather than formatting the whole
/// request (a prompt, a pasted image) to throw it away.
fn request_name(request: &Request) -> String {
    let mut name = VariantName(String::new());
    match std::fmt::write(&mut name, format_args!("{request:?}")) {
        // A unit variant is its name alone; any other stops with an error after its name.
        Ok(()) | Err(std::fmt::Error) => name.0,
    }
}

/// Takes what's written up to the first character that can't be in a name.
struct VariantName(String);

impl std::fmt::Write for VariantName {
    fn write_str(&mut self, text: &str) -> std::fmt::Result {
        match text.find(|character: char| !character.is_alphanumeric()) {
            Some(end) => {
                self.0.push_str(&text[..end]);
                Err(std::fmt::Error)
            }
            None => {
                self.0.push_str(text);
                Ok(())
            }
        }
    }
}

#[cfg(test)]
mod tests;
