//! The state the server owns, and how requests and background results change it.

mod account_requests;
mod account_sync;
mod agent_commands;
mod agent_switches;
mod agent_threads;
mod agent_updates;
mod agent_upkeep;
mod always_allowed;
mod approve_in_bypass;
mod artifact_requests;
mod attachment_requests;
mod auto_archive;
mod browser_file_requests;
mod build_output;
mod chats;
mod checkpoint_requests;
mod client_updates;
mod connected_apps;
mod copy_reads;
mod custom_agents;
mod dead_connections;
mod dispatch;
mod favicon_reads;
mod git_requests;
#[cfg(unix)]
mod hand_off;
mod instructions;
mod kept_conversations;
mod key_logins;
mod limit_waits;
mod local_server_scans;
mod login_checks;
mod login_pages;
mod machine_load_requests;
mod mcp_cards;
mod mcp_over_acp;
mod mcp_renewal;
mod mcp_server_requests;
mod mcp_sign_in;
mod message_edits;
mod message_ids;
mod message_searches;
mod model_preferences;
mod native_subagents;
mod network_exits;
mod network_requests;
mod paused_accounts;
mod project_clones;
mod project_skill_requests;
mod prompt_requests;
mod prompt_suggestions;
mod queue_requests;
mod quota_reads;
mod repo_skill_requests;
mod repository_reads;
mod restart_update;
pub(crate) mod restarts;
mod server_status;
mod session_requests;
mod session_resume;
mod setting_values;
mod skill_requests;
mod startup;
mod storage_reads;
mod subagents;
mod subthread_limit;
mod terminal_requests;
pub(crate) mod terminal_shells;
mod thread_changes;
mod thread_copies;
mod thread_frames;
mod thread_markdown;
mod thread_moves;
mod thread_watching;
mod thread_windows;
mod title_requests;
mod tools;
mod usage_reads;
mod usage_stats_requests;
mod workflow_runs;
mod workspace_cleanup;
mod workspace_requests;
mod workspace_setup;
mod workspace_shells;

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64};
use std::time::{Instant, SystemTime};

use agent_client_protocol::v1::schema as acp;
use agent_thread::{AgentThread, AttachmentWriter, ThreadMessage, ThreadView};
use agentz_protocol::accounts::{AccountId, AgentAccount};
use agentz_protocol::agents::{AgentId, RegistrySnapshot};
use agentz_protocol::mcp_servers::McpServer;
use agentz_protocol::skills::Skill;
use agentz_protocol::storage::Storage;
use agentz_protocol::terminal::{TerminalFrame, TerminalKey};
use agentz_protocol::thread::HeldBodies;
use agentz_protocol::title_generation::TitleGenerationState;
use agentz_protocol::{
    ConnectionId, ErrorResponse, MachineIcon, MachineInfo, Request, Response, ServerMessage,
};
use anyhow::Result;
use collections::{HashMap, HashSet};
use futures::channel::mpsc;
use projects::{ProjectId, ProjectStore, ProjectsSnapshot, ThreadCreator, ThreadId};
use registry::{AgentRegistryStore, RegistryMessage};
use serde::{Deserialize, Serialize};
use tokio::task::JoinSet;

use crate::accounts::AccountStore;
use crate::agent_settings::AgentSettingsStore;
use crate::artifacts::ArtifactStore;
use crate::connection::WaitingScreens;
use crate::folder_git::{FolderGit, GitDirHead};
use crate::keep_awake::KeepAwake;
use crate::pages::{self, Pages};
use crate::repositories::RepositoryChecks;
use crate::skills;
use crate::{AgentControl, CustomAgent};
use agent_upkeep::OPEN_GRACE;
pub(crate) use chats::claim_chat_folder;
use client_updates::send_to;
use connected_apps::names_thread;
pub(crate) use connected_apps::{AppCall, MAX_APP_THREADS, MAX_APP_WAIT};
use terminal_requests::Terminals;
pub(crate) use tools::AppLevel;
use tools::{PendingToolCall, ToolResults};

/// The views cut a title to the room they have; this only bounds a long pasted line, so the
/// header shows and renames the whole first line.
const MAX_THREAD_TITLE_CHARS: usize = 256;

pub(crate) type ClientId = u64;

pub(crate) enum Input {
    Connected {
        client: ClientId,
        outgoing: mpsc::UnboundedSender<ServerMessage>,
        screens: Arc<WaitingScreens>,
        /// Who the client said it is, for `agentz-server status`.
        hello: agentz_protocol::server_status::ConnectedClient,
    },
    Request {
        client: ClientId,
        id: u64,
        request: Request,
    },
    Disconnected(ClientId),
    Registry(RegistryMessage),
    Thread(ConnectionId, ThreadMessage),
    /// A waiting tool call's timeout has passed.
    ToolDeadline,
    /// A thread's agent asked for one of its terminals.
    AgentTerminal(ThreadId, agent_thread::TerminalRequest),
    /// A thread's agent sent agentZ's MCP server a request on its ACP connection.
    AgentMcp(
        acp::MessageMcpRequest,
        agent_client_protocol::v1::Responder<acp::MessageMcpResponse>,
        agent_client_protocol::v1::ConnectionTo<agent_client_protocol::Agent>,
    ),
    /// An event from a terminal's run (`serial`).
    Terminal {
        key: TerminalKey,
        serial: u64,
        event: alacritty_terminal::event::Event,
    },
    /// The answer to a request that needed background work.
    Respond {
        client: ClientId,
        id: u64,
        result: Result<Response, ErrorResponse>,
    },
    /// Background work's result, applied to the server's state.
    Run(Box<dyn FnOnce(&mut Server) + Send>),
    /// The pages server asked something ([`pages`]).
    PageAsk(pages::PageAsk),
    Shutdown,
}

/// A message for a thread that was busy, sent once its turn ends: from an agent, or word that
/// a task it delegated has ended.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct FollowUp {
    text: String,
    from: ThreadCreator,
    /// The subthread whose end this announces.
    task: Option<ThreadId>,
    /// The subthread and question this wakes the parent to, which it isn't sent once the
    /// question was answered or dismissed.
    question: Option<(ThreadId, u64)>,
    /// What the user did about a call that no longer waits for it — a sign-in finished
    /// (`mcp_cards`), or a secret card was answered (`tools/secret_requests.rs`) — sent like a
    /// task result, with no task it announces.
    #[serde(default)]
    mcp_notice: bool,
}

struct Client {
    outgoing: mpsc::UnboundedSender<ServerMessage>,
    /// Who it said it is; `None` for the server's own clients (agents' tool calls on their ACP
    /// connections).
    hello: Option<agentz_protocol::server_status::ConnectedClient>,
    subscribed_to_session: bool,
    /// The client shows Settings › Storage ([`agentz_protocol::Request::WatchStorage`]).
    watches_storage: bool,
    /// What the client has been sent of each thread it subscribed to: as it holds it, its
    /// entries not fetched yet [`agentz_protocol::thread::Entry::Unloaded`] and its calls held
    /// cut short as their previews.
    threads: HashMap<ConnectionId, ThreadView>,
    /// What's left out of the calls the client holds cut short, in each thread.
    held_bodies: HashMap<ConnectionId, HeldBodies>,
    /// The subscriptions the client keeps without showing them
    /// ([`agentz_protocol::Request::UnwatchThread`]): they don't count as open.
    unwatched: HashSet<ConnectionId>,
    /// Subscriptions shown again whose copy is brought up to date as a whole, once their
    /// thread has read its transcript ([`agentz_protocol::Request::WatchThread`]).
    catching_up: HashSet<ConnectionId>,
    /// Subscriptions answered once their thread has read its transcript, by the request's id
    /// ([`agentz_protocol::Request::SubscribeThread`]): no updates go to them meanwhile.
    subscribing: HashMap<ConnectionId, u64>,
    /// And of each terminal it watches.
    terminals: HashMap<TerminalKey, TerminalFrame>,
    /// The screens on their way to it.
    screens: Arc<WaitingScreens>,
    /// The terminals whose newest screen it's sent once those are.
    late_terminals: HashSet<TerminalKey>,
    /// It's sent the machine's load ([`Request::SubscribeMachineLoad`]).
    machine_load: bool,
    /// When it was last sent its threads' changes, and which it was held back.
    thread_frames: thread_frames::ThreadFrames,
    /// Each copy in `threads`' id and revision, to resume from (`Request::ResumeThread`).
    copies: HashMap<ConnectionId, thread_copies::CopyLog>,
    /// Its tool calls whose work ends with the call (`agentz_command_run`): dropped with the
    /// client, they stop.
    ending_with_it: Vec<futures::channel::oneshot::Sender<()>>,
}

impl Client {
    /// A client of the server's own, which never said hello: the internal kind
    /// `run_catalog_request` and the agents' MCP-over-ACP calls answer through.
    fn internal(outgoing: mpsc::UnboundedSender<ServerMessage>) -> Self {
        Self {
            outgoing,
            hello: None,
            subscribed_to_session: false,
            watches_storage: false,
            threads: Default::default(),
            held_bodies: Default::default(),
            unwatched: Default::default(),
            catching_up: Default::default(),
            subscribing: Default::default(),
            terminals: Default::default(),
            screens: Default::default(),
            late_terminals: Default::default(),
            machine_load: false,
            thread_frames: Default::default(),
            copies: Default::default(),
            ending_with_it: Vec::new(),
        }
    }

    fn is_internal(&self) -> bool {
        self.hello.is_none()
    }
}

/// An agent started only to log in or out, from its settings.
struct LoginSession {
    agent_id: AgentId,
    account: Option<AccountId>,
    /// The client that opened it, which closes with it; `None` for a login card's, which
    /// lives as long as its card whoever answers it.
    owner: Option<ClientId>,
    thread: AgentThread,
}

pub(crate) struct Server {
    runtime: tokio::runtime::Handle,
    inputs: mpsc::UnboundedSender<Input>,
    /// Shared with the listener: the server makes clients of its own for its agents' tool
    /// calls on their ACP connections.
    next_client_id: Arc<AtomicU64>,
    machine: MachineInfo,
    data_dir: PathBuf,
    custom_agents: BTreeMap<AgentId, CustomAgent>,
    agent_control: Option<AgentControl>,
    /// Where agentZ's `xdg-open` and the like are ([`Self::with_browser_programs`]).
    browser_programs: Option<PathBuf>,
    /// Agents' login pages go to the clients: this machine is reached over SSH.
    hands_pages_to_clients: bool,
    /// The connections whose login a client on another computer started: their login pages
    /// go to the clients too ([`login_pages`]).
    remote_logins: HashSet<ConnectionId>,
    terminal_shell: Option<String>,
    /// The shell new terminals start, from Settings › General › Shell ([`terminal_shells`]).
    chosen_shell: Option<agentz_protocol::terminal::TerminalShell>,
    agent_cli_home: Option<PathBuf>,
    /// Commands wait for it to have the user's `PATH`.
    shell_environment_ready: registry::ShellEnvironmentReady,
    /// The socket clients connect to, for handing off.
    #[cfg(unix)]
    listener: Option<std::os::fd::RawFd>,
    /// A handoff to a newer server is under way.
    handing_off: bool,
    /// One waiting for threads to pause, to go on once [`Self::pausing_threads`] is empty.
    #[cfg(unix)]
    pending_hand_off: Option<hand_off::PendingHandOff>,
    /// Threads whose connections are pausing to hand their agents over.
    #[cfg(unix)]
    pausing_threads: HashSet<ThreadId>,
    /// The user's messages that came during the handoff ([`Self::hold_for_hand_off`]).
    #[cfg(unix)]
    held_messages: Vec<Input>,
    /// Set once it's done, as the server stops.
    handed_off: Arc<AtomicBool>,
    /// A restart to update, for a server that can't hand off: set as the server stops, and
    /// carried out by its binary ([`crate::restart_update`]).
    restart: crate::restart_update::RestartSlot,
    /// Its binary carries out a restart ([`crate::ServerConfig::restarts_to_update`]).
    restarts_to_update: bool,
    /// When this process started, in milliseconds since the Unix epoch, for
    /// [`agentz_protocol::Request::ServerStatus`].
    started_at: u64,
    /// The tool credentials, each given to one thread's agent for its MCP server (the bridge's,
    /// or the server id on its ACP connection). Dropped with the agent.
    tool_sessions: HashMap<String, ThreadId>,
    /// The agent sessions' MCP relay routes, by session credential (`mcp_proxy`). Revoked
    /// everywhere `tool_sessions` is — same lifecycle.
    mcp_proxy: crate::mcp_proxy::Sessions,
    /// The MCP sign-in renewals in flight, by server name — one per server (`mcp_renewal`).
    renewals: mcp_renewal::Renewals,
    /// Tool calls holding on an MCP sign-in's card, in order asked (`mcp_cards`).
    mcp_sign_in_waits: Vec<mcp_cards::McpSignInWait>,
    /// Bumped per sign-in wait, so a late timer can't end a newer one.
    mcp_sign_in_wait_generation: u64,
    follow_ups: HashMap<ThreadId, VecDeque<FollowUp>>,
    /// Threads handed off to a new workspace, with their continuation prompts, whose agents
    /// restart there once their turn ends.
    moving_threads: HashMap<ThreadId, Option<String>>,
    /// Threads moving to other machines ([`thread_moves`]).
    moves: thread_moves::ThreadMoves,
    /// The folders projects are cloned into now ([`project_clones`]).
    cloning: HashSet<PathBuf>,
    /// The Commit block's pushes that run, each with what stops it (`git_requests`).
    git_pushes: HashMap<ThreadId, tokio::sync::oneshot::Sender<()>>,
    /// Models and efforts picked for sessions that haven't started yet: a draft's first, or
    /// the one an agent switch starts.
    pending_session_choices: HashMap<ThreadId, projects::ConfigValueChoices>,
    /// Tool calls waiting for a thread, answered as soon as it's ready or their time is up.
    pending_tool_calls: Vec<PendingToolCall>,
    /// Messages waiting for the threads they mention to load.
    pending_prompts: Vec<prompt_requests::PendingPrompt>,
    /// The ids clients gave the messages each thread took, so one sent again goes once.
    message_ids: message_ids::MessageIds,
    pending_mention_reads: Vec<prompt_requests::PendingMentionRead>,
    /// The conversations those mention whose agents aren't running, read from disk: `None`
    /// until one is.
    mentioned_conversations: HashMap<ThreadId, Option<agentz_protocol::thread::ThreadView>>,
    /// First messages waiting for their thread's new worktree or pasture.
    workspace_setups: HashMap<ThreadId, workspace_setup::SetupRun>,
    /// Where they're kept for the next server.
    saved_workspace_setups: workspace_setup::SavedSetups,
    /// Threads whose new workspace's branch is renamed after their title once they have one,
    /// with the workspace.
    branches_to_name: HashMap<ThreadId, PathBuf>,
    /// The connections of messages whose files and images are being read, one for each.
    reading_prompts: Vec<ConnectionId>,
    /// The messages the user queued for each thread.
    queues: queue_requests::Queues,
    tool_results: ToolResults,
    /// What it keeps of connected apps' calls.
    connected_apps: connected_apps::AppCalls,
    /// The setup cards catalog tools raised for the user to answer.
    setup: tools::SetupState,
    /// Catalog calls the app answers for this server (`tools/app_calls.rs`).
    app_calls: tools::AppCalls,
    /// The log of the changes the catalog made (`tools/activity.rs`).
    activities: tools::Activities,
    /// The private files secrets went to ([`crate::secret_files`]).
    secret_files: crate::secret_files::SecretFiles,
    /// The secret requests by `clientRequestId` (keyed with their thread), so a retry waits
    /// on the same card or gets the same file.
    secret_calls: HashMap<String, (ThreadId, u64)>,
    /// The secret requests whose answer is being saved into a setting, which can take a while.
    saving_secrets: collections::HashSet<(ThreadId, u64)>,
    /// Tool calls for other machines, relayed through app clients.
    relays: tools::Relays,
    projects: ProjectStore,
    repository_checks: RepositoryChecks,
    /// The folders whose branches were last read, so a new one is read at once.
    git_head_folders: BTreeSet<PathBuf>,
    /// The saved revision of the projects at which there was no new one.
    git_head_folders_checked: Option<u64>,
    reading_git_heads: bool,
    /// The projects whose folders were last looked in for an icon, with the icon file chosen
    /// for each then, so a new project or a new choice is looked at at once.
    favicon_projects: BTreeMap<ProjectId, Option<PathBuf>>,
    reading_favicons: bool,
    /// A read of the icons was asked for while one ran, and follows it.
    favicons_asked_again: bool,
    reading_copy_statuses: bool,
    /// The folders terminal threads are in are being read in git.
    reading_terminal_folders: bool,
    /// What git last said of each of those folders, and what the folder had checked out then.
    terminal_folder_gits: BTreeMap<PathBuf, (GitDirHead, FolderGit)>,
    /// A read of the local servers threads started is running.
    scanning_local_servers: bool,
    /// When one last ended.
    local_servers_read_at: Option<Instant>,
    /// How many were made since anything ran that could start one.
    local_server_reads_in_vain: u32,
    /// What agentZ keeps on the machine, as last measured, for Settings › Storage.
    storage: Storage,
    storage_reads: storage_reads::StorageReads,
    /// Stats: the agents' history as last scanned, and the requests waiting for a scan.
    usage_stats: usage_stats_requests::UsageStats,
    /// The machine's load, sampled while a client subscribes to it.
    machine_load: machine_load_requests::MachineLoadReads,
    /// What Settings › Storage's cleanup rules noted and are doing, besides the rules and the
    /// last run's report in `storage`.
    cleanups: workspace_cleanup::Cleanups,
    /// The pages agents published (design/artifacts), and the server that serves them to the
    /// browser, when its port could be had.
    artifacts: ArtifactStore,
    pages: Option<Pages>,
    artifacts_revision_sent: u64,
    registry: AgentRegistryStore,
    agent_settings: AgentSettingsStore,
    accounts: AccountStore,
    /// The accounts whose identity and limits are being read.
    reading_accounts: HashSet<(AgentId, Option<AccountId>)>,
    /// The accounts asked to be read while a read of them ran, read again once it ends.
    accounts_to_read_again: HashSet<(AgentId, Option<AccountId>)>,
    /// Held by each read of an account and each change to it, so two never run its agent's
    /// reader at once.
    account_locks: HashMap<(AgentId, Option<AccountId>), Arc<tokio::sync::Mutex<()>>>,
    /// Account sync's renewals, pulls and watched logins.
    account_sync: account_sync::AccountSyncState,
    /// The attempt each account's limit reset is on until the agent answers it, so a retry
    /// after a timeout (or a second click) is the same attempt and can't spend a second reset.
    limit_reset_attempts: HashMap<(AgentId, Option<AccountId>), String>,
    /// When the limit each account's agent last said a turn ran into resets (ACP's
    /// quota-exceeded error), for continuing at the reset ([`quota_reads`]).
    quota_limits: HashMap<(AgentId, Option<AccountId>), SystemTime>,
    /// The earliest reset each account's last read names, when it's read again, and the wait
    /// for it ([`usage_reads`]).
    reset_reads: HashMap<(AgentId, Option<AccountId>), (SystemTime, tokio::task::AbortHandle)>,
    /// The accounts whose last read failed, how long their timed reads wait, and the wait for
    /// the retry ([`usage_reads`]).
    usage_backoffs: HashMap<
        (AgentId, Option<AccountId>),
        (usage_reads::UsageBackoff, tokio::task::AbortHandle),
    >,
    /// Accounts made by Add Account that no read has found logged in yet: the first that does
    /// says whether the login is one already listed ([`usage_reads`]). Only these, so an
    /// account the user has had for a while is never taken for a duplicate and removed.
    added_accounts: HashSet<(AgentId, AccountId)>,
    /// When threads' turns ended with an error, until a read of their account since then says
    /// whether a limit stopped them ([`limit_waits`]).
    failed_turns: HashMap<ThreadId, Instant>,
    /// For readers that call a vendor's API.
    http_client: Arc<dyn http_client::HttpClient>,
    /// agentZ's skills, with the accounts that skip them as of the last sync.
    skills: Vec<Skill>,
    /// Whether `skills` was synced since the folder was last read.
    skills_synced: bool,
    /// Where the last sync linked them, and the accounts' revision then.
    skill_targets_synced: Vec<skills::SkillTarget>,
    skill_accounts_revision: u64,
    /// agentZ's MCP servers, given to every session opened.
    mcp_servers: Vec<McpServer>,
    /// The machine's OAuth sign-ins to them (design/mcp-auth); the public half of them is
    /// `mcp_servers`' `sign_in`.
    mcp_auth: crate::mcp_auth::SignIns,
    threads: HashMap<ThreadId, AgentThread>,
    login_sessions: HashMap<u64, LoginSession>,
    next_login_session_id: u64,
    /// Bumped each time a status command runs for an account, so an older check can't overwrite a
    /// newer one.
    login_check_generations: HashMap<(AgentId, Option<AccountId>), u64>,
    terminals: Terminals,
    /// Workspace mode's shells, just made terminal threads (`workspace_shells.rs`).
    kept_shells: Option<workspace_shells::KeptShells>,
    /// The kind of machine this is, as detected and as chosen.
    machine_icon: MachineIcon,
    /// How threads are titled, and the CLIs found to do it.
    title_generation: TitleGenerationState,
    title_generation_path: Option<std::ffi::OsString>,
    /// The titles being asked for, and the threads whose title couldn't be generated. Those that
    /// got one say so themselves ([`projects::Thread::has_generated_title`]).
    title_tries: HashMap<ThreadId, title_requests::TitleTry>,
    /// Days of inactivity after which threads are archived ([`Self::archive_stale_threads`]).
    auto_archive_days: Option<u32>,
    /// How many delegated tasks a thread runs at once ([`Self::place_under_limit`]); `None`
    /// is no limit.
    subthread_limit: Option<u32>,
    /// The tasks let start whose subthreads aren't there yet.
    starting_tasks: subthread_limit::StartingTasks,
    /// The catalog tools that change without asking ([`Self::always_allows`]).
    always_allowed_tools: Vec<String>,
    /// The files that couldn't be read whole at the start, until an app has told the user.
    unreadable_files: Vec<projects::UnreadableFile>,
    /// Shared's model preferences for each agent, the app's.
    model_preferences: BTreeMap<AgentId, agentz_protocol::models::ModelPreferences>,
    /// Agents are told agentZ takes their predictions of the next prompt.
    prompt_suggestions: bool,
    /// The workflows followed, by their run's folder ([`workflow_runs`]): the thread whose agent
    /// runs each, and the tool call.
    workflow_runs: std::collections::HashMap<std::path::PathBuf, (ThreadId, String)>,
    /// What agents still ask for in a mode that approves everything is allowed.
    approve_in_bypass: bool,
    /// Agents use their own subagents for same-agent work they split off by themselves.
    native_subagents: bool,
    /// The user's own instructions, which every account loads (design/skills-sharing topic
    /// 5 C, [`server::instructions`]).
    instructions: agentz_protocol::instructions::Instructions,
    /// The accounts whose instructions file isn't agentZ's to write.
    instructions_warnings: Vec<AgentAccount>,
    /// Whether the instructions were carried into the accounts' files since the agents or
    /// accounts last changed, and the accounts' revision then.
    instructions_synced: bool,
    instructions_accounts_revision: u64,
    /// Ended tasks whose changes are being read, announced once they're known.
    reading_task_changes: HashSet<ThreadId>,
    /// The questions of each running task its parent was woken to, or given by a wait.
    told_questions: HashMap<ThreadId, HashSet<u64>>,
    /// Since when each running task's turn ended with a tool call left running, which holds
    /// its end for a while (`Server::task_goes_on`).
    left_running_since: HashMap<ThreadId, Instant>,
    /// When unfinished tasks are next looked at, for a hold on their end that runs out.
    tasks_looked_at: Option<Instant>,
    clients: HashMap<ClientId, Client>,
    /// What clients get for the values of variables and headers.
    stand_ins: agentz_protocol::withheld::StandIns,
    // What session subscribers were last sent.
    projects_revision_sent: u64,
    /// The projects as of [`Self::projects_revision_sent`], which updates are made from.
    projects_sent: ProjectsSnapshot,
    /// Which threads each update since a while changed, for clients that resume their copy
    /// of the projects.
    projects_log: session_resume::ProjectsLog,
    /// Copies of threads clients let go of, for them to resume.
    kept_copies: thread_copies::KeptCopies,
    registry_sent: RegistrySnapshot,
    agent_settings_revision_sent: u64,
    accounts_revision_sent: u64,
    /// The accounts as of [`Self::accounts_revision_sent`], which updates are made from.
    accounts_sent: BTreeMap<AgentId, agentz_protocol::accounts::AgentAccounts>,
    skills_sent: Vec<Skill>,
    instructions_sent: agentz_protocol::instructions::Instructions,
    instructions_warnings_sent: Vec<AgentAccount>,
    mcp_servers_sent: Vec<McpServer>,
    machine_icon_sent: MachineIcon,
    /// Whether clients were last told the Agent HTTPS exit listens.
    https_exit_sent: bool,
    title_generation_sent: TitleGenerationState,
    storage_sent: Storage,
    /// The network listener, pairing and devices (Settings › Sharing).
    network: crate::network::Network,
    /// The route to other machines' Agent HTTPS exits, for accounts with a Network exit.
    exit_routes: crate::exit_route::ExitRoutes,
    registry_changed: bool,
    changed_connections: HashSet<ConnectionId>,
    /// The server's loop runs again soon to send clients what their threads held back.
    thread_frame_scheduled: bool,
    /// What each thread's session last taught its account it offers
    /// ([`Self::thread_changed`]), so a thread whose offers stay as they were doesn't teach
    /// them again over what another session of the account taught since.
    taught_offers: HashMap<ConnectionId, thread_changes::Offers>,
    /// The skills each thread's account started its running turn with, so its end finds the
    /// ones the turn made (design/skills-sharing topic 2 B).
    skill_baselines: HashMap<ThreadId, thread_changes::SkillBaseline>,
    /// The project-skills reconcile each next one is queued behind, so two never write the
    /// same `info/exclude` at once ([`Self::sync_checkout_skills`]).
    project_skills_tail: Option<futures::future::Shared<futures::future::BoxFuture<'static, ()>>>,
    /// Why each checkout's last reconcile failed, for the project's page to say.
    project_skills_failures: Arc<parking_lot::Mutex<BTreeMap<PathBuf, String>>>,
    /// The repository work each Add from GitHub… and skill's Update is queued behind
    /// ([`repo_skill_requests`]), so they land on the skills in request order.
    repo_skills_tail: Option<futures::channel::oneshot::Receiver<()>>,
    /// When the daily repository check last started, beside `skills-check.json`.
    repo_skills_checked_at: Option<Instant>,
    /// The commit each skill's source was last found at, with the source then, by the skill's
    /// name: a check with the source still there has nothing to fetch.
    repo_skills_looked_at: BTreeMap<String, (agentz_protocol::skills::SkillSource, String)>,
    /// When each draft no client has open is removed, unless something is typed in it (see
    /// [`Self::sweep_drafts`]).
    draft_due: HashMap<ThreadId, Instant>,
    /// When a sweep of them is due.
    draft_sweep_at: Option<Instant>,
    /// Since when each running agent has had nothing to do, sent nothing, and no client watching
    /// its thread (see [`Self::stop_idle_agents`]).
    agents_idle_since: HashMap<ThreadId, Instant>,
    /// When the next of them is due to stop.
    agent_sweep_at: Option<Instant>,
    /// Where each running agent connected from ([`Self::leave_dead_connection`]).
    pub(crate) agent_connections: dead_connections::AgentConnections,
    /// The agents that restart on a new version once what they left running ends.
    updates_waiting_for_commands: agent_updates::CommandWaits,
    /// The [`AgentThread::conversation_revision`] each running thread's transcript was last
    /// saved or loaded at.
    saved_transcripts: HashMap<ThreadId, u64>,
    /// When each running thread's transcript is due to be saved, and how long it was last.
    transcript_saves: HashMap<ThreadId, agent_upkeep::TranscriptSave>,
    /// Writes and removes transcripts off the event loop, in the order each thread changed.
    transcript_saver: crate::transcripts::TranscriptSaver,
    /// The threads' messages as Go To's search last read them ([`message_searches`]).
    message_index: std::sync::Arc<std::sync::Mutex<crate::message_search::MessageIndex>>,
    /// Writes and removes attachments off the event loop, in the order they changed.
    attachment_writer: AttachmentWriter,
    /// When the next of [`Self::transcript_saves`] is due.
    transcript_save_at: Option<Instant>,
    /// What a restart would cut short, and what the last one did ([`restarts`]).
    restarts: restarts::Restarts,
    /// Holds the machine awake while agents work ([`Self::keep_awake`]).
    keep_awake: KeepAwake,
    stopping: bool,
    /// Pass the stores' and threads' background results on to `inputs`.
    forwarders: JoinSet<()>,
}

/// The first line of the first prompt, shortened only when it's very long.
fn thread_title_from_prompt(prompt: &str) -> String {
    let first_line = prompt.lines().next().unwrap_or_default().trim();
    if first_line.chars().count() <= MAX_THREAD_TITLE_CHARS {
        return first_line.to_string();
    }
    let shortened: String = first_line
        .chars()
        .take(MAX_THREAD_TITLE_CHARS - 1)
        .collect();
    format!("{}…", shortened.trim_end())
}

#[cfg(test)]
mod tests {
    use super::{MAX_THREAD_TITLE_CHARS, thread_title_from_prompt};

    #[test]
    fn thread_titles() {
        assert_eq!(
            thread_title_from_prompt("Fix the login bug\nmore detail"),
            "Fix the login bug"
        );
        let sentence = "i want you to draft a plan to improve a couple of bugs and things, for now \
            just use temp dir, i'll give you bugs one by one";
        assert_eq!(thread_title_from_prompt(sentence), sentence);
        let long = "a".repeat(MAX_THREAD_TITLE_CHARS * 2);
        let title = thread_title_from_prompt(&long);
        assert_eq!(title.chars().count(), MAX_THREAD_TITLE_CHARS);
        assert!(title.ends_with('…'));
    }
}
