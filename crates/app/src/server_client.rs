//! The app's connection to one machine's `agentz-server`: this Mac's, started if it isn't
//! running, or another machine's over SSH. It keeps the app's copies of that server's session
//! (projects, registry, agent settings) and of its open threads and terminals up to date, and
//! reconnects when the connection drops. While it's down, the copies stay as they were.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::time::{Duration, Instant};

use agentz_client::Connection;
use agentz_client::ssh::{Ssh, UploadProgress};
use agentz_protocol::accounts::AgentAccounts;
use agentz_protocol::agents::{AgentId, AgentSettings, InstallState};
use agentz_protocol::artifacts::{Artifact, ArtifactRequest, Artifacts, DesignSettings};
use agentz_protocol::cloud::{CloudActivity, CloudSnapshot, CloudState};
use agentz_protocol::layout::PaneId;
use agentz_protocol::mcp_servers::McpServer;
use agentz_protocol::skills::Skill;
use agentz_protocol::spaces::SpacesSnapshot;
use agentz_protocol::storage::{CleanupRules, Storage};
use agentz_protocol::terminal::TerminalKey;
use agentz_protocol::title_generation::{TitleGeneration, TitleGenerationState};
use agentz_protocol::{
    CAPABILITY_HAND_OFF, CAPABILITY_RELAY, ConnectionId, DirectoryListing, Event, MachineIcon,
    Peers, RelayToolCall, Request, Response,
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

use crate::app_settings::CloudLink;
use crate::machines::MachineId;
use crate::project_store::{ProjectStore, ThreadStatus};
use crate::registry_store::AgentRegistryStore;
use crate::terminal_entity::Terminal;
use crate::thread_entity::AgentThread;

mod connection;
mod machine_load;
mod server_binary;
mod session_state;

use connection::maintain_connection;
pub use machine_load::MachineLoadFeed;
pub(crate) use server_binary::server_binary;
use session_state::panes;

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
/// How long a connection has to answer a ping after the Mac wakes (herdr's
/// `HEARTBEAT_TIMEOUT`).
const PING_TIMEOUT: Duration = Duration::from_secs(10);
/// How often a cloud machine that isn't running is looked at again, in this Mac's server's
/// latest listing (no request is sent for it). A new listing retries it at once.
const CLOUD_RECHECK_DELAY: Duration = Duration::from_secs(30);
const SERVER_BINARY_ENV_VAR: &str = "AGENTZ_SERVER_BIN";
/// A directory of `agentz-server-<rust target>` binaries for other machines.
const REMOTE_SERVERS_ENV_VAR: &str = "AGENTZ_REMOTE_SERVERS";
const VERSION: &str = env!("CARGO_PKG_VERSION");
/// The release this app was published as (`v0.4.0`), set by `.github/workflows/release.yml`.
/// Other machines' servers are downloaded from it. A development build has none, and carries
/// the servers it was built with instead.
const RELEASE_TAG: Option<&str> = option_env!("AGENTZ_RELEASE_TAG");
const RELEASES_URL: &str = "https://github.com/ahrorbeksoft/agentZ/releases/download";

/// How the server is reached.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Transport {
    Local,
    /// An SSH target.
    Ssh(String),
    /// A cloud provider's machine (design/cloud): dialed only while its provider says it runs,
    /// with the SSH options its CLI gives through this Mac's server, or with `target` when it
    /// was saved over SSH before it was linked.
    Cloud {
        link: CloudLink,
        target: Option<String>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub enum MachineStatus {
    Connecting,
    Online,
    /// Retrying after the error.
    Reconnecting(SharedString),
    /// Retrying won't help until the user does something (herdr's Attention).
    Attention {
        error: SharedString,
        hint: Option<SharedString>,
    },
    /// A cloud machine its provider says isn't running. It's dialed once it is.
    NotRunning(CloudState),
}

/// Why the wait before reconnecting was cut short.
#[derive(Debug, PartialEq)]
enum Retry {
    /// The user fixed what needed attention: the backoff starts over.
    Asked,
    /// The Mac woke: the network may need a moment, and the backoff stays.
    Woke,
}

/// What came of asking a server to update.
#[derive(Debug, PartialEq)]
pub enum ServerUpdate {
    /// The server installed now is taking over; the connection drops and comes back to it.
    Started,
    /// These threads' turns are running, and would stop.
    TurnsRunning(Vec<String>),
}

pub enum ServerClientEvent {
    /// An agent on this machine wants a tool run on another.
    RelayToolCall(RelayToolCall),
    /// A terminal pane's agent finished working (`Completed`) or got blocked on a prompt
    /// (`PendingApproval`).
    PaneNeedsAttention(PaneId, ThreadStatus),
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
    /// This Mac's server found the cloud providers' machines changed (design/cloud).
    CloudChanged,
}

pub struct ServerClient {
    machine: MachineId,
    label: SharedString,
    transport: Transport,
    connection: Option<Connection>,
    status: MachineStatus,
    /// The machine's server is older than the one installed there now, and keeps running
    /// until the user restarts it.
    is_outdated: bool,
    /// The copies of the server's session.
    projects: Entity<ProjectStore>,
    registry: Entity<AgentRegistryStore>,
    agent_settings: BTreeMap<AgentId, AgentSettings>,
    /// Each agent's accounts, for those that have any of agentZ's or a read of the External one.
    accounts: BTreeMap<AgentId, AgentAccounts>,
    /// agentZ's skills on this machine.
    skills: Vec<Skill>,
    /// agentZ's MCP servers on this machine.
    mcp_servers: Vec<McpServer>,
    /// The Workspaces view's spaces on this machine.
    spaces: SpacesSnapshot,
    /// Pane agents that finished working since this window last showed them (herdr's unseen
    /// idle), as `viewed.json` does for threads.
    unseen_panes: BTreeSet<PaneId>,
    /// What kind of machine the server says it's on, and the kind chosen for it.
    machine_icon: MachineIcon,
    /// How the machine titles threads whose agent doesn't, and the CLIs it found for it.
    title_generation: TitleGenerationState,
    /// Threads whose title was asked to be regenerated, till the server answers.
    regenerating_titles: HashSet<ThreadId>,
    /// What agentZ keeps on the machine, as its server last measured it.
    storage: Storage,
    /// The machine's published artifacts, and where its pages server is.
    artifacts: Artifacts,
    /// The cloud providers its server found, and their machines: this Mac's only.
    cloud: CloudSnapshot,
    /// The ids of the editors installed on the machine
    /// ([`agentz_protocol::editors::EDITORS`]), asked for of this Mac's server only.
    editors: Vec<String>,
    /// Open threads and login sessions, which get the server's updates.
    threads: HashMap<ConnectionId, WeakEntity<AgentThread>>,
    /// Terminals a view shows, which get the server's frames.
    terminals: HashMap<TerminalKey, WeakEntity<Terminal>>,
    /// The machine's load, while a view shows it.
    machine_load: Option<WeakEntity<MachineLoadFeed>>,
    /// Session events that arrived while the session snapshot was on its way.
    queued_session_events: Option<Vec<Event>>,
    /// The session snapshot arrived this connection, so what's kept reads as the server has it.
    session_loaded: bool,
    /// How far installing the server on the machine is, while connecting.
    upload_progress: Option<UploadProgress>,
    /// Cuts the wait before the next attempt short.
    retry_now: Option<oneshot::Sender<Retry>>,
    /// What last reached a machine over SSH, which forwards its ports.
    ssh: Option<Ssh>,
    /// Asks the connection to show it still works.
    check_connection: Option<mpsc::UnboundedSender<()>>,
    /// When the Mac last woke from sleep.
    woke_at: Option<Instant>,
    /// What the server was last told of the other machines, this connection.
    peers_sent: Option<Peers>,
    /// The design defaults the server was last given, this connection.
    design_settings_sent: Option<DesignSettings>,
    /// The days of inactivity the server was last told to archive threads after, this
    /// connection.
    auto_archive_sent: Option<Option<u32>>,
    /// How many subthreads the server was last told a thread runs at once, this connection.
    subthread_limit_sent: Option<u32>,
    subthread_roles_sent: Option<agentz_protocol::subthread_roles::SubthreadRoles>,
    model_preferences_sent: Option<BTreeMap<AgentId, agentz_protocol::models::ModelPreferences>>,
    /// Whether the server was last told to ask agents for ACP v2, this connection.
    acp_v2_sent: Option<bool>,
    /// What this Mac's server was last told of the provider machines' use, this connection.
    cloud_activity_sent: Option<Vec<CloudActivity>>,
    /// Shared's thread titles and cleanup rules as last given, this connection, while the
    /// machine follows Shared.
    shared_titles_sent: Option<TitleGeneration>,
    shared_cleanup_sent: Option<CleanupRules>,
    #[cfg(test)]
    sent_for_test: std::cell::RefCell<Vec<Request>>,
    /// Answers requests as the server would, for a test client.
    #[cfg(test)]
    answer_for_test: Option<Box<dyn Fn(&Request) -> Option<Response>>>,
    /// The features a test client's server says it has, as a connection's welcome would.
    #[cfg(test)]
    capabilities_for_test: Vec<String>,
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
                is_outdated: false,
                projects,
                registry,
                agent_settings: BTreeMap::new(),
                accounts: BTreeMap::new(),
                skills: Vec::new(),
                mcp_servers: Vec::new(),
                spaces: SpacesSnapshot::default(),
                unseen_panes: BTreeSet::new(),
                machine_icon: MachineIcon::default(),
                title_generation: TitleGenerationState::default(),
                regenerating_titles: HashSet::default(),
                storage: Storage::default(),
                artifacts: Artifacts::default(),
                cloud: CloudSnapshot::default(),
                editors: Vec::new(),
                threads: HashMap::default(),
                terminals: HashMap::default(),
                machine_load: None,
                queued_session_events: None,
                session_loaded: false,
                upload_progress: None,
                retry_now: None,
                ssh: None,
                check_connection: None,
                woke_at: None,
                peers_sent: None,
                design_settings_sent: None,
                auto_archive_sent: None,
                subthread_limit_sent: None,
                subthread_roles_sent: None,
                model_preferences_sent: None,
                acp_v2_sent: None,
                cloud_activity_sent: None,
                shared_titles_sent: None,
                shared_cleanup_sent: None,
                #[cfg(test)]
                sent_for_test: Default::default(),
                #[cfg(test)]
                answer_for_test: None,
                #[cfg(test)]
                capabilities_for_test: Vec::new(),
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

    /// `ssh` to the machine, for forwarding its ports: a cloud machine's is what last reached
    /// it.
    pub fn ssh(&self) -> Option<Ssh> {
        match &self.transport {
            Transport::Local => None,
            Transport::Ssh(target) => Ssh::new(target).log_err(),
            Transport::Cloud { .. } => self.ssh.clone(),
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

    /// Whether what's kept of the machine's settings is the server's, this connection.
    pub fn is_session_loaded(&self) -> bool {
        self.is_online() && self.session_loaded
    }

    pub fn is_installed(&self, agent_id: &AgentId, cx: &App) -> bool {
        matches!(
            self.registry.read(cx).install_state(agent_id),
            InstallState::Installed { .. }
        )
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

    /// The editors installed on this Mac, as last asked ([`Self::refresh_editors`]).
    pub fn editors(&self) -> &[String] {
        &self.editors
    }

    /// Asks this Mac's server which editors are installed, which Open in Editor lists. An
    /// editor installed later shows up the next time it's asked.
    pub fn refresh_editors(&mut self, cx: &mut Context<Self>) {
        if self.transport != Transport::Local {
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

    /// How far installing the server on the machine is, while connecting to it.
    pub fn upload_progress(&self) -> Option<UploadProgress> {
        self.upload_progress
            .filter(|_| self.status == MachineStatus::Connecting)
    }

    pub fn is_outdated(&self) -> bool {
        self.is_outdated && self.is_online()
    }

    /// What restarting the machine's server would stop: turns in progress, programs running in
    /// front of a terminal's shell, and agent CLIs in workspace panes. Idle shells come back.
    pub fn running(&self, cx: &App) -> Vec<String> {
        let store = self.projects.read(cx);
        let mut running = Vec::new();
        for thread in store.threads() {
            if store.is_thread_working(thread.id) {
                running.push(format!("the turn in {}", thread.title));
            }
            running.extend(store.terminal_command(thread.id).map(str::to_string));
            running.extend(
                store
                    .drawer_commands(thread.id)
                    .map(|(_, command)| command.to_string()),
            );
        }
        running.extend(
            panes(&self.spaces)
                .filter_map(|pane| pane.agent.as_ref().map(|agent| agent.name.clone())),
        );
        running
    }

    /// Stops the machine's server. The connection drops, and reconnecting starts the server
    /// installed now.
    pub fn restart_server(&self, cx: &App) {
        self.send(Request::Shutdown, cx);
    }

    /// Whether the server can update without ending its terminals ([`Self::update_server`]).
    pub fn can_update_server(&self) -> bool {
        self.has_capability(CAPABILITY_HAND_OFF)
    }

    /// Has the server hand its terminals to the binary installed now and exit, as herdr's
    /// server handoff does. Agents start again in the new server and load their sessions. A
    /// turn that's running stops only with `stop_running_turns`.
    pub fn update_server(&self, stop_running_turns: bool, cx: &App) -> Task<Result<ServerUpdate>> {
        let response = self.request(Request::HandOff { stop_running_turns });
        cx.background_spawn(async move {
            match response.await? {
                Response::Ok => Ok(ServerUpdate::Started),
                Response::TurnsRunning(threads) => Ok(ServerUpdate::TurnsRunning(threads)),
                response => Err(anyhow!("unexpected response: {response:?}")),
            }
        })
    }

    /// Tries again now instead of waiting out the backoff, as after fixing what needed
    /// attention.
    pub fn retry(&mut self) {
        if let Some(retry_now) = self.retry_now.take() {
            retry_now.send(Retry::Asked).ok();
        }
    }

    /// herdr's wake recovery. An SSH connection may have died while the Mac slept, which ssh's
    /// keepalives notice only a minute later, so a connection is asked to answer now, and a
    /// machine waiting to reconnect is tried now. A socket on this Mac doesn't go stale.
    pub fn system_woke(&mut self) {
        if self.transport == Transport::Local {
            return;
        }
        self.woke_at = Some(Instant::now());
        if let Some(check_connection) = &self.check_connection {
            check_connection.unbounded_send(()).ok();
        }
        if let Some(retry_now) = self.retry_now.take() {
            retry_now.send(Retry::Woke).ok();
        }
    }

    /// Whether the connected server has the feature. An older server lacks newer ones.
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
        if let Some(response) = self
            .answer_for_test
            .as_ref()
            .and_then(|answer| answer(&request))
        {
            return futures::future::ready(Ok(response)).boxed();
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
        #[cfg(test)]
        self.sent_for_test.borrow_mut().push(request.clone());
        let description = request_name(&request);
        let response = self.request(request);
        cx.background_spawn(async move {
            if let Err(error) = response.await {
                log::error!("{description} failed: {error:#}");
            }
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
        if !self.has_capability(CAPABILITY_RELAY) || self.peers_sent.as_ref() == Some(&peers) {
            return;
        }
        self.send(Request::SetPeers(peers.clone()), cx);
        self.peers_sent = Some(peers);
    }

    /// Gives the server the design defaults for its agents' design tool, when they've changed.
    pub(crate) fn set_design_settings(&mut self, settings: DesignSettings, cx: &App) {
        if !self.is_online() || self.design_settings_sent.as_ref() == Some(&settings) {
            return;
        }
        self.send(Request::SetDesignDefaults(settings.clone()), cx);
        self.design_settings_sent = Some(settings);
    }

    /// Tells the server how long a thread may go unused before it archives it, when that's
    /// changed.
    pub(crate) fn set_auto_archive(&mut self, days: Option<u32>, cx: &App) {
        if !self.is_online() || self.auto_archive_sent == Some(days) {
            return;
        }
        self.send(Request::SetAutoArchive(days), cx);
        self.auto_archive_sent = Some(days);
    }

    /// Tells the server how many subthreads a thread runs at once, when that's changed.
    pub(crate) fn set_subthread_limit(&mut self, limit: u32, cx: &App) {
        if !self.is_online() || self.subthread_limit_sent == Some(limit) {
            return;
        }
        self.send(Request::SetSubthreadLimit(limit), cx);
        self.subthread_limit_sent = Some(limit);
    }

    /// Tells the server what each role of delegated task runs on, when that's changed.
    pub(crate) fn set_subthread_roles(
        &mut self,
        roles: &agentz_protocol::subthread_roles::SubthreadRoles,
        cx: &App,
    ) {
        if !self.is_online() || self.subthread_roles_sent.as_ref() == Some(roles) {
            return;
        }
        self.send(Request::SetSubthreadRoles(roles.clone()), cx);
        self.subthread_roles_sent = Some(roles.clone());
    }

    /// Tells the server Shared's model preferences for each agent, when they've changed.
    pub(crate) fn set_model_preferences(
        &mut self,
        preferences: &BTreeMap<AgentId, agentz_protocol::models::ModelPreferences>,
        cx: &App,
    ) {
        if !self.is_online() || self.model_preferences_sent.as_ref() == Some(preferences) {
            return;
        }
        self.send(Request::SetModelPreferences(preferences.clone()), cx);
        self.model_preferences_sent = Some(preferences.clone());
    }

    /// Tells the server whether to ask agents for ACP v2, when that's changed.
    pub(crate) fn set_acp_v2(&mut self, acp_v2: bool, cx: &App) {
        if !self.is_online() || self.acp_v2_sent == Some(acp_v2) {
            return;
        }
        self.send(Request::SetAcpV2(acp_v2), cx);
        self.acp_v2_sent = Some(acp_v2);
    }

    /// Tells this Mac's server what's working on each provider machine and whether anything of
    /// it is open, when that's changed, so it can stop the machines left idle.
    pub(crate) fn report_cloud_activity(&mut self, activity: Vec<CloudActivity>, cx: &App) {
        if !self.is_online() || self.cloud_activity_sent.as_ref() == Some(&activity) {
            return;
        }
        self.send(Request::ReportCloudActivity(activity.clone()), cx);
        self.cloud_activity_sent = Some(activity);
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

    /// A client that never connects, holding the given spaces, for the views' tests.
    #[cfg(test)]
    pub fn new_for_test(
        machine: MachineId,
        label: SharedString,
        spaces: SpacesSnapshot,
        cx: &mut App,
    ) -> Entity<Self> {
        let client = Self::new(machine, label, Transport::Local, cx);
        client.update(cx, |client, _| {
            client._maintain_connection = Task::ready(());
            client.spaces = spaces;
        });
        client
    }

    /// New spaces, as the server would send them.
    #[cfg(test)]
    pub fn set_spaces_for_test(&mut self, spaces: SpacesSnapshot, cx: &mut Context<Self>) {
        self.set_spaces(spaces, cx);
    }

    /// What this Mac's server would say of the cloud providers.
    #[cfg(test)]
    pub fn set_cloud_for_test(&mut self, cloud: CloudSnapshot, cx: &mut Context<Self>) {
        self.set_cloud(cloud, cx);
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

    /// What `send` was given, oldest first.
    #[cfg(test)]
    pub fn sent_for_test(&self) -> Vec<Request> {
        self.sent_for_test.borrow().clone()
    }

    /// Answers the requests `answer` knows, as the server would; the rest fail as unconnected.
    #[cfg(test)]
    pub fn answer_for_test(&mut self, answer: impl Fn(&Request) -> Option<Response> + 'static) {
        self.answer_for_test = Some(Box::new(answer));
    }

    /// Gives a test client's server a feature, as its welcome would.
    #[cfg(test)]
    pub fn add_capability_for_test(&mut self, capability: &str) {
        self.capabilities_for_test.push(capability.to_string());
    }

    /// Reads as connected, though a test client has no connection.
    #[cfg(test)]
    pub fn set_online_for_test(&mut self, cx: &mut Context<Self>) {
        self.status = MachineStatus::Online;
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

/// The request's variant, for logs.
fn request_name(request: &Request) -> String {
    let debug = format!("{request:?}");
    debug
        .split(|character: char| !character.is_alphanumeric())
        .next()
        .unwrap_or_default()
        .to_string()
}

#[cfg(test)]
mod tests;
