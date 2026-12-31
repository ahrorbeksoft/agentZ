//! The envelopes the server and its clients exchange: the handshake, the messages that carry
//! requests and their answers, the session snapshot and the events that follow it. What a
//! client can ask is apart, in `request.rs`.

use std::collections::BTreeMap;
use std::path::PathBuf;

use projects::{ProjectId, ProjectsSnapshot, ProjectsUpdate, TaskChanges};
use serde::{Deserialize, Serialize};

use crate::accounts::{AccountId, AgentAccounts};
use crate::agents::{AgentIcon, AgentId, AgentSessions, AgentSettings, RegistrySnapshot};
use crate::artifacts::{ArtifactReply, ArtifactRequest, Artifacts, DesignSettings};
use crate::attachments::{AttachmentData, AttachmentId};
use crate::diff::{FileChanges, ThreadDiff};
use crate::instructions::Instructions;
use crate::mcp_servers::McpServer;
use crate::message_search::MessageMatch;
use crate::models::ModelPreferences;
use crate::skills::{FoundSkill, ProjectSkills, Skill};
use crate::storage::Storage;
use crate::terminal::{TerminalFrame, TerminalKey, TerminalMatches};
use crate::thread::{EntryPage, ThreadUpdate, ThreadWindow, ToolCall, TurnOutline};
use crate::usage_stats::UsageStats;
use crate::workspace::{ProjectGit, WorkspaceRemoval};
use crate::{
    DirectoryListing, FileListing, MachineIcon, MachineInfo, RelayToolCall, Request, ThreadId,
    ToolResult, title_generation,
};

/// Never changes but by new fields with defaults, so any client can still say hello to any
/// server: the server's answer tells whether they can talk ([`crate::bare`]).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ClientHello {
    pub protocol_version: u32,
    pub client_version: String,
    pub client_kind: ClientKind,
    /// The connection carries only [`crate::bare`] frames, as one whose protocol versions
    /// differ does: for updating the server, whatever protocol it speaks.
    #[serde(default)]
    pub bare: bool,
    /// The hostname of the machine the client runs on, which `agentz-server status` lists.
    #[serde(default)]
    pub machine: Option<String>,
    /// Every frame after the welcome, both ways, is compressed
    /// ([`crate::framing::compression`]): asked for over a network or SSH, not on this
    /// machine's socket. A bare connection never is.
    #[serde(default)]
    pub compress: bool,
    /// The client reaches this machine's socket over SSH (`agentz-server proxy`), from another
    /// computer, which the server can't tell from a local client by itself. A client over the
    /// network the server knows as remote without it.
    #[serde(default)]
    pub over_ssh: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum ClientKind {
    App,
    /// `agentz-server` itself, e.g. for `stop` or `call`.
    Cli,
    /// `agentz-server mcp-bridge`, started by an agent.
    Mcp,
}

/// Never changes but by new fields with defaults, as [`ClientHello`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ServerWelcome {
    pub protocol_version: u32,
    pub server_version: String,
    pub machine: MachineInfo,
    /// The process id, so a client can tell whether it's talking to the server it started.
    #[serde(default)]
    pub pid: u32,
    #[serde(default)]
    pub capabilities: Vec<String>,
    /// The SHA-256 recorded next to the binary when it was installed over SSH, read as the
    /// server started. A client that has since installed another binary can tell the running
    /// server is older.
    #[serde(default)]
    pub build: Option<String>,
    /// When the binary the server runs was last modified, in milliseconds since the Unix epoch,
    /// read as it started. A client next to a rebuilt binary can tell the server is older.
    #[serde(default)]
    pub binary_modified: Option<u64>,
    /// The binary the server runs, so a client can tell it runs from another path than the
    /// one it would install (an app's server where the script installed one).
    #[serde(default)]
    pub executable: Option<PathBuf>,
    /// Whether the server runs under `agentz-server service run`, which starts it at boot and
    /// again if it stops.
    #[serde(default)]
    pub service: bool,
    /// The machine's clock as the server wrote this, in milliseconds since the Unix epoch, so a
    /// client whose own is off counts how long things have run there by it.
    #[serde(default)]
    pub clock: Option<u64>,
    /// Set when the server refuses the client, e.g. for another protocol version, after which
    /// the connection carries only [`crate::bare`] frames.
    #[serde(default)]
    pub error: Option<String>,
}

/// A live agent connection on the server: a thread's, or one opened from an agent's settings
/// to log in or out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum ConnectionId {
    Thread(ThreadId),
    LoginSession(u64),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum ClientMessage {
    Request { id: u64, request: Request },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum ServerMessage {
    Response {
        id: u64,
        result: std::result::Result<Response, ErrorResponse>,
    },
    Event(Event),
    /// The server ends the connection, and why, for the user to read: the client neither takes
    /// it for a lost one nor connects again at once.
    Closing {
        reason: String,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ErrorResponse {
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Response {
    Ok,
    Session(SessionSnapshot),
    Thread(ThreadWindow),
    /// [`crate::Request::ResumeThread`]'s answer when the copy was kept: the updates that
    /// bring it up to date went before it. `copy` is the id to resume from next time: a new
    /// one when the copy was still held by a connection that had dropped.
    ThreadResumed {
        copy: u64,
    },
    /// [`crate::Request::ThreadEntries`]'s answer.
    ThreadEntries(EntryPage),
    /// [`crate::Request::ThreadOutline`]'s answer.
    ThreadOutline(Vec<TurnOutline>),
    /// [`crate::Request::ToolCallBodies`]'s answer: each call by its entry, and the client's
    /// copy's revision once it holds them ([`crate::thread::ThreadUpdate::revision`]).
    ToolCallBodies {
        calls: Vec<(usize, ToolCall)>,
        revision: u64,
    },
    ThreadCreated(ThreadId),
    ProjectAdded(ProjectId),
    LoginSessionOpened(u64),
    Tools(serde_json::Value),
    ToolResult(ToolResult),
    ThreadDiff(ThreadDiff),
    /// The client has the thread's changes as they are.
    ThreadDiffUnchanged,
    ThreadChanges {
        changes: TaskChanges,
        /// As [`ThreadDiff::base_ref`].
        base_ref: Option<String>,
    },
    /// `None` for a file the thread's checkpoints don't cover.
    FileChanges(Option<FileChanges>),
    /// Answers [`Request::ListBranches`].
    Branches {
        /// `None` when HEAD is detached.
        current: Option<String>,
        /// What [`crate::diff::DiffScope::AgainstBase`] compares with, such as `origin/main`.
        base_ref: Option<String>,
        /// The local branches, the most recently committed to first.
        branches: Vec<String>,
    },
    /// Answers [`Request::GitCommit`].
    GitCommitted {
        sha: String,
        pushed: bool,
    },
    /// Answers [`Request::GitPush`]: pushed, or `stopped` by [`Request::StopGitPush`].
    GitPushed {
        stopped: bool,
    },
    ProjectGit(ProjectGit),
    WorkspaceRemoval(WorkspaceRemoval),
    /// The number the thread's new drawer terminal got ([`crate::terminal::TerminalKey::drawer`]).
    TerminalStarted(u32),
    TerminalFrame(TerminalFrame),
    TerminalMatches(TerminalMatches),
    Directories(DirectoryListing),
    Files(FileListing),
    ExistingFiles(Vec<std::path::PathBuf>),
    FileStatuses(Vec<crate::prompts::FileStatus>),
    AgentIcons(Vec<AgentIcon>),
    MacPermissions(crate::mac_permissions::MacPermissions),
    AgentSessions(AgentSessions),
    ThreadsImported(Vec<ThreadId>),
    CustomAgentSaved(AgentId),
    AccountAdded(AccountId),
    Attachment(AttachmentId),
    AttachmentData(AttachmentData),
    /// A project's icon file, in base64.
    ProjectFavicon(String),
    /// Where the server keeps a file sent with [`Request::UploadFile`].
    UploadedFile(PathBuf),
    /// [`Request::ReadUploadedFile`]'s answer: the file's bytes, in base64, or `None` for a path
    /// that isn't one of the thread's uploaded files.
    UploadedFileData(Option<String>),
    /// [`Request::MentionedThread`]'s answer.
    Conversation {
        title: String,
        text: String,
    },
    /// [`Request::ThreadMarkdown`]'s answer.
    ThreadMarkdown(String),
    /// [`Request::CleanUpDictation`]'s answer: the transcript as the CLI cleaned it up.
    CleanedUp(String),
    /// [`Request::Activity`]'s answer: what agents changed, newest last.
    Activity(Vec<crate::setup::Activity>),
    /// The titles of the threads whose turns are running.
    TurnsRunning(Vec<String>),
    /// [`crate::Request::HandOff`] on a server that can't hand off: updating restarts it,
    /// which stops these threads' turns (continued once it's back) and this many terminals.
    WouldRestart {
        turns: Vec<String>,
        terminals: u32,
    },
    /// What a finished action did, to show the user.
    Message(String),
    /// The files [`Request::ChangesSinceMessage`] found changed, or those that keep
    /// [`Request::UndoRevert`] from going on, relative to the thread's folder.
    ChangedFiles(Vec<String>),
    /// What an edit replaced ([`Request::ReplacedEntries`]).
    Entries(Vec<crate::thread::Entry>),
    /// The ids of the editors installed on the machine ([`Request::ListEditors`]).
    Editors(Vec<String>),
    Artifact(ArtifactReply),
    /// The bytes [`Request::CleanBuildOutput`] freed.
    BuildOutputCleaned(u64),
    /// [`Request::UsageStats`]'s answer.
    UsageStats(UsageStats),
    /// [`Request::SearchMessages`]'s answer, the most recently written first.
    MessageMatches(Vec<MessageMatch>),
    /// [`Request::ServerStatus`]'s answer.
    ServerStatus(crate::server_status::ServerStatus),
    /// [`Request::TerminalShells`]' and [`Request::SetTerminalShell`]'s answer.
    TerminalShells(crate::terminal::TerminalShells),
    /// [`Request::Network`]'s answer.
    Network(crate::network::NetworkResponse),
    /// [`Request::AccountSync`]'s answer.
    AccountSync(crate::account_sync::AccountSyncResponse),
    /// [`Request::MoveThread`]'s answer.
    MoveThread(crate::thread_move::MoveResponse),
    /// [`Request::BrowserFiles`]'s answer.
    BrowserFiles(crate::browser_files::BrowserFilesResponse),
    /// The skills and commands [`Request::FindSkills`] found in the agents' folders.
    FoundSkills(Vec<FoundSkill>),
    /// The skills [`Request::ProjectSkills`] found in the project's checkout.
    ProjectSkills(ProjectSkills),
    /// The skills [`RepoRequest::List`] found in the repository.
    RepoSkills(crate::skills::RepoSkills),
    /// [`Request::SettingValues`]' answer.
    SettingValues(crate::withheld::Values),
    /// The files of the skill [`Request::ReadSkill`] named.
    SkillFiles(Vec<crate::skills::SkillFile>),
    /// [`Request::McpSignIn`]'s answer to `Start`: the page to open in the browser.
    McpSignInStarted {
        authorization_url: String,
    },
    /// [`Request::SaveMessageSecret`]'s answer: the file the value went to.
    SecretFile {
        path: std::path::PathBuf,
    },
}

/// Which copy of the projects a client has: the server's run (`epoch`, random as it
/// starts) and its revision then ([`projects::ProjectsUpdate::revision`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectsRevision {
    pub epoch: u64,
    pub revision: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SessionSnapshot {
    /// Every project and thread, or with `projects_thread_ids`, only the threads that changed
    /// since the copy the client resumed from (the rest whole).
    pub projects: ProjectsSnapshot,
    /// The copy `projects` brings the client to, to resume from later.
    #[serde(default)]
    pub projects_revision: ProjectsRevision,
    /// Set when `projects` is what changed since the client's copy: every thread's id, in
    /// order, as a [`projects::ProjectsUpdate`] has them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub projects_thread_ids: Option<Vec<ThreadId>>,
    /// `None` when the client said it has this copy ([`Request::ResubscribeSession`]).
    #[serde(default)]
    pub registry: Option<RegistrySnapshot>,
    pub agent_settings: BTreeMap<AgentId, AgentSettings>,
    #[serde(default)]
    pub accounts: BTreeMap<AgentId, AgentAccounts>,
    /// agentZ's skills on the machine, by name.
    #[serde(default)]
    pub skills: Vec<Skill>,
    /// The machine's instructions and the accounts whose own instructions file isn't
    /// agentZ's to write ([`Event::Instructions`]).
    #[serde(default)]
    pub instructions: Instructions,
    #[serde(default)]
    pub instructions_warnings: Vec<crate::accounts::AgentAccount>,
    /// agentZ's MCP servers on the machine, in the order they were added.
    #[serde(default)]
    pub mcp_servers: Vec<McpServer>,
    #[serde(default)]
    pub machine_icon: MachineIcon,
    #[serde(default)]
    pub title_generation: title_generation::TitleGenerationState,
    /// What agentZ keeps on the machine, as last measured.
    #[serde(default)]
    pub storage: Storage,
    #[serde(default)]
    pub artifacts: Artifacts,
    /// Whether the machine's Agent HTTPS exit is on, for other machines' Network exit.
    #[serde(default)]
    pub https_exit: bool,
    /// Per-agent model filter and order (`model-preferences.json`).
    #[serde(default)]
    pub model_preferences: BTreeMap<AgentId, ModelPreferences>,
    /// Whether agents send prompt suggestions (`prompt-suggestions.json`).
    #[serde(default)]
    pub prompt_suggestions: bool,
    /// Whether unfinished turns continue after server restarts (`continue-after-restarts.json`).
    #[serde(default = "default_true")]
    pub continue_after_restarts: bool,
    /// Whether what an agent still asks for in a mode that approves everything is allowed
    /// without the user (`approve-in-bypass.json`).
    #[serde(default)]
    pub approve_in_bypass: bool,
    /// Whether agents may use their own subagents (`native-subagents.json`).
    #[serde(default = "default_true")]
    pub native_subagents: bool,
    /// How many delegated subthreads run at once (`subthread-limit.json`).
    #[serde(default = "default_subthread_limit")]
    pub subthread_limit: Option<u32>,
    /// Days of inactivity before threads auto-archive (`auto-archive.json`).
    #[serde(default)]
    pub auto_archive_days: Option<u32>,
    /// Design defaults for this machine and its projects (`artifacts/design-defaults.json`).
    #[serde(default)]
    pub design_settings: DesignSettings,
    /// The catalog tools that change without asking on this machine
    /// (`always-allowed-tools.json`, [`crate::setup::ASKING_TOOLS`]).
    #[serde(default)]
    pub always_allowed_tools: Vec<String>,
    /// The server's files that couldn't be read whole as it started, until a client says the
    /// user has seen them ([`Request::UnreadableFilesSeen`]).
    #[serde(default)]
    pub unreadable_files: Vec<projects::UnreadableFile>,
}

fn default_true() -> bool {
    true
}

fn default_subthread_limit() -> Option<u32> {
    Some(crate::DEFAULT_SUBTHREAD_LIMIT)
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Event {
    /// What changed since the [`Response::Session`] snapshot or the last of these.
    Projects(ProjectsUpdate),
    Registry(RegistrySnapshot),
    AgentSettings(BTreeMap<AgentId, AgentSettings>),
    /// What changed in the accounts since the [`Response::Session`] snapshot or the last of
    /// these.
    Accounts(crate::accounts::AccountsUpdate),
    Skills(Vec<Skill>),
    /// The machine's instructions ([`crate::instructions`]) and the accounts whose own
    /// instructions file agentZ left alone because it isn't marked as its own.
    Instructions {
        settings: Instructions,
        warnings: Vec<crate::accounts::AgentAccount>,
    },
    McpServers(Vec<McpServer>),
    MachineIcon(MachineIcon),
    TitleGeneration(title_generation::TitleGenerationState),
    Storage(Storage),
    Artifacts(Artifacts),
    /// [`SessionSnapshot::https_exit`] changed.
    HttpsExit(bool),
    /// [`SessionSnapshot::model_preferences`] changed.
    ModelPreferences(BTreeMap<AgentId, ModelPreferences>),
    /// [`SessionSnapshot::prompt_suggestions`] changed.
    PromptSuggestions(bool),
    /// [`SessionSnapshot::continue_after_restarts`] changed.
    ContinueAfterRestarts(bool),
    /// [`SessionSnapshot::approve_in_bypass`] changed.
    ApproveInBypass(bool),
    /// [`SessionSnapshot::native_subagents`] changed.
    NativeSubagents(bool),
    /// [`SessionSnapshot::subthread_limit`] changed.
    SubthreadLimit(Option<u32>),
    /// [`SessionSnapshot::auto_archive_days`] changed.
    AutoArchive(Option<u32>),
    /// [`SessionSnapshot::design_settings`] changed.
    DesignSettings(DesignSettings),
    /// [`SessionSnapshot::always_allowed_tools`] changed.
    AlwaysAllowedTools(Vec<String>),
    Thread {
        connection: ConnectionId,
        update: ThreadUpdate,
    },
    /// The connection is gone (its thread was deleted, or its login session closed).
    ConnectionClosed(ConnectionId),
    /// What changed on a subscribed terminal's screen.
    TerminalFrame {
        terminal: TerminalKey,
        frame: TerminalFrame,
    },
    /// The terminal is gone (closed, or its thread deleted).
    TerminalClosed(TerminalKey),
    /// A sample of the machine's load, for a client subscribed to it.
    MachineLoad(crate::machine_load::MachineLoad),
    /// The machine's network access, for a client watching it
    /// ([`crate::network::NetworkRequest::Watch`]).
    Network(crate::network::NetworkStatus),
    /// A tool call for one of the client's other machines, from [`Request::SetPeers`].
    RelayToolCall(RelayToolCall),
    /// The call that runs a command on `machine` (a relayed `agentz_command_run`) is gone, so
    /// the client tells that machine to stop it ([`Request::StopRelayedCommand`]).
    StopRelayedCommand {
        machine: String,
        command: String,
    },
    /// A catalog tool needs what only the app can do: [`crate::setup::AppCall`]. The app
    /// answers with [`Request::AppCallResult`].
    AppCall {
        call_id: u64,
        call: crate::setup::AppCall,
    },
    /// The activity log gained an entry ([`Request::Activity`]); a page showing it refreshes.
    ActivityChanged,
    /// What a page this server serves needs from one of the client's other machines, by its
    /// name in [`Request::SetPeers`]: [`Request::ArtifactRelayed`] answers it.
    RelayArtifact {
        relay_id: u64,
        machine: String,
        request: ArtifactRequest,
    },
    /// A page's link to its thread was clicked: the app shows the thread, on the machine of
    /// that name, or with none, on this one.
    ShowThread {
        machine: Option<String>,
        thread_id: ThreadId,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_variants_are_refused() {
        assert!(
            serde_json::from_str::<ClientMessage>(
                r#"{"Request":{"id":1,"request":{"FromTheFuture":{"x":1}}}}"#
            )
            .is_err()
        );
        assert!(serde_json::from_str::<ServerMessage>(r#"{"Event":{"Novel":[1]}}"#).is_err());
        assert!(serde_json::from_str::<ClientKind>(r#""Telepathy""#).is_err());
    }
}
