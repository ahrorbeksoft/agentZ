//! The set of project folders the user has opened, their threads, and which of them the
//! window is currently showing ("All projects" or a single project).
//!
//! Plain Rust with no UI framework, so the server can own it. Whoever owns the store learns of
//! changes through [`ProjectStore::revision`].

pub mod clock;
mod connected_apps;
pub mod millis;
mod monogram;
pub mod order_key;
mod saving;
mod snapshot;
mod snooze;
mod store;
mod task;
mod thread;
mod thread_move;
mod turn_failure;
mod unreadable;

pub use connected_apps::{ConnectedApp, ConnectedAppId};
pub use monogram::{MONOGRAM_COLORS, monogram, monogram_color, monogram_text};
pub use saving::{
    OrderedWrite, OrderedWrites, Saver, read_state, replace_file, sync_folder_of, write_durably,
    write_state,
};
pub use snapshot::{
    CopyStatus, GitHead, LocalServer, ProjectsSnapshot, ProjectsUpdate, TerminalFolder,
};
pub use snooze::{indefinitely, is_indefinite};
pub use task::{
    RemoteThread, Task, TaskChanges, TaskEnd, TaskOutcome, WorkflowAgent, announced_end,
    notice_label,
};
pub use thread::{
    AgentSession, ImportedSession, LoginIdentity, Mentioned, NEW_THREAD_TITLE, NextAgent,
    TerminalCommand, Thread, UnsentMention,
};
pub use thread_move::{
    AskedMove, BranchTaken, LeftFolder, MoveId, MoveNote, MoveState, MovedFrom, MovedMachine,
    ThreadMove,
};
pub use turn_failure::TurnFailure;
pub use unreadable::{
    LoadedState, ParsedState, Unreadable, UnreadableFile, load_state, load_state_lines,
    parse_state, read_file, salvage, set_aside, take_unreadable, tell_unreadable, try_load_state,
    unreadable_path,
};

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::SystemTime;

use collections::HashSet;
use gpui_shared_string::SharedString;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ProjectId(pub u64);

impl ProjectId {
    /// Where threads in no project of the user's belong, each working in its
    /// [`Thread::workspace`], any folder on its machine: terminals opened outside every project,
    /// and the agents' threads once started in Workspace mode, which is gone. Those are listed
    /// in the sidebar's Workspaces section.
    pub const WORKSPACES: ProjectId = ProjectId(u64::MAX);
    /// Where chats belong (t3code's threads with no project): conversations outside every
    /// project, listed among the sidebar's threads. Each works in a folder of its own in the
    /// data directory, made with its first message ([`ProjectStore::set_chats_folder`]).
    pub const CHATS: ProjectId = ProjectId(u64::MAX - 1);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ThreadId(pub u64);

/// One of an agent's agentZ accounts, a login in its own home folder. Never reused within an
/// agent, so the threads of a removed account can't land on a newer one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct AccountId(pub u64);

/// Session settings a thread is to start with, each a setting's id and what's picked in it.
/// They travel with the threads' state, in words of this crate's own so it needn't know ACP.
pub type ConfigValueChoices = Vec<(String, ConfigValue)>;

/// What's picked in a session's setting.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ConfigValue {
    /// A switch's state.
    Switch(bool),
    /// A select setting's value, by its id.
    Value(String),
    /// A mode of an agent whose modes are ACP's session modes, no setting of its own: under
    /// the id [`SESSION_MODE`].
    SessionMode { mode: String },
}

/// The id [`ConfigValue::SessionMode`] is under.
pub const SESSION_MODE: &str = "session-mode";

impl From<String> for ConfigValue {
    fn from(value: String) -> Self {
        Self::Value(value)
    }
}

impl From<&str> for ConfigValue {
    fn from(value: &str) -> Self {
        Self::Value(value.to_string())
    }
}

impl std::fmt::Display for AccountId {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}", self.0)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Project {
    pub id: ProjectId,
    pub path: PathBuf,
    /// A name chosen in the project's settings, shown instead of the folder name.
    #[serde(default)]
    pub custom_name: Option<String>,
    /// An icon chosen in the project's settings, shown instead of the detected one.
    #[serde(default)]
    pub icon: Option<ProjectIcon>,
    /// Worktrees and pastures made for its threads, oldest first.
    #[serde(default)]
    pub workspaces: Vec<Workspace>,
    /// The repository the folder is in, by its primary remote, which projects on other
    /// machines and other checkouts are matched by. Kept up to date by the server.
    #[serde(default)]
    pub repository: Option<RepositoryIdentity>,
    /// "Give every agent this project's skills" (design/skills-sharing topic 3 B): the
    /// skills its checkouts keep are linked into the folders the other installed agents
    /// read, in the checkout itself.
    #[serde(default)]
    pub share_project_skills: bool,
    /// The project skills the project's threads are told not to use (topic 13 B).
    #[serde(default)]
    pub kept_off_skills: Vec<String>,
}

/// t3code's `RepositoryIdentity`, from a git remote.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct RepositoryIdentity {
    /// The remote's URL normalized, as `host/owner/repo`. Equal for every clone.
    pub canonical_key: String,
    /// The repository's top folder on its machine.
    pub root_path: PathBuf,
    pub remote_name: String,
    pub remote_url: String,
    /// The key without its host, as `owner/repo`.
    #[serde(default)]
    pub display_name: Option<String>,
    /// The last part of the key.
    #[serde(default)]
    pub name: Option<String>,
}

impl Project {
    pub fn name(&self) -> SharedString {
        match &self.custom_name {
            Some(name) => name.clone().into(),
            None => self.folder_name(),
        }
    }

    pub fn folder_name(&self) -> SharedString {
        project_name(&self.path)
    }

    /// The image file chosen for its icon, on its machine.
    pub fn icon_file(&self) -> Option<PathBuf> {
        match &self.icon {
            // An absolute path replaces the folder it's joined to.
            Some(ProjectIcon::Image { path }) => Some(self.path.join(path)),
            _ => None,
        }
    }
}

/// How a [`Workspace`] shares the project's repository.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkspaceKind {
    /// A `git worktree`: its own branch and folder, sharing the project's `.git`.
    Worktree,
    /// cow's copy-on-write clone of the whole folder, `.git`, dependencies and `.env`
    /// included, on its own branch.
    Pasture,
}

impl WorkspaceKind {
    pub fn label(self) -> &'static str {
        match self {
            WorkspaceKind::Worktree => "Worktree",
            WorkspaceKind::Pasture => "Pasture",
        }
    }
}

/// A checkout of the project besides its own folder, where threads can work apart from it.
/// It stays part of the project, never a project of its own.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Workspace {
    pub kind: WorkspaceKind,
    pub path: PathBuf,
    /// The branch it was made with. Whoever works there may have switched since.
    #[serde(default)]
    pub branch: Option<String>,
    /// What the branch started from.
    #[serde(default)]
    pub base: Option<String>,
    pub created_at: SystemTime,
    /// True while auto-cleanup removed this checkout from disk, kept only so its thread can
    /// remake it on the next message.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub removed: bool,
}

/// Where a fork came from ([`Thread::forked_from`]): its source, and how many of the source's
/// entries it began with, those up to the end of the turn it was forked from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForkPoint {
    pub thread: ThreadId,
    pub entries: usize,
    /// How many of those entries are messages, as its handoff counts them: a client holds only
    /// a long conversation's newest entries, so it can't count them itself. 0 in a fork from
    /// before this was kept.
    #[serde(default)]
    pub messages: usize,
}

/// What a subchat opened beside ([`Thread::subchat`]): its parent, and how many of the
/// parent's entries there were, those of its finished turns, when it opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Subchat {
    pub parent: ThreadId,
    pub entries: usize,
}

/// A new worktree or pasture for a draft, made as its first message is sent (t3code's thread
/// setup).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlannedWorkspace {
    pub kind: WorkspaceKind,
    /// What its branch starts from: what the folder has checked out when `None`.
    #[serde(default)]
    pub base: Option<String>,
    /// Its branch: a temporary name, renamed after the thread's title, when `None`.
    #[serde(default)]
    pub branch: Option<String>,
}

/// A project icon picked by the user, as in t3code's project settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ProjectIcon {
    /// One of the app's icons (Zed's), by its snake_case name, in the named color.
    Icon {
        name: String,
        color: String,
    },
    Emoji {
        emoji: String,
    },
    /// Up to two letters on a tile of the named color.
    Monogram {
        text: String,
        color: String,
    },
    /// An image file on the project's machine: relative to the project's folder when it's
    /// inside it, so each copy of a combined project finds its own.
    Image {
        path: PathBuf,
    },
}

/// An agent or app that started a thread or sent it a message, as opposed to the user
/// (t3code's `createdBy: agent`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ThreadCreator {
    /// Another thread's agent, through MCP or the CLI.
    Thread(ThreadId),
    /// The CLI run outside any thread, e.g. by an agent in a terminal or a script.
    Command,
    /// The server itself: continuing a turn its restart cut short.
    Server,
    /// An app the user connected to their account, named by
    /// [`ProjectStore::connected_app`].
    App(ConnectedAppId),
}

/// How threads (and, in "All projects", the projects themselves) are ordered.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThreadOrder {
    /// Most recent activity first.
    LastActivity,
    /// Newest thread first.
    #[default]
    Created,
}

/// The parts of the thread list the user arranges by hand, each with its own order keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThreadSection {
    Pinned,
    /// The unpinned threads.
    Active,
}

#[derive(Clone, Default, Serialize, Deserialize)]
struct PersistedState {
    #[serde(default)]
    next_id: u64,
    #[serde(default)]
    projects: Vec<Project>,
    #[serde(default)]
    threads: Vec<Thread>,
    #[serde(default)]
    thread_order: ThreadOrder,
    #[serde(default)]
    archived_expanded: bool,
    #[serde(default)]
    workspaces_expanded: bool,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    workspace_shells: BTreeMap<u64, ThreadId>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    connected_apps: Vec<ConnectedApp>,
}

pub struct ProjectStore {
    next_id: u64,
    projects: Vec<Project>,
    threads: Vec<Thread>,
    thread_order: ThreadOrder,
    /// Whether the sidebar's Archived shelf is open.
    archived_expanded: bool,
    /// Whether the sidebar's Workspaces section is open.
    workspaces_expanded: bool,
    /// The terminal thread each of Workspace mode's shells became, by its pane, until the file
    /// they came from is gone: a server that ended before it was makes no second one.
    workspace_shells: BTreeMap<u64, ThreadId>,
    /// The connected apps that started threads or wrote in them.
    connected_apps: Vec<ConnectedApp>,
    /// Where a chat works until its first message makes its own folder: the folder those are
    /// made in. Set by the server, which knows its data directory. Not persisted.
    chats_folder: Option<PathBuf>,
    /// Threads whose agent is currently running. Not persisted: nothing is running after a
    /// restart.
    working_threads: HashSet<ThreadId>,
    /// Threads with a permission request waiting. Not persisted either.
    blocked_threads: HashSet<ThreadId>,
    /// Threads with a request for input waiting. Not persisted either.
    awaiting_input_threads: HashSet<ThreadId>,
    /// Threads with a secret card waiting (`agentz_secret_request`), which their parents show too.
    /// Not persisted either.
    secret_threads: HashSet<ThreadId>,
    /// Threads whose work goes on after their turn. Not persisted either.
    waiting_threads: HashSet<ThreadId>,
    /// [`ProjectsSnapshot::busy_since`]. Not persisted either.
    busy_since: BTreeMap<ThreadId, SystemTime>,
    /// [`ProjectsSnapshot::working_since`]. Not persisted either.
    working_since: BTreeMap<ThreadId, SystemTime>,
    /// Terminal threads running an agent CLI, by its name. Not persisted either.
    terminal_agents: BTreeMap<ThreadId, String>,
    /// Terminal threads running a program in front of their shell. Not persisted either.
    terminal_commands: BTreeMap<ThreadId, String>,
    /// Where terminal threads' foreground processes are. Not persisted either.
    terminal_folders: BTreeMap<ThreadId, TerminalFolder>,
    /// The branches of [`ProjectStore::git_head_folders`]. Not persisted either.
    git_heads: BTreeMap<PathBuf, GitHead>,
    /// [`ProjectsSnapshot::favicons`]. Not persisted either.
    favicons: BTreeMap<ProjectId, PathBuf>,
    /// [`ProjectsSnapshot::copy_statuses`]. Not persisted either.
    copy_statuses: BTreeMap<ProjectId, CopyStatus>,
    /// [`ProjectsSnapshot::drawer_terminals`]. Not persisted either.
    drawer_terminals: BTreeMap<(ThreadId, u32), Option<String>>,
    /// [`ProjectsSnapshot::local_servers`]. Not persisted either.
    local_servers: BTreeMap<ThreadId, Vec<LocalServer>>,
    /// Counts changes, so the owner can tell whether a call changed anything.
    revision: u64,
    /// Counts changes to what's saved ([`ProjectStore::saved_revision`]).
    saved_revision: u64,
    /// What's saved changed since the saver last got it ([`ProjectStore::save_changes`]).
    is_unsaved: bool,
    saver: Option<Saver<PersistedState>>,
    /// A terminal's activity was recorded since the state was last given to be saved
    /// ([`ProjectStore::record_terminal_activity`]).
    has_unsaved_activity: bool,
    /// Made when first needed after the threads change.
    index: OnceLock<store::ThreadIndex>,
}

/// The project a folder is in: the deepest whose folder, worktree or pasture holds it.
pub fn project_at<'a>(projects: &'a [Project], folder: &Path) -> Option<&'a Project> {
    projects
        .iter()
        .flat_map(|project| {
            std::iter::once(&project.path)
                .chain(project.workspaces.iter().map(|workspace| &workspace.path))
                .filter(|root| folder.starts_with(root))
                .map(move |root| (root.components().count(), project))
        })
        .max_by_key(|(depth, _)| *depth)
        .map(|(_, project)| project)
}

fn project_name(path: &Path) -> SharedString {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string_lossy().into_owned())
        .into()
}

#[cfg(test)]
mod tests;
