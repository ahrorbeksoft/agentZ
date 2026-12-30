//! What a client can ask the server: every [`Request`], and the agent settings change one
//! carries. Apart because the enum alone is most of the protocol.

use std::collections::BTreeMap;
use std::path::PathBuf;

use agent_client_protocol::v1::schema as acp;
use projects::{
    PlannedWorkspace, ProjectIcon, ProjectId, ThreadOrder, ThreadSection, UnsentMention,
};
use serde::{Deserialize, Serialize};

use crate::accounts::{AccountChange, AccountChoice, AccountId, AgentAccount, SettingsSource};
use crate::agents::{AgentId, AgentSession, AgentSettings, CustomAgentChange, IconId};
use crate::artifacts::{ArtifactId, ArtifactReply, ArtifactRequest, DesignSettings, PageTheme};
use crate::attachments::AttachmentId;
use crate::diff::DiffScope;
use crate::instructions;
use crate::mcp_servers::McpServer;
use crate::mcp_sign_in::McpSignInRequest;
use crate::message_search::MessageSearch;
use crate::skills::{RepoRequest, SkillFile};
use crate::storage::{CleanupRules, StorageCache};
use crate::terminal::{TerminalCommand, TerminalInput, TerminalKey};
use crate::usage_stats::{ModelPrice, UsageStatsQuery};
use crate::workspace::WorkspaceChoice;
use crate::{
    ConnectionId, MachineKind, Peers, PromptPart, ThreadId, ToolCaller, ToolResult, accounts,
    agents, models, title_generation,
};
// Only the docs link to these.
#[cfg(doc)]
use crate::{Event, Response, editors, storage::Storage, thread};

/// Whose files a request is about.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FilesOf {
    /// The folder it works in.
    Thread(ThreadId),
    Folder(PathBuf),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Request {
    /// Projects, threads, the registry, agent settings, accounts, skills and MCP servers: a
    /// [`Response::Session`] snapshot, then [`Event::Projects`], [`Event::Registry`],
    /// [`Event::AgentSettings`], [`Event::Accounts`], [`Event::Skills`] and
    /// [`Event::McpServers`].
    SubscribeSession,
    /// As [`Request::SubscribeSession`], from a client that has a copy of the registry from
    /// before, by its [`crate::agents::RegistrySnapshot::content_hash`]: the snapshot leaves
    /// the registry out while it's the same (tens of kilobytes).
    ///
    /// With `projects`, the revision of its copy of the projects from before
    /// ([`crate::SessionSnapshot::projects_revision`]): the snapshot then brings only the
    /// threads that changed since, when the server still knows which.
    ResubscribeSession {
        registry_hash: Option<u64>,
        projects: Option<crate::ProjectsRevision>,
    },
    /// One connection's conversation: a [`Response::Thread`] window of its newest entries
    /// ([`thread::ThreadWindow`]), then [`Event::Thread`]s. Subscribing to a thread starts its
    /// agent if it isn't running; one whose transcript is still being read answers once it's
    /// in, so the window has the conversation.
    SubscribeThread(ConnectionId),
    /// As [`Request::SubscribeThread`], from a client holding a copy of the thread from before:
    /// the server's `copy` ([`thread::ThreadWindow::copy`]) at `revision`
    /// ([`thread::ThreadUpdate::revision`]). While the server still keeps that copy (for a
    /// while after the client unsubscribed or its connection dropped), it answers
    /// [`Response::ThreadResumed`] after the updates that bring the copy up to date;
    /// otherwise a window, as subscribing does.
    ResumeThread {
        connection: ConnectionId,
        copy: u64,
        revision: u64,
    },
    /// A subscribed connection's entries before `before`, a page of them, or from `from` when
    /// given, as previews: [`Response::ThreadEntries`].
    ThreadEntries {
        connection: ConnectionId,
        before: usize,
        from: Option<usize>,
    },
    /// What the user's messages before `before` say, and the replies to them, the start of
    /// each: [`Response::ThreadOutline`]. For the turn rail, once it's drawn: a phone's
    /// conversation has no room for one.
    ThreadOutline {
        connection: ConnectionId,
        before: usize,
    },
    /// The tool calls at these entries whole, whose bodies a window or a page left out
    /// ([`thread::ElidedBody`]): [`Response::ToolCallBodies`].
    ToolCallBodies {
        connection: ConnectionId,
        entries: Vec<usize>,
    },
    UnsubscribeThread(ConnectionId),
    /// The client keeps its subscription to the connection, and its copy of the conversation,
    /// but no longer shows it: the thread no longer counts as open there, so its agent stops
    /// once idle and an empty draft is removed, as after [`Request::UnsubscribeThread`].
    /// [`Event::Thread`]s still come, so the copy stays current.
    UnwatchThread(ConnectionId),
    /// The client shows the connection it unwatched again: its agent starts if it was
    /// stopped meanwhile, and what changed since the client's copy comes as an
    /// [`Event::Thread`], held while a restarted thread reads its transcript.
    WatchThread(ConnectionId),

    /// The folders matching a path being typed, as t3code's `filesystem.browse`: the folder's
    /// own entries after a trailing `/`, otherwise its siblings starting with the last segment.
    /// `~` is the server's home.
    BrowseDirectories {
        partial_path: String,
    },
    AddProject {
        path: PathBuf,
    },
    /// Clones the repository into `path`, a folder that isn't there yet, and adds it as a
    /// project: [`Response::ProjectAdded`], or git's words when it can't, as when it needs a
    /// login that machine doesn't have. Only the app may ask.
    CloneProject {
        url: String,
        path: PathBuf,
    },
    SetProjectName {
        project_id: ProjectId,
        name: String,
    },
    SetProjectIcon {
        project_id: ProjectId,
        icon: Option<ProjectIcon>,
    },
    RemoveProject(ProjectId),
    SetThreadOrder(ThreadOrder),
    ToggleArchivedExpanded,
    ToggleWorkspacesExpanded,

    /// Answered with [`Response::ThreadCreated`], once its workspace is ready.
    CreateThread {
        project_id: ProjectId,
        agent_id: AgentId,
        #[serde(default)]
        workspace: WorkspaceChoice,
        #[serde(default)]
        account: AccountChoice,
        /// The model and effort picked for its first session.
        config_options: projects::ConfigValueChoices,
    },
    /// A thread in no project ([`ProjectId::WORKSPACES`]), started from `folder`, any
    /// folder: a draft of one with another agent or checkout. [`WorkspaceChoice::Checkout`] works in `folder` itself; a new worktree or pasture
    /// is made from the repository `folder` is in, and an existing one is any folder.
    /// [`Response::ThreadCreated`], once that's made.
    CreateWorkspacesThread {
        folder: PathBuf,
        agent_id: AgentId,
        #[serde(default)]
        workspace: WorkspaceChoice,
        #[serde(default)]
        account: AccountChoice,
        /// The model and effort picked for its first session.
        config_options: projects::ConfigValueChoices,
    },
    /// Makes a Workspaces thread one of the project its folder is in, adding the folder as a
    /// project when it's in none (the user agreed first).
    MoveToAgents(ThreadId),
    /// A thread that runs a terminal instead of an agent: [`Response::ThreadCreated`].
    CreateTerminalThread {
        project_id: ProjectId,
        command: TerminalCommand,
        #[serde(default)]
        workspace: WorkspaceChoice,
    },
    /// Starts another drawer terminal in the thread's folder, the first if it has none:
    /// [`Response::TerminalStarted`]. The server numbers it, so devices starting one at once
    /// don't get the same.
    StartTerminal(ThreadId),
    /// A terminal's screen: a full [`Response::TerminalFrame`], then [`Event::TerminalFrame`]s
    /// while it changes. A thread's terminal or drawer starts if it isn't running.
    SubscribeTerminal(TerminalKey),
    UnsubscribeTerminal(TerminalKey),
    /// The machine's load ([`Event::MachineLoad`]), every few seconds until unsubscribed, the
    /// last one at once if there's one. Read only while some client subscribes.
    SubscribeMachineLoad,
    UnsubscribeMachineLoad,
    /// Whether this Mac's server, and so every command its terminals and agents run, has
    /// Screen Recording and Accessibility: [`Response::MacPermissions`]. With `ask`, it first
    /// asks macOS for that one, which adds it to System Settings' list for that permission.
    MacPermissions {
        #[serde(default)]
        ask: Option<crate::mac_permissions::MacPermission>,
    },
    /// Whether the client shows Settings › Storage for this machine: what agentZ keeps here is
    /// measured ([`Event::Storage`]) only while a client does, at once as one starts to.
    WatchStorage(bool),
    /// Settings › Sharing: the machine's network listener, pairing and devices.
    Network(crate::network::NetworkRequest),
    /// Syncing an account's login to the user's other machines.
    AccountSync(crate::account_sync::AccountSyncRequest),
    /// Moving a thread to another machine, only from the app
    /// ([`Response::MoveThread`](crate::Response)).
    MoveThread(crate::thread_move::MoveRequest),
    /// The web app's picture and Shared's skills, which it keeps on its first machine.
    BrowserFiles(crate::browser_files::BrowserFilesRequest),
    TerminalInput {
        terminal: TerminalKey,
        input: TerminalInput,
    },
    /// The selected text: [`Response::Message`], empty without a selection.
    TerminalSelectionText(TerminalKey),
    /// Where `query` appears, as plain text, in the screen and the history:
    /// [`Response::TerminalMatches`]. Lowercase queries ignore case, as alacritty's do.
    FindInTerminal {
        terminal: TerminalKey,
        query: String,
    },
    /// Starts the terminal's command again, after it exited or to replace it.
    RestartTerminal(TerminalKey),
    /// Ends the terminal's process and forgets it.
    CloseTerminal(TerminalKey),
    /// The project's branches and whether pastures work there: [`Response::ProjectGit`].
    ProjectGit(ProjectId),
    /// The repository a folder is in, a project or not: [`Response::ProjectGit`], with
    /// `branch` what the folder has checked out. An error outside git.
    FolderGit(PathBuf),
    /// `git fetch origin` in the repository `folder` is in, then its branches as
    /// [`Response::ProjectGit`], with `branch` what `folder` has checked out.
    FetchOrigin(PathBuf),
    /// Where a draft will work: a new worktree or pasture made as its first message is sent,
    /// or (`None`) the folder it's in. Only for a draft in its project's folder, or a
    /// Workspaces draft in the folder it was started in.
    PlanWorkspace {
        thread_id: ThreadId,
        plan: Option<PlannedWorkspace>,
    },
    /// Makes the thread's worktree or pasture again, from the step that failed
    /// ([`thread::ThreadState::workspace_setup`]).
    RetryWorkspaceSetup(ThreadId),
    /// Gives up on the thread's new worktree or pasture: its first message goes to the agent
    /// in the folder it's in.
    UseLocal(ThreadId),
    /// Deletes a project's worktree or pasture, or any linked worktree, from disk, keeping its
    /// branch: [`Response::WorkspaceRemoval`]. Refused while a running thread works there.
    RemoveWorkspace {
        path: PathBuf,
        /// Remove even with uncommitted changes or commits the project doesn't have.
        force: bool,
    },
    /// cow's `sync`: brings a pasture up to date with a branch of the project's checkout
    /// (the pasture's base by default), by rebase or merge. [`Response::Message`].
    SyncWorkspace {
        project_id: ProjectId,
        path: PathBuf,
        #[serde(default)]
        branch: Option<String>,
        #[serde(default)]
        merge: bool,
    },
    /// cow's `extract --branch`: makes the pasture's `HEAD` a branch of the project's checkout
    /// (the pasture's branch name by default). [`Response::Message`].
    BringBackWorkspace {
        project_id: ProjectId,
        path: PathBuf,
        #[serde(default)]
        branch: Option<String>,
    },
    /// The user's own title, which shows instead of the automatic one. An empty title shows
    /// the automatic one again.
    RenameThread {
        thread_id: ThreadId,
        title: String,
    },
    ArchiveThread(ThreadId),
    UnarchiveThread(ThreadId),
    /// [`projects::ProjectStore::pin_thread`]: at `order_key` among the pinned threads, or
    /// after the arranged ones.
    PinThread {
        thread_id: ThreadId,
        #[serde(default)]
        order_key: Option<String>,
    },
    UnpinThread(ThreadId),
    /// [`projects::ProjectStore::snooze_thread`]: the thread leaves the list until `until`.
    /// [`projects::indefinitely`] leaves it until the user wakes it.
    SnoozeThread {
        thread_id: ThreadId,
        until: std::time::SystemTime,
    },
    /// [`projects::ProjectStore::keep_snoozed`]: the user's messages leave the thread snoozed.
    /// A client sends it before a message, while its setting says so.
    KeepSnoozed(ThreadId),
    /// [`projects::ProjectStore::wake_thread`].
    WakeThread(ThreadId),
    /// The order keys a drag writes on this machine ([`projects::order_key::plan_reorder`]),
    /// all or none.
    ReorderThreads {
        section: ThreadSection,
        keys: Vec<(ThreadId, String)>,
    },
    DeleteThread(ThreadId),
    /// What's typed in the thread's composer and not sent ([`projects::Thread::unsent_text`]),
    /// and the mentions in it.
    SetUnsentText {
        thread_id: ThreadId,
        text: Option<String>,
        mentions: Vec<UnsentMention>,
    },
    /// The thread's changes from its checkpoints: [`Response::ThreadDiff`], or
    /// [`Response::ThreadDiffUnchanged`] when they're still those of the version `known`
    /// ([`crate::diff::ThreadDiff::version`]), which the client has.
    ThreadDiff {
        thread_id: ThreadId,
        scope: DiffScope,
        known: Option<u64>,
    },
    /// How many files and lines [`Request::ThreadDiff`] would show, without the patch, which
    /// may take megabytes: [`Response::ThreadChanges`].
    ThreadChanges {
        thread_id: ThreadId,
        scope: DiffScope,
    },
    /// What the thread changed in a file on its machine, for the lines marked where the file is
    /// shown: [`Response::FileChanges`].
    FileChanges {
        thread_id: ThreadId,
        path: PathBuf,
    },
    /// Puts the files the scope's changes touch back as they were before them: before the thread's
    /// latest turn, or before its first. The reverted checkpoints leave the active refs but stay with
    /// the pre-revert checkpoint for [`Request::UndoRevert`] until the thread's next turn.
    /// Answers with the new [`Response::ThreadDiff`].
    RestoreCheckpoint {
        thread_id: ThreadId,
        scope: DiffScope,
    },
    /// Takes back the last revert, whose pre-revert checkpoint the server keeps until the
    /// thread's next turn. Answers with the scope's new [`Response::ThreadDiff`]; or, without
    /// `discard_changes`, where files changed since the revert, which no checkpoint has, with
    /// those ([`Response::ChangedFiles`]) and nothing done.
    UndoRevert {
        thread_id: ThreadId,
        scope: DiffScope,
        discard_changes: bool,
    },
    /// The local branches in the thread's checkout, for t3code's branch selector:
    /// [`Response::Branches`].
    ListBranches {
        thread_id: ThreadId,
    },
    /// Checks out `branch` in the thread's checkout, or with `create` makes it from what's
    /// checked out and checks it out (`git checkout -b`). The thread's branch changes at once.
    SwitchBranch {
        thread_id: ThreadId,
        branch: String,
        create: bool,
    },
    /// Commits all of the thread's checkout's changes, untracked files included, with
    /// `message`, then with `push` pushes the branch (t3code's "Commit" and "Commit & push"):
    /// [`Response::GitCommitted`]. Fails when there's nothing to commit.
    GitCommit {
        thread_id: ThreadId,
        message: String,
        push: bool,
    },
    /// Pushes the thread's checkout's branch, publishing it to `origin` when it has no
    /// upstream yet: [`Response::GitPushed`]. The Commit block's Commit & Push sends it after
    /// its commit, so the push can be stopped ([`Request::StopGitPush`]).
    GitPush {
        thread_id: ThreadId,
    },
    /// Stops the thread's [`Request::GitPush`] that's running: git's push is ended, which
    /// answers it as stopped. A push the remote already took isn't undone.
    StopGitPush {
        thread_id: ThreadId,
    },

    /// Sends a message, or queues it while the agent works. `message_id` is the client's own
    /// id for it, so a message sent again after its answer was lost goes once
    /// ([`thread::MessageMark`]).
    Prompt {
        connection: ConnectionId,
        prompt: Vec<PromptPart>,
        #[serde(default)]
        message_id: Option<u64>,
    },
    Cancel(ConnectionId),
    /// Stops the thread's turn, as [`Request::Cancel`] does, and every subthread it delegated
    /// that hasn't ended.
    CancelWithSubthreads(ConnectionId),
    /// Adds a message to the thread's queue ([`thread::ThreadState::queued_messages`]), which
    /// the server keeps and sends one at a time whenever the agent is free, as Zed's queue does.
    QueueMessage {
        connection: ConnectionId,
        prompt: Vec<PromptPart>,
        /// As [`Request::Prompt`]'s.
        #[serde(default)]
        message_id: Option<u64>,
    },
    /// Takes a message out of the queue, unsent: to delete it.
    RemoveQueuedMessage {
        connection: ConnectionId,
        id: u64,
    },
    /// Replaces a queued message's prompt, keeping its place in the queue: an edit of it.
    UpdateQueuedMessage {
        connection: ConnectionId,
        id: u64,
        prompt: Vec<PromptPart>,
    },
    /// Zed's Steer: an agent that takes messages into its turn gets this one at once; for any
    /// other, it goes first and the turn ends once the agent's current step is done
    /// ([`thread::ThreadState::steering_queued`]). Steering the steering message again stops it.
    SteerQueuedMessage {
        connection: ConnectionId,
        id: u64,
    },
    /// Puts the message first and sends it as soon as possible, stopping the agent's turn.
    SendQueuedMessageNow {
        connection: ConnectionId,
        id: u64,
    },
    ClearQueue(ConnectionId),
    /// Keeps an image for the thread's messages: [`Response::Attachment`] with its id.
    AddAttachment {
        thread_id: ThreadId,
        mime_type: String,
        /// Its bytes, in base64.
        data: String,
    },
    /// Keeps another thread's image for this one's messages too, both on this machine, without
    /// the image going to the client and back: [`Response::Attachment`].
    CopyAttachment {
        thread_id: ThreadId,
        from: ThreadId,
        id: AttachmentId,
    },
    /// An image the thread's messages link to, or a thumbnail of it that fits a hover
    /// preview: [`Response::AttachmentData`].
    Attachment {
        thread_id: ThreadId,
        id: AttachmentId,
        thumbnail: bool,
    },
    /// An image file on the thread's machine that its agent's markdown names or a tool read,
    /// as t3code serves a message's media files, or a thumbnail of it as for an attachment:
    /// absolute, from `~`, or in the folder the thread works in: [`Response::AttachmentData`].
    ImageFile {
        thread_id: ThreadId,
        path: String,
        thumbnail: bool,
    },
    /// Keeps a file from the client's machine on the server's, for a thread whose agent can't
    /// reach the client's files (one on another machine): [`Response::UploadedFile`] with
    /// where it's kept.
    UploadFile {
        thread_id: ThreadId,
        name: String,
        /// Its bytes, in base64.
        data: String,
    },
    /// A file kept with [`Request::UploadFile`], by where that said, for the thread made in
    /// this one's place to keep too: [`Response::UploadedFileData`].
    ReadUploadedFile {
        thread_id: ThreadId,
        path: PathBuf,
    },
    /// The files and folders of the folder a thread works in, for its composer's @-mentions, or
    /// of any folder, for a file explorer: [`Response::Files`].
    ListFiles(FilesOf),
    /// Which of these files are there, by their absolute paths, for those a message names in
    /// backticks: [`Response::ExistingFiles`].
    ExistingFiles(Vec<PathBuf>),
    /// What git says changed in that folder, for its file explorer: [`Response::FileStatuses`],
    /// none outside git.
    FileStatuses(FilesOf),
    /// A thread's conversation as a mention of it sends it ([`thread::mentioned_thread`]), for
    /// a message on another machine, which gets it as [`PromptPart::Conversation`]:
    /// [`Response::Conversation`]. A thread whose agent isn't running starts to load it.
    MentionedThread(ThreadId),
    /// A thread's conversation as Markdown, in Zed's format ([`crate::thread::thread_markdown`]), for
    /// Copy as Markdown and Open as Markdown: [`Response::ThreadMarkdown`]. Read from its
    /// transcript when its agent isn't running, which this doesn't start.
    ThreadMarkdown(ThreadId),
    /// The icon file chosen for a project, or else the one the server found in its folder
    /// ([`projects::ProjectsSnapshot::favicons`]), for a client on another machine, which can't
    /// read it: [`Response::ProjectFavicon`].
    ProjectFavicon(ProjectId),
    /// The image files in a project's folder, to choose its icon from: [`Response::Files`],
    /// files only.
    ProjectImageFiles(ProjectId),
    RespondToPermission {
        connection: ConnectionId,
        tool_call_id: acp::ToolCallId,
        option_id: acp::PermissionOptionId,
    },
    /// Cancels a tool call the agent lets the client cancel
    /// ([`thread::ToolCall::can_cancel`]), without stopping the turn.
    CancelToolCall {
        connection: ConnectionId,
        tool_call_id: acp::ToolCallId,
    },
    SetConfigOption {
        connection: ConnectionId,
        config_id: acp::SessionConfigId,
        value: acp::SessionConfigOptionValue,
    },
    SetMode {
        connection: ConnectionId,
        mode_id: acp::SessionModeId,
    },
    ClearPlan(ConnectionId),
    Authenticate {
        connection: ConnectionId,
        method_id: acp::AuthMethodId,
        /// What the method takes from the user, such as an API key or a gateway, in the shape
        /// the agent reads from `authenticate`'s `_meta`.
        #[serde(default)]
        meta: Option<acp::Meta>,
    },
    /// Gives up on the `authenticate` in flight, restarting the agent: browser logins don't
    /// return until the user finishes.
    CancelAuthentication(ConnectionId),
    RespondToElicitation {
        connection: ConnectionId,
        elicitation: u64,
        action: acp::ElicitationAction,
    },
    /// Answers a secret card (`agentz_secret_request`, design/secrets): saves the values to their
    /// private files on the thread's server, or declines. Its errors are only the
    /// `SECRET_*` messages of [`crate::thread`], never what was typed.
    AnswerSecretRequest {
        connection: ConnectionId,
        request: u64,
        answer: crate::thread::SecretAnswer,
    },
    /// Saves a secret the user adds to a message (`design/upstream-features`, topic 5 A) to a
    /// private file of the thread, as a `agentz_secret_request` answer's, and answers
    /// [`Response::SecretFile`] with its path. Its only error is `SECRET_NOT_STORED`.
    SaveMessageSecret {
        connection: ConnectionId,
        value: crate::thread::SecretValue,
    },
    /// Deletes a saved secret's files at once (the row's Delete Now).
    DeleteSecretFiles {
        connection: ConnectionId,
        request: u64,
    },
    /// Hides an opened URL elicitation the agent never said was done. It was answered when
    /// opened, so the agent hears nothing.
    DismissElicitation {
        connection: ConnectionId,
        elicitation: u64,
    },
    /// The user's answer to a card the server raised on the thread
    /// ([`thread::SetupCard`]). The first answer wins.
    AnswerSetupCard {
        thread_id: ThreadId,
        id: u64,
        answer: crate::thread::SetupAnswer,
    },
    /// A login card's browser callback address the user pasted, which a web client can't
    /// reach itself: the server replays it against the loopback listener the agent's login
    /// opened, validating it against that login page's redirect target first. Only the app
    /// may send it, only while the card's login session waits.
    CompleteSetupLogin {
        thread_id: ThreadId,
        id: u64,
        address: String,
    },
    /// The app's answer to an [`Event::AppCall`]: only the client the call went to may send
    /// it.
    AppCallResult {
        call_id: u64,
        result: crate::ToolResult,
    },
    /// Runs a catalog tool the user already approved on the machine that asked
    /// ([`crate::setup::AppCall::Remote`]). Only the app may send it; it validates the
    /// schema and never relays on.
    RunApprovedTool {
        name: String,
        arguments: serde_json::Value,
    },
    /// What agents changed lately, newest last: [`Response::Activity`]. `since` asks only
    /// for entries after that id.
    Activity {
        since: Option<u64>,
    },
    /// Stops a local server a thread started ([`projects::LocalServer`]): its job, and its
    /// process if it doesn't end in a few seconds.
    StopLocalServer {
        pid: u32,
    },
    /// The user was told of the snapshot's [`crate::SessionSnapshot::unreadable_files`], which
    /// no other client then tells of again.
    UnreadableFilesSeen,
    /// Removes one of the agent's notices. The agent hears nothing, as in Zed.
    DismissNotice {
        connection: ConnectionId,
        notice: u64,
    },
    /// Runs one of the agent's terminal login methods in [`TerminalKey::Login`] on the server's
    /// machine, where the agent keeps its login. The agent restarts once the login exits
    /// successfully.
    TerminalLogin {
        connection: ConnectionId,
        method_id: acp::AuthMethodId,
    },
    /// Goes on without a conversation the next message would have brought: the
    /// [`thread::PendingHandoff`] made then.
    DropHandoff {
        connection: ConnectionId,
        made_at: std::time::SystemTime,
    },
    /// Forks the thread from the finished reply at `entry`: a thread with the same agent and
    /// account, in the same folder, that begins with the conversation up to the end of that
    /// reply's turn and brings it with its first message ([`thread::fork_handoff`]), as
    /// t3code's Fork from This Response. [`Response::ThreadCreated`].
    ForkThread {
        thread_id: ThreadId,
        entry: usize,
    },
    /// Edit from Here: the user's message at `entry` is replaced by `prompt`, and with it the
    /// conversation from there on, kept for its divider ([`thread::ThreadState::edits`]). ACP
    /// can't cut an agent's conversation, so the thread's agent goes on in a new session, on the
    /// same agent and account, whose first message, `prompt`, brings the conversation before
    /// it ([`thread::edit_handoff`]), as a fork's does. With `put_files_back`, the thread's
    /// files go back to the checkpoint taken as that message's turn started
    /// ([`Request::ChangesSinceMessage`]) before `prompt` is sent, which a turn running in its
    /// folder refuses. Not while the thread works, nor in a subthread or subchat.
    /// [`Response::Ok`] once it's sent.
    EditMessage {
        thread_id: ThreadId,
        entry: usize,
        prompt: Vec<PromptPart>,
        #[serde(default)]
        put_files_back: bool,
    },
    /// The files the thread's turns changed since the checkpoint taken as the turn of the user's
    /// message at `entry` started, which [`Request::EditMessage`] with `put_files_back` puts back:
    /// [`Response::ChangedFiles`], none when there's no such checkpoint or the thread's files
    /// can't be restored.
    ChangesSinceMessage {
        thread_id: ThreadId,
        entry: usize,
    },
    /// What the edit made at `made_at` replaced ([`thread::ReplacedPart`]):
    /// [`Response::Entries`].
    ReplacedEntries {
        thread_id: ThreadId,
        made_at: std::time::SystemTime,
    },
    /// Opens a subchat beside the thread, as t3code's side chat starts: a thread on the same
    /// agent and account, in the same folder, linked to it ([`projects::Thread::subchat`]), so
    /// it opens full screen under it as a subthread does. The thread's turn and folder go on
    /// undisturbed. Its first message brings the thread's conversation and what its agent has
    /// done since its last finished turn ([`thread::subchat_handoff`]), unless its agent forks
    /// the thread's session. With `prompt`, that message is sent at once; with `draft`, it's
    /// left unsent in its composer. [`Response::ThreadCreated`].
    ForkSubchat {
        thread_id: ThreadId,
        #[serde(default)]
        prompt: Option<String>,
        #[serde(default)]
        draft: Option<String>,
    },
    /// Which of [`editors::EDITORS`] are installed on the server's machine, by id:
    /// [`Response::Editors`].
    ListEditors,
    /// Opens a path in an editor installed on the server's machine ([`Request::ListEditors`]),
    /// at `line` where the editor takes one. The editor starts detached and the request is
    /// answered once it has.
    OpenInEditor {
        editor: String,
        path: PathBuf,
        #[serde(default)]
        line: Option<u32>,
    },
    /// Merges a fork back into the thread it was forked from: what happened in the fork since
    /// waits there for its next message ([`thread::merge_handoff`]).
    MergeBack(ThreadId),
    /// The thread goes on with another agent, or another account of its agent, between turns.
    /// An agent and account it was with before goes back to its session; otherwise a new
    /// session starts. Either way the next message brings what that session hasn't seen
    /// ([`thread::switch_handoff`]).
    SwitchAgent {
        thread_id: ThreadId,
        agent_id: AgentId,
        #[serde(default)]
        account: AccountChoice,
        /// The model and effort picked with it, for its first session with them.
        config_options: projects::ConfigValueChoices,
    },
    /// From the agent's own process, through agentZ's `xdg-open`: it tried to open a page in a
    /// browser. While it logs in, clients show it ([`thread::ThreadState::login_page`]); refused
    /// when the connection isn't logging in, or the page opens on the agent's machine. Dropped
    /// when its session opens with nobody asking it to log in, or it's a login session's.
    OpenLoginPage {
        connection: ConnectionId,
        url: String,
    },
    /// The address the browser ended on after a login's page ([`thread::ThreadState::login_page`]),
    /// pasted in the app where nothing on the user's computer listens for it: a machine reached
    /// over the network or the relay, or the web app. The server replays it against the
    /// loopback listener the agent's login opened on its own machine, once it checks out as
    /// that page's `redirect_uri`, as [`Request::CompleteSetupLogin`] does. Only the app may
    /// send it, only while the connection logs in.
    CompleteLoginPage {
        connection: ConnectionId,
        address: String,
    },
    Reauthenticate(ConnectionId),
    Logout(ConnectionId),
    RetrySession(ConnectionId),
    /// Sends the message that didn't get through ([`thread::ThreadState::failed_message`])
    /// again, once the agent is ready. One that failed for the lost conversation goes with it
    /// ([`thread::session_handoff`]): Resend with Context.
    RetryMessage(ConnectionId),
    Reload(ConnectionId),

    /// Starts an agent only to log in or out. Answered with [`Response::LoginSessionOpened`]. It
    /// closes with [`Request::CloseLoginSession`], or when the client disconnects.
    OpenLoginSession {
        agent_id: AgentId,
        /// The account it logs in or out. With `None` the session only says why the agent
        /// doesn't run: agentZ runs an agent only on accounts it keeps.
        account: Option<AccountId>,
    },
    CloseLoginSession(u64),

    RefreshRegistry {
        /// Only if the last refresh was over an hour ago.
        if_stale: bool,
    },
    InstallAgent(AgentId),
    UninstallAgent(AgentId),
    /// Adds a custom agent, run from a command rather than the registry, or changes one. The
    /// server starts it once, only to initialize it, to check that it runs and to learn what
    /// it calls itself (ACP's `agentInfo`): [`Response::CustomAgentSaved`].
    SaveCustomAgent(CustomAgentChange),
    RemoveCustomAgent(AgentId),
    /// The registry's icons by id, answered with [`Response::AgentIcons`], leaving out those
    /// this machine doesn't have.
    AgentIcons(Vec<IconId>),
    /// Changes the account's settings. Its Environment and defaults change Shared's
    /// ([`accounts::AgentAccounts::shared`]) while it uses them.
    UpdateAgentSettings {
        agent_id: AgentId,
        /// The account whose settings change, `None` for the agent's own: a custom agent's
        /// form keeps its environment there.
        #[serde(default)]
        account: Option<AccountId>,
        change: AgentSettingsChange,
    },
    /// Changes the Environment or defaults the agent's accounts share.
    UpdateSharedAccountSettings {
        agent_id: AgentId,
        change: AgentSettingsChange,
    },
    /// An account's "Use shared settings" on its Defaults or Environment tab: off, it gets a
    /// copy of Shared's to change; back on, its copy goes.
    UseSharedAccountSettings {
        agent_id: AgentId,
        /// `None` is refused.
        account: Option<AccountId>,
        section: accounts::SharedAccountSection,
        on: bool,
    },
    /// A new agentZ account for the agent, logged out until it logs in:
    /// [`Response::AccountAdded`]. Its settings are copied from the account for new threads
    /// ([`accounts::AgentAccounts::default_settings_source`]).
    AddAccount(AgentId),
    /// Copy settings from: puts another account's Environment, defaults and the agent's own
    /// settings files in place of the account's (none with [`SettingsSource::Nothing`]), but
    /// never its login. Defaults it doesn't offer are dropped once a session lists what it
    /// does.
    CopyAccountSettings {
        agent_id: AgentId,
        account: AccountId,
        from: SettingsSource,
    },
    /// Deletes an agentZ account and its folder: its login, sessions and history. Its threads
    /// stay, but can't continue.
    RemoveAccount {
        agent_id: AgentId,
        account: AccountId,
    },
    UpdateAccount {
        agent_id: AgentId,
        /// `None` is refused.
        account: Option<AccountId>,
        change: AccountChange,
    },
    /// Network exit (design/account-sync, topic 4 A): the account's agent, its logins and its
    /// usage reads reach the vendor's hosts through the machine `exit` grants, or with `None`
    /// directly. The account's agents restart on it.
    SetNetworkExit {
        agent_id: AgentId,
        account: AccountId,
        exit: Option<crate::https_exit::ExitGrant>,
    },
    /// The limit notice's Continue at <reset>: the thread, stopped by a limit its account's
    /// last read has used up, gets "Continue." when it resets ([`projects::Thread::continues_at`]).
    /// `on: false` cancels it.
    ContinueAtReset {
        thread_id: ThreadId,
        on: bool,
    },
    /// Refresh Usage: reads the account's identity and limits now. The read arrives with
    /// [`Event::Accounts`].
    RefreshUsage {
        agent_id: AgentId,
        /// `None` is refused.
        account: Option<AccountId>,
    },
    /// Uses one of the account's limit resets ([`accounts::LimitResets`]), which clears its
    /// limits now and can't be given back. Answered once the agent says it's used, with the
    /// account read again.
    UseLimitReset {
        agent_id: AgentId,
        /// `None` is refused.
        account: Option<AccountId>,
    },
    /// The conversations the agent keeps on this machine for one account (`None` is refused), to
    /// import as threads, as Zed's thread import lists them: [`Response::AgentSessions`]. The
    /// agent starts only for this.
    ListAgentSessions {
        agent_id: AgentId,
        account: Option<AccountId>,
    },
    /// Add from Folder…: a copy of a skill's folder, its `SKILL.md` at the top, becomes one of
    /// agentZ's skills, named as its `SKILL.md` says. Every account then loads it.
    AddSkill(Vec<SkillFile>),
    /// Create a Skill: one of agentZ's skills with a new `SKILL.md`, as Zed's form writes it.
    CreateSkill {
        name: String,
        description: String,
        body: String,
    },
    /// Deletes one of agentZ's skills, by its name, and its links from every account.
    DeleteSkill(String),
    /// One of agentZ's skills' files, by its name, for Move to Shared
    /// (design/skills-sharing topic 11 A): [`Response::SkillFiles`].
    ReadSkill(String),
    /// The skills and commands found in the folders the installed agents read
    /// (design/skills-sharing topic 1 C): [`Response::FoundSkills`].
    FindSkills,
    /// Add to agentZ: a skill [`Request::FindSkills`] found becomes one of agentZ's, its
    /// contents copied. `path` must be a path the last scan returned.
    AdoptSkill {
        path: PathBuf,
    },
    /// A thread's "made the skill" notice for `path`, dismissed.
    DismissSkill {
        thread_id: ThreadId,
        path: PathBuf,
    },
    /// The variables or headers a form of Settings shows, with their values, which come with
    /// nothing else ([`crate::withheld`]): [`crate::Response::SettingValues`].
    SettingValues(crate::withheld::ValuesOf),
    /// Adds one of agentZ's MCP servers, or with `replacing`, changes the one of that name.
    /// Sessions opened from then on get it.
    SaveMcpServer {
        replacing: Option<String>,
        server: McpServer,
    },
    /// Deletes one of agentZ's MCP servers, by its name.
    DeleteMcpServer(String),
    /// Its switch: an MCP server that's off stays listed, and goes to no session.
    SetMcpServerEnabled {
        name: String,
        enabled: bool,
    },
    /// Its accounts menu: the accounts whose sessions don't get an MCP server.
    SetMcpServerKeptOff {
        name: String,
        kept_off: Vec<AgentAccount>,
    },
    /// The machine's sign-in to an MCP server (design/mcp-auth): start it (answered
    /// [`Response::McpSignInStarted`]), finish it from a pasted address, cancel it, or
    /// log out.
    McpSignIn(McpSignInRequest),
    /// Its accounts menu: the accounts a skill isn't linked into.
    SetSkillKeptOff {
        name: String,
        kept_off: Vec<AgentAccount>,
    },
    /// A repository's skills, or a skill that came from one (design/skills-sharing topics
    /// 8 A, 9 A): Add from GitHub…'s listing and adds, and the update check and Update on a
    /// sourced row.
    RepoSkills {
        action: RepoRequest,
    },
    /// The skills a project keeps in its checkout, each with the agents that load it
    /// (design/skills-sharing topic 3 B): [`Response::ProjectSkills`]. Asked on the project's
    /// page and after the Skills switch changes, so the discovery is fresh, and answered once
    /// the links that asks for are made.
    ProjectSkills(ProjectId),
    /// Project settings' "Give every agent this project's skills": `on` links the project's
    /// skills into the folders the other installed agents read, in every checkout, and off
    /// removes only the links it made.
    SetProjectSkills {
        project_id: ProjectId,
        on: bool,
    },
    /// A switch in project settings' Skills section: `name` stays out of the project's
    /// threads (its instructions say so) when `off` (topic 13 B).
    SetProjectSkillKeptOff {
        project_id: ProjectId,
        name: String,
        off: bool,
    },
    /// Settings › Instructions (topic 5 C): the text every account loads, and whether each
    /// agent's own file follows it. [`Event::Instructions`] carries it and the warnings.
    SetInstructions(instructions::Instructions),

    /// Adds a thread on the account for each of the agent's sessions from
    /// [`Request::ListAgentSessions`], in the project its folder belongs to. The agent loads
    /// the session when its thread opens. Sessions that have a thread already, or no project,
    /// are left out: [`Response::ThreadsImported`].
    ImportAgentSessions {
        agent_id: AgentId,
        account: Option<AccountId>,
        sessions: Vec<AgentSession>,
        /// Straight into Archived.
        #[serde(default)]
        archived: bool,
    },

    /// Settings › Storage's Delete or Clear. Refused for Node.js while an agent runs on it.
    /// Threads are deleted with [`Request::DeleteThread`], checkouts with
    /// [`Request::RemoveWorkspace`].
    ClearStorage(StorageCache),
    /// Settings › Storage's Cleaning up rules for this machine's worktrees and pastures. The
    /// server keeps them, and runs them now and every hour while any is on.
    SetCleanupRules(CleanupRules),
    /// Settings › Storage's Clean Up Now. Answered once the run ends; its report is in
    /// [`Storage::cleanup`]. Refused while no rule is on.
    CleanUpNow,
    /// Settings › Storage's Clean build output: deletes the build output of the pasture at
    /// the path, or with `None` of every pasture, keeping the pastures. A pasture whose thread
    /// is working is skipped, and refused when named. Answers [`Response::BuildOutputCleaned`].
    CleanBuildOutput(Option<PathBuf>),

    /// Stats: what the machine's agents used in a range, read from their history files.
    /// Answered with [`Response::UsageStats`], from a scan of the last minute or once a scan
    /// ends; a long scan is answered with what it has so far, marked as scanning, and the
    /// client asks again.
    UsageStats(UsageStatsQuery),
    /// Sets the price of a model (Set Price), on this machine, or with `None` goes back to
    /// the published one. The next [`Request::UsageStats`] prices with it.
    SetModelPrice {
        model: String,
        price: Option<ModelPrice>,
    },

    /// Go To's search of the messages in the threads' kept conversations
    /// (`transcripts/<id>.json`): [`Response::MessageMatches`]. Read off the server's loop.
    SearchMessages(MessageSearch),

    /// Answers [`Response::Ok`] at once, to show the connection still carries messages, as
    /// herdr's heartbeat does after the Mac wakes.
    Ping,
    /// Ends the server, its agents and terminals.
    Shutdown,
    /// Starts the server binary installed now and hands it the terminals, which keep running
    /// with their screens, then ends this server and its agents. Agents start again in the new
    /// server and load their sessions. While turns run it answers
    /// [`Response::TurnsRunning`] instead, unless `stop_running_turns`. A server that can't
    /// hand off (without [`crate::CAPABILITY_HAND_OFF`]) restarts into the binary instead,
    /// answering [`Response::WouldRestart`] unless `stop_running_turns`, and [`Response::Ok`]
    /// once the new one listens.
    HandOff {
        #[serde(default)]
        stop_running_turns: bool,
        /// The binary to hand over to, in place of the one at the server's own path: the app's
        /// own, for a server that runs from where the install script put it.
        #[serde(default)]
        executable: Option<std::path::PathBuf>,
    },
    /// Since when the server runs, and what runs in it: [`Response::ServerStatus`], for
    /// `agentz-server status`.
    ServerStatus,
    /// The shells found on the machine for its terminals, and the one chosen:
    /// [`Response::TerminalShells`] (Settings › General › Shell, on Windows).
    TerminalShells,
    /// The shell new terminals start, `None` for the default. Running ones keep theirs.
    /// Answered with [`Response::TerminalShells`].
    SetTerminalShell(Option<crate::terminal::TerminalShell>),

    /// The agent-control tools, as MCP tool definitions: [`Response::Tools`]. With a caller,
    /// the design tool's description ends with its project's design defaults.
    ListTools {
        caller: Option<ToolCaller>,
    },
    /// Runs an agent-control tool for the caller: [`Response::ToolResult`]. Tools that wait
    /// answer when they're done.
    CallTool {
        caller: ToolCaller,
        name: String,
        arguments: serde_json::Value,
    },

    /// The app's other machines, and which of their projects it combines with this server's,
    /// so agents here can work there: their tool calls naming a machine are relayed through
    /// this client ([`Event::RelayToolCall`]). Replaces what the client sent before.
    SetPeers(Peers),
    /// What changed in the artifacts of one of the app's other machines, by its name in
    /// [`Request::SetPeers`], for the pages this server serves of them: published again or
    /// picked in, and deleted.
    PeerArtifacts {
        machine: String,
        changed: Vec<crate::artifacts::ArtifactId>,
        deleted: Vec<crate::artifacts::ArtifactId>,
    },
    /// The machine's icon, or `None` for the detected one. Reaches session subscribers as
    /// [`Event::MachineIcon`].
    SetMachineIcon(Option<MachineKind>),
    /// How the machine titles threads whose agent doesn't. Reaches session subscribers as
    /// [`Event::TitleGeneration`], once the server has looked for the providers again.
    SetTitleGeneration(title_generation::TitleGeneration),
    /// Titles the thread again from its conversation so far, as t3code's Regenerate title
    /// does, even over a title the user gave it. Answered once the title is set, or with why
    /// it couldn't be (title generation is off, or the CLI failed).
    RegenerateTitle(ThreadId),
    /// Has a CLI clean up a dictated transcript (`design/dictation-2`, topics 9 to 11): the
    /// machine runs `generation`'s provider, model and effort with `instructions` on `text`,
    /// as it writes a title. Answered with [`crate::Response::CleanedUp`], or why it couldn't.
    CleanUpDictation {
        text: String,
        instructions: String,
        generation: title_generation::TitleGeneration,
    },
    /// Archives threads left alone for this many days, going by their last activity; `None`
    /// archives none. The app's setting, given to each server as it connects and as it
    /// changes. The server keeps it, so threads archive while the app is closed.
    SetAutoArchive(Option<u32>),
    /// How many delegated tasks each thread runs at once; an agent delegating one more gets an
    /// error that says what runs. `None` is no limit. The app's setting, given to each server as
    /// it connects and as it changes.
    SetSubthreadLimit(Option<u32>),
    /// The catalog tools that change without asking on this machine, from
    /// [`crate::setup::ASKING_TOOLS`]; a card's Always Allow adds one.
    SetAlwaysAllowedTools(Vec<String>),
    /// Shared's model preferences for each agent: the models its pickers leave out, in the
    /// user's order. The app's setting, given to each server as it connects
    /// and as it changes, for what `agentz_agent_capabilities` tells agents.
    SetModelPreferences(BTreeMap<agents::AgentId, models::ModelPreferences>),
    /// Whether agents are asked for ACP v2 before v1 (Settings › General › Experimental). The
    /// app's setting, given to each server as it connects and as it changes. Agents started
    /// after it changes use it.
    SetAcpV2(bool),
    /// Whether agents are told agentZ takes their predictions of the user's next prompt
    /// (Settings › General › Experimental), shown in the empty composer. The app's setting,
    /// given to each server as it connects and as it changes. Agents started after it changes
    /// use it.
    SetPromptSuggestions(bool),
    /// Whether agents use their own subagents for same-agent work they split off by
    /// themselves; off, every subagent is a subthread. A subthread the user asks for is
    /// always one. The app's setting, given to each server as it connects and as it changes.
    /// Each session hears of a change with its next prompt.
    SetNativeSubagents(bool),
    /// Whether threads a restart of the server cut short are continued once it's back
    /// (Settings › General › Continue threads after restarts). The app's setting, given to each
    /// server as it connects and as it changes.
    SetContinueAfterRestarts(bool),
    /// Whether what an agent still asks for in a mode that approves everything (Claude's
    /// Bypass permissions) is allowed without the user (Settings › General › Approve everything
    /// in Bypass permissions). The app's setting, given to each server as it connects and as it
    /// changes. It holds for running threads at once.
    SetApproveInBypass(bool),
    /// The answer to an [`Event::RelayToolCall`].
    RelayToolResult {
        relay_id: u64,
        result: ToolResult,
    },
    /// Stops a command another machine's call runs here, by the key the call gave it, since
    /// that call is gone ([`Event::StopRelayedCommand`]).
    StopRelayedCommand {
        command: String,
    },

    /// One of the machine's artifacts, for the pages the app's own machine serves:
    /// [`Response::Artifact`].
    Artifact(ArtifactRequest),
    /// Deletes an artifact and all its versions.
    DeleteArtifact(ArtifactId),
    /// The app's theme, for the pages this server serves. Open pages change at once.
    SetPageTheme(PageTheme),
    /// What designs should be like, for the agents here (`agentz_design_publish`'s
    /// description). Replaces what the app sent before.
    SetDesignDefaults(DesignSettings),
    /// The answer to an [`Event::RelayArtifact`], or why there's none.
    ArtifactRelayed {
        relay_id: u64,
        result: std::result::Result<ArtifactReply, String>,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum AgentSettingsChange {
    SetEnv(BTreeMap<String, String>),
    SetLoginMethod(Option<String>),
    SetDefaultConfigOption {
        config_id: String,
        value: Option<acp::SessionConfigOptionValue>,
    },
    /// A choice made outside a session, for the account's next one. Session choices already
    /// become the account's last picks; a model picker's other target has no session yet.
    SetLastConfigOption {
        config_id: String,
        value: Option<acp::SessionConfigOptionValue>,
    },
    SetDefaultMode(Option<acp::SessionModeId>),
    /// The mode last picked, for the next session where Settings sets none.
    SetLastMode(Option<acp::SessionModeId>),
    /// The account's own model preferences, `None` to follow Shared's again.
    SetModels(Option<models::ModelPreferences>),
    /// The default Devin fusion pairing, a `fusion-<lead>-sidekick-<sidekick>` value: the
    /// Defaults row's pairing when the default model isn't one (decision 3 B/C). It follows
    /// Shared's defaults as the mode does.
    SetDefaultFusion(Option<String>),
    /// Forgets the sidekick a fusion lead last ran with
    /// ([`agents::AgentSettings::fusion_sidekicks`]), which is the account's own, never
    /// Shared's.
    ForgetFusionSidekick(String),
}

impl AgentSettingsChange {
    pub fn apply(self, settings: &mut AgentSettings) {
        match self {
            Self::SetEnv(env) => settings.env = env,
            Self::SetLoginMethod(method) => settings.login_method = method,
            Self::SetDefaultConfigOption { config_id, value } => match value {
                Some(value) => {
                    settings.default_config_options.insert(config_id, value);
                }
                None => {
                    settings.default_config_options.remove(&config_id);
                }
            },
            Self::SetLastConfigOption { config_id, value } => match value {
                Some(value) => {
                    settings.last_config_options.insert(config_id, value);
                }
                None => {
                    settings.last_config_options.remove(&config_id);
                }
            },
            Self::SetDefaultMode(mode) => settings.default_mode = mode,
            Self::SetLastMode(mode) => settings.last_mode = mode,
            Self::SetModels(models) => settings.models = models,
            Self::SetDefaultFusion(fusion) => settings.default_fusion = fusion,
            Self::ForgetFusionSidekick(lead) => {
                settings.fusion_sidekicks.remove(&lead);
            }
        }
    }
}
