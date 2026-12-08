//! The state the server owns, and how requests and background results change it.

mod account_requests;
mod acp_v2;
mod artifact_requests;
mod attachment_requests;
mod auto_archive;
mod chats;
mod cloud_requests;
mod copy_reads;
mod custom_agents;
mod favicon_reads;
mod git_requests;
#[cfg(unix)]
mod hand_off;
mod key_logins;
mod limit_waits;
mod login_checks;
mod mcp_over_acp;
mod mcp_server_requests;
mod model_preferences;
mod prompt_requests;
mod queue_requests;
mod session_requests;
mod skill_requests;
mod space_requests;
mod storage_reads;
mod subagents;
mod subthread_limit;
mod subthread_roles;
mod terminal_requests;
mod title_requests;
mod tools;
mod usage_reads;
mod workspace_cleanup;
mod workspace_requests;
mod workspace_setup;

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::future::Future;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64};
use std::time::{Duration, Instant, SystemTime};

use agent_client_protocol::v1::schema as acp;
use agent_thread::{AgentThread, AgentThreadEvent, Attachments, ThreadMessage, ThreadView};
use agentz_protocol::accounts::{AccountId, AgentAccount};
use agentz_protocol::agents::{
    AgentId, AgentListing, AgentSettings, InstallState, RegistryAgentMetadata, RegistrySnapshot,
};
use agentz_protocol::diff::{DiffScope, RestoreAvailability, ThreadDiff};
use agentz_protocol::mcp_servers::{AGENTZ_SERVER_NAME, McpServer};
use agentz_protocol::skills::Skill;
use agentz_protocol::storage::{Storage, WorkspaceCleanup};
use agentz_protocol::terminal::{TerminalFrame, TerminalKey};
use agentz_protocol::thread::ThreadAgent;
use agentz_protocol::title_generation::TitleGenerationState;
use agentz_protocol::{
    AgentSettingsChange, ConnectionId, ErrorResponse, Event, MachineIcon, MachineInfo, Request,
    Response, ServerMessage, SessionSnapshot,
};
use anyhow::{Context as _, Result, anyhow};
use collections::{HashMap, HashSet};
use futures::channel::mpsc;
use futures::{FutureExt as _, StreamExt as _};
use gpui_shared_string::SharedString;
use projects::{ProjectId, ProjectStore, ProjectsSnapshot, ThreadCreator, ThreadId};
use registry::{AgentRegistryStore, CommandFuture, RegistryMessage};
use serde::{Deserialize, Serialize};
use tokio::task::JoinSet;
use util::ResultExt as _;

use crate::accounts::{self, AccountStore};
use crate::agent_settings::AgentSettingsStore;
use crate::artifacts::ArtifactStore;
use crate::browser;
use crate::checkpoints::Checkpoints;
use crate::continuations;
use crate::keep_awake::KeepAwake;
use crate::machine_kind;
use crate::mcp_servers;
use crate::pages::{self, Pages};
use crate::repositories::{self, RepositoryChecks};
use crate::skills;
use crate::spaces::SpaceStore;
use crate::transcripts;
use crate::{AgentControl, CustomAgent, ServerConfig};
use terminal_requests::Terminals;
use tools::{PendingToolCall, ToolResults};

/// The views cut a title to the room they have; this only bounds a long pasted line, so the
/// header shows and renames the whole first line.
const MAX_THREAD_TITLE_CHARS: usize = 256;
/// t3code sweeps every project each minute; lookups that aren't stale are skipped.
const REPOSITORY_SWEEP_INTERVAL: Duration = Duration::from_secs(60);
/// How often the branches checked out where projects and threads work, projects' icons, and
/// how combined projects' copies stand in git are read again, so a change made outside agentZ
/// shows soon.
const GIT_HEAD_INTERVAL: Duration = Duration::from_secs(5);

pub(crate) type ClientId = u64;

pub(crate) enum Input {
    Connected {
        client: ClientId,
        outgoing: mpsc::UnboundedSender<ServerMessage>,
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
#[derive(Serialize, Deserialize)]
pub(crate) struct FollowUp {
    text: String,
    from: ThreadCreator,
    /// The subthread whose end this announces.
    task: Option<ThreadId>,
    /// The subthread and question this wakes the parent to, which it isn't sent once the
    /// question was answered or dismissed.
    question: Option<(ThreadId, u64)>,
}

struct Client {
    outgoing: mpsc::UnboundedSender<ServerMessage>,
    subscribed_to_session: bool,
    /// What the client has been sent of each thread it subscribed to.
    threads: HashMap<ConnectionId, ThreadView>,
    /// And of each terminal it watches.
    terminals: HashMap<TerminalKey, TerminalFrame>,
}

/// An agent started only to log in or out, from its settings.
struct LoginSession {
    agent_id: AgentId,
    account: Option<AccountId>,
    owner: ClientId,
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
    terminal_shell: Option<String>,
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
    pausing_threads: HashSet<ThreadId>,
    /// Set once it's done, as the server stops.
    handed_off: Arc<AtomicBool>,
    /// The tool credentials, each given to one thread's agent for its MCP server (the bridge's,
    /// or the server id on its ACP connection). Dropped with the agent.
    tool_sessions: HashMap<String, ThreadId>,
    follow_ups: HashMap<ThreadId, VecDeque<FollowUp>>,
    /// Threads handed off to a new workspace, with their continuation prompts, whose agents
    /// restart there once their turn ends.
    moving_threads: HashMap<ThreadId, Option<String>>,
    /// Tool calls waiting for a thread, answered as soon as it's ready or their time is up.
    pending_tool_calls: Vec<PendingToolCall>,
    /// Messages waiting for the threads they mention to load.
    pending_prompts: Vec<prompt_requests::PendingPrompt>,
    pending_mention_reads: Vec<prompt_requests::PendingMentionRead>,
    /// First messages waiting for their thread's new worktree or pasture.
    workspace_setups: HashMap<ThreadId, workspace_setup::SetupRun>,
    /// Threads whose new workspace's branch is renamed after their title once they have one,
    /// with the workspace.
    branches_to_name: HashMap<ThreadId, PathBuf>,
    /// The connections of messages whose files and images are being read, one for each.
    reading_prompts: Vec<ConnectionId>,
    /// The messages the user queued for each thread.
    queues: queue_requests::Queues,
    tool_results: ToolResults,
    /// Tool calls for other machines, relayed through app clients.
    relays: tools::Relays,
    projects: ProjectStore,
    repository_checks: RepositoryChecks,
    /// The folders whose branches were last read, so a new one is read at once.
    git_head_folders: BTreeSet<PathBuf>,
    reading_git_heads: bool,
    /// The projects whose folders were last looked in for an icon, with the icon file chosen
    /// for each then, so a new project or a new choice is looked at at once.
    favicon_projects: BTreeMap<ProjectId, Option<PathBuf>>,
    reading_favicons: bool,
    reading_copy_statuses: bool,
    /// What agentZ keeps on the machine, as last measured, for Settings › Storage.
    storage: Storage,
    storage_reads: storage_reads::StorageReads,
    cloud: cloud_requests::CloudStore,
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
    /// Held by each read of an account and each change to it, so two never run its agent's
    /// reader at once.
    account_locks: HashMap<(AgentId, Option<AccountId>), Arc<tokio::sync::Mutex<()>>>,
    /// The attempt each account's limit reset is on until the agent answers it, so a retry
    /// after a timeout (or a second click) is the same attempt and can't spend a second reset.
    limit_reset_attempts: HashMap<(AgentId, Option<AccountId>), String>,
    /// The earliest reset each account's last read names, when it's read again, and the wait
    /// for it ([`usage_reads`]).
    reset_reads: HashMap<(AgentId, Option<AccountId>), (SystemTime, tokio::task::AbortHandle)>,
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
    threads: HashMap<ThreadId, AgentThread>,
    login_sessions: HashMap<u64, LoginSession>,
    next_login_session_id: u64,
    /// Bumped each time a status command runs for an account, so an older check can't overwrite a
    /// newer one.
    login_check_generations: HashMap<(AgentId, Option<AccountId>), u64>,
    terminals: Terminals,
    spaces: SpaceStore,
    /// The kind of machine this is, as detected and as chosen.
    machine_icon: MachineIcon,
    /// How threads are titled, and the CLIs found to do it.
    title_generation: TitleGenerationState,
    title_generation_path: Option<std::ffi::OsString>,
    /// Threads a title was generated for, or is being: once each, and then the agent's own
    /// titles don't replace it.
    generated_titles: HashSet<ThreadId>,
    /// Days of inactivity after which threads are archived ([`Self::archive_stale_threads`]).
    auto_archive_days: Option<u32>,
    /// How many delegated tasks a thread runs at once ([`Self::start_queued_tasks`]).
    subthread_limit: u32,
    /// What each role of delegated task runs on.
    subthread_roles: agentz_protocol::subthread_roles::SubthreadRoles,
    /// Shared's model preferences for each agent, the app's.
    model_preferences: BTreeMap<AgentId, agentz_protocol::models::ModelPreferences>,
    /// Agents are asked for ACP v2 before v1.
    acp_v2: bool,
    /// Ended tasks whose changes are being read, announced once they're known.
    reading_task_changes: HashSet<ThreadId>,
    /// The questions of each running task its parent was woken to, or given by a wait.
    told_questions: HashMap<ThreadId, HashSet<u64>>,
    clients: HashMap<ClientId, Client>,
    // What session subscribers were last sent.
    projects_revision_sent: u64,
    /// The projects as of [`Self::projects_revision_sent`], which updates are made from.
    projects_sent: ProjectsSnapshot,
    spaces_revision_sent: u64,
    registry_sent: RegistrySnapshot,
    agent_settings_revision_sent: u64,
    accounts_revision_sent: u64,
    skills_sent: Vec<Skill>,
    mcp_servers_sent: Vec<McpServer>,
    machine_icon_sent: MachineIcon,
    title_generation_sent: TitleGenerationState,
    storage_sent: Storage,
    cloud_revision_sent: u64,
    registry_changed: bool,
    changed_connections: HashSet<ConnectionId>,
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
    /// The [`AgentThread::conversation_revision`] each running thread's transcript was last
    /// saved or loaded at.
    saved_transcripts: HashMap<ThreadId, u64>,
    /// Transcripts that changed are saved soon.
    transcript_save_scheduled: bool,
    /// Holds the machine awake while agents work ([`Self::keep_awake`]).
    keep_awake: KeepAwake,
    stopping: bool,
    /// Pass the stores' and threads' background results on to `inputs`.
    forwarders: JoinSet<()>,
}

/// How long a draft with nothing typed may go unwatched, once the user leaves it, before it's
/// removed: long enough for a view to be rebuilt.
const LEAVE_GRACE: Duration = Duration::from_secs(3);
/// The same, for one just made or found at start: the client opening it may be far away.
const OPEN_GRACE: Duration = Duration::from_secs(60);
/// How long a thread's agent keeps running with nothing to do and no client watching it
/// (t3code's idle timeout). An archived thread's stops after [`LEAVE_GRACE`], which lets a view
/// be rebuilt.
const AGENT_IDLE_TIMEOUT: Duration = Duration::from_secs(30 * 60);
/// How soon a changed conversation is saved: what a crash of the server can lose of it.
const TRANSCRIPT_SAVE_DELAY: Duration = Duration::from_secs(2);

impl Server {
    pub(crate) fn new(
        runtime: tokio::runtime::Handle,
        config: ServerConfig,
        machine: MachineInfo,
        inputs: mpsc::UnboundedSender<Input>,
        next_client_id: Arc<AtomicU64>,
        handed_off: Arc<AtomicBool>,
    ) -> Result<Self> {
        let data_dir = config.data_dir;
        // Started empty instead, the server would take every thread for deleted, and remove
        // their transcripts and attachments as it starts.
        let mut projects = ProjectStore::load(Some(data_dir.join("state.json")))
            .context("the threads can't be read, so the server won't start")?;
        projects.set_chats_folder(data_dir.join("chats"));
        tools::interrupt_unfinished_tasks(&mut projects);
        let agent_settings = AgentSettingsStore::load(
            Some(data_dir.join("agents").join("settings.json")),
            Some(&data_dir.join("settings.json")),
        );
        let accounts = AccountStore::load(Some(data_dir.join("agents").join("accounts.json")));
        let mcp_servers = mcp_servers::load(&data_dir).log_err().unwrap_or_default();
        let http_client = config.http_client;
        let (mut registry, registry_inbox) = AgentRegistryStore::new(
            runtime.clone(),
            http_client.clone(),
            config.shell_environment_ready.clone(),
            registry_dir(&data_dir),
            data_dir.join("node"),
        );
        registry.refresh_if_stale();
        let spaces = SpaceStore::load(Some(data_dir.join("spaces.json")));
        let cloud = cloud_requests::CloudStore::load(
            Some(data_dir.join("cloud.json")),
            config.cloud_path,
            cloud::OwnKey::new(data_dir.join("cloud").join("id_ed25519")),
        );
        let mut queues = queue_requests::Queues::load(data_dir.join("queues.json"));
        queues.retain(|thread_id| projects.thread(thread_id).is_some());
        let machine_icon = MachineIcon {
            detected: None,
            chosen: machine_kind::load_choice(&data_dir.join("machine.json")),
        };
        let title_generation = TitleGenerationState {
            settings: crate::title_generation::load(&data_dir)
                .log_err()
                .unwrap_or_default(),
            providers: Vec::new(),
        };
        let auto_archive_days = auto_archive::load(&data_dir).log_err().flatten();
        let subthread_limit = subthread_limit::load(&data_dir)
            .log_err()
            .unwrap_or(agentz_protocol::DEFAULT_SUBTHREAD_LIMIT);
        let acp_v2 = acp_v2::load(&data_dir).log_err().unwrap_or(false);
        let subthread_roles = subthread_roles::load(&data_dir)
            .log_err()
            .unwrap_or_default();
        let model_preferences = model_preferences::load(&data_dir)
            .log_err()
            .unwrap_or_default();
        let cleanup_file = workspace_cleanup::load(&data_dir)
            .log_err()
            .unwrap_or_default();
        let artifacts = ArtifactStore::load(&data_dir);
        let artifact_pages = pages::start(&runtime, &data_dir, inputs.clone());
        let browser_programs = config.agent_control.as_ref().and_then(|control| {
            let directory = data_dir.join("browser");
            browser::install(&directory, &control.executable)
                .log_err()
                .map(|()| directory)
        });
        let mut server = Self {
            runtime,
            inputs,
            next_client_id,
            machine,
            data_dir,
            custom_agents: config.custom_agents,
            agent_control: config.agent_control,
            browser_programs,
            hands_pages_to_clients: config.hands_pages_to_clients,
            terminal_shell: config.terminal_shell,
            shell_environment_ready: config.shell_environment_ready,
            #[cfg(unix)]
            listener: config.listener,
            handing_off: false,
            #[cfg(unix)]
            pending_hand_off: None,
            pausing_threads: HashSet::default(),
            handed_off,
            tool_sessions: HashMap::default(),
            follow_ups: HashMap::default(),
            moving_threads: HashMap::default(),
            pending_tool_calls: Vec::new(),
            pending_prompts: Vec::new(),
            pending_mention_reads: Vec::new(),
            workspace_setups: HashMap::default(),
            branches_to_name: HashMap::default(),
            reading_prompts: Vec::new(),
            queues,
            tool_results: ToolResults::default(),
            relays: tools::Relays::default(),
            projects_revision_sent: projects.revision(),
            projects_sent: projects.snapshot(),
            registry_sent: RegistrySnapshot::default(),
            agent_settings_revision_sent: agent_settings.revision(),
            accounts_revision_sent: accounts.revision(),
            skills_sent: Vec::new(),
            mcp_servers_sent: mcp_servers.clone(),
            projects,
            repository_checks: RepositoryChecks::default(),
            git_head_folders: BTreeSet::new(),
            reading_git_heads: false,
            favicon_projects: BTreeMap::new(),
            reading_favicons: false,
            reading_copy_statuses: false,
            storage: Storage {
                cleanup: WorkspaceCleanup {
                    rules: cleanup_file.rules.clone(),
                    last_run: cleanup_file.last_run.clone(),
                    running: false,
                },
                ..Storage::default()
            },
            storage_reads: storage_reads::StorageReads::default(),
            cloud,
            cleanups: workspace_cleanup::Cleanups::new(&cleanup_file),
            artifacts,
            pages: artifact_pages,
            artifacts_revision_sent: 0,
            registry,
            agent_settings,
            accounts,
            reading_accounts: HashSet::default(),
            account_locks: HashMap::default(),
            limit_reset_attempts: HashMap::default(),
            reset_reads: HashMap::default(),
            added_accounts: HashSet::default(),
            failed_turns: HashMap::default(),
            http_client,
            skills: Vec::new(),
            skills_synced: false,
            skill_targets_synced: Vec::new(),
            skill_accounts_revision: 0,
            mcp_servers,
            threads: HashMap::default(),
            login_sessions: HashMap::default(),
            next_login_session_id: 1,
            login_check_generations: HashMap::default(),
            terminals: Terminals::default(),
            spaces_revision_sent: spaces.revision(),
            spaces,
            machine_icon_sent: machine_icon.clone(),
            machine_icon,
            title_generation_sent: title_generation.clone(),
            title_generation,
            storage_sent: Storage::default(),
            cloud_revision_sent: 0,
            title_generation_path: config.title_generation_path,
            generated_titles: HashSet::default(),
            auto_archive_days,
            subthread_limit,
            subthread_roles,
            model_preferences,
            acp_v2,
            reading_task_changes: HashSet::default(),
            told_questions: HashMap::default(),
            clients: HashMap::default(),
            registry_changed: false,
            changed_connections: HashSet::default(),
            draft_due: HashMap::default(),
            agents_idle_since: HashMap::default(),
            agent_sweep_at: None,
            draft_sweep_at: None,
            saved_transcripts: HashMap::default(),
            transcript_save_scheduled: false,
            keep_awake: KeepAwake::new(config.keep_awake),
            stopping: false,
            forwarders: JoinSet::new(),
        };
        let sharing_to_start: Vec<AgentId> = server
            .accounts
            .all()
            .iter()
            .filter(|(_, accounts)| accounts.shared.is_none() && !accounts.accounts.is_empty())
            .map(|(agent_id, _)| agent_id.clone())
            .collect();
        for agent_id in sharing_to_start {
            server.start_account_sharing(&agent_id);
        }
        server.forward(registry_inbox, Input::Registry);
        server.registry_sent = server.registry_snapshot();
        server.list_skills();
        server.skills_sent = server.skills.clone();
        server.refresh_repositories();
        #[cfg(unix)]
        if let Some(handed_over) = config.handed_over {
            let crate::handoff::HandedOver {
                manifest,
                ptys,
                agent_pipes,
            } = handed_over;
            server.adopt_terminals(manifest.terminals, manifest.palette, ptys);
            server.adopt_agents(manifest.agents, agent_pipes);
            server.follow_ups = manifest
                .follow_ups
                .into_iter()
                .map(|(thread_id, follow_ups)| (thread_id, follow_ups.into()))
                .collect();
        }
        server.restore_spaces();
        let opened_by = Instant::now() + OPEN_GRACE;
        for thread in server.projects.threads() {
            if thread.is_draft {
                server.draft_due.insert(thread.id, opened_by);
            }
        }
        for thread_id in continuations::list(&server.data_dir) {
            if server.projects.thread(thread_id).is_none() {
                continuations::remove(&server.data_dir, thread_id).log_err();
            }
        }
        // Those of threads removed along with their project.
        let orphaned = Attachments::threads_with_attachments(&server.data_dir)
            .into_iter()
            .filter(|thread_id| server.projects.thread(*thread_id).is_none())
            .collect();
        server.delete_attachments(orphaned);
        for thread_id in transcripts::list(&server.data_dir) {
            if server.projects.thread(thread_id).is_none() {
                transcripts::remove(&server.data_dir, thread_id).log_err();
            }
        }
        server.sweep_drafts();
        server.archive_stale_threads();
        server.spawn_then(machine_kind::detect(), |server, detected| {
            server.machine_icon.detected = detected;
        });
        server.find_title_providers();
        let inputs = server.inputs.clone();
        server.runtime.spawn(async move {
            loop {
                tokio::time::sleep(REPOSITORY_SWEEP_INTERVAL).await;
                let sweep = Input::Run(Box::new(|server: &mut Server| {
                    server.refresh_repositories()
                }));
                if inputs.unbounded_send(sweep).is_err() {
                    break;
                }
            }
        });
        let inputs = server.inputs.clone();
        server.runtime.spawn(async move {
            loop {
                tokio::time::sleep(GIT_HEAD_INTERVAL).await;
                let refresh = Input::Run(Box::new(|server: &mut Server| {
                    server.refresh_git_heads();
                    server.refresh_favicons();
                    server.refresh_copy_statuses();
                }));
                if inputs.unbounded_send(refresh).is_err() {
                    break;
                }
            }
        });
        let inputs = server.inputs.clone();
        server.runtime.spawn(async move {
            loop {
                tokio::time::sleep(auto_archive::AUTO_ARCHIVE_INTERVAL).await;
                let sweep = Input::Run(Box::new(|server: &mut Server| {
                    server.archive_stale_threads()
                }));
                if inputs.unbounded_send(sweep).is_err() {
                    break;
                }
            }
        });
        let inputs = server.inputs.clone();
        server.runtime.spawn(async move {
            tokio::time::sleep(workspace_cleanup::FIRST_CLEANUP_DELAY).await;
            loop {
                let cleanup =
                    Input::Run(Box::new(|server: &mut Server| server.clean_up_workspaces()));
                if inputs.unbounded_send(cleanup).is_err() {
                    break;
                }
                tokio::time::sleep(workspace_cleanup::CLEANUP_INTERVAL).await;
            }
        });
        let inputs = server.inputs.clone();
        server.runtime.spawn(async move {
            loop {
                tokio::time::sleep(storage_reads::STORAGE_CHECK_INTERVAL).await;
                let refresh = Input::Run(Box::new(|server: &mut Server| server.refresh_storage()));
                if inputs.unbounded_send(refresh).is_err() {
                    break;
                }
            }
        });
        let inputs = server.inputs.clone();
        server.runtime.spawn(async move {
            loop {
                tokio::time::sleep(tools::REMOTE_TASK_POLL_INTERVAL).await;
                let poll = Input::Run(Box::new(|server: &mut Server| server.poll_remote_tasks()));
                if inputs.unbounded_send(poll).is_err() {
                    break;
                }
            }
        });
        server.refresh_git_heads();
        server.refresh_favicons();
        server.start_usage_refreshes();
        server.resume_limit_waits();
        Ok(server)
    }

    /// Looks up the repository of each project whose last lookup is stale. A lookup git
    /// couldn't answer keeps the repository the project had: dropping it would take the
    /// project out of its combined project, and other machines' agents would lose its
    /// checkout here.
    fn refresh_repositories(&mut self) {
        let paths = self
            .projects
            .projects()
            .iter()
            .map(|project| project.path.clone());
        for path in self.repository_checks.take_due(paths, Instant::now()) {
            let resolved = repositories::resolve(path.clone());
            self.spawn_then(resolved, move |server, resolved| {
                server.repository_checks.finish(
                    path.clone(),
                    matches!(resolved, Ok(Some(_))),
                    Instant::now(),
                );
                let repository = match resolved {
                    Ok(repository) => repository,
                    Err(error) => {
                        log::warn!(
                            "couldn't look up {}'s repository: {error:#}",
                            path.display()
                        );
                        return;
                    }
                };
                let project = server
                    .projects
                    .projects()
                    .iter()
                    .find(|project| project.path == path)
                    .map(|project| project.id);
                if let Some(project) = project {
                    server.projects.set_project_repository(project, repository);
                }
            });
        }
    }

    /// Reads the branch checked out in each folder projects and threads work in.
    fn refresh_git_heads(&mut self) {
        if self.reading_git_heads {
            return;
        }
        self.reading_git_heads = true;
        let folders: BTreeSet<PathBuf> = self.projects.git_head_folders().cloned().collect();
        let read = self.runtime.spawn_blocking(move || {
            let heads = folders
                .iter()
                .filter_map(|folder| Some((folder.clone(), repositories::read_git_head(folder)?)))
                .collect();
            (folders, heads)
        });
        self.spawn_then(read, |server, read| {
            server.reading_git_heads = false;
            if let Some((folders, heads)) = read.log_err() {
                server.git_head_folders = folders;
                server.projects.set_git_heads(heads);
            }
        });
    }

    /// Reads the branches at once when a project, worktree, pasture or thread works in a folder
    /// that wasn't read yet.
    fn refresh_new_git_heads(&mut self) {
        let has_new_folder = self
            .projects
            .git_head_folders()
            .any(|folder| !self.git_head_folders.contains(folder));
        if has_new_folder {
            self.refresh_git_heads();
        }
    }

    pub(crate) async fn run(mut self, mut inbox: mpsc::UnboundedReceiver<Input>) {
        self.resume_cloud_watch();
        while let Some(input) = inbox.next().await {
            self.handle(input);
            // Take whatever else has arrived, so a burst of agent output is sent as one update.
            while let Ok(input) = inbox.try_recv() {
                self.handle(input);
            }
            self.send_changes();
            self.keep_awake();
            if self.stopping {
                break;
            }
        }
        // A newer server took the threads, and keeps their transcripts now.
        if !self.handed_off.load(std::sync::atomic::Ordering::Acquire) {
            self.save_transcripts();
        }
        log::info!("shutting down");
    }

    fn forward<T: Send + 'static>(
        &mut self,
        mut inbox: mpsc::UnboundedReceiver<T>,
        input: impl Fn(T) -> Input + Send + 'static,
    ) {
        while self.forwarders.try_join_next().is_some() {}
        let inputs = self.inputs.clone();
        self.forwarders.spawn_on(
            async move {
                while let Some(message) = inbox.next().await {
                    if inputs.unbounded_send(input(message)).is_err() {
                        break;
                    }
                }
            },
            &self.runtime,
        );
    }

    fn handle(&mut self, input: Input) {
        match input {
            Input::Connected { client, outgoing } => {
                self.clients.insert(
                    client,
                    Client {
                        outgoing,
                        subscribed_to_session: false,
                        threads: HashMap::default(),
                        terminals: HashMap::default(),
                    },
                );
            }
            Input::Request {
                client,
                id,
                request:
                    Request::CallTool {
                        caller,
                        name,
                        arguments,
                    },
            } => self.call_tool(client, id, caller, name, arguments),
            Input::Request {
                client,
                id,
                request: Request::ThreadDiff { thread_id, scope },
            } => self.thread_diff(client, id, thread_id, scope),
            #[cfg(unix)]
            Input::Request {
                client,
                id,
                request: Request::HandOff { stop_running_turns },
            } => self.hand_off(client, id, stop_running_turns),
            Input::Request {
                client,
                id,
                request: Request::RestoreCheckpoint { thread_id, scope },
            } => self.restore_checkpoint(client, id, thread_id, scope),
            Input::Request {
                client,
                id,
                request:
                    request @ (Request::ListBranches { .. }
                    | Request::SwitchBranch { .. }
                    | Request::GitCommit { .. }),
            } => self.git_request(client, id, request),
            Input::Request {
                client,
                id,
                request: Request::ListAgentSessions { agent_id, account },
            } => self.list_agent_sessions(client, id, agent_id, account),
            Input::Request {
                client,
                id,
                request: Request::UseLimitReset { agent_id, account },
            } => self.use_limit_reset(client, id, agent_id, account),
            Input::Request {
                client,
                id,
                request:
                    Request::Authenticate {
                        connection,
                        method_id,
                        meta,
                    },
            } => self.authenticate(client, id, connection, method_id, meta),
            Input::Request {
                client,
                id,
                request: Request::ListFiles(thread_id),
            } => self.list_files(client, id, thread_id),
            Input::Request {
                client,
                id,
                request: Request::MentionedThread(thread_id),
            } => self.read_mentioned_thread(client, id, thread_id),
            Input::Request {
                client,
                id,
                request: Request::ProjectFavicon(project_id),
            } => self.project_favicon(client, id, project_id),
            Input::Request {
                client,
                id,
                request: Request::RegenerateTitle(thread_id),
            } => self.regenerate_title(client, id, thread_id),
            Input::Request {
                client,
                id,
                request: Request::ProjectImageFiles(project_id),
            } => self.project_image_files(client, id, project_id),
            Input::Request {
                client,
                id,
                request: Request::SaveCustomAgent(change),
            } => self.save_custom_agent(client, id, change),
            Input::Request {
                client,
                id,
                request: Request::ClearStorage(cache),
            } => self.clear_storage(client, id, cache),
            Input::Request {
                client,
                id,
                request: Request::CleanUpNow,
            } => self.clean_up_now(client, id),
            Input::Request {
                client,
                id,
                request: Request::CheckCloud,
            } => self.check_cloud(client, id),
            Input::Request {
                client,
                id,
                request:
                    Request::ChangeCloudMachine {
                        provider,
                        machine,
                        change,
                    },
            } => self.change_cloud_machine(client, id, provider, machine, change),
            Input::Request {
                client,
                id,
                request: Request::CreateCloudMachine { provider, machine },
            } => self.create_cloud_machine(client, id, provider, machine),
            Input::Request {
                client,
                id,
                request: Request::CloudSshOptions { provider, machine },
            } => self.cloud_ssh_options(client, id, provider, machine),
            Input::Request {
                client,
                id,
                request: Request::CloudMachineDetails { provider, machine },
            } => self.cloud_machine_details(client, id, provider, machine),
            Input::Request {
                client,
                id,
                request:
                    Request::CloudMachineAction {
                        provider,
                        machine,
                        action,
                    },
            } => self.cloud_machine_action(client, id, provider, machine, action),
            Input::Request {
                client,
                id,
                request:
                    request @ (Request::AddAttachment { .. }
                    | Request::Attachment { .. }
                    | Request::ImageFile { .. }
                    | Request::UploadFile { .. }),
            } => self.attachment_request(client, id, request),
            Input::Respond { client, id, result } => {
                self.send(client, ServerMessage::Response { id, result })
            }
            Input::PageAsk(ask) => self.answer_page_ask(ask),
            Input::Run(then) => then(self),
            Input::Request {
                client,
                id,
                request:
                    request @ (Request::CreateThread { .. }
                    | Request::CreateTerminalThread { .. }
                    | Request::CreateWorkspacesThread { .. }
                    | Request::ProjectGit(_)
                    | Request::RepositoryCheckouts(_)
                    | Request::FetchOrigin(_)
                    | Request::CreateWorkspace { .. }
                    | Request::RemoveWorkspace { .. }
                    | Request::SyncWorkspace { .. }
                    | Request::BringBackWorkspace { .. }),
            } => self.workspace_request(client, id, request),
            Input::Request {
                client,
                id,
                request: Request::BrowseDirectories { partial_path },
            } => self.spawn_then(
                async move {
                    tokio::task::spawn_blocking(move || crate::directories::browse(&partial_path))
                        .await
                        .map_err(anyhow::Error::from)
                        .and_then(|listing| listing)
                },
                move |server, listing| {
                    server.respond(client, id, listing.map(Response::Directories))
                },
            ),
            Input::Request {
                client,
                id,
                request,
            } => {
                let result = self
                    .handle_request(client, request)
                    .map_err(|error| ErrorResponse {
                        message: format!("{error:#}"),
                    });
                // What the request changed goes first, so a client that hears back from, say,
                // `CreateThread` already has the thread.
                self.send_changes();
                self.send(client, ServerMessage::Response { id, result });
            }
            Input::Disconnected(client) => {
                self.clients.remove(&client);
                self.relays.client_gone(client);
                self.cloud_client_gone(client);
                // Nobody is left to see these login sessions.
                self.login_sessions
                    .retain(|_, login_session| login_session.owner != client);
                self.sweep_drafts();
            }
            Input::Registry(message) => {
                self.registry.handle(message);
                self.registry_changed = true;
                // Installed, removed, or the registry's list fetched again.
                self.storage_reads.agents_due = true;
            }
            Input::Shutdown => self.stopping = true,
            // The waiting calls are checked once this batch is handled.
            Input::ToolDeadline => {}
            Input::Terminal { key, serial, event } => self.terminal_event(key, serial, event),
            Input::AgentTerminal(thread_id, request) => {
                self.agent_terminal_request(thread_id, request)
            }
            Input::AgentMcp(request, responder) => self.answer_mcp_message(request, responder),
            Input::Thread(connection, message) => {
                let thread = match connection {
                    ConnectionId::Thread(id) => self.threads.get_mut(&id),
                    ConnectionId::LoginSession(id) => self
                        .login_sessions
                        .get_mut(&id)
                        .map(|login_session| &mut login_session.thread),
                };
                // Otherwise the thread was deleted or the login session closed.
                if let Some(thread) = thread {
                    thread.handle(message);
                    self.thread_changed(connection);
                    // Whatever the agent sends is activity, as for t3code's idle release: an
                    // agent can work after its turn ends (Claude Agent's background tasks).
                    if let ConnectionId::Thread(thread_id) = connection {
                        self.agents_idle_since.remove(&thread_id);
                    }
                }
            }
        }
    }

    fn handle_request(&mut self, client: ClientId, request: Request) -> Result<Response> {
        match request {
            Request::SubscribeSession => {
                // The other subscribers catch up first, so what's sent from now on is a change
                // from the snapshot this one gets.
                self.broadcast_projects();
                let client = self.client(client)?;
                let first = !client.subscribed_to_session;
                client.subscribed_to_session = true;
                // An app opened: what wasn't read lately is read now, then every 5 minutes.
                if first {
                    self.refresh_usage();
                }
                self.refresh_storage();
                Ok(Response::Session(SessionSnapshot {
                    projects: self.projects_sent.clone(),
                    registry: self.registry_snapshot(),
                    agent_settings: self.agent_settings.all().clone(),
                    accounts: self.accounts.all().clone(),
                    skills: self.skills.clone(),
                    mcp_servers: self.mcp_servers.clone(),
                    spaces: self.spaces.snapshot(),
                    machine_icon: self.machine_icon.clone(),
                    title_generation: self.title_generation.clone(),
                    storage: self.storage.clone(),
                    artifacts: self.artifacts_snapshot(),
                    cloud: self.cloud.snapshot().clone(),
                }))
            }
            Request::SubscribeThread(connection) => {
                self.client(client)?;
                let view = self.update_thread(connection, |thread| ThreadView::clone(thread))?;
                self.client(client)?
                    .threads
                    .insert(connection, view.clone());
                self.sweep_drafts();
                Ok(Response::Thread(view))
            }
            Request::UnsubscribeThread(connection) => {
                self.client(client)?.threads.remove(&connection);
                self.sweep_drafts();
                Ok(Response::Ok)
            }

            Request::AddProject { path } => {
                // Typed on another machine, so it may not exist here.
                // Collecting the components drops a trailing `/` left by completion.
                let path: PathBuf = crate::directories::expand_home(&path)
                    .components()
                    .collect();
                if !path.is_dir() {
                    return Err(anyhow!("{} isn't a folder here", path.display()));
                }
                let project = self.projects.add_project(path);
                self.refresh_repositories();
                Ok(Response::ProjectAdded(project))
            }
            Request::SetProjectName { project_id, name } => {
                self.projects.set_project_name(project_id, &name);
                Ok(Response::Ok)
            }
            Request::SetProjectIcon { project_id, icon } => {
                self.projects.set_project_icon(project_id, icon);
                Ok(Response::Ok)
            }
            Request::RemoveProject(project_id) => {
                let threads = self
                    .projects
                    .threads()
                    .iter()
                    .filter(|thread| thread.project_id == project_id)
                    .map(|thread| thread.id)
                    .collect::<Vec<_>>();
                for thread_id in &threads {
                    self.queues.remove(*thread_id);
                }
                self.delete_attachments(threads.clone());
                self.delete_checkpoints(threads);
                self.projects.remove_project(project_id);
                Ok(Response::Ok)
            }
            Request::SetScope(scope) => {
                self.projects.set_scope(scope);
                Ok(Response::Ok)
            }
            Request::SetThreadOrder(order) => {
                self.projects.set_thread_order(order);
                Ok(Response::Ok)
            }
            Request::ToggleArchivedExpanded => {
                self.projects.toggle_archived_expanded();
                Ok(Response::Ok)
            }
            Request::ToggleWorkspacesExpanded => {
                self.projects.toggle_workspaces_expanded();
                Ok(Response::Ok)
            }
            Request::MoveToAgents(thread_id) => {
                self.move_to_agents(thread_id)?;
                Ok(Response::Ok)
            }

            Request::RenameThread { thread_id, title } => {
                self.existing_thread(thread_id)?;
                // An agent that keeps session titles has the new one too, as in Zed.
                if let Some(thread) = self.threads.get_mut(&thread_id)
                    && !thread.is_paused()
                    && !title.trim().is_empty()
                {
                    thread.set_title(title.clone());
                }
                self.projects.set_custom_title(thread_id, title);
                Ok(Response::Ok)
            }
            Request::ArchiveThread(thread_id) => {
                self.existing_thread(thread_id)?;
                self.projects.archive_thread(thread_id);
                self.thread_archived();
                Ok(Response::Ok)
            }
            Request::UnarchiveThread(thread_id) => {
                self.existing_thread(thread_id)?;
                self.projects.unarchive_thread(thread_id);
                Ok(Response::Ok)
            }
            Request::PinThread {
                thread_id,
                order_key,
            } => {
                self.existing_thread(thread_id)?;
                self.projects.pin_thread(thread_id, order_key)?;
                Ok(Response::Ok)
            }
            Request::UnpinThread(thread_id) => {
                self.existing_thread(thread_id)?;
                self.projects.unpin_thread(thread_id);
                Ok(Response::Ok)
            }
            Request::SnoozeThread { thread_id, until } => {
                self.existing_thread(thread_id)?;
                self.projects.snooze_thread(thread_id, until)?;
                Ok(Response::Ok)
            }
            Request::WakeThread(thread_id) => {
                self.existing_thread(thread_id)?;
                self.projects.wake_thread(thread_id);
                Ok(Response::Ok)
            }
            Request::ReorderThreads { section, keys } => {
                self.projects.set_order_keys(section, keys)?;
                Ok(Response::Ok)
            }
            Request::DeleteThread(thread_id) => {
                self.existing_thread(thread_id)?;
                self.delete_thread(thread_id);
                Ok(Response::Ok)
            }
            Request::SetUnsentText {
                thread_id,
                text,
                mentions,
            } => {
                self.existing_thread(thread_id)?;
                self.projects.set_unsent_text(thread_id, text, mentions);
                // A draft emptied elsewhere goes, like one left empty.
                self.sweep_drafts();
                Ok(Response::Ok)
            }
            Request::PlanWorkspace { thread_id, plan } => self.plan_workspace(thread_id, plan),
            Request::RetryWorkspaceSetup(thread_id) => self.retry_workspace_setup(thread_id),
            Request::UseLocal(thread_id) => self.use_local(thread_id),
            Request::DropHandoff {
                connection,
                made_at,
            } => {
                self.update_thread(connection, |thread| thread.drop_handoff(made_at))?;
                Ok(Response::Ok)
            }
            Request::ListEditors => Ok(Response::Editors(crate::editors::installed(
                &crate::editors::Environment::current(),
            ))),
            Request::OpenInEditor { editor, path, line } => {
                crate::editors::launch(
                    &crate::editors::Environment::current(),
                    &editor,
                    &path,
                    line,
                )?;
                Ok(Response::Ok)
            }
            Request::ForkThread { thread_id, entry } => {
                Ok(Response::ThreadCreated(self.fork_thread(thread_id, entry)?))
            }
            Request::ForkSubchat {
                thread_id,
                prompt,
                draft,
            } => Ok(Response::ThreadCreated(
                self.fork_subchat(thread_id, prompt, draft)?,
            )),
            Request::MergeBack(thread_id) => {
                self.merge_back(thread_id)?;
                Ok(Response::Ok)
            }
            Request::SwitchAgent {
                thread_id,
                agent_id,
                account,
            } => {
                self.switch_agent(thread_id, agent_id, account)?;
                Ok(Response::Ok)
            }

            Request::Prompt { connection, prompt } => self.prompt(connection, prompt, None),
            Request::Cancel(connection) => {
                let is_subagent = match connection {
                    ConnectionId::Thread(thread_id) => self.stop_subagent(thread_id),
                    ConnectionId::LoginSession(_) => false,
                };
                if !is_subagent {
                    self.update_thread(connection, |thread| thread.cancel())?;
                }
                Ok(Response::Ok)
            }
            request @ (Request::QueueMessage { .. }
            | Request::RemoveQueuedMessage { .. }
            | Request::SteerQueuedMessage { .. }
            | Request::SendQueuedMessageNow { .. }
            | Request::ClearQueue(_)) => self.queue_request(request),
            Request::AddAttachment { .. }
            | Request::Attachment { .. }
            | Request::ImageFile { .. }
            | Request::UploadFile { .. } => Err(anyhow!("attachments are handled separately")),
            Request::RespondToPermission {
                connection,
                tool_call_id,
                option_id,
            } => {
                self.update_thread(connection, |thread| {
                    thread.respond_to_permission(&tool_call_id, option_id)
                })?;
                Ok(Response::Ok)
            }
            Request::CancelToolCall {
                connection,
                tool_call_id,
            } => {
                self.update_thread(connection, |thread| thread.cancel_tool_call(&tool_call_id))?;
                Ok(Response::Ok)
            }
            Request::SetConfigOption {
                connection,
                config_id,
                value,
            } => {
                self.update_thread(connection, |thread| {
                    thread.set_config_option(config_id, value)
                })?;
                Ok(Response::Ok)
            }
            Request::SetMode {
                connection,
                mode_id,
            } => {
                self.update_thread(connection, |thread| thread.set_mode(mode_id))?;
                Ok(Response::Ok)
            }
            Request::ClearPlan(connection) => {
                self.update_thread(connection, |thread| thread.clear_plan())?;
                Ok(Response::Ok)
            }
            Request::Authenticate { .. } => Err(anyhow!("logging in is handled separately")),
            Request::CancelAuthentication(connection) => {
                self.update_thread(connection, |thread| thread.cancel_authentication())?;
                Ok(Response::Ok)
            }
            Request::RespondToElicitation {
                connection,
                elicitation,
                action,
            } => {
                self.update_thread(connection, |thread| {
                    thread.respond_to_elicitation(elicitation, action)
                })?;
                Ok(Response::Ok)
            }
            Request::DismissElicitation {
                connection,
                elicitation,
            } => {
                self.update_thread(connection, |thread| thread.dismiss_elicitation(elicitation))?;
                Ok(Response::Ok)
            }
            Request::DismissNotice { connection, notice } => {
                self.update_thread(connection, |thread| thread.dismiss_notice(notice))?;
                Ok(Response::Ok)
            }
            Request::TerminalLogin {
                connection,
                method_id,
            } => {
                self.client(client)?;
                self.start_terminal_login(connection, method_id)?;
                Ok(Response::Ok)
            }
            Request::OpenLoginPage { connection, url } => {
                let in_terminal_login = self.terminal_login_runs(connection);
                let for_clients = self.hands_pages_to_clients;
                // Only a connection that's running: this mustn't start a thread's agent.
                let runs = match connection {
                    ConnectionId::Thread(thread_id) => self.threads.contains_key(&thread_id),
                    ConnectionId::LoginSession(login_session_id) => {
                        self.login_sessions.contains_key(&login_session_id)
                    }
                };
                if !runs {
                    return Err(anyhow!("the agent isn't running"));
                }
                self.update_thread(connection, |thread| {
                    thread.open_login_page(url.into(), in_terminal_login, for_clients)
                })?
                .map_err(|error| anyhow!(error))?;
                Ok(Response::Ok)
            }
            Request::Reauthenticate(connection) => {
                self.update_thread(connection, |thread| thread.reauthenticate())?;
                Ok(Response::Ok)
            }
            Request::Logout(connection) => {
                self.logout(connection)?;
                Ok(Response::Ok)
            }
            Request::RetrySession(connection) => {
                self.update_thread(connection, |thread| thread.retry_session())?;
                Ok(Response::Ok)
            }
            Request::RetryMessage(connection) => {
                self.retry_message(connection)?;
                Ok(Response::Ok)
            }
            Request::Reload(connection) => {
                self.update_thread(connection, |thread| thread.reload())?;
                if let ConnectionId::LoginSession(login_session_id) = connection {
                    self.check_login_session_with_command(login_session_id);
                }
                Ok(Response::Ok)
            }
            Request::CheckLogin(connection) => {
                self.update_thread(connection, |thread| thread.check_login())?;
                if let ConnectionId::LoginSession(login_session_id) = connection {
                    self.check_login_session_with_command(login_session_id);
                }
                Ok(Response::Ok)
            }

            Request::OpenLoginSession { agent_id, account } => {
                self.client(client)?;
                let id = self.runs_on(&agent_id, account)?;
                self.accounts
                    .get(&agent_id)
                    .account(id)
                    .context("there's no such account")?;
                let login_session_id = self.open_login_session(agent_id, account, client);
                // Opening the agent's settings checks its login.
                self.check_login_session_with_command(login_session_id);
                Ok(Response::LoginSessionOpened(login_session_id))
            }
            Request::CloseLoginSession(login_session_id) => {
                self.login_sessions
                    .remove(&login_session_id)
                    .context("no such login session")?;
                Ok(Response::Ok)
            }

            Request::RefreshRegistry { if_stale } => {
                if if_stale {
                    self.registry.refresh_if_stale();
                } else {
                    self.registry.refresh();
                }
                self.registry_changed = true;
                Ok(Response::Ok)
            }
            Request::InstallAgent(agent_id) => {
                self.registry.install(&agent_id);
                self.registry_changed = true;
                Ok(Response::Ok)
            }
            Request::UninstallAgent(agent_id) => {
                self.registry.uninstall(&agent_id);
                self.registry_changed = true;
                Ok(Response::Ok)
            }
            Request::SaveCustomAgent(_) => Err(anyhow!("saving an agent is handled separately")),
            Request::RemoveCustomAgent(agent_id) => self.remove_custom_agent(&agent_id),
            Request::AgentIcons(ids) => Ok(Response::AgentIcons(
                ids.iter()
                    .filter_map(|id| self.registry.icon(id).cloned())
                    .collect(),
            )),
            Request::UpdateAgentSettings {
                agent_id,
                account,
                change,
            } => {
                if let Some(id) = account {
                    self.accounts
                        .get(&agent_id)
                        .account(id)
                        .context("there's no such account")?;
                }
                match change {
                    AgentSettingsChange::Unknown(change) => {
                        Err(anyhow!("unsupported agent settings change: {change}"))
                    }
                    // An account's own, never Shared's.
                    change @ (AgentSettingsChange::SetLoginMethod(_)
                    | AgentSettingsChange::SetModels(_)) => {
                        self.update_account_settings(&agent_id, account, |settings| {
                            change.apply(settings)
                        });
                        Ok(Response::Ok)
                    }
                    change => {
                        self.change_account_choices(&agent_id, account, |settings| {
                            change.apply(settings)
                        });
                        Ok(Response::Ok)
                    }
                }
            }
            request @ (Request::AddAccount(_)
            | Request::UpdateSharedAccountSettings { .. }
            | Request::UseSharedAccountSettings { .. }
            | Request::CopyAccountSettings { .. }
            | Request::RemoveAccount { .. }
            | Request::UpdateAccount { .. }
            | Request::RefreshUsage { .. }) => self.account_request(request),
            request @ (Request::AddSkill(_)
            | Request::CreateSkill { .. }
            | Request::DeleteSkill(_)
            | Request::SetSkillKeptOff { .. }) => self.skill_request(request),
            request @ (Request::SaveMcpServer { .. }
            | Request::DeleteMcpServer(_)
            | Request::SetMcpServerEnabled { .. }
            | Request::SetMcpServerKeptOff { .. }) => self.mcp_server_request(request),
            Request::ContinueAtReset { thread_id, on } => {
                self.continue_at_reset(thread_id, on)?;
                Ok(Response::Ok)
            }
            Request::ImportAgentSessions {
                agent_id,
                account,
                sessions,
                archived,
            } => self.import_agent_sessions(agent_id, account, sessions, archived),
            Request::ListAgentSessions { .. } => {
                Err(anyhow!("listing sessions is handled separately"))
            }
            Request::UseLimitReset { .. } => {
                Err(anyhow!("using a limit reset is handled separately"))
            }
            Request::ListFiles(_) => Err(anyhow!("listing files is handled separately")),
            Request::MentionedThread(_) => Err(anyhow!("mentioned threads are read separately")),
            Request::ProjectFavicon(_) => Err(anyhow!("favicons are handled separately")),
            Request::RegenerateTitle(_) => {
                Err(anyhow!("regenerating titles is handled separately"))
            }
            Request::ClearStorage(_) => Err(anyhow!("clearing storage is handled separately")),
            Request::CleanUpNow => Err(anyhow!("cleaning up is handled separately")),
            Request::CheckCloud
            | Request::ChangeCloudMachine { .. }
            | Request::CreateCloudMachine { .. }
            | Request::CloudSshOptions { .. }
            | Request::CloudMachineDetails { .. }
            | Request::CloudMachineAction { .. } => {
                Err(anyhow!("cloud providers are handled separately"))
            }
            Request::ReportCloudActivity(activity) => {
                self.report_cloud_activity(client, activity);
                Ok(Response::Ok)
            }
            Request::DismissCloudNotices(up_to) => {
                self.dismiss_cloud_notices(up_to);
                Ok(Response::Ok)
            }
            Request::SetCleanupRules(rules) => {
                self.set_cleanup_rules(rules)?;
                Ok(Response::Ok)
            }
            Request::ProjectImageFiles(_) => {
                Err(anyhow!("listing image files is handled separately"))
            }

            Request::Ping => Ok(Response::Ok),
            Request::Shutdown => {
                self.stopping = true;
                Ok(Response::Ok)
            }
            Request::HandOff { .. } => Err(anyhow!("this server can't hand off")),
            Request::ListTools { caller } => Ok(Response::Tools(self.tool_definitions(caller))),
            Request::SetMachineIcon(icon) => {
                machine_kind::save_choice(&self.data_dir.join("machine.json"), icon.clone())?;
                self.machine_icon.chosen = icon;
                Ok(Response::Ok)
            }
            Request::SetTitleGeneration(settings) => self.set_title_generation(settings),
            Request::SetPeers(peers) => {
                self.client(client)?;
                self.relays.set_peers(client, peers);
                // A project just combined shows how it stands without waiting for the next read.
                self.refresh_copy_statuses();
                Ok(Response::Ok)
            }
            Request::RelayToolResult { relay_id, result } => {
                self.relays.finish(relay_id, result);
                Ok(Response::Ok)
            }
            // Handled by `call_tool`, `thread_diff` and `workspace_request`, since they may answer
            // later.
            Request::CallTool { .. } => Err(anyhow!("tool calls are handled separately")),
            Request::ThreadDiff { .. } | Request::RestoreCheckpoint { .. } => {
                Err(anyhow!("diffs are handled separately"))
            }
            Request::ListBranches { .. }
            | Request::SwitchBranch { .. }
            | Request::GitCommit { .. } => Err(anyhow!("git requests are handled separately")),
            request @ (Request::DrawerTerminals(_)
            | Request::SubscribeTerminal(_)
            | Request::UnsubscribeTerminal(_)
            | Request::TerminalInput { .. }
            | Request::TerminalSelectionText(_)
            | Request::FindInTerminal { .. }
            | Request::RestartTerminal(_)
            | Request::CloseTerminal(_)) => self.terminal_request(client, request),
            Request::CreateThread { .. }
            | Request::CreateTerminalThread { .. }
            | Request::CreateWorkspacesThread { .. }
            | Request::ProjectGit(_)
            | Request::RepositoryCheckouts(_)
            | Request::FetchOrigin(_)
            | Request::CreateWorkspace { .. }
            | Request::RemoveWorkspace { .. }
            | Request::SyncWorkspace { .. }
            | Request::BringBackWorkspace { .. } => {
                Err(anyhow!("workspace requests are handled separately"))
            }
            Request::BrowseDirectories { .. } => Err(anyhow!("browsing is handled separately")),
            Request::Spaces(request) => self.space_request(request),
            Request::Artifact(request) => self
                .artifact_request(request)
                .map(Response::Artifact)
                .map_err(|error| anyhow!(error)),
            Request::DeleteArtifact(id) => {
                self.delete_artifact(id)?;
                Ok(Response::Ok)
            }
            Request::SetPageTheme(theme) => {
                self.set_page_theme(theme);
                Ok(Response::Ok)
            }
            Request::SetAutoArchive(days) => {
                self.set_auto_archive(days)?;
                Ok(Response::Ok)
            }
            Request::SetSubthreadLimit(limit) => {
                self.set_subthread_limit(limit)?;
                Ok(Response::Ok)
            }
            Request::SetSubthreadRoles(roles) => {
                self.set_subthread_roles(roles)?;
                Ok(Response::Ok)
            }
            Request::SetModelPreferences(preferences) => {
                self.set_model_preferences(preferences)?;
                Ok(Response::Ok)
            }
            Request::SetAcpV2(acp_v2) => {
                self.set_acp_v2(acp_v2)?;
                Ok(Response::Ok)
            }
            Request::SetDesignDefaults(settings) => {
                self.set_design_defaults(settings)?;
                Ok(Response::Ok)
            }
            Request::ArtifactRelayed { relay_id, result } => {
                self.artifact_relayed(relay_id, result);
                Ok(Response::Ok)
            }
            Request::Unknown(request) => Err(anyhow!("unsupported request: {request}")),
        }
    }

    fn client(&mut self, client: ClientId) -> Result<&mut Client> {
        self.clients
            .get_mut(&client)
            .context("the client disconnected")
    }

    /// The thread's checkpoints, in the folder it works in: a terminal thread's are where its
    /// shell is, as the agent CLIs it runs work there.
    fn checkpoints(&self, thread_id: ThreadId) -> Option<Checkpoints> {
        Some(Checkpoints::new(
            self.terminal_folder(thread_id)
                .or_else(|| self.projects.thread_folder(thread_id))?,
            &self.machine.id,
            thread_id,
        ))
    }

    /// Runs `work` off the server's task, then `then` with its result on it.
    fn spawn_then<T: Send + 'static>(
        &self,
        work: impl Future<Output = T> + Send + 'static,
        then: impl FnOnce(&mut Server, T) + Send + 'static,
    ) {
        let inputs = self.inputs.clone();
        self.runtime.spawn(async move {
            let result = work.await;
            inputs
                .unbounded_send(Input::Run(Box::new(move |server| then(server, result))))
                .ok();
        });
    }

    /// Answers a request, after sending what it changed.
    fn respond(&mut self, client: ClientId, id: u64, result: Result<Response>) {
        let result = result.map_err(|error| ErrorResponse {
            message: format!("{error:#}"),
        });
        self.send_changes();
        self.send(client, ServerMessage::Response { id, result });
    }

    /// A checkpoint is the whole folder, so restoring is only for a thread alone in its own
    /// worktree or pasture, with its own subthreads (t3code's isolation rule).
    fn restore_availability(&self, thread_id: ThreadId) -> RestoreAvailability {
        let Some(folder) = self.projects.thread_folder(thread_id) else {
            return RestoreAvailability::Unavailable("There's no such thread.".into());
        };
        let Some(workspace) = self.projects.thread_workspace(thread_id) else {
            return RestoreAvailability::Unavailable(
                "Restoring files needs a thread in its own worktree or pasture. The project's \
                 folder may hold changes from other threads and from you."
                    .into(),
            );
        };
        let is_shared = self
            .projects
            .threads_in_folder(&folder)
            .into_iter()
            .any(|other| other != thread_id && self.projects.root_thread(other) != thread_id);
        if is_shared {
            return RestoreAvailability::Unavailable(format!(
                "Another thread works in this {} too, so its files may hold that thread's \
                 changes.",
                workspace.kind.label().to_lowercase()
            ));
        }
        RestoreAvailability::Available
    }

    fn restore_checkpoint(
        &mut self,
        client: ClientId,
        id: u64,
        thread_id: ThreadId,
        scope: DiffScope,
    ) {
        let prepared = (|| {
            if let RestoreAvailability::Unavailable(reason) = self.restore_availability(thread_id) {
                anyhow::bail!(reason);
            }
            let checkpoints = self.checkpoints(thread_id).context("no such thread")?;
            let folder = self
                .projects
                .thread_folder(thread_id)
                .context("no such thread")?;
            anyhow::ensure!(
                !self
                    .projects
                    .threads_in_folder(&folder)
                    .into_iter()
                    .any(|thread| self.projects.is_thread_working(thread)),
                "a turn is running there; wait for it to end, or stop it"
            );
            Ok(checkpoints)
        })();
        let checkpoints = match prepared {
            Ok(checkpoints) => checkpoints,
            Err(error) => return self.respond(client, id, Err(error)),
        };
        self.spawn_then(
            async move {
                checkpoints.restore(scope).await?;
                thread_diff(&checkpoints, scope, RestoreAvailability::Available).await
            },
            move |server, diff| server.respond(client, id, diff.map(Response::ThreadDiff)),
        );
    }

    fn delete_attachments(&self, threads: Vec<ThreadId>) {
        if threads.is_empty() {
            return;
        }
        let attachments: Vec<Attachments> = threads
            .into_iter()
            .map(|thread_id| Attachments::for_thread(&self.data_dir, thread_id))
            .collect();
        self.runtime.spawn_blocking(move || {
            for attachments in attachments {
                attachments.remove_all().log_err();
            }
        });
    }

    fn delete_checkpoints(&self, threads: Vec<ThreadId>) {
        let checkpoints: Vec<Checkpoints> = threads
            .into_iter()
            .filter_map(|thread_id| self.checkpoints(thread_id))
            .collect();
        self.runtime.spawn(async move {
            for checkpoints in checkpoints {
                checkpoints.delete().await.log_err();
            }
        });
    }

    fn thread_diff(&mut self, client: ClientId, id: u64, thread_id: ThreadId, scope: DiffScope) {
        let Some(checkpoints) = self.checkpoints(thread_id) else {
            let error = ErrorResponse {
                message: "no such thread".into(),
            };
            self.send(
                client,
                ServerMessage::Response {
                    id,
                    result: Err(error),
                },
            );
            return;
        };
        let restore = self.restore_availability(thread_id);
        let inputs = self.inputs.clone();
        self.runtime.spawn(async move {
            let result = thread_diff(&checkpoints, scope, restore)
                .await
                .map(Response::ThreadDiff)
                .map_err(|error| ErrorResponse {
                    message: format!("{error:#}"),
                });
            inputs
                .unbounded_send(Input::Respond { client, id, result })
                .ok();
        });
    }

    fn existing_thread(&self, thread_id: ThreadId) -> Result<()> {
        self.projects
            .thread(thread_id)
            .map(|_| ())
            .context("no such thread")
    }

    fn move_to_agents(&mut self, thread_id: ThreadId) -> Result<()> {
        let thread = self.projects.thread(thread_id).context("no such thread")?;
        anyhow::ensure!(
            thread.in_workspaces(),
            "the thread is already in the Agents list"
        );
        let folder = self
            .projects
            .thread_folder(thread_id)
            .context("the thread has no folder")?;
        let project_id = match self.projects.thread_project(thread_id) {
            Some(project_id) => project_id,
            None => {
                anyhow::ensure!(folder.is_dir(), "{} was removed", folder.display());
                let project_id = self.projects.add_project(folder);
                self.refresh_repositories();
                project_id
            }
        };
        self.projects.move_thread_to_project(thread_id, project_id);
        Ok(())
    }

    /// Changes a connection's agent thread, starting a thread's agent if it isn't running.
    fn update_thread<R>(
        &mut self,
        connection: ConnectionId,
        change: impl FnOnce(&mut AgentThread) -> R,
    ) -> Result<R> {
        let thread = match connection {
            ConnectionId::Thread(thread_id) => {
                // What's sent to it now would be lost with this server.
                if self
                    .threads
                    .get(&thread_id)
                    .is_some_and(AgentThread::is_paused)
                {
                    return Err(anyhow!(
                        "agentZ is updating its server; try again in a moment"
                    ));
                }
                if !self.threads.contains_key(&thread_id) {
                    let thread = self.start_thread(thread_id)?;
                    self.threads.insert(thread_id, thread);
                }
                self.threads.get_mut(&thread_id).context("no such thread")?
            }
            ConnectionId::LoginSession(login_session_id) => {
                &mut self
                    .login_sessions
                    .get_mut(&login_session_id)
                    .context("no such login session")?
                    .thread
            }
        };
        let result = change(thread);
        self.thread_changed(connection);
        Ok(result)
    }

    fn start_thread(&mut self, thread_id: ThreadId) -> Result<AgentThread> {
        let thread = self.projects.thread(thread_id).context("no such thread")?;
        let cwd = self
            .projects
            .thread_folder(thread_id)
            .context("no such project")?;
        // Older builds saved a session for every new thread, even before its first prompt. An
        // untitled thread never got one, so the agent has nothing to load.
        let never_prompted = !thread.has_custom_title && thread.title == projects::NEW_THREAD_TITLE;
        let previous_session = thread
            .session_id
            .clone()
            .filter(|_| !never_prompted)
            .map(acp::SessionId::new);
        let session_login = thread.session_login.clone();
        if let Some(task) = thread.task.as_ref().filter(|task| task.is_agents_own()) {
            let running = task.outcome.is_none();
            let agent_name = thread
                .agent_id
                .clone()
                .map(|agent_id| self.agent_name(&AgentId::new(agent_id)))
                .unwrap_or_else(|| "Agent".into());
            let agent_thread = self.restored_subagent_thread(thread_id, agent_name, cwd, running);
            self.saved_transcripts.remove(&thread_id);
            if let Some(revision) = agent_thread.conversation_revision() {
                self.saved_transcripts.insert(thread_id, revision);
            }
            return Ok(agent_thread);
        }
        if thread.terminal.is_some() {
            return Ok(AgentThread::failed(
                "Terminal".into(),
                "This thread runs a terminal, not an agent.",
            ));
        }
        if let Some(runs_on) = thread.runs_on() {
            return Ok(AgentThread::failed(
                "Agent".into(),
                format!(
                    "This task runs on {} as thread {} there.",
                    runs_on.machine, runs_on.thread.0
                ),
            ));
        }
        let Some(agent_id) = thread.agent_id.clone().map(AgentId::new) else {
            return Ok(AgentThread::failed(
                "Agent".into(),
                "This thread has no agent.",
            ));
        };
        let mut account = thread.account;
        let is_draft = thread.is_draft;
        // A draft has nothing of a login's yet, so one made while the agent had no account
        // takes the account for new threads once there is one.
        if account.is_none() && is_draft {
            account = self.accounts.get(&agent_id).new_thread_account();
            self.projects.set_thread_account(thread_id, account);
        }
        if let Some(reason) = self.kept_to_read(&agent_id, account, is_draft) {
            let agent_thread = AgentThread::read_only(self.agent_name(&agent_id), cwd, reason);
            return Ok(self.restored_thread(thread_id, &agent_id, account, agent_thread));
        }
        if self.workspace_is_gone(thread_id) {
            let agent_thread = AgentThread::without_agent(self.agent_name(&agent_id), cwd);
            return Ok(self.restored_thread(thread_id, &agent_id, account, agent_thread));
        }
        let mut command = self.agent_command(&agent_id, account, true);
        let session_account = AgentAccount {
            agent_id: agent_id.clone(),
            account,
        };
        let mut mcp_servers = Vec::new();
        if let Some(control) = self.agent_control.clone() {
            if mcp_servers::gives_agentz(&self.mcp_servers, &session_account) {
                let token = uuid::Uuid::new_v4().to_string();
                self.tool_sessions.insert(token.clone(), thread_id);
                // Agents that take MCP servers on their ACP connection get this one in place
                // of the bridge.
                mcp_servers.push(acp::McpServer::Acp(acp::McpServerAcp::new(
                    AGENTZ_SERVER_NAME,
                    token.clone(),
                )));
                mcp_servers.push(acp::McpServer::Stdio(
                    acp::McpServerStdio::new(AGENTZ_SERVER_NAME, &control.executable)
                        .args(vec!["mcp-bridge".into()])
                        .env(vec![
                            acp::EnvVariable::new(
                                "AGENTZ_SOCKET",
                                control.socket.to_string_lossy().into_owned(),
                            ),
                            acp::EnvVariable::new("AGENTZ_MCP_TOKEN", token),
                        ]),
                ));
            }
            // For agents without MCP, which can still run the CLI from their shell tool, as
            // herdr's `HERDR_*` variables allow.
            command = async move {
                let mut command = command.await?;
                command.env.extend([
                    (
                        "AGENTZ_BIN_PATH".to_string(),
                        control.executable.to_string_lossy().into_owned(),
                    ),
                    (
                        "AGENTZ_SOCKET".to_string(),
                        control.socket.to_string_lossy().into_owned(),
                    ),
                    ("AGENTZ_THREAD_ID".to_string(), thread_id.0.to_string()),
                ]);
                Ok(command)
            }
            .boxed();
        }
        let command = self.with_browser_programs(command, ConnectionId::Thread(thread_id));
        let (mut agent_thread, inbox) = AgentThread::start(
            self.runtime.clone(),
            self.agent_name(&agent_id),
            command,
            cwd.clone(),
            previous_session,
            Some(self.agent_terminal_host(thread_id)),
            Some(self.agent_mcp_host()),
            self.acp_v2,
        );
        agent_thread.set_session_login(session_login);
        agent_thread.set_agent(ThreadAgent {
            agent_id: agent_id.0.to_string(),
            name: self.agent_name(&agent_id).to_string(),
            account,
        });
        if let Some(handoffs) = continuations::load(&self.data_dir, thread_id).log_err() {
            agent_thread.set_handoffs(handoffs);
        }
        if let Some(transcript) = transcripts::load(&self.data_dir, thread_id)
            .log_err()
            .flatten()
        {
            agent_thread.restore_transcript(transcript);
        }
        self.end_subagent_cards(thread_id, &mut agent_thread);
        self.saved_transcripts.remove(&thread_id);
        if let Some(revision) = agent_thread.conversation_revision() {
            self.saved_transcripts.insert(thread_id, revision);
        }
        mcp_servers.extend(mcp_servers::for_session(
            &self.mcp_servers,
            &session_account,
        ));
        agent_thread.set_mcp_servers(mcp_servers);
        agent_thread.set_turn_hook(self.turn_hook(cwd, thread_id));
        agent_thread.set_attachments(Attachments::for_thread(&self.data_dir, thread_id));
        let (queued_messages, steering) = self.queues.state(thread_id);
        agent_thread.set_queued_messages(queued_messages, steering);
        agent_thread.set_workspace_setup(self.workspace_setup(thread_id));
        agent_thread.set_defaults(self.account_settings(&agent_id, account).session_defaults());
        if let Some(key_login) = self.key_login(&agent_id, account) {
            agent_thread.set_key_method(acp::AuthMethodId::new(key_login.method));
        }
        let connection = ConnectionId::Thread(thread_id);
        self.forward(inbox, move |message| Input::Thread(connection, message));
        Ok(agent_thread)
    }

    /// Runs the `terminal/*` requests of a thread's agent.
    fn agent_terminal_host(&self, thread_id: ThreadId) -> agent_thread::TerminalHost {
        let inputs = self.inputs.clone();
        Arc::new(move |request| {
            inputs
                .unbounded_send(Input::AgentTerminal(thread_id, request))
                .ok();
        })
    }

    /// Takes a checkpoint as each of a thread's turns starts and ends.
    fn turn_hook(&self, cwd: PathBuf, thread_id: ThreadId) -> agent_thread::TurnHook {
        let checkpoints = Checkpoints::new(cwd, &self.machine.id, thread_id);
        Arc::new(move |point| {
            let checkpoints = checkpoints.clone();
            async move { checkpoints.on_turn(point).await }.boxed()
        })
    }

    /// The registry's agents, then the custom ones, which count as installed.
    fn registry_snapshot(&self) -> RegistrySnapshot {
        let mut snapshot = self.registry.snapshot();
        snapshot
            .agents
            .extend(self.custom_agents.iter().map(|(id, agent)| {
                let version: SharedString = custom_agents::custom_agent_version(agent).into();
                AgentListing {
                    metadata: RegistryAgentMetadata {
                        id: id.clone(),
                        name: agent.name.clone(),
                        description: "A custom agent".into(),
                        version: version.clone(),
                        repository: None,
                        website: None,
                        license_url: None,
                        icon: self.custom_agent_icon(agent),
                    },
                    supports_current_platform: true,
                    install_state: InstallState::Installed {
                        version,
                        update_available: false,
                    },
                    custom_command: Some(agent.command.clone()),
                    accounts: None,
                }
            }));
        for listing in &mut snapshot.agents {
            listing.accounts = self.account_support(&listing.metadata.id);
        }
        snapshot
    }

    fn agent_name(&self, agent_id: &AgentId) -> SharedString {
        if let Some(agent) = self.custom_agents.get(agent_id) {
            return agent.name.clone();
        }
        self.registry
            .agent(agent_id)
            .map(|agent| agent.name().clone())
            .unwrap_or_else(|| agent_id.0.clone())
    }

    /// Removes the thread, its subthreads, and what they kept: their transcripts, checkpoints,
    /// attachments, queued messages, and any conversation waiting to go with a first message.
    /// A chat's folder goes too. Their agents stop with the next changes.
    fn delete_thread(&mut self, thread_id: ThreadId) {
        let chat_folder = self
            .projects
            .thread(thread_id)
            .filter(|thread| thread.is_chat() && thread.task.is_none())
            .and_then(|thread| thread.workspace.clone());
        let threads = self.projects.thread_and_subthreads(thread_id);
        for thread_id in &threads {
            self.draft_due.remove(thread_id);
            self.branches_to_name.remove(thread_id);
            self.drop_workspace_setup(*thread_id);
            continuations::remove(&self.data_dir, *thread_id).log_err();
            transcripts::remove(&self.data_dir, *thread_id).log_err();
            self.saved_transcripts.remove(thread_id);
            self.queues.remove(*thread_id);
        }
        self.delete_attachments(threads.clone());
        self.delete_checkpoints(threads);
        let workspaces = self.note_deleted_workspaces(thread_id);
        self.projects.delete_thread(thread_id);
        self.thread_deleted(workspaces);
        self.forget_thread_storage();
        if let Some(folder) = chat_folder {
            self.remove_chat_folder(folder);
        }
    }

    /// A thread the user starts is a draft until its first message, and is removed once they
    /// leave it with nothing typed, as t3code drops an empty draft: when no client has had it
    /// open for a moment. Typed text keeps it, as a draft in the sidebar.
    pub(super) fn sweep_drafts(&mut self) {
        let now = Instant::now();
        let watched = self.watched_threads();
        let left_empty: Vec<ThreadId> = self
            .projects
            .threads()
            .iter()
            .filter(|thread| {
                thread.is_draft && thread.unsent_text.is_none() && !watched.contains(&thread.id)
            })
            .map(|thread| thread.id)
            .collect();
        self.draft_due
            .retain(|thread_id, _| left_empty.contains(thread_id));
        let mut expired = Vec::new();
        let mut next_due: Option<Instant> = None;
        for thread_id in left_empty {
            let due = *self.draft_due.entry(thread_id).or_insert(now + LEAVE_GRACE);
            if due <= now {
                expired.push(thread_id);
            } else {
                next_due = Some(next_due.map_or(due, |next| next.min(due)));
            }
        }
        for thread_id in expired {
            log::info!("removing draft thread {} that was left empty", thread_id.0);
            self.delete_thread(thread_id);
        }
        if let Some(due) = next_due
            && self.draft_sweep_at.is_none_or(|scheduled| scheduled > due)
        {
            self.draft_sweep_at = Some(due);
            self.spawn_then(
                tokio::time::sleep(due.saturating_duration_since(now)),
                |server, ()| {
                    server.draft_sweep_at = None;
                    server.sweep_drafts();
                },
            );
        }
    }

    /// The threads some client has open.
    fn watched_threads(&self) -> HashSet<ThreadId> {
        self.clients
            .values()
            .flat_map(|client| client.threads.keys())
            .filter_map(|connection| match connection {
                ConnectionId::Thread(thread_id) => Some(*thread_id),
                ConnectionId::LoginSession(_) => None,
            })
            .collect()
    }

    /// Stops the thread's agent, keeping its conversation first: starting again, the thread
    /// opens with it.
    pub(super) fn stop_agent(&mut self, thread_id: ThreadId) {
        self.save_transcript(thread_id);
        self.saved_transcripts.remove(&thread_id);
        self.threads.remove(&thread_id);
    }

    /// Saves the conversations that changed, at most every [`TRANSCRIPT_SAVE_DELAY`].
    fn schedule_transcript_saves(&mut self) {
        if self.transcript_save_scheduled {
            return;
        }
        let saved = &self.saved_transcripts;
        let changed = self.threads.iter().any(|(thread_id, thread)| {
            thread
                .conversation_revision()
                .is_some_and(|revision| saved.get(thread_id) != Some(&revision))
        });
        if !changed {
            return;
        }
        self.transcript_save_scheduled = true;
        self.spawn_then(tokio::time::sleep(TRANSCRIPT_SAVE_DELAY), |server, ()| {
            server.transcript_save_scheduled = false;
            server.save_transcripts();
        });
    }

    pub(super) fn save_transcripts(&mut self) {
        let threads: Vec<ThreadId> = self.threads.keys().copied().collect();
        for thread_id in threads {
            self.save_transcript(thread_id);
        }
    }

    /// Keeps the thread's conversation in its transcript, if it changed since.
    fn save_transcript(&mut self, thread_id: ThreadId) {
        let Some(thread) = self.threads.get(&thread_id) else {
            return;
        };
        let Some(revision) = thread.conversation_revision() else {
            return;
        };
        // A thread deleted in this batch of inputs is still running until its end.
        if self.saved_transcripts.get(&thread_id) == Some(&revision)
            || self.projects.thread(thread_id).is_none()
        {
            return;
        }
        let Some(transcript) = thread.transcript() else {
            return;
        };
        if !transcript.entries.is_empty()
            && transcripts::save(&self.data_dir, thread_id, transcript)
                .log_err()
                .is_none()
        {
            return;
        }
        self.saved_transcripts.insert(thread_id, revision);
    }

    /// Stops the agents of threads that have had nothing to do, sent nothing, and no client
    /// watching them for [`AGENT_IDLE_TIMEOUT`], or for a moment once archived, as t3code
    /// releases idle provider sessions. Opening the thread again starts its agent and loads its
    /// session.
    fn stop_idle_agents(&mut self) {
        let now = Instant::now();
        let watched = self.watched_threads();
        let idle: Vec<ThreadId> = self
            .threads
            .keys()
            .copied()
            .filter(|thread_id| !watched.contains(thread_id) && !self.needs_agent(*thread_id))
            .collect();
        self.agents_idle_since
            .retain(|thread_id, _| idle.contains(thread_id));
        let mut stopping = Vec::new();
        let mut next_due: Option<Instant> = None;
        for thread_id in idle {
            let is_archived = self
                .projects
                .thread(thread_id)
                .is_some_and(|thread| thread.archived_at.is_some());
            let timeout = if is_archived {
                LEAVE_GRACE
            } else {
                AGENT_IDLE_TIMEOUT
            };
            let due = *self.agents_idle_since.entry(thread_id).or_insert(now) + timeout;
            if due <= now {
                stopping.push((thread_id, is_archived));
            } else {
                next_due = Some(next_due.map_or(due, |next| next.min(due)));
            }
        }
        for (thread_id, is_archived) in stopping {
            if is_archived {
                log::info!("stopping the agent of archived thread {}", thread_id.0);
            } else {
                log::info!(
                    "stopping the agent of thread {}, idle for {} minutes",
                    thread_id.0,
                    AGENT_IDLE_TIMEOUT.as_secs() / 60
                );
            }
            self.agents_idle_since.remove(&thread_id);
            self.stop_agent(thread_id);
        }
        if let Some(due) = next_due
            && self.agent_sweep_at.is_none_or(|scheduled| scheduled > due)
        {
            self.agent_sweep_at = Some(due);
            self.spawn_then(
                tokio::time::sleep(due.saturating_duration_since(now)),
                |server, ()| {
                    server.agent_sweep_at = None;
                    server.stop_idle_agents();
                },
            );
        }
    }

    /// Whether a thread's agent has something to do or to finish: a turn, a question or login
    /// waiting on the user, messages to send, a task to report, a command in its terminal or
    /// in the background.
    fn needs_agent(&self, thread_id: ThreadId) -> bool {
        let Some(thread) = self.threads.get(&thread_id) else {
            return false;
        };
        let is_unfinished_task = self
            .projects
            .thread(thread_id)
            .and_then(|thread| thread.task.as_ref())
            .is_some_and(|task| task.outcome.is_none());
        self.is_busy(thread_id)
            || *thread.status() == agentz_protocol::thread::ConnectionStatus::Connecting
            || thread.is_paused()
            || thread.state.authenticating.is_some()
            || is_unfinished_task
            || self.has_unannounced_tasks(thread_id)
            || self.moving_threads.contains_key(&thread_id)
            || self.has_waiting_prompt(thread_id)
            || self.has_running_agent_terminal(thread_id)
            || thread.has_background_work()
    }

    /// The thread's work goes on after its turn: in its agent's background, where the agent
    /// waits for it, or in its subthreads until it has heard of the last one's end. It
    /// completes once that's over, so it's done (and its sound plays) once, not with each
    /// piece.
    fn is_waiting(&self, thread_id: ThreadId) -> bool {
        self.threads
            .get(&thread_id)
            .is_some_and(AgentThread::is_waiting)
            || self.has_unannounced_tasks(thread_id)
    }

    /// Holds the machine awake while agents work, and lets it sleep once they're done.
    fn keep_awake(&mut self) {
        let working = self.agents_work();
        if let Some((id, hold)) = self.keep_awake.update(working) {
            self.spawn_then(hold, move |server, result| {
                server.keep_awake.ended(id, result)
            });
        }
    }

    /// Whether any of this machine's agents works: in a turn, unless it waits on the user (as
    /// Zed lets the machine sleep while a thread waits for a permission or an answer), in the
    /// background work it waits for, or as an agent CLI in a terminal. A task on another machine keeps that one
    /// awake.
    fn agents_work(&self) -> bool {
        let threads_work = self.threads.iter().any(|(thread_id, thread)| {
            let waits_on_user =
                !thread.state.permission_requests.is_empty() || thread.is_awaiting_input();
            ((thread.is_working() && !waits_on_user) || thread.is_waiting())
                && self
                    .projects
                    .thread(*thread_id)
                    .is_none_or(|thread| thread.runs_on().is_none())
        });
        threads_work || self.terminal_agents_work()
    }

    /// The command that starts the agent on an agentZ account, with its description's
    /// variables and the environment from the account's settings. The agent runs in the
    /// account's home, so each account is an agent process of its own. Never on the agent's
    /// own login ([`Self::runs_on`]). Threads opened right after launch wait for the registry
    /// to load.
    fn agent_command(
        &mut self,
        agent_id: &AgentId,
        account: Option<AccountId>,
        when_loaded: bool,
    ) -> CommandFuture {
        let home = match self
            .runs_on(agent_id, account)
            .and_then(|account| self.account_home(agent_id, account))
        {
            Ok(home) => home,
            Err(error) => return futures::future::ready(Err(error)).boxed(),
        };
        let command = match self.custom_agents.get(agent_id) {
            Some(agent) => futures::future::ready(Ok(agent.command.clone())).boxed(),
            None if when_loaded => self.registry.command_when_loaded(agent_id),
            None => self.registry.command(agent_id),
        };
        let is_antigravity =
            agent_id.0 == "antigravity-acp" && !self.custom_agents.contains_key(agent_id);
        let env = self.account_settings(agent_id, account).env;
        let acp_v2 = self.acp_v2;
        async move {
            let mut command = command.await?;
            let (description, home) = home;
            std::fs::create_dir_all(&home)
                .with_context(|| format!("creating {}", home.display()))?;
            // Without them the agent still runs, but the tools it runs miss their config.
            description
                .link_shared_folders(&home)
                .context("linking the user's folders into the account's home")
                .log_err();
            let key = accounts::stored_key(&home)?;
            description.apply(&mut command, env, &home, key, acp_v2);
            if is_antigravity {
                accounts::use_antigravity_cli_acp(&mut command, &home);
            }
            Ok(command)
        }
        .boxed()
    }

    /// Why a thread of the agent on `account` is only kept to read, if it is: agentZ won't
    /// start its agent there ([`Self::runs_on`]), so it shows its conversation and takes no
    /// messages.
    pub(super) fn kept_to_read(
        &self,
        agent_id: &AgentId,
        account: Option<AccountId>,
        is_draft: bool,
    ) -> Option<String> {
        let error = self.runs_on(agent_id, account).err()?;
        Some(match account {
            None if !is_draft && self.account_description(agent_id).is_some() => format!(
                "This thread ran on {name}'s own login, which agentZ no longer uses, so it's \
                kept to read. Start a new thread to go on with {name}.",
                name = self.agent_name(agent_id)
            ),
            None if !is_draft => format!("{error:#} This thread is kept to read."),
            _ => format!("{error:#}"),
        })
    }

    /// The agentZ account the agent may run on. agentZ keeps every login itself (the user's
    /// word of December 8, 2026): it never runs an agent on its own login, which its CLI
    /// shares and agentZ can't tell apart from the user's, nor an agent it can't keep
    /// accounts for.
    pub(super) fn runs_on(
        &self,
        agent_id: &AgentId,
        account: Option<AccountId>,
    ) -> Result<AccountId> {
        let name = self.agent_name(agent_id);
        anyhow::ensure!(
            self.account_description(agent_id).is_some(),
            "agentZ can't keep {name}'s logins itself, so it doesn't run {name}."
        );
        account.with_context(|| {
            format!(
                "agentZ runs {name} only on accounts it keeps, not on {name}'s own login. \
                Add one in Settings › Agents › {name}."
            )
        })
    }

    /// Starts the agent on the account to log in or out, and opens an empty session to learn
    /// whether it's logged in.
    fn open_login_session(
        &mut self,
        agent_id: AgentId,
        account: Option<AccountId>,
        owner: ClientId,
    ) -> u64 {
        let login_session_id = self.next_login_session_id;
        self.next_login_session_id += 1;
        let command = self.agent_command(&agent_id, account, false);
        let command =
            self.with_browser_programs(command, ConnectionId::LoginSession(login_session_id));
        let (mut thread, inbox) = AgentThread::start_for_login_session(
            self.runtime.clone(),
            self.agent_name(&agent_id),
            command,
            self.acp_v2,
        );
        if let Some(key_login) = self.key_login(&agent_id, account) {
            thread.set_key_method(acp::AuthMethodId::new(key_login.method));
        }
        if matches!(
            self.login_check(&agent_id),
            crate::accounts::LoginCheck::Command(_)
        ) {
            thread.set_session_proves_login(false);
        }
        self.login_sessions.insert(
            login_session_id,
            LoginSession {
                agent_id,
                account,
                owner,
                thread,
            },
        );
        let connection = ConnectionId::LoginSession(login_session_id);
        self.forward(inbox, move |message| Input::Thread(connection, message));
        self.thread_changed(connection);
        login_session_id
    }

    /// Puts agentZ's `xdg-open` and the like first for the agent of `connection`, which ask the
    /// server before opening a page ([`AgentThread::open_login_page`]).
    fn with_browser_programs(
        &self,
        command: CommandFuture,
        connection: ConnectionId,
    ) -> CommandFuture {
        let (Some(directory), Some(control)) = (&self.browser_programs, &self.agent_control) else {
            return command;
        };
        let directory = directory.clone();
        let socket = control.socket.clone();
        async move {
            let mut command = command.await?;
            // Read once the command is ready, which waits for the login shell's environment.
            let path = command
                .env
                .get("PATH")
                .cloned()
                .or_else(|| std::env::var("PATH").ok());
            command
                .env
                .extend(browser::agent_env(&directory, connection, path.as_deref()));
            command.env.insert(
                "AGENTZ_SOCKET".to_string(),
                socket.to_string_lossy().into_owned(),
            );
            Ok(command)
        }
        .boxed()
    }

    /// Applies what the thread reports to the projects and its account's settings.
    fn thread_changed(&mut self, connection: ConnectionId) {
        self.changed_connections.insert(connection);
        // Set before a turn's end is applied, so it doesn't complete the thread; cleared after,
        // once the thread's working is up to date.
        let waiting = match connection {
            ConnectionId::Thread(thread_id) => {
                let waiting = self.is_waiting(thread_id);
                if waiting {
                    self.projects.set_thread_waiting(thread_id, true);
                }
                Some((thread_id, waiting))
            }
            ConnectionId::LoginSession(_) => None,
        };
        // A subagent's turn is its parent's agent's, which reads the account as it ends.
        let mut runs_in_parent = false;
        let (thread, agent_id, account) = match connection {
            ConnectionId::Thread(thread_id) => {
                let record = self.projects.thread(thread_id);
                let agent_id = record
                    .and_then(|thread| thread.agent_id.clone())
                    .map(AgentId::new);
                let account = record.and_then(|thread| thread.account);
                runs_in_parent = record
                    .and_then(|thread| thread.task.as_ref())
                    .is_some_and(projects::Task::is_agents_own);
                (self.threads.get_mut(&thread_id), agent_id, account)
            }
            ConnectionId::LoginSession(login_session_id) => {
                match self.login_sessions.get_mut(&login_session_id) {
                    Some(login_session) => (
                        Some(&mut login_session.thread),
                        Some(login_session.agent_id.clone()),
                        login_session.account,
                    ),
                    None => (None, None, None),
                }
            }
        };
        let Some(thread) = thread else {
            return;
        };
        let events = thread.take_events();
        // What still waits, once a handoff went or was dropped, for its file.
        let pending_handoffs = events
            .iter()
            .any(|event| {
                matches!(
                    event,
                    AgentThreadEvent::HandoffSent | AgentThreadEvent::HandoffDropped
                )
            })
            .then(|| thread.state.pending_handoffs.clone());
        let mut paused = false;
        let model = thread.model_name();
        let config_options = thread.config_options().to_vec();
        let modes = thread.modes().cloned();
        // Known once it has started.
        let mcp_capabilities = thread
            .state
            .command
            .is_some()
            .then(|| thread.state.capabilities.mcp_capabilities.clone());
        let logged_in = thread.state.logged_in;
        let turn_failed = thread.turn_error().is_some();
        let mut logged_in_or_out = false;
        let mut logged_in_here = false;
        let mut reported_login = None;
        let mut turn_ended = false;
        let mut subagent_events = Vec::new();

        for event in events {
            match (connection, event) {
                (ConnectionId::Thread(thread_id), AgentThreadEvent::WorkingChanged(working)) => {
                    self.projects.set_thread_working(thread_id, working);
                    if working {
                        self.turn_started(thread_id);
                    }
                    turn_ended |= !working;
                }
                (ConnectionId::Thread(thread_id), AgentThreadEvent::SessionStarted(session)) => {
                    self.projects
                        .set_thread_session(thread_id, session.0.to_string())
                }
                (ConnectionId::Thread(thread_id), AgentThreadEvent::SessionLogin(login)) => {
                    self.projects.set_session_login(thread_id, login)
                }
                (ConnectionId::Thread(thread_id), AgentThreadEvent::TitleChanged(title)) => {
                    if self.takes_agents_title(thread_id) {
                        self.projects
                            .rename_thread(thread_id, thread_title_from_prompt(&title));
                        self.name_branch_after_title(thread_id);
                    }
                }
                // Its first message, sent or queued, makes a draft a thread.
                (ConnectionId::Thread(thread_id), AgentThreadEvent::FirstPrompt(title)) => {
                    self.projects
                        .rename_thread(thread_id, thread_title_from_prompt(&title));
                    self.projects.set_draft(thread_id, false);
                    self.draft_due.remove(&thread_id);
                }
                // As in Zed, the user's last choice becomes the default, here the account's.
                (
                    ConnectionId::Thread(_),
                    AgentThreadEvent::ConfigOptionChanged(config_id, value),
                ) => {
                    if let Some(agent_id) = &agent_id {
                        self.change_account_choices(agent_id, account, |settings| {
                            settings
                                .default_config_options
                                .insert(config_id.0.to_string(), value);
                        });
                    }
                }
                (ConnectionId::Thread(_), AgentThreadEvent::ModeChanged(mode)) => {
                    if let Some(agent_id) = &agent_id {
                        self.change_account_choices(agent_id, account, |settings| {
                            settings.default_mode = Some(mode)
                        });
                    }
                }
                // What agentZ logged in, until the agent is logged out or in again elsewhere.
                (_, AgentThreadEvent::LoggedIn(method)) => {
                    logged_in_or_out = true;
                    logged_in_here = true;
                    if let Some(agent_id) = &agent_id {
                        self.update_account_settings(agent_id, account, |settings| {
                            settings.logged_in(method.to_string())
                        });
                    }
                }
                (_, AgentThreadEvent::LoggedOut) => {
                    logged_in_or_out = true;
                    if let Some(agent_id) = &agent_id {
                        self.update_account_settings(agent_id, account, AgentSettings::logged_out);
                    }
                }
                (_, AgentThreadEvent::AccountReported(status)) => {
                    reported_login = Some(status.is_logged_in());
                    if let Some(agent_id) = &agent_id {
                        self.update_account_settings(agent_id, account, |settings| {
                            settings.account_reported(&status)
                        });
                    }
                }
                (ConnectionId::Thread(_), AgentThreadEvent::Paused) => paused = true,
                (
                    ConnectionId::Thread(_),
                    AgentThreadEvent::HandoffSent | AgentThreadEvent::HandoffDropped,
                ) => {}
                // Unless more work was sent to it since: then its next end is told.
                (ConnectionId::Thread(_), AgentThreadEvent::TaskNoticeSent(tasks)) => {
                    for task in tasks {
                        self.projects.update_task(task, |task| {
                            if task.outcome.is_some() {
                                task.delivered = true;
                            }
                        });
                    }
                }
                (
                    ConnectionId::Thread(_),
                    event @ (AgentThreadEvent::SubagentStarted(_)
                    | AgentThreadEvent::SubagentUpdate { .. }
                    | AgentThreadEvent::SubagentPrompted { .. }
                    | AgentThreadEvent::SubagentEnded { .. }),
                ) => subagent_events.push(event),
                (ConnectionId::LoginSession(_), _) => {}
            }
        }
        if let ConnectionId::Thread(thread_id) = connection {
            for event in subagent_events {
                self.subagent_event(thread_id, event);
            }
            if let Some(pending_handoffs) = pending_handoffs {
                continuations::save(&self.data_dir, thread_id, &pending_handoffs).log_err();
            }
        }
        if let Some((thread_id, false)) = waiting {
            self.projects.set_thread_waiting(thread_id, false);
        }
        if turn_ended
            && !runs_in_parent
            && let ConnectionId::Thread(thread_id) = connection
        {
            self.title_after_first_turn(thread_id);
        }
        #[cfg(unix)]
        if paused && let ConnectionId::Thread(thread_id) = connection {
            self.thread_paused(thread_id);
        }
        #[cfg(not(unix))]
        let _ = paused;

        // Remembered so clients can name the model of threads that aren't open.
        if let (ConnectionId::Thread(thread_id), Some(model)) = (connection, model) {
            self.projects.set_thread_model(thread_id, model);
        }
        // The same for every account, so it's kept in the agent's own settings.
        if let (Some(agent_id), Some(capabilities)) = (&agent_id, mcp_capabilities) {
            self.agent_settings.update(agent_id, |settings| {
                settings.mcp_capabilities = Some(capabilities)
            });
        }
        // And so the account's settings can list its options without starting it.
        if let Some(agent_id) = &agent_id
            && (!config_options.is_empty() || modes.is_some())
        {
            self.update_account_settings(agent_id, account, |settings| {
                settings.learn_offers(config_options, modes)
            });
        }
        if let Some(agent_id) = &agent_id {
            if logged_in_here {
                self.keep_key_of_login(connection, agent_id, account);
                // The new login has its own identity and limits, and with a key, maybe its
                // own reader.
                self.read_account_if_it_can(agent_id, account);
            }
            self.thread_login_changed(
                agent_id,
                account,
                logged_in,
                logged_in_or_out,
                reported_login,
            );
            // The turn moved its account's limits.
            if turn_ended && !runs_in_parent {
                if turn_failed && let ConnectionId::Thread(thread_id) = connection {
                    self.turn_failed(thread_id, agent_id, account);
                }
                self.read_account_if_it_can(agent_id, account);
            }
        }
    }

    /// Sends subscribers what changed since the last call.
    fn send_changes(&mut self) {
        // Stop the agents of threads that were deleted, or removed along with their project.
        let projects = &self.projects;
        self.threads
            .retain(|thread_id, _| projects.thread(*thread_id).is_some());
        let threads = &self.threads;
        self.tool_sessions
            .retain(|_, thread_id| threads.contains_key(thread_id));
        self.saved_transcripts
            .retain(|thread_id, _| threads.contains_key(thread_id));
        self.close_orphaned_panes();
        self.close_orphaned_terminals();
        self.move_threads();
        self.end_orphaned_subagents();
        self.finish_tasks();
        self.start_queued_tasks();
        let answers = self.answer_waiting_tool_calls();
        self.send_waiting_prompts();
        self.announce_finished_tasks();
        self.tell_parents_of_questions();
        // The user's messages before agents'.
        self.send_queued_messages();
        self.send_follow_ups();
        // After the waiting tool calls, which may have started an agent to read its thread.
        self.stop_idle_agents();
        self.schedule_transcript_saves();
        self.refresh_new_git_heads();
        self.refresh_new_favicons();
        for (thread_id, thread) in &self.threads {
            // A task on another machine is as it was there when last asked.
            if self
                .projects
                .thread(*thread_id)
                .is_some_and(|thread| thread.runs_on().is_some())
            {
                continue;
            }
            self.projects
                .set_thread_blocked(*thread_id, !thread.state.permission_requests.is_empty());
            self.projects
                .set_thread_awaiting_input(*thread_id, thread.is_awaiting_input());
        }
        // A subthread's end changes its parent's, and a stopped agent's work is over.
        let waiting: Vec<(ThreadId, bool)> = self
            .threads
            .keys()
            .copied()
            .chain(self.projects.waiting_threads())
            .map(|thread_id| (thread_id, self.is_waiting(thread_id)))
            .collect();
        for (thread_id, waiting) in waiting {
            self.projects.set_thread_waiting(thread_id, waiting);
        }
        let projects = &self.projects;
        let login_sessions = &self.login_sessions;
        for client in self.clients.values_mut() {
            client.threads.retain(|connection, _| {
                let is_live = match connection {
                    ConnectionId::Thread(thread_id) => projects.thread(*thread_id).is_some(),
                    ConnectionId::LoginSession(login_session_id) => {
                        login_sessions.contains_key(login_session_id)
                    }
                };
                if !is_live {
                    send_to(
                        &client.outgoing,
                        ServerMessage::Event(Event::ConnectionClosed(*connection)),
                    );
                }
                is_live
            });
        }

        self.broadcast_projects();
        if self.spaces.revision() != self.spaces_revision_sent {
            self.spaces_revision_sent = self.spaces.revision();
            self.broadcast(Event::Spaces(self.spaces.snapshot()));
        }
        let registry_changed = std::mem::take(&mut self.registry_changed);
        if registry_changed {
            let registry = self.registry_snapshot();
            if registry != self.registry_sent {
                self.registry_sent = registry.clone();
                self.broadcast(Event::Registry(registry));
            }
        }
        self.sync_skills(registry_changed);
        if self.skills != self.skills_sent {
            self.skills_sent = self.skills.clone();
            self.broadcast(Event::Skills(self.skills.clone()));
        }
        if self.mcp_servers != self.mcp_servers_sent {
            self.mcp_servers_sent = self.mcp_servers.clone();
            self.broadcast(Event::McpServers(self.mcp_servers.clone()));
        }
        if self.agent_settings.revision() != self.agent_settings_revision_sent {
            self.agent_settings_revision_sent = self.agent_settings.revision();
            self.broadcast(Event::AgentSettings(self.agent_settings.all().clone()));
        }
        if self.accounts.revision() != self.accounts_revision_sent {
            self.accounts_revision_sent = self.accounts.revision();
            self.broadcast(Event::Accounts(self.accounts.all().clone()));
        }
        if self.machine_icon != self.machine_icon_sent {
            self.machine_icon_sent = self.machine_icon.clone();
            self.broadcast(Event::MachineIcon(self.machine_icon.clone()));
        }
        if self.title_generation != self.title_generation_sent {
            self.title_generation_sent = self.title_generation.clone();
            self.broadcast(Event::TitleGeneration(self.title_generation.clone()));
        }
        self.refresh_storage();
        self.update_node_in_use();
        if self.storage != self.storage_sent {
            self.storage_sent = self.storage.clone();
            self.broadcast(Event::Storage(self.storage.clone()));
        }
        if self.artifacts.revision() != self.artifacts_revision_sent {
            self.artifacts_revision_sent = self.artifacts.revision();
            self.broadcast(Event::Artifacts(self.artifacts_snapshot()));
        }
        if self.cloud.revision() != self.cloud_revision_sent {
            self.cloud_revision_sent = self.cloud.revision();
            self.broadcast(Event::Cloud(self.cloud.snapshot().clone()));
        }

        for connection in std::mem::take(&mut self.changed_connections) {
            // Entries before the first that changed are as every subscriber last got them.
            let changed_from = match connection {
                ConnectionId::Thread(thread_id) => self
                    .threads
                    .get_mut(&thread_id)
                    .and_then(AgentThread::take_entries_changed_from),
                ConnectionId::LoginSession(login_session_id) => self
                    .login_sessions
                    .get_mut(&login_session_id)
                    .and_then(|login_session| login_session.thread.take_entries_changed_from()),
            }
            .unwrap_or(usize::MAX);
            let view = match connection {
                ConnectionId::Thread(thread_id) => self.threads.get(&thread_id),
                ConnectionId::LoginSession(login_session_id) => self
                    .login_sessions
                    .get(&login_session_id)
                    .map(|login_session| &login_session.thread),
            };
            let Some(view) = view else {
                continue;
            };
            for client in self.clients.values_mut() {
                let Some(sent) = client.threads.get_mut(&connection) else {
                    continue;
                };
                if let Some(update) = view.changes_since_from(sent, changed_from) {
                    sent.apply(update.clone());
                    send_to(
                        &client.outgoing,
                        ServerMessage::Event(Event::Thread { connection, update }),
                    );
                }
            }
        }

        self.send_terminal_frames();

        // After the changes, as for any other response.
        for (client, id, result) in answers {
            self.send(
                client,
                ServerMessage::Response {
                    id,
                    result: Ok(Response::ToolResult(result)),
                },
            );
        }
    }

    /// Sends session subscribers what changed in the projects since they were last sent them.
    fn broadcast_projects(&mut self) {
        if self.projects.revision() == self.projects_revision_sent {
            return;
        }
        self.projects_revision_sent = self.projects.revision();
        let projects = self.projects.snapshot();
        let update = self.projects_sent.update_to(&projects);
        self.projects_sent = projects;
        self.broadcast(Event::Projects(update));
    }

    fn broadcast(&self, event: Event) {
        for client in self.clients.values() {
            if client.subscribed_to_session {
                send_to(&client.outgoing, ServerMessage::Event(event.clone()));
            }
        }
    }

    fn send(&self, client: ClientId, message: ServerMessage) {
        if let Some(client) = self.clients.get(&client) {
            send_to(&client.outgoing, message);
        }
    }
}

/// Fails only once the client has disconnected, which the server hears about separately.
fn send_to(outgoing: &mpsc::UnboundedSender<ServerMessage>, message: ServerMessage) {
    outgoing.unbounded_send(message).ok();
}

/// The thread's changes in the scope, with the patch parsed into files.
async fn thread_diff(
    checkpoints: &Checkpoints,
    scope: DiffScope,
    restore: RestoreAvailability,
) -> Result<ThreadDiff> {
    let diff = checkpoints.diff(scope).await?;
    let files = agentz_protocol::diff::parse_patch(&diff.patch);
    let (added, removed) = diff.totals.unwrap_or_else(|| {
        files.iter().fold((0, 0), |(added, removed), file| {
            (added + file.additions, removed + file.deletions)
        })
    });
    Ok(ThreadDiff {
        status: diff.status,
        turns: diff.turns,
        files,
        truncated: diff.truncated,
        // Only turns can be reverted.
        restore: if scope.is_turns() {
            restore
        } else {
            RestoreAvailability::Unavailable("Only turns' changes can be reverted.".into())
        },
        finished_turns: diff.finished_turns,
        base_ref: diff.base_ref,
        added,
        removed,
    })
}

fn registry_dir(data_dir: &std::path::Path) -> PathBuf {
    data_dir.join("agents").join("registry")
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
