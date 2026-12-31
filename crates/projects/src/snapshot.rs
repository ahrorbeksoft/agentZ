//! The store as a server sends it to clients, and the folder states it reports.

use std::path::PathBuf;
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use crate::{ConnectedApp, Project, ProjectId, Thread, ThreadId, ThreadOrder};

/// The whole store as a server sends it to clients.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProjectsSnapshot {
    pub projects: Vec<Project>,
    pub threads: Vec<Thread>,
    pub thread_order: ThreadOrder,
    pub archived_expanded: bool,
    pub workspaces_expanded: bool,
    pub working_threads: Vec<ThreadId>,
    /// Threads waiting for the user to answer a permission request.
    pub blocked_threads: Vec<ThreadId>,
    /// Threads whose agent asked for input (ACP's elicitation) that the user hasn't given.
    pub awaiting_input_threads: Vec<ThreadId>,
    /// Threads with a secret card waiting (`agentz_secret_request`), also in
    /// `awaiting_input_threads`. A parent shows Awaiting input for its subthreads' cards, as
    /// they show in its conversation too, but not for their questions.
    #[serde(default)]
    pub secret_threads: Vec<ThreadId>,
    /// Threads whose turn ended with their work still going: a background task, or tasks
    /// delegated to subthreads. They complete once it's over.
    pub waiting_threads: Vec<ThreadId>,
    /// When each working or waiting thread started to be: its turn's start, held while the
    /// work goes on after it and through the turns that work brings.
    pub busy_since: Vec<(ThreadId, SystemTime)>,
    /// When each working thread's turn started, for how long its card says it has worked: the
    /// turn's own time, so without the pause before a turn that went on by itself.
    pub working_since: Vec<(ThreadId, SystemTime)>,
    /// Terminal threads running an agent CLI, with its name. The rest are plain shells.
    pub terminal_agents: Vec<(ThreadId, String)>,
    /// Terminal threads running a program in front of their shell, with its name.
    pub terminal_commands: Vec<(ThreadId, String)>,
    /// Where each terminal thread's foreground process is.
    pub terminal_folders: Vec<(ThreadId, TerminalFolder)>,
    /// The branches checked out where projects and threads work, by folder: projects' own
    /// folders, their worktrees and pastures, and Workspaces threads' folders. Folders outside
    /// git have none.
    pub git_heads: Vec<(PathBuf, GitHead)>,
    /// The icon file of each project on its server's machine: the one chosen
    /// ([`Project::icon_file`]) while it's there, else the one found in its folder (t3code's
    /// favicon scan). Projects without one aren't listed.
    pub favicons: Vec<(ProjectId, PathBuf)>,
    /// How each project with copies on other machines stands in git, read with the branches.
    /// Other projects aren't listed.
    pub copy_statuses: Vec<(ProjectId, CopyStatus)>,
    /// The threads' drawer terminals running now, by thread and number, each with the program
    /// in front of its shell, `None` while that's the shell itself.
    pub drawer_terminals: Vec<(ThreadId, u32, Option<String>)>,
    /// The local servers each thread's agent and terminals started that are listening, by
    /// port (t3code's thread Servers).
    pub local_servers: Vec<(ThreadId, LocalServer)>,
    /// The connected apps that started threads or wrote in them, for their names.
    pub connected_apps: Vec<ConnectedApp>,
}

/// A process listening on a local port that a thread's agent or terminal started, as t3code's
/// port discovery finds it (`DiscoveredLocalServer`): a dev server, say.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct LocalServer {
    pub port: u16,
    pub pid: u32,
}

/// What a server sends its clients as the store changes, after the whole of it once: every
/// part of [`ProjectsSnapshot`] but the threads, of which only those that changed come, with
/// every thread's id in order. A parent with hundreds of subthreads made each change send them
/// all, their task prompts and results too.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProjectsUpdate {
    /// The store, with only the threads that changed or are new.
    pub changed: ProjectsSnapshot,
    /// Every thread's id, in the store's order: those not listed are gone.
    pub thread_ids: Vec<ThreadId>,
    /// The server's revision of the projects once this is made (a client resumes from it).
    #[serde(skip_serializing_if = "is_zero")]
    pub revision: u64,
}

fn is_zero(value: &u64) -> bool {
    *value == 0
}

/// `current` with the threads an update changed or added, only those it lists, in its order.
pub(crate) fn merge_threads(
    current: Vec<Thread>,
    changed: Vec<Thread>,
    thread_ids: Vec<ThreadId>,
) -> Vec<Thread> {
    let mut threads: collections::HashMap<ThreadId, Thread> = current
        .into_iter()
        .chain(changed)
        .map(|thread| (thread.id, thread))
        .collect();
    thread_ids
        .into_iter()
        .filter_map(|id| threads.remove(&id))
        .collect()
}

impl ProjectsSnapshot {
    /// What changed from this snapshot to `newer`.
    pub fn update_to(&self, newer: &ProjectsSnapshot) -> ProjectsUpdate {
        let before: collections::HashMap<ThreadId, &Thread> = self
            .threads
            .iter()
            .map(|thread| (thread.id, thread))
            .collect();
        let threads = newer
            .threads
            .iter()
            .filter(|thread| before.get(&thread.id) != Some(thread))
            .cloned()
            .collect();
        ProjectsUpdate {
            changed: ProjectsSnapshot {
                threads,
                ..newer.without_threads()
            },
            thread_ids: newer.threads.iter().map(|thread| thread.id).collect(),
            revision: 0,
        }
    }

    /// The snapshot with `update` made to it.
    pub fn apply(&mut self, update: ProjectsUpdate) {
        let ProjectsUpdate {
            mut changed,
            thread_ids,
            revision: _,
        } = update;
        changed.threads = merge_threads(
            std::mem::take(&mut self.threads),
            std::mem::take(&mut changed.threads),
            thread_ids,
        );
        *self = changed;
    }

    /// Everything but the threads, which a [`ProjectsUpdate`] sends only as they change.
    pub fn without_threads(&self) -> ProjectsSnapshot {
        ProjectsSnapshot {
            projects: self.projects.clone(),
            threads: Vec::new(),
            thread_order: self.thread_order,
            archived_expanded: self.archived_expanded,
            workspaces_expanded: self.workspaces_expanded,
            working_threads: self.working_threads.clone(),
            blocked_threads: self.blocked_threads.clone(),
            awaiting_input_threads: self.awaiting_input_threads.clone(),
            secret_threads: self.secret_threads.clone(),
            waiting_threads: self.waiting_threads.clone(),
            busy_since: self.busy_since.clone(),
            working_since: self.working_since.clone(),
            terminal_agents: self.terminal_agents.clone(),
            terminal_commands: self.terminal_commands.clone(),
            terminal_folders: self.terminal_folders.clone(),
            git_heads: self.git_heads.clone(),
            favicons: self.favicons.clone(),
            copy_statuses: self.copy_statuses.clone(),
            drawer_terminals: self.drawer_terminals.clone(),
            local_servers: self.local_servers.clone(),
            connected_apps: self.connected_apps.clone(),
        }
    }
}

/// How a project's folder stands in git, as its machine's server reads it, so the copies of a
/// project on several machines can be told apart where a new thread picks one.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CopyStatus {
    /// `None` when detached.
    pub branch: Option<String>,
    /// The commit checked out, abbreviated.
    pub commit: Option<String>,
    /// What the branch tracks, such as `origin/main`.
    pub upstream: Option<String>,
    /// Commits ahead of and behind the upstream as of the machine's last fetch: nothing is
    /// fetched to read them. Without an upstream, ahead counts the commits no remote has.
    pub ahead: u32,
    pub behind: u32,
    /// Files changed or new, and the lines added and removed, not committed.
    pub changed_files: u32,
    pub added_lines: u32,
    pub removed_lines: u32,
    pub stashes: u32,
    /// When the repository last fetched, by its `FETCH_HEAD`.
    pub fetched_at: Option<SystemTime>,
}

/// The folder a terminal's foreground process works in, and its git branch.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TerminalFolder {
    pub path: PathBuf,
    /// `None` outside a git repository, or on a detached head.
    #[serde(default)]
    pub branch: Option<String>,
    #[serde(default)]
    pub is_repository: bool,
    /// The repository's name: its main checkout's folder, also for a worktree of it.
    #[serde(default)]
    pub repository: Option<String>,
    /// The path as its machine's user would write it, `~` for home, since a client can't
    /// tell another machine's home.
    #[serde(default)]
    pub display_path: Option<String>,
}

/// The branch checked out in a folder, as its machine's server reads it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitHead {
    /// The branch name, or the abbreviated commit when HEAD is detached.
    pub branch: String,
    /// Set when the folder is in a linked worktree rather than the main checkout.
    #[serde(default)]
    pub worktree: Option<PathBuf>,
}
