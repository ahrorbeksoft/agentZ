//! A thread as the store keeps it, and what it remembers about its agent's session.

use std::ops::Range;
use std::path::PathBuf;
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use crate::{
    AccountId, ForkPoint, MovedFrom, PlannedWorkspace, ProjectId, RemoteThread, Subchat, Task,
    ThreadCreator, ThreadId, ThreadMove, TurnFailure,
};

/// A thread's title until its first prompt names it.
pub const NEW_THREAD_TITLE: &str = "New thread";

/// What a terminal thread runs (herdr's panes).
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TerminalCommand {
    /// A command line for the user's login shell to run, such as `claude`. `None` is the login
    /// shell itself.
    #[serde(default)]
    pub command: Option<String>,
}

impl TerminalCommand {
    /// What the thread is called until the user renames it.
    pub fn title(&self) -> String {
        match &self.command {
            Some(command) => command.clone(),
            None => "Terminal".to_string(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Thread {
    pub id: ThreadId,
    pub project_id: ProjectId,
    pub title: String,
    /// The registry id of the thread's agent. It can change between turns
    /// ([`ProjectStore::switch_thread_agent`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_id: Option<String>,
    /// The agent's account the thread runs on. `None` without an agent, and on a thread from
    /// before agentZ kept accounts, which ran on the agent's own login and is kept to read.
    /// Accounts share no sessions, so another account goes on in a session of its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<AccountId>,
    /// When the thread was created or its agent last did something.
    #[serde(
        default,
        with = "crate::millis::option",
        skip_serializing_if = "Option::is_none"
    )]
    pub last_activity_at: Option<SystemTime>,
    /// Orders threads newest first across machines, where ids don't compare. Missing on
    /// threads made before it was recorded.
    #[serde(
        default,
        with = "crate::millis::option",
        skip_serializing_if = "Option::is_none"
    )]
    pub created_at: Option<SystemTime>,
    /// The agent's ACP session, so the conversation can be restored after a restart.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    /// The login the agent reported while that session was in use. A session that doesn't
    /// load while the agent reports another one was lost to the account change.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_login: Option<LoginIdentity>,
    /// The sessions of the agents and accounts the thread went on from, to go back to.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub other_sessions: Vec<AgentSession>,
    /// Set when the thread is archived; archived threads only show in the Archived shelf.
    #[serde(
        default,
        with = "crate::millis::option",
        skip_serializing_if = "Option::is_none"
    )]
    pub archived_at: Option<SystemTime>,
    /// Set while the thread is pinned (t3code's `pinnedAt`): the sidebar lists it above the
    /// rest.
    #[serde(
        default,
        with = "crate::millis::option",
        skip_serializing_if = "Option::is_none"
    )]
    pub pinned_at: Option<SystemTime>,
    /// Where the user put the pinned thread among the pinned ones, as an [`order_key`]. Pinned
    /// threads without one follow those with one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pin_order_key: Option<String>,
    /// Where the user put the unpinned thread among the rest, as an [`order_key`]. Those
    /// without one, like new threads, lead.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_order_key: Option<String>,
    /// The user renamed the thread, so automatic titles no longer replace it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub has_custom_title: bool,
    /// The latest automatic title (from the first prompt, the agent, a shell's folder), kept
    /// while the user's own shows, so clearing that brings it back. Missing on threads from
    /// before it was kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub automatic_title: Option<String>,
    /// A CLI wrote its automatic title: once a thread, and the agent's own titles don't
    /// replace it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub has_generated_title: bool,
    /// The model last selected in the thread, as the agent names it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// The mode the thread was in before its Plan mode, while it's in that: leaving Plan goes
    /// back to it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode_before_plan: Option<String>,
    /// When the agent last finished a turn. A client shows the thread as done until it has
    /// displayed this completion.
    #[serde(
        default,
        with = "crate::millis::option",
        skip_serializing_if = "Option::is_none"
    )]
    pub completed_at: Option<SystemTime>,
    /// Why the thread's last turn failed, which its state says until the user retries it or
    /// sends something ([`ProjectStore::set_thread_failure`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<TurnFailure>,
    /// The thread's last turn ended on an action its agent blocked by itself, as Claude Code's
    /// Auto mode does, rather than finding another way: it needs the user until they've seen
    /// it ([`ProjectStore::set_thread_stopped_at_block`]).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub stopped_at_block: bool,
    /// Set while a limit of the thread's account stopped it and agentZ sends "Continue." when
    /// the limit resets, at this time. A turn that starts by then cancels it.
    #[serde(
        default,
        with = "crate::millis::option",
        skip_serializing_if = "Option::is_none"
    )]
    pub continues_at: Option<SystemTime>,
    /// Set while the thread is snoozed (t3code's `snoozedUntil`): it leaves the thread list
    /// until then, unless it needs the user or finishes a turn first
    /// ([`ProjectStore::is_thread_snoozed`]). It stays once the thread wakes, which clients
    /// mark until the user opens it and wakes it for good ([`ProjectStore::wake_thread`]).
    #[serde(
        default,
        with = "crate::millis::option",
        skip_serializing_if = "Option::is_none"
    )]
    pub snoozed_until: Option<SystemTime>,
    /// When the thread was snoozed: a turn it finishes after this wakes it, unless
    /// `snooze_kept`.
    #[serde(
        default,
        with = "crate::millis::option",
        skip_serializing_if = "Option::is_none"
    )]
    pub snoozed_at: Option<SystemTime>,
    /// A message sent to the snoozed thread left it snoozed ([`ProjectStore::keep_snoozed`]):
    /// a turn that finishes doesn't wake it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub snooze_kept: bool,
    /// When the user last woke the thread (t3code's `lastSnoozeWakeAt`), or took it out of the
    /// Archived shelf. Auto-archive counts its inactivity from then, without moving it in the
    /// list as activity would.
    #[serde(
        default,
        with = "crate::millis::option",
        skip_serializing_if = "Option::is_none"
    )]
    pub woke_at: Option<SystemTime>,
    /// Who started the thread, when it wasn't the user.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_by: Option<ThreadCreator>,
    /// Set on a subthread: a task another thread's agent delegated (t3code's `subagent`
    /// lineage). Subthreads show in their parent rather than in the thread list.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task: Option<Task>,
    /// The worktree or pasture the thread works in, one of its project's workspaces, or
    /// another folder inside the project. `None` is the project's own folder. A Workspaces
    /// thread ([`ProjectId::WORKSPACES`]) always has one, any folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace: Option<PathBuf>,
    /// The folder a Workspaces thread was started in, when it works in a worktree or pasture
    /// made from that folder's repository, so its draft can go back there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_in: Option<PathBuf>,
    /// The new worktree or pasture a draft will work in, made from the folder it's in once its
    /// first message is sent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub planned_workspace: Option<PlannedWorkspace>,
    /// Set on a terminal thread, which runs this instead of an ACP agent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal: Option<TerminalCommand>,
    /// The thread this one is a fork of, and where: it began with that thread's conversation up
    /// to there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub forked_from: Option<ForkPoint>,
    /// Set on a subchat (t3code's side chat): a conversation the user opened beside another
    /// thread, which goes on there undisturbed, in the same folder. Its first message brings
    /// that thread's conversation. It opens full screen under its parent, as a subthread does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subchat: Option<Subchat>,
    /// A thread the user started and hasn't sent anything in yet: t3code's draft thread. It's
    /// left out of the thread list, and removed once the user leaves it with nothing typed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_draft: bool,
    /// What's typed in the thread's composer and not sent yet (t3code's composer draft), kept
    /// while the user is elsewhere. Its mentions are written as their `@name`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unsent_text: Option<String>,
    /// The mentions in [`Thread::unsent_text`], in order, so they come back as chips.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unsent_mentions: Vec<UnsentMention>,
    /// The agent and account the thread goes on with once its turn ends, picked while the turn
    /// ran (`design/composer-subthreads`, topic 4 A): the turn goes on with the agent it
    /// started on, and the next message goes to this one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_agent: Option<NextAgent>,
    /// Set while the thread moves to another machine, and once it has: it's then the copy that
    /// stayed ([`Thread::has_moved`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub moving_to: Option<ThreadMove>,
    /// The moves that brought it here from other machines, oldest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub moves: Vec<MovedFrom>,
}

/// An agent on one of its accounts, for a thread to go on with ([`Thread::next_agent`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NextAgent {
    pub agent_id: String,
    pub account: Option<AccountId>,
    /// The model and effort picked with it, for its first session.
    #[serde(default)]
    pub config_options: crate::ConfigValueChoices,
}

/// The session an agent on one of its accounts had in a thread before the thread went on with
/// another ([`Thread::other_sessions`]).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AgentSession {
    pub agent_id: String,
    pub account: Option<AccountId>,
    pub session_id: String,
    #[serde(default)]
    pub session_login: Option<LoginIdentity>,
    /// How many of the thread's entries the session has seen: the ones after are new to it.
    pub seen: usize,
    /// Another agent compacted the conversation after it, so going back to it would bring
    /// back what that compaction dropped: the agent starts a new session instead
    /// (`design/upstream-features/`, topic 13 B). Kept for the thread's sessions to delete
    /// and count.
    #[serde(default)]
    pub retired: bool,
}

/// What tells one of an agent's logins from another, from what the agent reports of it: the
/// account's email or where an API key comes from, or the kind of login alone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoginIdentity {
    pub kind: String,
    /// The email or key source, when the agent says which.
    #[serde(default)]
    pub key: Option<String>,
}

impl LoginIdentity {
    /// Whether `other` is a different login. One the agent reported without its email (Claude
    /// Agent's CLI check leaves it out at times) can't be told from one with it.
    pub fn differs_from(&self, other: &LoginIdentity) -> bool {
        self.kind != other.kind
            || matches!((&self.key, &other.key), (Some(key), Some(other)) if key != other)
    }

    /// Whether `other` is this login, saying more about it.
    pub fn is_completed_by(&self, other: &LoginIdentity) -> bool {
        !self.differs_from(other) && self.key.is_none() && other.key.is_some()
    }
}

/// A mention in a thread's [`Thread::unsent_text`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UnsentMention {
    /// Where its `@name` is in the text, in bytes.
    pub range: Range<usize>,
    pub target: Mentioned,
}

/// What a mention names, as the protocol's prompt parts do, which this crate is below.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mentioned {
    /// A file or folder on the thread's machine.
    Path(PathBuf),
    Thread(ThreadId),
    /// An image kept for the thread, by its attachment id.
    Image(String),
}

/// An agent's session to add as a thread: [`ProjectStore::add_imported_thread`].
#[derive(Clone, Debug, PartialEq)]
pub struct ImportedSession {
    pub project_id: ProjectId,
    /// The project's worktree or pasture the session ran in, or `None` for its own folder.
    pub workspace: Option<PathBuf>,
    pub agent_id: String,
    /// The account whose home keeps the session, `None` being the agent's own login.
    pub account: Option<AccountId>,
    pub session_id: String,
    pub title: String,
    /// When the agent last worked on it, which orders it among the other threads.
    pub updated_at: Option<SystemTime>,
    /// Imported straight into Archived.
    pub archived: bool,
}

impl Thread {
    /// Two words for why its turn failed, a subthread's whose failure isn't known included.
    pub fn failure_words(&self) -> &'static str {
        self.failure.unwrap_or(TurnFailure::Other).words()
    }

    /// The thread that delegated this one, for a subthread of a thread on this machine, or
    /// that a subchat opened beside ([`Thread::subchat`]): the lineage both open under.
    pub fn parent(&self) -> Option<ThreadId> {
        self.task
            .as_ref()
            .filter(|task| task.parent_machine.is_none())
            .map(|task| task.parent)
            .or_else(|| self.subchat.map(|subchat| subchat.parent))
    }

    /// A subchat, opened beside another thread ([`Thread::subchat`]).
    pub fn is_subchat(&self) -> bool {
        self.subchat.is_some()
    }

    /// The thread on another machine that delegated this one ([`Task::parent_machine`]).
    pub fn remote_parent(&self) -> Option<RemoteThread> {
        let task = self.task.as_ref()?;
        Some(RemoteThread {
            machine: task.parent_machine.clone()?,
            thread: task.parent,
        })
    }

    /// Where the task this thread stands for works, for a task delegated to another machine
    /// ([`Task::runs_on`]).
    pub fn runs_on(&self) -> Option<&RemoteThread> {
        self.task.as_ref()?.runs_on.as_ref()
    }

    /// In no project ([`ProjectId::WORKSPACES`]).
    pub fn in_workspaces(&self) -> bool {
        self.project_id == ProjectId::WORKSPACES
    }

    /// Listed in the sidebar's Workspaces section. A terminal in no project is among the other
    /// terminals, which are listed by where their shells are.
    pub fn in_workspaces_section(&self) -> bool {
        self.in_workspaces() && self.terminal.is_none()
    }

    /// A chat ([`ProjectId::CHATS`]): a thread outside every project, listed among the rest.
    pub fn is_chat(&self) -> bool {
        self.project_id == ProjectId::CHATS
    }

    pub fn is_pinned(&self) -> bool {
        self.pinned_at.is_some()
    }

    /// Listed among the threads, where the user can arrange it: not a subthread, a draft or a
    /// thread of the Workspaces section, which have places of their own.
    pub fn can_arrange(&self) -> bool {
        self.task.is_none() && !self.is_draft && !self.in_workspaces_section()
    }

    /// An agent thread among the threads, which the user can pin. Terminal threads aren't: a
    /// shell can't, and an agent CLI running in one only arranges among the rest.
    pub fn can_pin(&self) -> bool {
        self.can_arrange() && self.terminal.is_none()
    }

    /// An agent thread among the threads, which the user can snooze as they can archive it.
    pub fn can_snooze(&self) -> bool {
        self.can_arrange() && self.terminal.is_none() && self.archived_at.is_none()
    }

    /// For a Workspaces thread, the folder it was started in, which may differ from the
    /// worktree or pasture it works in.
    pub fn starting_folder(&self) -> Option<&PathBuf> {
        self.started_in.as_ref().or(self.workspace.as_ref())
    }
}
