//! The app's copy of one machine's projects and threads. Reads go to the copy; changes go to
//! that machine's server, and come back as a new snapshot.

use std::collections::BTreeMap;
use std::ops::Deref;
use std::path::PathBuf;
use std::time::SystemTime;

use agentz_client::ClockDifference;
use agentz_protocol::accounts::{AccountChoice, AccountId};
use agentz_protocol::agents::{AgentId, AgentSession, AgentSessions};
use agentz_protocol::skills::ProjectSkills;
use agentz_protocol::terminal::TerminalCommand;
use agentz_protocol::workspace::{ProjectGit, WorkspaceChoice, WorkspaceRemoval};
use agentz_protocol::{Request, Response};
use anyhow::{Result, anyhow};
use collections::HashMap;
use futures::FutureExt as _;
use futures::future::BoxFuture;
use gpui::{App, AppContext as _, Context, EventEmitter, Task, WeakEntity};
use projects::{
    PlannedWorkspace, ProjectIcon, ProjectId, ProjectsSnapshot, Thread, ThreadCreator, ThreadId,
    ThreadOrder, ThreadSection, TurnFailure, UnsentMention, WorkspaceKind,
};
use util::ResultExt as _;

use crate::machines::MachineId;
use crate::server_client::ServerClient;

mod attention;
mod rename;
mod repositories;
mod snoozing;
mod status;
mod viewed;

pub use rename::RenameStart;
pub(crate) use repositories::BaseChanges;
#[cfg(any(target_family = "wasm", not(test)))]
pub(crate) use viewed::viewed_path;

/// What a thread needs from the user, as t3code's sidebar shows it. Ordered by priority, so a
/// project shows the most pressing status of its threads.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ThreadStatus {
    /// The agent finished a turn this client hasn't displayed yet.
    Completed,
    /// The agent's turn ended, but it goes on once background work it waits on ends, which
    /// t3code shows as Waiting in place of Completed.
    Waiting,
    Working,
    /// It goes to another machine.
    Moving,
    /// The last turn failed, which shows until the user retries it or sends something: seen
    /// or not, it waits for them (`design/small-and-wide`, topic 36 D).
    Failed(TurnFailure),
    /// The agent asked for input (ACP's elicitation) that the user hasn't given yet.
    AwaitingInput,
    /// A permission request is waiting.
    PendingApproval,
}

pub enum ProjectStoreEvent {
    /// The thread finished a turn, or started waiting for a permission answer or input, or
    /// its turn ended with its agent waiting on background work
    /// ([`ThreadStatus::Waiting`], which only plays a soft sound).
    NeedsAttention(ThreadId, ThreadStatus),
    /// The user archived the thread from this app, rather than an agent or another app.
    Archiving(ThreadId),
    /// The user snoozed, archived or unpinned the thread from this app, which offers to undo
    /// it for a moment.
    Undoable(ThreadId, ThreadUndo),
    /// The thread is deleted from this app, rather than by its server or another app.
    Deleting(ThreadId),
    /// The user discarded a thread's draft from this app, with what its composer typed last and
    /// hasn't saved yet.
    DraftDiscarded(ThreadId),
    /// The user changed something of a machine that isn't connected, which was left as it was.
    Refused,
}

/// What the user did to a thread from this app that Undo takes back (t3code's thread undo).
#[derive(Clone, Debug, PartialEq)]
pub enum ThreadUndo {
    Snoozed,
    Archived(ThreadPlacement),
    Unpinned(ThreadPlacement),
}

/// Where a thread was in the list before it was archived or unpinned, which Undo puts it back
/// to (t3code's `planThreadUndo`): archiving drops its pin, its place among the unpinned and
/// its snooze, and pinning it again wakes it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ThreadPlacement {
    /// Its key among the pinned threads, while it was pinned.
    pub pinned: Option<Option<String>>,
    /// Its place among the unpinned threads, where the user arranged it.
    pub active_order_key: Option<String>,
    /// When it would have woken, while it was snoozed.
    pub snoozed_until: Option<SystemTime>,
}

pub struct ProjectStore {
    machine: MachineId,
    client: WeakEntity<ServerClient>,
    store: projects::ProjectStore,
    has_snapshot: bool,
    /// The last completion this client displayed, per thread. Only this client's, so it's kept
    /// in the app's own file rather than on the server (herdr).
    viewed: BTreeMap<u64, SystemTime>,
    viewed_path: Option<PathBuf>,
    /// Another tab of the web app may change `viewed`'s file.
    shares_viewed: bool,
    viewed_writes: projects::OrderedWrites,
    _save_viewed: Option<Task<()>>,
    /// Notifies as the soonest snooze ends ([`Self::schedule_wake`]).
    _wake_timer: Option<Task<()>>,
    last_read: repositories::LastRead,
    /// Moves this app makes that the thread's server doesn't know of ([`LocalMove`]).
    local_moves: HashMap<ThreadId, LocalMove>,
    clock: ClockDifference,
}

/// A move of a thread to another machine as this app has it, before the thread's own server
/// hears of it: while its project is cloned there, or as it ends over that.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LocalMove {
    Going,
    Failed,
}

impl EventEmitter<ProjectStoreEvent> for ProjectStore {}

impl Deref for ProjectStore {
    type Target = projects::ProjectStore;

    fn deref(&self) -> &Self::Target {
        &self.store
    }
}

impl ProjectStore {
    pub(crate) fn new(machine: MachineId, client: WeakEntity<ServerClient>) -> Self {
        let viewed_path = viewed::viewed_path(machine);
        let viewed = viewed_path
            .as_deref()
            .map(|path| crate::storage::load_state(path).state)
            .unwrap_or_default();
        Self {
            machine,
            client,
            store: projects::ProjectStore::from_snapshot(ProjectsSnapshot::default()),
            has_snapshot: false,
            viewed,
            viewed_path,
            shares_viewed: crate::storage::IS_SHARED,
            viewed_writes: projects::OrderedWrites::default(),
            _save_viewed: None,
            _wake_timer: None,
            last_read: Default::default(),
            local_moves: HashMap::default(),
            clock: ClockDifference::default(),
        }
    }

    pub fn machine(&self) -> MachineId {
        self.machine
    }

    pub(crate) fn set_clock(&mut self, clock: ClockDifference) {
        self.clock = clock;
    }

    /// What the machine's clock says now, which timed what runs there.
    pub(crate) fn now_there(&self) -> SystemTime {
        self.clock.there(crate::clock::now())
    }

    /// How long something on the machine has run that started at `since` by its clock.
    pub(crate) fn running_for(&self, since: SystemTime) -> std::time::Duration {
        self.now_there().duration_since(since).unwrap_or_default()
    }

    pub fn revision(&self) -> u64 {
        self.store.revision()
    }

    /// Whether the server's projects and threads have arrived, so an empty list means none.
    pub fn has_snapshot(&self) -> bool {
        self.has_snapshot
    }

    /// A thread's status counts its subthreads': it's where their requests are answered, and
    /// it works while they do, unless it waits itself: a workflow's agents are subthreads, and
    /// the thread that waits for them says so, as its conversation does.
    pub fn thread_status(&self, id: ThreadId) -> Option<ThreadStatus> {
        let thread = self.store.thread(id)?;
        if thread.is_moving() {
            return Some(ThreadStatus::Moving);
        }
        // What happened to it since, it says on the other machine.
        if thread.has_moved() {
            return None;
        }
        let local_move = self.local_moves.get(&id);
        if local_move == Some(&LocalMove::Going) {
            return Some(ThreadStatus::Moving);
        }
        if self.store.is_thread_or_subthread_blocked(id) {
            return Some(ThreadStatus::PendingApproval);
        }
        if self.store.is_thread_or_subthread_awaiting_input(id) {
            return Some(ThreadStatus::AwaitingInput);
        }
        let finished = thread
            .completed_at
            .filter(|completed_at| self.is_completion_unseen(id, *completed_at))
            .map(|_| ThreadStatus::finished(thread));
        // A failure, or a turn that stopped at a block, comes before the work it left.
        let waits = self.store.is_thread_waiting(id)
            && !self.store.is_thread_working(id)
            && thread.failure.is_none()
            && local_move != Some(&LocalMove::Failed)
            && finished != Some(ThreadStatus::AwaitingInput);
        if waits {
            return Some(ThreadStatus::Waiting);
        }
        if self.has_turn_running(id) {
            return Some(ThreadStatus::Working);
        }
        // Over the background work a failed turn left: that ends by itself, and this doesn't.
        if let Some(failure) = thread.failure {
            return Some(ThreadStatus::Failed(failure));
        }
        if local_move == Some(&LocalMove::Failed) {
            return Some(ThreadStatus::Failed(TurnFailure::CouldNotMove));
        }
        finished
    }

    /// Since when the thread has worked, while it shows as Working: its own turn's start, or
    /// while only subthreads of it work, that of the one at it longest.
    pub fn working_since(&self, id: ThreadId) -> Option<SystemTime> {
        if self.thread_status(id) != Some(ThreadStatus::Working) {
            return None;
        }
        self.store.working_since(id).or_else(|| {
            self.store
                .thread_and_subthreads(id)
                .into_iter()
                .filter_map(|id| self.store.working_since(id))
                .min()
        })
    }

    /// Whether a turn runs in the thread or a subthread of it.
    fn has_turn_running(&self, id: ThreadId) -> bool {
        self.store
            .thread_and_subthreads(id)
            .into_iter()
            .any(|id| self.store.is_thread_working(id))
    }

    /// Whether the thread shows as Working, or as Waiting while subthreads of it work.
    pub fn is_at_work(&self, id: ThreadId) -> bool {
        match self.thread_status(id) {
            Some(ThreadStatus::Working) => true,
            Some(ThreadStatus::Waiting) => self.has_turn_running(id),
            _ => false,
        }
    }

    /// Shows a move the thread's server doesn't know of, or that there's none any more.
    pub(crate) fn set_local_move(
        &mut self,
        id: ThreadId,
        local_move: Option<LocalMove>,
        cx: &mut Context<Self>,
    ) {
        let before = match local_move {
            Some(local_move) => self.local_moves.insert(id, local_move),
            None => self.local_moves.remove(&id),
        };
        if before == local_move {
            return;
        }
        if local_move == Some(LocalMove::Failed) {
            cx.emit(ProjectStoreEvent::NeedsAttention(
                id,
                ThreadStatus::Failed(TurnFailure::CouldNotMove),
            ));
        }
        cx.notify();
    }

    /// Who an agent-started thread or agent-sent message came from, to follow "Started by" or
    /// "Sent by".
    pub fn describe_creator(&self, creator: ThreadCreator) -> String {
        match creator {
            ThreadCreator::Thread(id) => match self.store.thread(id) {
                Some(thread) => format!("the agent in “{}”", thread.title),
                None => "an agent in a deleted thread".to_string(),
            },
            ThreadCreator::Command => "the agentZ CLI".to_string(),
            ThreadCreator::App(app) => match self.store.connected_app(app) {
                Some(name) => format!("{name}, a connected app"),
                None => "a connected app".to_string(),
            },
            ThreadCreator::Server => "agentZ's server".to_string(),
        }
    }

    /// The most pressing status among the project's threads that aren't archived.
    pub fn project_status(&self, id: ProjectId) -> Option<ThreadStatus> {
        self.store
            .threads()
            .iter()
            .filter(|thread| {
                thread.project_id == id && thread.archived_at.is_none() && thread.task.is_none()
            })
            .filter_map(|thread| self.thread_status(thread.id))
            .max()
    }

    fn send(&self, request: Request, cx: &App) {
        if let Some(client) = self.client.upgrade() {
            client.read(cx).send(request, cx);
        }
    }

    /// Sends a change this copy shows already.
    fn send_change(&self, request: Request, cx: &mut App) {
        if let Some(client) = self.client.upgrade() {
            ServerClient::send_change(&client, request, cx);
        }
    }

    /// Whether the machine is there to take a change. One made here while it isn't would look
    /// done, and be undone as the machine came back.
    pub fn takes_changes(&self, cx: &App) -> bool {
        self.client
            .upgrade()
            .is_some_and(|client| client.read(cx).is_online())
    }

    /// [`Self::takes_changes`], which tells the user when it doesn't.
    pub fn take_change(&self, cx: &mut Context<Self>) -> bool {
        let takes = self.takes_changes(cx);
        if !takes {
            cx.emit(ProjectStoreEvent::Refused);
        }
        takes
    }

    fn server_request(&self, request: Request, cx: &App) -> BoxFuture<'static, Result<Response>> {
        match self.client.upgrade() {
            Some(client) => client.read(cx).request(request),
            None => futures::future::ready(Err(anyhow!("the machine was removed"))).boxed(),
        }
    }

    pub fn toggle_archived_expanded(&mut self, cx: &mut Context<Self>) {
        self.store.toggle_archived_expanded();
        cx.notify();
        self.send_change(Request::ToggleArchivedExpanded, cx)
    }

    pub fn toggle_workspaces_expanded(&mut self, cx: &mut Context<Self>) {
        self.store.toggle_workspaces_expanded();
        cx.notify();
        self.send_change(Request::ToggleWorkspacesExpanded, cx)
    }

    /// Makes a Workspaces thread one of the project its folder is in, adding the folder as a
    /// project when it's in none.
    pub fn move_to_agents(&mut self, id: ThreadId, cx: &mut Context<Self>) -> Task<Result<()>> {
        self.request(Request::MoveToAgents(id), ok_response, cx)
    }

    /// The limit notice's Continue at <reset>, or with `on: false` its cancel.
    pub fn continue_at_reset(
        &mut self,
        id: ThreadId,
        on: bool,
        cx: &mut Context<Self>,
    ) -> Task<Result<()>> {
        self.request(
            Request::ContinueAtReset { thread_id: id, on },
            ok_response,
            cx,
        )
    }

    pub fn set_thread_order(&mut self, order: ThreadOrder, cx: &mut Context<Self>) {
        if !self.take_change(cx) {
            return;
        }
        self.store.set_thread_order(order);
        cx.notify();
        self.send_change(Request::SetThreadOrder(order), cx)
    }

    /// Resolves once the project is in this copy.
    pub fn add_project(
        &mut self,
        path: PathBuf,
        cx: &mut Context<Self>,
    ) -> Task<Result<ProjectId>> {
        self.request(
            Request::AddProject { path },
            |response| match response {
                Response::ProjectAdded(project_id) => Some(project_id),
                _ => None,
            },
            cx,
        )
    }

    pub fn set_project_name(&mut self, id: ProjectId, name: &str, cx: &mut Context<Self>) {
        self.send(
            Request::SetProjectName {
                project_id: id,
                name: name.to_string(),
            },
            cx,
        )
    }

    pub fn set_project_icon(
        &mut self,
        id: ProjectId,
        icon: Option<ProjectIcon>,
        cx: &mut Context<Self>,
    ) {
        self.send(
            Request::SetProjectIcon {
                project_id: id,
                icon,
            },
            cx,
        )
    }

    pub fn remove_project(&mut self, id: ProjectId, cx: &mut Context<Self>) {
        self.send(Request::RemoveProject(id), cx)
    }

    /// "Give every agent this project's skills" (design/skills-sharing topic 3 B).
    pub fn set_project_skills(&mut self, id: ProjectId, on: bool, cx: &mut Context<Self>) {
        self.send(Request::SetProjectSkills { project_id: id, on }, cx)
    }

    /// `name` is (not) told off in the project's threads (topic 13 B).
    pub fn set_project_skill_kept_off(
        &mut self,
        id: ProjectId,
        name: String,
        off: bool,
        cx: &mut Context<Self>,
    ) {
        self.send(
            Request::SetProjectSkillKeptOff {
                project_id: id,
                name,
                off,
            },
            cx,
        )
    }

    /// The skills the project's checkout keeps, as its page's Skills section lists them.
    /// Asked fresh each time it's shown: a checkout's folders change with its work.
    pub fn project_skills(
        &mut self,
        id: ProjectId,
        cx: &mut Context<Self>,
    ) -> Task<Result<ProjectSkills>> {
        self.request(
            Request::ProjectSkills(id),
            |response| match response {
                Response::ProjectSkills(skills) => Some(skills),
                _ => None,
            },
            cx,
        )
    }

    /// Resolves once the thread is in this copy, after any new workspace is made. The server
    /// starts its agent right away, its first session with the model and effort in
    /// `config_options`.
    pub fn create_thread(
        &mut self,
        project_id: ProjectId,
        agent_id: AgentId,
        workspace: WorkspaceChoice,
        account: AccountChoice,
        config_options: projects::ConfigValueChoices,
        cx: &mut Context<Self>,
    ) -> Task<Result<ThreadId>> {
        self.request(
            Request::CreateThread {
                project_id,
                agent_id,
                workspace,
                account,
                config_options,
            },
            thread_response,
            cx,
        )
    }

    /// A new thread as the draft `thread` was, which its server removed.
    pub(crate) fn create_again(
        &mut self,
        thread: &Thread,
        account: AccountChoice,
        cx: &mut Context<Self>,
    ) -> Task<Result<ThreadId>> {
        let Some(agent_id) = thread.agent_id.clone().map(AgentId::new) else {
            return Task::ready(Err(anyhow!("the thread had no agent")));
        };
        let workspace = workspace_choice(thread);
        match thread.starting_folder().filter(|_| thread.in_workspaces()) {
            Some(folder) => self.create_workspaces_thread(
                folder.clone(),
                agent_id,
                workspace,
                account,
                Vec::new(),
                cx,
            ),
            None => self.create_thread(
                thread.project_id,
                agent_id,
                workspace,
                account,
                Vec::new(),
                cx,
            ),
        }
    }

    /// A thread that runs a terminal instead of an agent. Resolves once the thread is in
    /// this copy.
    pub fn create_terminal_thread(
        &mut self,
        project_id: ProjectId,
        command: TerminalCommand,
        workspace: WorkspaceChoice,
        cx: &mut Context<Self>,
    ) -> Task<Result<ThreadId>> {
        self.request(
            Request::CreateTerminalThread {
                project_id,
                command,
                workspace,
            },
            thread_response,
            cx,
        )
    }

    /// A thread in no project, working in `folder` or in a new worktree or pasture of its
    /// repository, with the model and effort its first session starts with. Resolves once it's
    /// in this copy.
    pub fn create_workspaces_thread(
        &mut self,
        folder: PathBuf,
        agent_id: AgentId,
        workspace: WorkspaceChoice,
        account: AccountChoice,
        config_options: projects::ConfigValueChoices,
        cx: &mut Context<Self>,
    ) -> Task<Result<ThreadId>> {
        self.request(
            Request::CreateWorkspacesThread {
                folder,
                agent_id,
                workspace,
                account,
                config_options,
            },
            thread_response,
            cx,
        )
    }

    /// The thread goes on with `agent_id` on `account` and the model and effort picked for
    /// it. Between turns it switches now; during one they wait for its end with it. The next
    /// message brings what they haven't seen of the thread.
    pub fn switch_agent_with_options(
        &mut self,
        thread_id: ThreadId,
        agent_id: AgentId,
        account: AccountChoice,
        config_options: projects::ConfigValueChoices,
        cx: &mut Context<Self>,
    ) -> Task<Result<()>> {
        self.request(
            Request::SwitchAgent {
                thread_id,
                agent_id,
                account,
                config_options,
            },
            ok_response,
            cx,
        )
    }

    /// Fork from This Response: a thread that begins with the conversation up to the end of
    /// the turn of the reply at `entry`.
    pub fn fork_thread(
        &mut self,
        thread_id: ThreadId,
        entry: usize,
        cx: &mut Context<Self>,
    ) -> Task<Result<ThreadId>> {
        self.request(
            Request::ForkThread { thread_id, entry },
            thread_response,
            cx,
        )
    }

    /// Edit from Here: the user's message at `entry` and the conversation after it give way
    /// to `prompt`, sent to a new session of the thread's agent, with the files put back first
    /// if asked ([`Request::EditMessage`]).
    pub fn edit_message(
        &mut self,
        thread_id: ThreadId,
        entry: usize,
        prompt: Vec<agentz_protocol::PromptPart>,
        put_files_back: bool,
        cx: &mut Context<Self>,
    ) -> Task<Result<()>> {
        self.sending_message(thread_id, cx);
        self.request(
            Request::EditMessage {
                thread_id,
                entry,
                prompt,
                put_files_back,
            },
            ok_response,
            cx,
        )
    }

    /// The files changed since the user's message at `entry`, which an edit of it can put
    /// back ([`Request::ChangesSinceMessage`]).
    pub fn changes_since_message(
        &mut self,
        thread_id: ThreadId,
        entry: usize,
        cx: &mut Context<Self>,
    ) -> Task<Result<Vec<String>>> {
        self.request(
            Request::ChangesSinceMessage { thread_id, entry },
            |response| match response {
                Response::ChangedFiles(files) => Some(files),
                _ => None,
            },
            cx,
        )
    }

    /// What the edit made at `made_at` replaced ([`Request::ReplacedEntries`]).
    pub fn replaced_entries(
        &mut self,
        thread_id: ThreadId,
        made_at: SystemTime,
        cx: &mut Context<Self>,
    ) -> Task<Result<Vec<agentz_protocol::thread::Entry>>> {
        self.request(
            Request::ReplacedEntries { thread_id, made_at },
            |response| match response {
                Response::Entries(entries) => Some(entries),
                _ => None,
            },
            cx,
        )
    }

    /// Merges a fork back into the thread it was forked from, for that thread's next message.
    pub fn merge_back(&mut self, thread_id: ThreadId, cx: &mut Context<Self>) -> Task<Result<()>> {
        self.request(Request::MergeBack(thread_id), ok_response, cx)
    }

    /// The conversations the agent keeps on this machine for the account (`None` being the
    /// External one), each with the project it would be imported into. The server starts the
    /// agent only to ask.
    pub fn list_agent_sessions(
        &self,
        agent_id: AgentId,
        account: Option<AccountId>,
        cx: &App,
    ) -> Task<Result<AgentSessions>> {
        self.request(
            Request::ListAgentSessions { agent_id, account },
            |response| match response {
                Response::AgentSessions(sessions) => Some(sessions),
                _ => None,
            },
            cx,
        )
    }

    /// Adds an archived thread on the account for each session that has none yet. Resolves
    /// once they're in this copy.
    pub fn import_agent_sessions(
        &self,
        agent_id: AgentId,
        account: Option<AccountId>,
        sessions: Vec<AgentSession>,
        cx: &App,
    ) -> Task<Result<Vec<ThreadId>>> {
        self.request(
            Request::ImportAgentSessions {
                agent_id,
                account,
                sessions,
                archived: true,
            },
            |response| match response {
                Response::ThreadsImported(threads) => Some(threads),
                _ => None,
            },
            cx,
        )
    }

    /// The project's branches and whether pastures can be made, for New Thread.
    pub fn project_git(&self, project_id: ProjectId, cx: &App) -> Task<Result<ProjectGit>> {
        self.request(
            Request::ProjectGit(project_id),
            |response| match response {
                Response::ProjectGit(git) => Some(git),
                _ => None,
            },
            cx,
        )
    }

    /// The repository `folder` is in, a project or not, with what `folder` has checked out.
    pub fn folder_git(&self, folder: PathBuf, cx: &App) -> Task<Result<ProjectGit>> {
        self.request(
            Request::FolderGit(folder),
            |response| match response {
                Response::ProjectGit(git) => Some(git),
                _ => None,
            },
            cx,
        )
    }

    /// `git fetch origin` in the repository `folder` is in, then its branches.
    pub fn fetch_origin(&self, folder: PathBuf, cx: &App) -> Task<Result<ProjectGit>> {
        self.request(
            Request::FetchOrigin(folder),
            |response| match response {
                Response::ProjectGit(git) => Some(git),
                _ => None,
            },
            cx,
        )
    }

    /// Where a draft will work: a new worktree or pasture made as its first message is sent,
    /// or (`None`) the folder it's in. Shows at once, as the server will have it.
    pub fn plan_workspace(
        &mut self,
        thread_id: ThreadId,
        plan: Option<PlannedWorkspace>,
        cx: &mut Context<Self>,
    ) -> Task<Result<()>> {
        self.store.set_planned_workspace(thread_id, plan.clone());
        cx.notify();
        self.request(Request::PlanWorkspace { thread_id, plan }, ok_response, cx)
    }

    /// Removes a worktree or pasture; without `force`, work it would lose is reported first.
    pub fn remove_workspace(
        &self,
        path: PathBuf,
        force: bool,
        cx: &App,
    ) -> Task<Result<WorkspaceRemoval>> {
        self.request(
            Request::RemoveWorkspace { path, force },
            |response| match response {
                Response::WorkspaceRemoval(removal) => Some(removal),
                _ => None,
            },
            cx,
        )
    }

    /// Rebases a pasture onto the branch it started from, and says how it went.
    pub fn sync_workspace(
        &self,
        project_id: ProjectId,
        path: PathBuf,
        cx: &App,
    ) -> Task<Result<String>> {
        self.request(
            Request::SyncWorkspace {
                project_id,
                path,
                branch: None,
                merge: false,
            },
            message_response,
            cx,
        )
    }

    /// Creates the pasture's branch in the project's checkout, and says how it went.
    pub fn bring_back_workspace(
        &self,
        project_id: ProjectId,
        path: PathBuf,
        cx: &App,
    ) -> Task<Result<String>> {
        self.request(
            Request::BringBackWorkspace {
                project_id,
                path,
                branch: None,
            },
            message_response,
            cx,
        )
    }

    fn request<T: Send + 'static>(
        &self,
        request: Request,
        answer: fn(Response) -> Option<T>,
        cx: &App,
    ) -> Task<Result<T>> {
        let response = self.server_request(request, cx);
        cx.background_spawn(async move {
            let response = response.await?;
            let description = format!("{response:?}");
            answer(response).ok_or_else(|| anyhow!("unexpected response: {description}"))
        })
    }

    // Archiving, pinning and arranging show at once, as the server will have them, so a
    // dropped card stays where it was let go until the server's snapshot replaces this copy.
    // Without the machine they're refused.

    pub fn archive_thread(&mut self, id: ThreadId, cx: &mut Context<Self>) {
        if !self.take_change(cx) {
            return;
        }
        let placement = self.placement(id);
        self.store.archive_thread(id);
        cx.notify();
        self.send_change(Request::ArchiveThread(id), cx);
        cx.emit(ProjectStoreEvent::Archiving(id));
        cx.emit(ProjectStoreEvent::Undoable(
            id,
            ThreadUndo::Archived(placement),
        ));
    }

    pub fn unarchive_thread(&mut self, id: ThreadId, cx: &mut Context<Self>) {
        if !self.take_change(cx) {
            return;
        }
        self.store.unarchive_thread(id);
        cx.notify();
        self.send_change(Request::UnarchiveThread(id), cx)
    }

    pub fn pin_thread(&mut self, id: ThreadId, order_key: Option<String>, cx: &mut Context<Self>) {
        if !self.take_change(cx) {
            return;
        }
        self.store.pin_thread(id, order_key.clone()).log_err();
        cx.notify();
        self.send_change(
            Request::PinThread {
                thread_id: id,
                order_key,
            },
            cx,
        )
    }

    pub fn unpin_thread(&mut self, id: ThreadId, cx: &mut Context<Self>) {
        if !self.take_change(cx) {
            return;
        }
        let placement = self.placement(id);
        self.store.unpin_thread(id);
        cx.notify();
        self.send_change(Request::UnpinThread(id), cx);
        if placement.pinned.is_some() {
            cx.emit(ProjectStoreEvent::Undoable(
                id,
                ThreadUndo::Unpinned(placement),
            ));
        }
    }

    fn placement(&self, id: ThreadId) -> ThreadPlacement {
        let Some(thread) = self.store.thread(id) else {
            return ThreadPlacement::default();
        };
        ThreadPlacement {
            pinned: thread
                .pinned_at
                .is_some()
                .then(|| thread.pin_order_key.clone()),
            active_order_key: thread.active_order_key.clone(),
            snoozed_until: thread
                .snoozed_until
                .filter(|_| self.store.is_thread_snoozed(id, crate::clock::now())),
        }
    }

    /// Undo of an archive or an unpin: the thread back where it was, as t3code's undo plan
    /// restores it, its place among the unpinned first, which the server refuses for a pinned
    /// one, then its pin, then its snooze, which pinning ends.
    pub fn restore_placement(
        &mut self,
        id: ThreadId,
        placement: &ThreadPlacement,
        cx: &mut Context<Self>,
    ) {
        if self
            .store
            .thread(id)
            .is_some_and(|thread| thread.archived_at.is_some())
        {
            self.unarchive_thread(id, cx);
        }
        if let Some(key) = &placement.active_order_key {
            self.reorder_threads(ThreadSection::Active, vec![(id, key.clone())], cx);
        }
        if let Some(key) = &placement.pinned {
            self.pin_thread(id, key.clone(), cx);
        }
        if let Some(until) = placement
            .snoozed_until
            .filter(|until| *until > crate::clock::now())
        {
            self.snooze_without_undo(id, until, cx).log_err();
        }
    }

    pub fn reorder_threads(
        &mut self,
        section: ThreadSection,
        keys: Vec<(ThreadId, String)>,
        cx: &mut Context<Self>,
    ) {
        if keys.is_empty() || !self.take_change(cx) {
            return;
        }
        self.store.set_order_keys(section, keys.clone()).log_err();
        cx.notify();
        self.send_change(Request::ReorderThreads { section, keys }, cx)
    }

    /// The worktree or pasture that deleting the thread removes too, by its machine's cleanup
    /// rule (design/archive-cleanup), unless it has changes or another thread uses it.
    pub fn workspace_removed_on_delete(&self, id: ThreadId, cx: &App) -> Option<WorkspaceKind> {
        let client = self.client.upgrade()?;
        if !client.read(cx).storage().cleanup.rules.deleted {
            return None;
        }
        self.thread_and_subthreads(id)
            .into_iter()
            .find_map(|thread_id| self.thread_workspace(thread_id))
            .map(|workspace| workspace.kind)
    }

    /// Gone at once, as archiving is: a draft made again with another account or agent is
    /// deleted right after, and its row would otherwise flash above the cards until the server
    /// answers.
    pub fn delete_thread(&mut self, id: ThreadId, cx: &mut Context<Self>) {
        if !self.take_change(cx) {
            return;
        }
        self.store.delete_thread(id);
        // Before its views see that it's gone, which would make a draft again (`rescue_draft`).
        cx.emit(ProjectStoreEvent::Deleting(id));
        cx.notify();
        self.send_change(Request::DeleteThread(id), cx)
    }

    /// Discards what's typed in the thread, on its machine and in its composer here; the machine
    /// removes a draft left with nothing.
    pub fn discard_draft(&mut self, id: ThreadId, cx: &mut Context<Self>) {
        if !self.take_change(cx) {
            return;
        }
        self.set_unsent_text(id, None, Vec::new(), cx);
        cx.emit(ProjectStoreEvent::DraftDiscarded(id));
    }

    /// Keeps what's typed in the thread's composer, and the mentions in it, on its machine. Only reads the app, so a closing view can still save.
    pub fn set_unsent_text(
        &self,
        id: ThreadId,
        text: Option<String>,
        mentions: Vec<UnsentMention>,
        cx: &App,
    ) {
        self.send(
            Request::SetUnsentText {
                thread_id: id,
                text,
                mentions,
            },
            cx,
        )
    }

    /// [`Self::set_unsent_text`], for a composer that keeps the text until it's saved.
    pub fn save_unsent_text(
        &self,
        thread_id: ThreadId,
        text: Option<String>,
        mentions: Vec<UnsentMention>,
        cx: &App,
    ) -> Task<Result<()>> {
        self.request(
            Request::SetUnsentText {
                thread_id,
                text,
                mentions,
            },
            |response| matches!(response, Response::Ok).then_some(()),
            cx,
        )
    }

    /// Renames the thread, at once here too. An empty title goes back to the automatic one.
    pub fn set_custom_title(&mut self, id: ThreadId, title: String, cx: &mut Context<Self>) {
        if !self.take_change(cx) {
            return;
        }
        self.store.set_custom_title(id, title.clone());
        cx.notify();
        self.send_change(
            Request::RenameThread {
                thread_id: id,
                title,
            },
            cx,
        )
    }
}

/// Where the thread works now, as a choice for a thread made in its place. A Workspaces
/// thread's checkout is the folder it was started in.
pub(crate) fn workspace_choice(thread: &Thread) -> WorkspaceChoice {
    if let Some(plan) = &thread.planned_workspace {
        return WorkspaceChoice::New {
            kind: plan.kind,
            base: plan.base.clone(),
            branch: plan.branch.clone(),
        };
    }
    match &thread.workspace {
        Some(_) if thread.in_workspaces() && thread.started_in.is_none() => {
            WorkspaceChoice::Checkout
        }
        Some(path) => WorkspaceChoice::Existing(path.clone()),
        None => WorkspaceChoice::Checkout,
    }
}

fn ok_response(response: Response) -> Option<()> {
    matches!(response, Response::Ok).then_some(())
}

fn thread_response(response: Response) -> Option<ThreadId> {
    match response {
        Response::ThreadCreated(thread_id) => Some(thread_id),
        _ => None,
    }
}

fn message_response(response: Response) -> Option<String> {
    match response {
        Response::Message(message) => Some(message),
        _ => None,
    }
}

#[cfg(test)]
mod tests;
