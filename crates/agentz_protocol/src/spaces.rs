//! Workspace mode's workspaces, herdr's model: a folder on the server's machine, with tabs,
//! each a tree of split panes holding terminals, threads, files and changes. They're called
//! spaces here, since a thread's workspace is the checkout it works in (see
//! [`crate::workspace`]).
//!
//! Spaces are shared session state (herdr's runtime/client rule): the server keeps, saves and
//! restores them. Which tab is shown, which pane is focused, and zoom belong to each client.
//!
//! With tabs in panes (`design/small-and-wide`, topic 23 B) several panes share one place in
//! the tree. The tree names one of them, and the others name that one ([`Pane::shares`]), so
//! every pane keeps its own id, and its terminal, wherever it goes.

use std::path::{Path, PathBuf};

use projects::{ProjectId, ThreadId};
use serde::{Deserialize, Serialize};

use crate::layout::{Direction, NavDirection, Node, PaneId};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct SpaceId(pub u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct TabId(pub u64);

/// Every space on the server, in the sidebar's order.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SpacesSnapshot {
    pub spaces: Vec<Space>,
}

impl SpacesSnapshot {
    pub fn space(&self, id: SpaceId) -> Option<&Space> {
        self.spaces.iter().find(|space| space.id == id)
    }

    /// The space and tab holding a pane.
    pub fn pane(&self, id: PaneId) -> Option<(&Space, &Tab, &Pane)> {
        self.spaces.iter().find_map(|space| {
            space.tabs.iter().find_map(|tab| {
                tab.panes
                    .iter()
                    .find(|pane| pane.id == id)
                    .map(|pane| (space, tab, pane))
            })
        })
    }

    pub fn tab(&self, id: TabId) -> Option<(&Space, &Tab)> {
        self.spaces.iter().find_map(|space| {
            space
                .tabs
                .iter()
                .find(|tab| tab.id == id)
                .map(|tab| (space, tab))
        })
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Space {
    pub id: SpaceId,
    /// The user's name for it. Without one, clients name it after its folder.
    #[serde(default)]
    pub name: Option<String>,
    pub folder: PathBuf,
    /// The project it was opened from, if any.
    #[serde(default)]
    pub project_id: Option<ProjectId>,
    /// Never empty: closing the last tab closes the space.
    pub tabs: Vec<Tab>,
    /// The folder's branch, looked up by the server from time to time. Not saved.
    #[serde(default)]
    pub git: Option<SpaceGit>,
    /// The folder most of its tabs are in now, which may not be where it was opened. The
    /// server looks it up from time to time, and `git` describes it. Not saved.
    #[serde(default)]
    pub current: Option<SpaceFolder>,
}

impl Space {
    /// The name the sidebar shows: the user's, or the folder the workspace is in now, or the
    /// folder it was opened in.
    pub fn label(&self) -> String {
        if let Some(name) = &self.name {
            return name.clone();
        }
        match &self.current {
            Some(current) => current.name(),
            None => folder_name(&self.folder),
        }
    }

    /// Where the workspace is now.
    pub fn current_folder(&self) -> &Path {
        self.current
            .as_ref()
            .map_or(self.folder.as_path(), |current| current.path.as_path())
    }
}

/// A folder as its machine's user would write it, since a client can't tell another
/// machine's home.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpaceFolder {
    pub path: PathBuf,
    /// `~` for home.
    pub display_path: String,
}

impl SpaceFolder {
    /// The folder's own name, or `~` for home.
    pub fn name(&self) -> String {
        if self.display_path == "~" {
            return self.display_path.clone();
        }
        folder_name(&self.path)
    }
}

fn folder_name(folder: &Path) -> String {
    folder
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| folder.to_string_lossy().into_owned())
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Tab {
    pub id: TabId,
    /// The user's name for it. Without one, clients number it, as herdr does.
    #[serde(default)]
    pub name: Option<String>,
    pub root: Node,
    /// Every pane in the tab. Those sharing a place in `root` are in their tabs' order.
    pub panes: Vec<Pane>,
}

impl Tab {
    pub fn pane(&self, id: PaneId) -> Option<&Pane> {
        self.panes.iter().find(|pane| pane.id == id)
    }

    /// The pane `root` names where `id` is: itself, or the one whose place it shares.
    pub fn place(&self, id: PaneId) -> Option<PaneId> {
        self.pane(id).map(Pane::place)
    }

    /// The panes sharing `place` in `root`, in their tabs' order.
    pub fn sharing(&self, place: PaneId) -> impl Iterator<Item = &Pane> {
        self.panes.iter().filter(move |pane| pane.place() == place)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pane {
    pub id: PaneId,
    pub content: PaneContent,
    /// The pane whose place in the tree it shares, as one of the tabs there. `None` for the one
    /// the tree names.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shares: Option<PaneId>,
    /// The user's name for it as a tab in a pane: a tab at the top gives it its own, and takes
    /// it back, as the tabs move between them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The agent CLI detected in a terminal pane, and its state. Not saved.
    #[serde(default)]
    pub agent: Option<PaneAgent>,
    /// Where a terminal pane's foreground works now. Not saved.
    #[serde(default)]
    pub folder: Option<SpaceFolder>,
    /// The program in a terminal pane's foreground, unless that's the shell. Not saved.
    #[serde(default)]
    pub program: Option<String>,
    /// That program's command line, to run it again, as a saved layout does. Not saved.
    #[serde(default)]
    pub command_line: Option<String>,
}

impl Pane {
    pub fn new(id: PaneId, content: PaneContent) -> Self {
        Self {
            id,
            content,
            shares: None,
            name: None,
            agent: None,
            folder: None,
            program: None,
            command_line: None,
        }
    }

    /// The pane the tree names where this one is.
    pub fn place(&self) -> PaneId {
        self.shares.unwrap_or(self.id)
    }

    /// Forgets what's looked up while it runs, which isn't saved.
    pub fn clear_runtime(&mut self) {
        self.agent = None;
        self.folder = None;
        self.program = None;
        self.command_line = None;
    }
}

/// A saved layout's tab: its splits, and the command each pane runs, `None` for a shell.
/// Clients keep layouts, so one opens in any workspace on any machine.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum LayoutNode {
    Pane {
        command: Option<String>,
    },
    Split {
        direction: Direction,
        ratio: f32,
        first: Box<LayoutNode>,
        second: Box<LayoutNode>,
    },
}

impl LayoutNode {
    /// A tab's splits, each pane running what `command` gives it.
    pub fn of(root: &Node, command: &impl Fn(PaneId) -> Option<String>) -> Self {
        match root {
            Node::Pane(pane) => Self::Pane {
                command: command(*pane),
            },
            Node::Split {
                direction,
                ratio,
                first,
                second,
            } => Self::Split {
                direction: *direction,
                ratio: *ratio,
                first: Box::new(Self::of(first, command)),
                second: Box::new(Self::of(second, command)),
            },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum PaneContent {
    /// A terminal of its own, [`crate::terminal::TerminalKey::Pane`]. After a server restart
    /// it starts again in its folder.
    Terminal(PaneTerminal),
    /// A thread: an agent's conversation, or a terminal thread's terminal. The same thread
    /// the other modes show.
    Thread(ThreadId),
    /// A thread of another machine, shown by the clients that have that machine too.
    RemoteThread(RemotePaneThread),
    /// A file, read-only.
    File(PaneFile),
    /// A thread's changes.
    Changes(PaneChanges),
    /// One of a thread's drawer terminals, the same shell the other modes show in its drawer.
    /// Closing the pane doesn't end it, and once it ends the pane closes. After a server
    /// restart it starts again in the thread's folder.
    DrawerTerminal(PaneDrawerTerminal),
    /// Nothing yet: links to what it could show.
    Empty,
    /// From a newer version.
    #[serde(untagged)]
    Unknown(serde_json::Value),
}

/// A thread on another machine than the workspace's.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemotePaneThread {
    /// That machine's id ([`crate::ServerMachine::id`]): each client names machines its own way.
    pub machine: String,
    pub thread: ThreadId,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PaneFile {
    /// The id of the machine it's on, `None` for the workspace's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub machine: Option<String>,
    /// The thread it was opened from, whose turns it's read again after and whose message its
    /// lines go to. On the same machine as the file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread: Option<ThreadId>,
    pub path: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PaneChanges {
    /// The id of the thread's machine, `None` for the workspace's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub machine: Option<String>,
    pub thread: ThreadId,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PaneDrawerTerminal {
    /// The id of the thread's machine, `None` for the workspace's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub machine: Option<String>,
    pub thread: ThreadId,
    /// Its number in the drawer ([`crate::terminal::TerminalKey::drawer`]).
    pub number: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PaneTerminal {
    pub folder: PathBuf,
    /// Run by the user's shell; `None` is the shell itself.
    #[serde(default)]
    pub command: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PaneAgent {
    /// As herdr names it, such as "Claude Code".
    pub name: String,
    pub state: PaneAgentState,
    /// The ACP Registry agent whose icon stands for it, such as `claude-acp`.
    #[serde(default)]
    pub registry_agent: Option<String>,
}

/// herdr's agent states.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PaneAgentState {
    /// Finished, waiting for the next task.
    Idle,
    Working,
    /// Waiting for the user, such as at a permission prompt.
    Blocked,
    /// Its screen says nothing either way.
    Unknown,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpaceGit {
    /// `None` when detached.
    pub branch: Option<String>,
    /// Commits ahead of and behind the branch's upstream; zero without one.
    pub ahead: u32,
    pub behind: u32,
    /// The repository's name: its main checkout's folder, also for a worktree of it.
    #[serde(default)]
    pub repository: Option<String>,
    /// The top of the checkout the folder is in.
    #[serde(default)]
    pub checkout: Option<PathBuf>,
    /// The repository's main checkout. A linked worktree's differs from its `checkout`.
    #[serde(default)]
    pub main_checkout: Option<PathBuf>,
    /// The branch's upstream, such as `origin/main`.
    #[serde(default)]
    pub upstream: Option<String>,
    /// What isn't committed yet.
    #[serde(default)]
    pub changes: SpaceChanges,
    /// The checkout's last commit.
    #[serde(default)]
    pub last_commit: Option<SpaceCommit>,
}

/// A checkout's uncommitted changes: files changed or new, and lines added and removed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpaceChanges {
    pub files: u32,
    pub added: u32,
    pub removed: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpaceCommit {
    pub subject: String,
    /// Seconds since the Unix epoch.
    pub time: u64,
}

impl SpaceGit {
    /// A linked worktree of a repository, rather than its main checkout (herdr's
    /// `is_linked_worktree`).
    pub fn is_linked_worktree(&self) -> bool {
        self.checkout.is_some()
            && self.main_checkout.is_some()
            && self.checkout != self.main_checkout
    }
}

/// Where a request put a pane: [`crate::Response::SpacePane`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PaneLocation {
    pub space: SpaceId,
    pub tab: TabId,
    pub pane: PaneId,
}

/// Where a pane goes ([`SpaceRequest::OpenPane`], [`SpaceRequest::MovePane`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PanePlace {
    /// A tab of its own at the top, at `index` or after the workspace's others.
    Tab {
        space: SpaceId,
        #[serde(default)]
        index: Option<usize>,
    },
    /// Beside `target`, splitting its place in half on `edge`'s side.
    Beside { target: PaneId, edge: NavDirection },
    /// In place of `target`, which closes.
    InPlaceOf(PaneId),
    /// Where `target` is, as one more tab there, at `index` or after the others.
    With {
        target: PaneId,
        #[serde(default)]
        index: Option<usize>,
    },
}

/// The spaces' requests, [`crate::Request::Spaces`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum SpaceRequest {
    /// A space with one tab holding `content`: [`crate::Response::SpacePane`].
    CreateSpace {
        folder: PathBuf,
        #[serde(default)]
        project_id: Option<ProjectId>,
        content: PaneContent,
    },
    /// `None` names it after its folder again.
    RenameSpace {
        space: SpaceId,
        name: Option<String>,
    },
    /// Ends its terminals. Its threads stay.
    CloseSpace(SpaceId),
    MoveSpace {
        space: SpaceId,
        index: usize,
    },
    /// A new pane holding `content`: [`crate::Response::SpacePane`].
    OpenPane {
        content: PaneContent,
        at: PanePlace,
    },
    /// A tab after the space's others, split as `layout` is, its panes in the space's folder:
    /// [`crate::Response::SpacePane`] with the top-left pane.
    CreateTabFromLayout {
        space: SpaceId,
        layout: LayoutNode,
    },
    RenameTab {
        tab: TabId,
        name: Option<String>,
    },
    /// A space's last tab leaves an empty one, and that one closes the space.
    CloseTab(TabId),
    MoveTab {
        tab: TabId,
        index: usize,
    },
    /// Closing a tab's last pane closes the tab.
    ClosePane(PaneId),
    /// `None` names it after what's in it again.
    RenamePane {
        pane: PaneId,
        name: Option<String>,
    },
    /// Swaps the places of two panes of one tab.
    SwapPanes(PaneId, PaneId),
    /// Moves `pane`, with its terminal, anywhere on this server: [`crate::Response::SpacePane`].
    MovePane {
        pane: PaneId,
        to: PanePlace,
    },
    /// Every pane of the space's other tabs becomes a tab where `into` is, and `into`'s tab the
    /// only one at the top. Empty panes close.
    GatherTabs {
        space: SpaceId,
        into: PaneId,
    },
    /// The other way: where panes share a place, the one of `shown` there stays, and each other
    /// gets a tab of its own at the top.
    SpreadTabs {
        space: SpaceId,
        shown: Vec<PaneId>,
    },
    /// Sets the first child's share of the split at `path` (see
    /// [`crate::layout::SplitBorder::path`]).
    SetSplitRatio {
        tab: TabId,
        path: Vec<bool>,
        ratio: f32,
    },
    /// Shows something else in a pane, ending its terminal if it had one.
    SetPaneContent {
        pane: PaneId,
        content: PaneContent,
    },
    /// From a newer version.
    #[serde(untagged)]
    Unknown(serde_json::Value),
}

#[cfg(test)]
mod tests {
    use super::*;

    fn space(name: Option<&str>, current: Option<(&str, &str)>) -> Space {
        Space {
            id: SpaceId(1),
            name: name.map(str::to_string),
            folder: PathBuf::from("/work/app"),
            project_id: None,
            tabs: Vec::new(),
            git: None,
            current: current.map(|(path, display_path)| SpaceFolder {
                path: PathBuf::from(path),
                display_path: display_path.to_string(),
            }),
        }
    }

    #[test]
    fn the_label_follows_the_current_folder_unless_renamed() {
        assert_eq!(space(None, None).label(), "app");
        assert_eq!(space(None, Some(("/work/lib", "/work/lib"))).label(), "lib");
        assert_eq!(space(None, Some(("/Users/me", "~"))).label(), "~");
        assert_eq!(
            space(Some("Mine"), Some(("/work/lib", "/work/lib"))).label(),
            "Mine"
        );
        assert_eq!(
            space(None, Some(("/work/lib", "/work/lib"))).current_folder(),
            Path::new("/work/lib")
        );
        assert_eq!(space(None, None).current_folder(), Path::new("/work/app"));
    }
}
