//! The machines the app works with: this Mac, and those saved in Settings › Machines and
//! reached over SSH. Each has its own server, connection, and copies of that server's projects,
//! threads and agents. One machine failing never affects another.
//!
//! Views of a single thread hold that thread's machine. The sidebar, the project switcher and
//! New Thread show every machine's projects together, as t3code shows its environments.

use std::cell::RefCell;
use std::rc::Rc;

use collections::HashMap;
use gpui::{App, AppContext as _, Context, Entity, EventEmitter, Global, Subscription, Task};
pub use projects::project_at;
use projects::{Project, ProjectId, RemoteThread, Thread, ThreadId};
use serde::{Deserialize, Serialize};
use ui::{IconName, SharedString};

use crate::app_settings::{AppSettingsStore, MachineProfile};
use crate::project_store::{ProjectStore, ProjectStoreEvent, ThreadStatus, ThreadUndo};
use crate::server_client::{ServerClient, ServerClientEvent, Transport};
use crate::shared_settings::{ListStep, SharedSkill};
use agentz_protocol::MachineKind;
use agentz_protocol::artifacts::{Artifact, PageTheme};

mod app_calls;
mod found;
mod login_pushes;
pub(crate) mod move_places;
#[cfg(not(target_family = "wasm"))]
mod network_change;
pub(crate) mod network_exits;
mod project_groups;
mod relay;
mod removed;
mod sync;
mod thread_filter;
mod thread_lists;
pub(crate) mod thread_moves;

pub use thread_lists::{ThreadCounts, by_latest_activity};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum MachineId {
    /// This Mac.
    Local,
    /// A saved machine, by its profile's id.
    Remote(u64),
}

impl MachineId {
    /// Stable, for element ids and file names.
    pub fn slug(self) -> String {
        match self {
            MachineId::Local => "local".to_string(),
            MachineId::Remote(id) => format!("remote-{id}"),
        }
    }

    pub fn from_slug(slug: &str) -> Option<Self> {
        match slug {
            "local" => Some(MachineId::Local),
            _ => slug
                .strip_prefix("remote-")?
                .parse()
                .ok()
                .map(MachineId::Remote),
        }
    }
}

/// A thread on a machine. Thread ids are only unique per server.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ThreadKey {
    pub machine: MachineId,
    pub thread: ThreadId,
}

/// A project on a machine: one physical folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectKey {
    pub machine: MachineId,
    pub project: ProjectId,
}

/// One entry in the projects list, standing for one or more projects.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct GroupKey(pub String);

impl GroupKey {
    pub fn of_project(key: ProjectKey) -> Self {
        Self(format!("{}/{}", key.machine.slug(), key.project.0))
    }

    /// The project, for a key made by [`Self::of_project`].
    pub fn project(&self) -> Option<ProjectKey> {
        let (machine, project) = self.0.split_once('/')?;
        Some(ProjectKey {
            machine: MachineId::from_slug(machine)?,
            project: ProjectId(project.parse().ok()?),
        })
    }
}

/// How checkouts of one repository combine in the projects list (t3code's
/// `SidebarProjectGroupingMode`). Projects without a remote never combine.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProjectGroupingMode {
    /// Every checkout of the repository, whichever folder of it was added.
    #[default]
    Repository,
    /// Checkouts of the repository added at the same folder inside it, so a monorepo's
    /// packages stay apart.
    RepositoryPath,
    Separate,
}

impl ProjectGroupingMode {
    pub const ALL: [Self; 3] = [Self::Repository, Self::RepositoryPath, Self::Separate];

    pub fn label(self) -> &'static str {
        match self {
            Self::Repository => "Group by repository",
            Self::RepositoryPath => "Group by repository path",
            Self::Separate => "Keep separate",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Repository => "Projects from the same repository share one row.",
            Self::RepositoryPath => {
                "Projects combine only when the repository and the folder inside it match."
            }
            Self::Separate => "Every project folder gets its own row.",
        }
    }

    pub fn combines(self) -> bool {
        self != Self::Separate
    }
}

/// Which projects the sidebar shows threads for.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    #[default]
    All,
    /// Chats only, as if they were a project of their own.
    Chats,
    Group(GroupKey),
}

/// A project as the projects list shows it: one folder, or checkouts of one repository on
/// any machines, combined (t3code's `ProjectGroup`).
#[derive(Clone, Debug, PartialEq)]
pub struct ProjectGroup {
    pub key: GroupKey,
    pub label: SharedString,
    /// This Mac's first, then each machine's in order.
    pub members: Vec<(MachineId, Project)>,
}

impl ProjectGroup {
    pub fn name(&self) -> SharedString {
        self.label.clone()
    }

    /// The machines the group's checkouts are on, once each, in order.
    pub fn machines(&self) -> Vec<MachineId> {
        let mut machines: Vec<MachineId> = Vec::new();
        for (machine, _) in &self.members {
            if !machines.contains(machine) {
                machines.push(*machine);
            }
        }
        machines
    }

    /// The member shown for the whole group: its icon and settings.
    pub fn primary(&self) -> Option<(MachineId, &Project)> {
        self.members
            .first()
            .map(|(machine, project)| (*machine, project))
    }

    pub fn contains(&self, machine: MachineId, project: ProjectId) -> bool {
        self.members
            .iter()
            .any(|(member_machine, member)| *member_machine == machine && member.id == project)
    }
}

pub enum MachinesEvent {
    /// A thread finished a turn or started waiting for a permission answer.
    NeedsAttention(ThreadKey, ThreadStatus),
    /// The user archived the thread from this app.
    Archiving(ThreadKey),
    /// The user snoozed, archived or unpinned the thread from this app.
    Undoable(ThreadKey, ThreadUndo),
    /// The user changed something of a machine that isn't connected, which was left as it was.
    Refused(MachineId),
    /// The thread is about to be packed for another machine: what's typed in it goes along
    /// once it's saved.
    MovesNow(ThreadKey),
    /// A thread this app moved goes on on the other machine.
    ThreadMoved { from: ThreadKey, to: ThreadKey },
    /// A page asks agentZ to show its thread.
    ShowThread(ThreadKey),
    /// A machine's agent published an artifact, or a new version of one.
    ArtifactPublished(MachineId, Artifact),
    /// Files a machine's server couldn't read whole as it started.
    UnreadableFiles(MachineId, Vec<projects::UnreadableFile>),
    /// Regenerate Title didn't give one, and why.
    TitleFailed(String),
}

pub struct Machines {
    /// This Mac first, then the enabled saved machines in their saved order.
    clients: Vec<Entity<ServerClient>>,
    subscriptions: HashMap<MachineId, Vec<Subscription>>,
    /// Requests giving a machine Shared's skills and MCP servers, while they're sent.
    shared_list_syncs: HashMap<MachineId, Task<()>>,
    /// The steps last tried for each machine's lists, this connection.
    shared_list_attempts: HashMap<MachineId, Vec<ListStep>>,
    /// Shared's skills whose files no connected machine could give.
    missing_skills: Vec<SharedSkill>,
    /// The machines saved in the settings, switched-off ones too, to see one go.
    saved: Vec<MachineProfile>,
    /// Account sync's pushes of logins between machines, while they're sent.
    login_pushes: HashMap<login_pushes::LoginPushKey, login_pushes::LoginPush>,
    /// The commands one machine's agents run on another through this app, by their keys.
    relayed_commands: HashMap<String, relay::RelayedCommand>,
    /// The app's theme for every machine's pages, given to each as it connects.
    page_theme: Option<PageTheme>,
    /// Cached project groups and O(1) lookups, invalidated when store revisions or grouping
    /// settings change.
    project_groups_cache: RefCell<Option<Rc<project_groups::CachedProjectGroups>>>,
    /// In a browser, what [`Machines::local`] gives before any machine is paired.
    #[cfg(target_family = "wasm")]
    no_machine: Entity<ServerClient>,
    /// The threads that move between them (`thread_moves.rs`).
    thread_moves: thread_moves::ThreadMoves,
    /// Servers found on this network or the tailnet that aren't added.
    found: Vec<crate::discovery::FoundMachine>,
    _settings_subscription: Subscription,
    _wake_subscription: Subscription,
    _discovery_subscription: Option<Subscription>,
    /// Tells the machines as the network changes; none in tests, nor in a browser, whose
    /// `online` event comes as a wake.
    _network_watch: Option<Task<()>>,
}

impl EventEmitter<MachinesEvent> for Machines {}

struct GlobalMachines(Entity<Machines>);

impl Global for GlobalMachines {}

/// How the app reaches a saved machine: over SSH and the routes found for it, or, added from
/// Found, over the network alone.
pub fn transport_of(profile: &MachineProfile) -> Transport {
    if profile.target.trim().is_empty() {
        Transport::Network
    } else {
        Transport::Ssh(profile.target.clone())
    }
}

/// What the machine the app runs on is called.
pub const LOCAL_MACHINE_NAME: &str = if cfg!(target_family = "wasm") {
    "This Browser"
} else if cfg!(target_os = "macos") {
    "This Mac"
} else {
    "This Computer"
};

/// [`LOCAL_MACHINE_NAME`] inside a sentence.
pub const LOCAL_MACHINE_IN_SENTENCE: &str = if cfg!(target_family = "wasm") {
    "this browser"
} else if cfg!(target_os = "macos") {
    "this Mac"
} else {
    "this computer"
};

pub fn init(cx: &mut App) {
    let settings = AppSettingsStore::global(cx);
    let machines = cx.new(|cx| {
        let mut this = Machines {
            clients: Vec::new(),
            subscriptions: HashMap::default(),
            shared_list_syncs: HashMap::default(),
            shared_list_attempts: HashMap::default(),
            missing_skills: Vec::new(),
            saved: Vec::new(),
            login_pushes: HashMap::default(),
            relayed_commands: HashMap::default(),
            page_theme: None,
            project_groups_cache: RefCell::new(None),
            #[cfg(target_family = "wasm")]
            no_machine: ServerClient::new_unconnected(LOCAL_MACHINE_NAME.into(), cx),
            thread_moves: Default::default(),
            found: Vec::new(),
            _settings_subscription: cx
                .observe(&settings, |this: &mut Machines, _, cx| this.sync(cx)),
            _wake_subscription: Machines::observe_wake(cx),
            _discovery_subscription: Machines::observe_discovery(cx),
            #[cfg(not(target_family = "wasm"))]
            _network_watch: Some(Machines::watch_network(cx)),
            #[cfg(target_family = "wasm")]
            _network_watch: None,
        };
        // A browser runs no server: it has only the machines it paired with.
        #[cfg(not(target_family = "wasm"))]
        {
            let local = ServerClient::new(
                MachineId::Local,
                LOCAL_MACHINE_NAME.into(),
                Transport::Local,
                cx,
            );
            this.add(local, cx);
        }
        this.forget_removed_before(cx);
        this.sync(cx);
        this
    });
    cx.set_global(GlobalMachines(machines));
}

/// Machines of the given clients only, for the views' tests.
#[cfg(test)]
pub fn init_for_test(clients: Vec<Entity<ServerClient>>, cx: &mut App) {
    let settings = AppSettingsStore::global(cx);
    let machines = cx.new(|cx| {
        let mut this = Machines {
            clients: Vec::new(),
            subscriptions: HashMap::default(),
            shared_list_syncs: HashMap::default(),
            shared_list_attempts: HashMap::default(),
            missing_skills: Vec::new(),
            saved: Vec::new(),
            login_pushes: HashMap::default(),
            relayed_commands: HashMap::default(),
            page_theme: None,
            project_groups_cache: RefCell::new(None),
            thread_moves: Default::default(),
            found: Vec::new(),
            _settings_subscription: cx.observe(&settings, |this: &mut Machines, _, cx| {
                this.sync_servers(cx)
            }),
            _wake_subscription: Machines::observe_wake(cx),
            _discovery_subscription: Machines::observe_discovery(cx),
            _network_watch: None,
        };
        for client in clients {
            this.add(client, cx);
        }
        // As a connection would, so the views' tests start from what's already been sent.
        this.sync_servers(cx);
        this.sync_found(cx);
        this
    });
    cx.set_global(GlobalMachines(machines));
}

#[cfg(test)]
impl Machines {
    /// The machines there are from now on, as once one is added, removed or switched off in
    /// Settings.
    pub fn set_clients_for_test(
        &mut self,
        clients: Vec<Entity<ServerClient>>,
        cx: &mut Context<Self>,
    ) {
        self.clients.clear();
        self.subscriptions.clear();
        for client in clients {
            self.add(client, cx);
        }
        cx.notify();
    }
}

impl Machines {
    /// The app's, when it was started (a dialog's tests may have none).
    pub fn try_global(cx: &App) -> Option<Entity<Self>> {
        cx.try_global::<GlobalMachines>()
            .map(|global| global.0.clone())
    }

    pub fn global(cx: &App) -> Entity<Self> {
        cx.global::<GlobalMachines>().0.clone()
    }

    fn observe_wake(cx: &mut Context<Self>) -> Subscription {
        let this = cx.weak_entity();
        cx.on_system_wake(move |cx| {
            this.update(cx, |this, cx| {
                for client in &this.clients {
                    client.update(cx, |client, _| client.system_woke());
                }
            })
            .ok();
        })
    }

    /// This Mac's server. In a browser, which runs none, the first machine it's paired with,
    /// or with none yet, a client that never connects.
    pub fn local(cx: &App) -> Entity<ServerClient> {
        Self::global(cx).read(cx).local_client().clone()
    }

    /// `local`'s client, for what this Mac's server keeps for the app (the sidebar's order).
    pub(crate) fn local_client(&self) -> &Entity<ServerClient> {
        #[cfg(target_family = "wasm")]
        return self.clients.first().unwrap_or(&self.no_machine);
        #[cfg(not(target_family = "wasm"))]
        &self.clients[0]
    }

    pub fn clients(&self) -> &[Entity<ServerClient>] {
        &self.clients
    }

    pub fn client(&self, machine: MachineId, cx: &App) -> Option<Entity<ServerClient>> {
        // A browser's This Mac is the first machine it paired with, as `local` gives it.
        #[cfg(target_family = "wasm")]
        if machine == MachineId::Local {
            return self.clients.first().cloned();
        }
        self.clients
            .iter()
            .find(|client| client.read(cx).machine() == machine)
            .cloned()
    }

    pub fn projects(&self, machine: MachineId, cx: &App) -> Option<Entity<ProjectStore>> {
        Some(self.client(machine, cx)?.read(cx).projects().clone())
    }

    /// The machine's icon: its kind as its server detected it, or as chosen (t3code).
    pub fn machine_icon(&self, machine: MachineId, cx: &App) -> IconName {
        let kind = self
            .client(machine, cx)
            .map_or(MachineKind::Server, |client| {
                client.read(cx).machine_icon().kind()
            });
        machine_kind_icon(&kind)
    }

    /// The machine's icon beside something of its: the crossed-out cloud while it shows as
    /// offline. [`Self::machine_icon`] is the icon alone, for a list that says how each
    /// machine is.
    pub fn machine_mark(&self, machine: MachineId, cx: &App) -> IconName {
        if self.shows_offline(machine, cx) {
            IconName::Disconnected
        } else {
            self.machine_icon(machine, cx)
        }
    }

    /// The mark of the route the machine's server is reached by (Wi-Fi for this network, the
    /// network for Tailscale, a terminal for SSH), shown beside its name; none for This Mac.
    pub fn route_mark(&self, machine: MachineId, cx: &App) -> Option<IconName> {
        let client = self.client(machine, cx)?;
        let route = client.read(cx).route_in_use()?;
        crate::server_client::route_mark(route.kind)
    }

    /// Whether any saved machine is enabled. With only this Mac, nothing mentions machines.
    pub fn has_remotes(&self) -> bool {
        // A browser runs no machine of its own: every one it has is elsewhere.
        let own = if cfg!(target_family = "wasm") { 0 } else { 1 };
        self.clients.len() > own
    }

    pub fn label(&self, machine: MachineId, cx: &App) -> SharedString {
        self.client(machine, cx)
            .map(|client| client.read(cx).label().clone())
            .unwrap_or_else(|| "Unknown machine".into())
    }

    /// The machine by the name servers know it by, which is its label ([`Peers`]).
    pub fn machine_named(&self, name: &str, cx: &App) -> Option<MachineId> {
        self.clients
            .iter()
            .map(|client| client.read(cx))
            .find(|client| client.label().as_ref() == name)
            .map(|client| client.machine())
    }

    /// A thread on another machine, as a server names it.
    pub fn remote_thread(&self, remote: &RemoteThread, cx: &App) -> Option<ThreadKey> {
        Some(ThreadKey {
            machine: self.machine_named(&remote.machine, cx)?,
            thread: remote.thread,
        })
    }

    /// The thread that works for this one: for a task delegated to another machine, its
    /// thread there, else the thread itself.
    pub fn working_thread(&self, key: ThreadKey, cx: &App) -> ThreadKey {
        self.projects(key.machine, cx)
            .and_then(|store| {
                let runs_on = store.read(cx).thread(key.thread)?.runs_on()?.clone();
                self.remote_thread(&runs_on, cx)
            })
            .unwrap_or(key)
    }

    /// The top-level thread a subthread belongs to, also when it was delegated from another
    /// machine, or the thread itself.
    pub fn root_thread(&self, key: ThreadKey, cx: &App) -> ThreadKey {
        let mut key = key;
        // Bounded, in case two machines' threads name each other as parents.
        for _ in 0..self.clients.len() {
            let Some(store) = self.projects(key.machine, cx) else {
                break;
            };
            let store = store.read(cx);
            key.thread = store.root_thread(key.thread);
            match store
                .thread(key.thread)
                .and_then(Thread::remote_parent)
                .and_then(|parent| self.remote_thread(&parent, cx))
            {
                Some(parent) => key = parent,
                None => break,
            }
        }
        key
    }

    pub fn is_online(&self, machine: MachineId, cx: &App) -> bool {
        self.client(machine, cx)
            .is_some_and(|client| client.read(cx).is_online())
    }

    /// Whether the machine shows as offline ([`ServerClient::shows_offline`]): one that drops
    /// and is back within a few seconds on another route shows nothing meanwhile.
    pub fn shows_offline(&self, machine: MachineId, cx: &App) -> bool {
        self.client(machine, cx)
            .is_none_or(|client| client.read(cx).shows_offline())
    }

    /// This desktop machine's own server `machine_id`, once its local server has connected.
    pub fn local_machine_id(&self, cx: &App) -> Option<String> {
        #[cfg(target_family = "wasm")]
        {
            let _ = cx;
            None
        }
        #[cfg(not(target_family = "wasm"))]
        self.client(MachineId::Local, cx)
            .and_then(|client| client.read(cx).machine_id())
    }

    fn add(&mut self, client: Entity<ServerClient>, cx: &mut Context<Self>) {
        let machine = client.read(cx).machine();
        let projects = client.read(cx).projects().clone();
        let registry = client.read(cx).registry().clone();
        self.subscriptions.insert(
            machine,
            vec![
                cx.observe(&client, |this, client, cx| {
                    this.stop_commands_of_disconnected(&client, cx);
                    this.sync_servers(cx);
                    this.sync_machine_ids(cx);
                    this.sync_found(cx);
                    this.settle_moves(cx);
                    this.tell_waiting_moves();
                    cx.notify()
                }),
                cx.observe(&projects, |this, _, cx| {
                    this.sync_servers(cx);
                    this.settle_moves(cx);
                    this.tell_arrivals(cx);
                    this.tell_waiting_moves();
                    this.stop_moves_of_gone_threads(cx);
                    cx.notify()
                }),
                cx.subscribe(&client, move |this, client, event, cx| match event {
                    ServerClientEvent::RelayToolCall(call) => {
                        this.relay_tool_call(client, call.clone(), cx)
                    }
                    ServerClientEvent::StopRelayedCommand { machine, command } => {
                        this.stop_relayed_command(machine, command.clone(), cx)
                    }
                    ServerClientEvent::AppCall { call_id, call } => {
                        this.app_call(client, *call_id, call.clone(), cx)
                    }
                    ServerClientEvent::ActivityChanged => {}
                    ServerClientEvent::TitleFailed(reason) => {
                        cx.emit(MachinesEvent::TitleFailed(reason.clone()))
                    }
                    ServerClientEvent::LearnedAddresses(addresses) => {
                        this.keep_learned_addresses(machine, addresses.clone(), cx)
                    }
                    ServerClientEvent::RelayArtifact {
                        relay_id,
                        machine,
                        request,
                    } => {
                        this.relay_artifact(client, *relay_id, machine.clone(), request.clone(), cx)
                    }
                    ServerClientEvent::ShowThread {
                        machine: named,
                        thread_id,
                    } => {
                        let machine = match named {
                            Some(name) => this.machine_named(name, cx),
                            None => Some(machine),
                        };
                        if let Some(machine) = machine {
                            cx.emit(MachinesEvent::ShowThread(ThreadKey {
                                machine,
                                thread: *thread_id,
                            }))
                        }
                    }
                    ServerClientEvent::ArtifactsChanged { changed, deleted } => {
                        this.tell_pages(machine, changed.clone(), deleted.clone(), cx)
                    }
                    ServerClientEvent::ArtifactPublished(artifact) => {
                        cx.emit(MachinesEvent::ArtifactPublished(machine, artifact.clone()))
                    }
                    ServerClientEvent::UnreadableFiles(files) => {
                        cx.emit(MachinesEvent::UnreadableFiles(machine, files.clone()))
                    }
                }),
                cx.observe(&registry, |_, _, cx| cx.notify()),
                cx.subscribe(&projects, move |_, _, event, cx| match event {
                    ProjectStoreEvent::NeedsAttention(thread, status) => {
                        cx.emit(MachinesEvent::NeedsAttention(
                            ThreadKey {
                                machine,
                                thread: *thread,
                            },
                            *status,
                        ))
                    }
                    ProjectStoreEvent::Archiving(thread) => {
                        cx.emit(MachinesEvent::Archiving(ThreadKey {
                            machine,
                            thread: *thread,
                        }))
                    }
                    ProjectStoreEvent::Undoable(thread, undo) => cx.emit(MachinesEvent::Undoable(
                        ThreadKey {
                            machine,
                            thread: *thread,
                        },
                        undo.clone(),
                    )),
                    ProjectStoreEvent::Refused => cx.emit(MachinesEvent::Refused(machine)),
                    // Its views' to follow.
                    ProjectStoreEvent::Deleting(_) | ProjectStoreEvent::DraftDiscarded(_) => {}
                }),
            ],
        );
        self.clients.push(client);
    }
}

#[cfg(test)]
mod tests;

/// t3code's icon for each kind of machine.
pub fn machine_kind_icon(kind: &MachineKind) -> IconName {
    match kind {
        MachineKind::Server | MachineKind::Unknown(_) => IconName::Server,
        MachineKind::Cloud => IconName::Cloud,
        MachineKind::Linux => IconName::Linux,
        MachineKind::Desktop => IconName::Screen,
        MachineKind::Laptop => IconName::Laptop,
        MachineKind::MacMini => IconName::MacMini,
        MachineKind::MacStudio => IconName::MacStudio,
    }
}
