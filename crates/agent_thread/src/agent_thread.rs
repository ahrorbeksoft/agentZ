//! One conversation with an ACP agent: starts the agent process, runs an ACP session in the
//! project folder, and keeps the conversation (messages, tool calls, plan, permission
//! requests) as it streams in.
//!
//! The connection setup follows Zed's `agent_servers::acp`. Plain Rust on tokio, so the server
//! can own it: the agent's process, the SDK's handlers and requests in flight report back as
//! [`ThreadMessage`]s, which the thread's owner passes to [`AgentThread::handle`]. What the
//! owner should hear about queues up as [`AgentThreadEvent`]s.

mod acp_v2;
mod attachments;
mod background_work;
mod wire;

pub use attachments::Attachments;
pub use background_work::BackgroundWait;

use std::collections::{HashMap, HashSet, VecDeque};
use std::future::Future;
use std::os::fd::OwnedFd;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use agent_client_protocol::schema::{MaybeUndefined, ProtocolVersion};
use agent_client_protocol::v1::schema as acp;
use agent_client_protocol::v1::{ConnectionTo, Responder};
use agent_client_protocol::{Agent, Client};
use agentz_protocol::agents::select_offers;
use agentz_protocol::attachments::AttachmentId;
pub use agentz_protocol::thread::{
    AuthStatus, BackgroundTask, BackgroundTaskKind, Compaction, ConnectionStatus, ContextUsage,
    DiffLineKind, Elicitation, Entry, FailedMessage, FileDiff, HandoffMark, HandoffSource,
    ImageSize, KeyedPlan, LoginIdentity, LostHistory, ModeSwitch, PendingHandoff, PermissionOption,
    PermissionRequest, PlanContent, PlanItem, QueuedMessage, SessionDefaults, SessionNotice,
    SessionRestore, ThreadAgent, ThreadState, ThreadView, ToolAnswer, ToolCall, TurnOutcome,
    TurnTime,
};
use agentz_protocol::thread::{form_answer, login_code};
use anyhow::{Context as _, Result, anyhow};
use base64::Engine as _;
use futures::channel::{mpsc, oneshot};
use futures::future::BoxFuture;
use futures::{FutureExt as _, SinkExt as _, StreamExt as _};
use gpui_shared_string::SharedString;
use registry::AgentCommand;
pub use registry::CommandFuture;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::task::JoinSet;

use crate::acp_v2::{PROMPT_TAKEN_NOTIFICATION, STEERED_PROMPT_META, Translator};
use crate::wire::{ANSWER_MARKER_SESSION, PAUSE_MARKER_SESSION, Parked, Wire, marker_line};

const STDERR_LINES_KEPT: usize = 20;

/// How long an agent may take to answer `auth/status` before the session opens without it,
/// as in Zed.
const AUTH_STATUS_TIMEOUT: Duration = Duration::from_millis(200);

/// How long an agent may take to close its session before it's stopped anyway.
const CLOSE_SESSION_TIMEOUT: Duration = Duration::from_secs(3);

/// How long after background work the agent waited for ended it may take to go on with
/// its result, as Claude Agent does once it's woken, before the thread counts as done.
const BACKGROUND_RESULT_GRACE: Duration = Duration::from_secs(15);

pub enum AgentThreadEvent {
    /// The agent started or finished working on a prompt.
    WorkingChanged(bool),
    /// The ACP session to restore the thread from later: sent once the session has a prompt.
    SessionStarted(acp::SessionId),
    /// The login the agent reported while that session is in use, to start the thread with
    /// later ([`AgentThread::set_session_login`]).
    SessionLogin(LoginIdentity),
    /// The first prompt of a new conversation was sent; useful as a title.
    FirstPrompt(String),
    /// The agent named the session.
    TitleChanged(String),
    /// The user changed one of the session's settings; Zed keeps it as the agent's default.
    ConfigOptionChanged(acp::SessionConfigId, acp::SessionConfigOptionValue),
    /// The user changed the session's mode; Zed keeps it as the agent's default.
    ModeChanged(acp::SessionModeId),
    /// The agent took a message with handoffs that went with it
    /// ([`ThreadState::pending_handoffs`]).
    HandoffSent,
    /// The user went on without a conversation the next message would have brought, or the
    /// agent knows it already (a fork's, once its session is forked).
    HandoffDropped,
    /// The agent has the notice of these ended tasks ([`AgentThread::send_task_notice`]), so
    /// their parent is told. Until then the notice is the thread's
    /// ([`AgentThread::holds_task_notice`]), and one that goes with the agent is the server's to
    /// tell again.
    TaskNoticeSent(Vec<projects::ThreadId>),
    /// Logging in with the named method succeeded.
    LoggedIn(SharedString),
    /// The agent is logged out: agentZ logged it out, or it asked for a login.
    LoggedOut,
    /// The account the agent says it's logged in to (ACP's `auth/status`).
    AccountReported(AuthStatus),
    /// The connection paused after [`AgentThread::pause`], with everything the agent sent
    /// before handled: the thread can be handed off.
    Paused,
    /// The agent started one of its own subagents, in a session of its own.
    SubagentStarted(Subagent),
    /// What the agent sent in a subagent's session, for its subthread.
    SubagentUpdate {
        session: String,
        update: acp::SessionUpdate,
    },
    /// A message the agent sent one of its subagents in the subagent's session (ACP's
    /// `session_message`): the prompt that starts it, or one that sets it working again.
    SubagentPrompted { session: String, prompt: String },
    /// A subagent ended, or stopped with the agent or its session.
    SubagentEnded {
        session: String,
        end: projects::TaskEnd,
    },
}

/// One of the agent's own subagents, which it runs in a session under the thread's: ACP's
/// subagent sessions, or the earlier draft of them Claude Agent sends JetBrains AIR
/// (`nativeSubagentSessions`). The agent sends its steps to that session, and hears of its
/// end itself.
#[derive(Clone, Debug, PartialEq)]
pub struct Subagent {
    /// The subagent's session.
    pub session: String,
    /// The subagent that started it, by its session; `None` for the thread's own.
    pub parent_session: Option<String>,
    pub name: String,
    /// What it was asked, when the agent says so as it starts it (AIR's draft): its prompt,
    /// or else its description. Otherwise its prompt follows
    /// ([`AgentThreadEvent::SubagentPrompted`]).
    pub task: Option<String>,
    /// Its agent lets agentZ stop it ([`AgentThread::stop_subagent`]).
    pub stoppable: bool,
}

/// Work the owner does around every turn, such as taking checkpoints. The turn waits for it:
/// the prompt goes to the agent once [`TurnPoint::Starting`] is done, and the thread stops
/// working once [`TurnPoint::Ended`] is.
pub type TurnHook = Arc<dyn Fn(TurnPoint) -> BoxFuture<'static, ()> + Send + Sync>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TurnPoint {
    Starting,
    Ended,
}

/// A `terminal/*` request from the agent, with its answer to give (ACP's client terminals).
pub enum TerminalRequest {
    Create(
        acp::CreateTerminalRequest,
        Responder<acp::CreateTerminalResponse>,
    ),
    Output(
        acp::TerminalOutputRequest,
        Responder<acp::TerminalOutputResponse>,
    ),
    WaitForExit(
        acp::WaitForTerminalExitRequest,
        Responder<acp::WaitForTerminalExitResponse>,
    ),
    Kill(
        acp::KillTerminalRequest,
        Responder<acp::KillTerminalResponse>,
    ),
    Release(
        acp::ReleaseTerminalRequest,
        Responder<acp::ReleaseTerminalResponse>,
    ),
}

/// Runs the terminals the agent asks for. With one, the client advertises ACP's `terminal`
/// capability. It must answer without blocking: waiting for an exit answers later.
pub type TerminalHost = Arc<dyn Fn(TerminalRequest) + Send + Sync>;

/// Answers the agent's `mcp/message` requests to the MCP servers declared on the ACP connection
/// itself (MCP-over-ACP's `acp` servers), routed by the server id. It must answer without
/// blocking: a tool call answers later.
pub type McpHost =
    Arc<dyn Fn(acp::MessageMcpRequest, Responder<acp::MessageMcpResponse>) + Send + Sync>;

/// The result of background work, for [`AgentThread::handle`].
pub struct ThreadMessage {
    /// Which connection the message belongs to. Messages from before a reload are dropped.
    generation: u64,
    kind: MessageKind,
}

pub type ThreadInbox = mpsc::UnboundedReceiver<ThreadMessage>;

enum MessageKind {
    Connected(Result<(AgentCommand, Connected)>),
    Incoming(Incoming),
    Stderr(String),
    Exited(String),
    SessionOpened {
        connection: ConnectionTo<Agent>,
        result: std::result::Result<SessionSetup, agent_client_protocol::Error>,
    },
    Authenticated {
        method_name: Option<SharedString>,
        result: std::result::Result<(), agent_client_protocol::Error>,
    },
    LoggedOut(std::result::Result<(), agent_client_protocol::Error>),
    ConfigOptionSet {
        previous: Vec<acp::SessionConfigOption>,
        previous_synthetic_yolo: bool,
        result:
            std::result::Result<acp::SetSessionConfigOptionResponse, agent_client_protocol::Error>,
    },
    ModeSet {
        previous_mode: acp::SessionModeId,
        previous_synthetic_yolo: bool,
        result: std::result::Result<(), agent_client_protocol::Error>,
    },
    TitleSet(std::result::Result<acp::SetSessionTitleResponse, agent_client_protocol::Error>),
    PromptFinished(std::result::Result<acp::PromptResponse, agent_client_protocol::Error>),
    /// The pause's marker made it through the SDK.
    PauseMarker,
    /// The answer to an adopted agent's prompt arrived, after what the agent sent before it.
    AnswerMarker,
    /// A pause that was called off finished; the connection resumes.
    PauseCalledOff(Parked),
    /// An adopted agent's new connection is ready.
    Reconnected(ConnectionTo<Agent>),
    /// The agent says the URL elicitation is done (`elicitation/complete`).
    ElicitationCompleted(acp::ElicitationId),
    /// The agent called off an elicitation it asked for.
    ElicitationCancelled(u64),
    /// The agent reported its login via `auth/status_update`.
    AuthStatus(AuthStatus),
    /// The initial `auth/status` probe finished after `AUTH_STATUS_TIMEOUT`; ignored if a
    /// notification or login transition superseded it.
    AuthStatusQuery(AuthStatus),
    /// The owner's work after the agent's work of its own is done.
    OwnWorkEnded,
    /// An agent on ACP v2 finished replaying the history of the session given.
    ReplayComplete {
        session: String,
    },
    /// An agent on ACP v2 reported its foreground work in the session given, and the
    /// `background` items it listed, if it listed them.
    AgentState {
        session: String,
        state: AgentState,
        background: Option<Vec<Value>>,
    },
    /// [`BACKGROUND_RESULT_GRACE`] passed since the background work with this count ended.
    BackgroundResultOverdue(u64),
    /// An agent on ACP v2 took in the oldest message sent into its turn, in the session given.
    SteeredTaken {
        session: String,
    },
    /// The agent answered a message sent into its turn on ACP v2.
    SteeredPromptFinished {
        id: u64,
        result: std::result::Result<acp::PromptResponse, agent_client_protocol::Error>,
    },
}

/// What an agent on ACP v2 reports of its foreground work (`state_update`). Background work
/// goes on while it's idle.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum AgentState {
    Running,
    RequiresAction,
    Idle,
}

/// A message waiting for the turn to end.
struct AfterTurn {
    parts: Vec<MessagePart>,
    /// The queued message sent into the turn that it is, shown as steering until it goes
    /// ([`ThreadState::steering_messages`]).
    steering: Option<u64>,
    /// The agent that sent it, when not the user (`prompts_from_agents`).
    from: Option<projects::ThreadCreator>,
    /// The notice of ended tasks it is ([`AgentThread::send_task_notice`]), marked as one once
    /// the agent has it.
    notice: Option<TaskNotice>,
}

/// Who a notice of ended tasks is from, and the tasks it announces
/// ([`AgentThread::send_task_notice`]).
#[derive(Clone)]
struct TaskNotice {
    from: projects::ThreadCreator,
    tasks: Vec<projects::ThreadId>,
}

/// A message sent into the turn, as a prompt of its own.
struct SteeredPrompt {
    id: u64,
    /// The queued message it is ([`ThreadState::steering_messages`]).
    steering: u64,
    parts: Vec<MessagePart>,
    /// The agent that sent it, when not the user (`prompts_from_agents`).
    from: Option<projects::ThreadCreator>,
    /// The agent took it in, and it shows in the thread.
    taken: bool,
}

#[derive(Clone)]
struct MessageSender {
    sender: mpsc::UnboundedSender<ThreadMessage>,
    generation: u64,
}

impl MessageSender {
    /// Hands the message back if the thread is gone.
    fn send(&self, kind: MessageKind) -> std::result::Result<(), Box<MessageKind>> {
        self.sender
            .unbounded_send(ThreadMessage {
                generation: self.generation,
                kind,
            })
            .map_err(|error| Box::new(error.into_inner().kind))
    }
}

enum Incoming {
    Notification(acp::SessionNotification),
    Permission(
        acp::RequestPermissionRequest,
        Responder<acp::RequestPermissionResponse>,
    ),
    Elicitation(
        acp::CreateElicitationRequest,
        Responder<acp::CreateElicitationResponse>,
    ),
}

/// The answer to an elicitation in [`ThreadState::elicitations`].
struct ElicitationResponder {
    id: u64,
    responder: Responder<acp::CreateElicitationResponse>,
    /// Dropped once answered, which ends the task watching for the agent to call it off.
    _answered: oneshot::Sender<()>,
}

struct Session {
    connection: ConnectionTo<Agent>,
    session_id: acp::SessionId,
}

struct SentMessage {
    parts: Vec<MessagePart>,
}

/// Each thread's connections are counted from a number of their own, so what a stopped
/// thread's agent sent can't pass for a message to the thread that took its place.
fn next_generation() -> u64 {
    static GENERATIONS: AtomicU64 = AtomicU64::new(0);
    GENERATIONS.fetch_add(1, Ordering::Relaxed)
}

pub struct AgentThread {
    /// What clients see.
    view: ThreadView,
    /// Answers to the permission requests in `view`, by tool call.
    permission_responders: Vec<(acp::ToolCallId, Responder<acp::RequestPermissionResponse>)>,
    elicitation_responders: Vec<ElicitationResponder>,
    next_elicitation_id: u64,
    next_notice_id: u64,
    /// Set once the agent is initialized; kept so a session can be (re)opened after logging in.
    connection: Option<ConnectionTo<Agent>>,
    previous_session: Option<acp::SessionId>,
    /// The session the thread's first one forks ([`Self::fork_session`]).
    fork_source: Option<acp::SessionId>,
    /// The login the agent reported while `previous_session` was in use.
    session_login: Option<LoginIdentity>,
    session: Option<Session>,
    pending_title: Option<String>,
    queued_prompts: Vec<Vec<MessagePart>>,
    /// Messages sent into a turn that the agent didn't take, sent one a turn as turns end.
    after_turn: VecDeque<AfterTurn>,
    /// The first entry that changed since the server last sent this thread's changes, so it
    /// doesn't compare a long conversation's every entry on each update.
    entries_changed_from: Option<usize>,
    /// The handoffs that went with the prompt in flight, taken from
    /// [`ThreadState::pending_handoffs`]. They go back there if the prompt fails, for the next
    /// message to bring.
    handoff_in_flight: Vec<PendingHandoff>,
    /// Who answers the thread's turns, for their records ([`TurnTime::agent`]).
    agent: Option<ThreadAgent>,
    /// How many entries there were when the turn in progress started.
    turn_started_entries: usize,
    /// How the turn ending ended, for its record.
    turn_outcome: TurnOutcome,
    /// The user's last message, as it went to the agent, to send again if it doesn't get
    /// through ([`ThreadState::failed_message`]).
    last_message: Option<SentMessage>,
    /// Given to the agent with every session it opens.
    mcp_servers: Vec<acp::McpServer>,
    /// Where images the agent shows or replays are kept, for messages to link to.
    attachments: Option<Attachments>,
    terminal_host: Option<TerminalHost>,
    mcp_host: Option<McpHost>,
    turn_hook: Option<TurnHook>,
    /// Set by [`Self::cancel`] for the turn in flight, in case its prompt hasn't gone out yet.
    turn_cancelled: Option<Arc<AtomicBool>>,
    stderr_lines: VecDeque<String>,
    /// False for a connection made only to log in or out (from settings), which never opens a
    /// session.
    opens_session: bool,
    /// False for agents whose sessions open while logged out too (Claude, Devin), so
    /// `session/new` succeeding doesn't mean the account is logged in.
    session_proves_login: bool,
    /// Login state from the server's status command, held until the agent finishes connecting so
    /// the UI doesn't leave `Connecting` before `auth_methods` arrive.
    checked_logged_in: Option<bool>,
    /// Whether an `auth/status_update` or login transition superseded a pending initial
    /// `auth/status` probe.
    auth_status_updated: bool,
    /// The agent is asked for ACP v2 before v1 (Settings › General › Experimental), for each
    /// start of it.
    acp_v2: bool,
    /// The login method that reads a key from the agent's environment, which clients are asked
    /// for ([`Self::set_key_method`]).
    key_method: Option<acp::AuthMethodId>,
    /// The login to start once the restarted agent is up ([`Self::restart_with`]).
    authenticate_once_connected: Option<acp::AuthMethodId>,
    /// The restarted agent waits for the user to log in instead of opening a session
    /// ([`Self::started_login_unasked`]).
    waits_for_login: bool,
    defaults: SessionDefaults,
    events: Vec<AgentThreadEvent>,
    /// `None` for a thread that never starts.
    runtime: Option<tokio::runtime::Handle>,
    messages: mpsc::UnboundedSender<ThreadMessage>,
    generation: u64,
    /// The agent process, its connection and requests in flight. Dropping the thread (or
    /// reloading it) aborts them, which also stops the agent.
    tasks: JoinSet<()>,
    /// The agent's pipes under the SDK.
    wire: Option<Wire>,
    /// The agent's process, which [`Self::release`] leaves running.
    process: Option<AgentProcess>,
    /// Stops an adopted agent, which isn't this process's child, with the thread.
    adopted_process: Option<ProcessGuard>,
    /// A pause in progress (see [`Self::pause`]).
    pausing: Option<Arc<Mutex<PauseSlot>>>,
    /// An adopted agent's session, open once its new connection is.
    pending_session: Option<acp::SessionId>,
    /// The thread has its whole conversation: from its [`Transcript`], or since a session
    /// opened. What the agent replays as the session loads again is dropped then, as t3code
    /// drops it.
    has_conversation: bool,
    /// The session is loading, and what the agent replays is dropped.
    dropping_replay: bool,
    /// Counts changes to what [`Self::transcript`] gives, so the server saves it only when it
    /// changed.
    conversation_revision: u64,
    /// The agent works without a prompt, as it reports on ACP v2 (`state_update`): going on
    /// once background work it started ended, or past its prompt's answer. It ends at `idle`.
    working_on_its_own: bool,
    /// The agent's work of its own ended, and the owner's work after a turn is being done.
    own_work_ending: bool,
    /// The agent's next message starts an entry of its own rather than going on with the last.
    new_message_due: bool,
    /// The sessions of the agent's own subagents ([`Subagent`]), and whether each still runs.
    /// Their updates go to their subthreads rather than into this conversation. Those of one
    /// that's over, or that a loading session replays (its subthread has its conversation
    /// already), are dropped.
    subagent_sessions: HashMap<String, bool>,
    /// The subagents whose agent lets agentZ stop them (ACP's subagent `cancel` capability).
    stoppable_subagents: HashSet<String>,
    /// The last message each subagent was sent ([`AgentThreadEvent::SubagentPrompted`]), by
    /// its session, which the agent may go on streaming.
    subagent_messages: HashMap<String, acp::MessageId>,
    /// The messages subagents sent out of their own sessions: their answers, whose chunks
    /// aren't prompts for them.
    subagent_answers: HashSet<acp::MessageId>,
    /// The sessions whose history an agent on ACP v2 finished replaying (`replay_complete`):
    /// what comes in them next is live, even before the session's answer.
    replay_completed: HashSet<String>,
    /// The thread is a subagent's ([`Self::subagent`]): it takes no messages, and only the
    /// parent's agent stops it.
    runs_in_parent: bool,
    /// The agent's foreground work as it last reported it, on ACP v2.
    agent_state: Option<AgentState>,
    /// The tool calls whose background work the agent said it waits for
    /// (`agentz_background_wait`), which hold its turn until they end.
    awaited_tool_calls: HashSet<acp::ToolCallId>,
    /// Background work the agent waited for ended while it was idle, and it's expected to go
    /// on with the result for up to [`BACKGROUND_RESULT_GRACE`].
    background_result_due: bool,
    /// Counts the times background work the agent waited for ended, so only the latest
    /// one's grace ends [`Self::background_result_due`].
    background_endings: u64,
    /// The states the agent reported, by session, while the session opened: `session/new`'s
    /// session is known only once it's answered, and v2 reports a resumed session's state
    /// before its answer (Zed's `PendingSessionUpdates`).
    opening_states: HashMap<String, (AgentState, Option<Vec<Value>>)>,
    /// Messages sent into the turn, oldest first, until the agent answers them: on ACP v2, or
    /// on v1 to an agent that steers with prompts ([`Self::steers_with_prompts`]).
    steered_prompts: VecDeque<SteeredPrompt>,
    next_steered_prompt: u64,
    /// The agent on ACP v1 carries a running turn on under the next prompt sent into it, as
    /// `agy acp` does from 1.5.0: its answer to the running prompt says the next was taken in
    /// ([`Wire::steer_with_prompts`]).
    steers_with_prompts: bool,
    /// The agent is `agy acp`, which has no YOLO mode, so agentZ offers one: `agy acp` stays in
    /// its `default` mode, which asks before acting, and agentZ allows what it asks.
    synthesizes_yolo: bool,
    /// The user chose agentZ's YOLO ([`Self::synthesizes_yolo`]).
    synthetic_yolo: bool,
}

/// The agent's process id, and whether stopping the thread stops it.
#[derive(Clone)]
struct AgentProcess {
    pid: u32,
    armed: Arc<AtomicBool>,
}

/// Kills the agent when dropped, unless disarmed: once it exited (its id may be reused) or
/// was handed to another server.
struct ProcessGuard(AgentProcess);

impl Drop for ProcessGuard {
    fn drop(&mut self) {
        if self.0.armed.swap(false, Ordering::SeqCst) {
            kill(self.0.pid);
        }
    }
}

/// Kills the agent with what it started (Zed's `util::process::Child::kill`): agents start
/// tools and MCP servers.
fn kill(pid: u32) {
    let Ok(pid) = libc::pid_t::try_from(pid) else {
        return;
    };
    // SAFETY: only sends a signal to the agent's process group, which it leads.
    if unsafe { libc::killpg(pid, libc::SIGKILL) } == 0 {
        return;
    }
    // An agent started by an older server, handed off from it, shares that server's group.
    // SAFETY: only sends a signal to the agent's process.
    if unsafe { libc::kill(pid, libc::SIGKILL) } != 0 {
        log::warn!(
            "failed to stop the agent (pid {pid}): {}",
            std::io::Error::last_os_error()
        );
    }
}

#[derive(Default)]
struct PauseSlot {
    parked: Option<Parked>,
    called_off: bool,
}

/// What a thread knew when its agent was handed to another server, to go on from there with
/// [`AgentThread::adopt`].
#[derive(Serialize, Deserialize)]
pub struct AgentSnapshot {
    view: ThreadView,
    session_id: acp::SessionId,
    previous_session: Option<acp::SessionId>,
    pending_title: Option<String>,
    mcp_servers: Vec<acp::McpServer>,
    defaults: SessionDefaults,
    stderr_lines: Vec<String>,
    pid: u32,
    /// The prompt the agent works on, by its JSON-RPC id.
    prompt_id: Option<Value>,
    /// The agent works without a prompt ([`AgentThread::working_on_its_own`]).
    #[serde(default)]
    working_on_its_own: bool,
    /// [`AgentThread::subagent_sessions`].
    #[serde(default)]
    subagent_sessions: HashMap<String, bool>,
    /// [`AgentThread::stoppable_subagents`].
    #[serde(default)]
    stoppable_subagents: HashSet<String>,
    /// [`AgentThread::handoff_in_flight`].
    #[serde(default)]
    handoff_in_flight: Vec<PendingHandoff>,
    /// [`AgentThread::agent`].
    #[serde(default)]
    agent: Option<ThreadAgent>,
    /// Requests the agent waits on an answer to, as it sent them.
    unanswered: Vec<String>,
    stdout_rest: Vec<u8>,
    stderr_rest: Vec<u8>,
    /// What's in flight in ACP v2's translation, for an agent on v2.
    #[serde(default = "Translator::v1")]
    translator: Translator,
    /// [`AgentThread::agent_state`].
    #[serde(default)]
    agent_state: Option<AgentState>,
    /// [`AgentThread::awaited_tool_calls`].
    #[serde(default)]
    awaited_tool_calls: HashSet<acp::ToolCallId>,
}

/// A thread's conversation as its server keeps it, as t3code keeps each thread's messages, so
/// the thread opens with all of it: an agent's `session/load` may replay only the end of a long
/// conversation, and some can't replay at all.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Transcript {
    pub entries: Vec<Entry>,
    pub plan: Vec<PlanItem>,
    pub plans: Vec<KeyedPlan>,
    pub finished_turns: Vec<TurnTime>,
    pub prompts_from_agents: Vec<(usize, projects::ThreadCreator)>,
    pub task_notices: Vec<usize>,
    pub announced_tasks: Vec<(usize, Vec<projects::ThreadId>)>,
    pub sent_times: Vec<(usize, SystemTime)>,
    pub handoffs: Vec<HandoffMark>,
}

/// A [`Transcript`] borrowed from its thread, which saves in the same form. The server saves
/// it every few seconds while the thread works, and copying a long conversation each time
/// left it holding many times the conversation's size in memory.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct TranscriptRef<'a> {
    pub entries: &'a [Entry],
    pub plan: &'a [PlanItem],
    pub plans: &'a [KeyedPlan],
    pub finished_turns: &'a [TurnTime],
    pub prompts_from_agents: &'a [(usize, projects::ThreadCreator)],
    pub task_notices: &'a [usize],
    pub announced_tasks: &'a [(usize, Vec<projects::ThreadId>)],
    pub sent_times: &'a [(usize, SystemTime)],
    pub handoffs: &'a [HandoffMark],
}

impl From<TranscriptRef<'_>> for Transcript {
    fn from(transcript: TranscriptRef<'_>) -> Self {
        Self {
            entries: transcript.entries.to_vec(),
            plan: transcript.plan.to_vec(),
            plans: transcript.plans.to_vec(),
            finished_turns: transcript.finished_turns.to_vec(),
            prompts_from_agents: transcript.prompts_from_agents.to_vec(),
            task_notices: transcript.task_notices.to_vec(),
            announced_tasks: transcript.announced_tasks.to_vec(),
            sent_times: transcript.sent_times.to_vec(),
            handoffs: transcript.handoffs.to_vec(),
        }
    }
}

/// A thread's agent, handed to another server: the snapshot and the agent's pipes.
pub struct HandedOffAgent {
    pub snapshot: AgentSnapshot,
    pub stdin: OwnedFd,
    pub stdout: OwnedFd,
    pub stderr: OwnedFd,
}

impl std::ops::Deref for AgentThread {
    type Target = ThreadView;

    fn deref(&self) -> &Self::Target {
        &self.view
    }
}

impl Drop for AgentThread {
    /// A thread that goes away closes its session before its agent stops. Otherwise the agent
    /// stops with the thread's fields.
    fn drop(&mut self) {
        if !self.can_close_session() {
            return;
        }
        let Some(runtime) = self.runtime.clone() else {
            return;
        };
        runtime.spawn(self.stop_agent());
    }
}

impl AgentThread {
    /// Starts the agent and an ACP session in `cwd`. With `previous_session`, the earlier
    /// conversation is loaded (or at least resumed) when the agent supports it. Prompts sent
    /// before the session is ready are queued. With `acp_v2`, the agent is asked for ACP v2
    /// first.
    ///
    /// Pass what arrives on the returned inbox to [`Self::handle`], and drain
    /// [`Self::take_events`] after each call.
    #[allow(clippy::too_many_arguments)]
    pub fn start(
        runtime: tokio::runtime::Handle,
        agent_name: SharedString,
        command: CommandFuture,
        cwd: PathBuf,
        previous_session: Option<acp::SessionId>,
        terminal_host: Option<TerminalHost>,
        mcp_host: Option<McpHost>,
        acp_v2: bool,
    ) -> (Self, ThreadInbox) {
        let (mut this, inbox) =
            Self::new(Some(runtime), agent_name, ConnectionStatus::Connecting, cwd);
        this.previous_session = previous_session;
        this.terminal_host = terminal_host;
        this.mcp_host = mcp_host;
        this.acp_v2 = acp_v2;
        this.connect_agent(command);
        (this, inbox)
    }

    /// Starts the agent only to log in or out of it, as from its settings. No session is opened,
    /// so the agent starts in a scratch directory.
    pub fn start_for_login_session(
        runtime: tokio::runtime::Handle,
        agent_name: SharedString,
        command: CommandFuture,
        acp_v2: bool,
    ) -> (Self, ThreadInbox) {
        let (mut this, inbox) = Self::new(
            Some(runtime),
            agent_name,
            ConnectionStatus::Connecting,
            std::env::temp_dir(),
        );
        this.opens_session = false;
        this.acp_v2 = acp_v2;
        this.connect_agent(command);
        (this, inbox)
    }

    /// A thread that cannot start, e.g. because its agent is not installed.
    pub fn failed(agent_name: SharedString, error: impl Into<SharedString>) -> Self {
        let (this, _) = Self::new(
            None,
            agent_name,
            ConnectionStatus::Failed(error.into()),
            PathBuf::new(),
        );
        this
    }

    /// A thread whose agent can't start until its folder is made again: it shows the
    /// conversation restored into it, and takes no messages itself.
    pub fn without_agent(agent_name: SharedString, cwd: PathBuf) -> Self {
        let (this, _) = Self::new(None, agent_name, ConnectionStatus::Ready, cwd);
        this
    }

    /// A thread whose agent agentZ won't start, for `reason`: it shows the conversation
    /// restored into it, and takes no messages.
    pub fn read_only(agent_name: SharedString, cwd: PathBuf, reason: String) -> Self {
        let (this, _) = Self::new(
            None,
            agent_name,
            ConnectionStatus::Failed(reason.into()),
            cwd,
        );
        this
    }

    /// The subthread of one of the agent's own subagents ([`Subagent`]). It has no agent of its
    /// own: the parent's runs the subagent, and the owner passes on what that sends in the
    /// subagent's session ([`Self::apply_subagent_update`]).
    pub fn subagent(agent_name: SharedString, cwd: PathBuf) -> Self {
        let (mut this, _) = Self::new(None, agent_name, ConnectionStatus::Ready, cwd);
        this.has_conversation = true;
        this.runs_in_parent = true;
        this
    }

    /// The subagent works, from the agent that gave it `prompt`, if that's still to show.
    pub fn start_subagent(&mut self, prompt: Option<(String, projects::ThreadCreator)>) {
        if let Some((prompt, from)) = prompt {
            let index = self.view.entries.len();
            self.view.state.sent_times.push((index, SystemTime::now()));
            self.view.state.prompts_from_agents.push((index, from));
            self.push_entry(Entry::UserMessage(prompt));
        }
        self.set_working(true);
    }

    /// Whether it's a subagent's thread ([`Self::subagent`]).
    pub fn runs_in_parent(&self) -> bool {
        self.runs_in_parent
    }

    /// What the parent's agent sent in the subagent's session.
    pub fn apply_subagent_update(&mut self, update: acp::SessionUpdate) {
        self.apply_update(update);
        // Named by the parent's agent as it started it.
        self.pending_title = None;
    }

    /// The subagent ended, so its subthread is done.
    pub fn end_subagent(&mut self) {
        self.set_working(false);
    }

    /// Shows a subagent the agent started as a card in the conversation, which opens its
    /// subthread.
    pub fn add_subagent_card(&mut self, subagent: &Subagent, subthread: projects::ThreadId) {
        self.push_entry(Entry::ToolCall(ToolCall {
            started_at: Some(SystemTime::now()),
            subthread: Some(subthread),
            ..ToolCall::new(
                subagent_card_id(&subagent.session),
                subagent.name.clone(),
                acp::ToolKind::Other,
                acp::ToolCallStatus::InProgress,
            )
        }));
    }

    /// The card of the subagent working in `subthread` shows its end, and its report.
    pub fn end_subagent_card(
        &mut self,
        subthread: projects::ThreadId,
        end: projects::TaskEnd,
        report: Option<String>,
    ) {
        let Some(index) = self.view.entries.iter().rposition(|entry| {
            matches!(
                entry,
                Entry::ToolCall(tool_call)
                    if tool_call.subthread == Some(subthread) && tool_call.is_running()
            )
        }) else {
            return;
        };
        self.entry_changed(index);
        let Entry::ToolCall(tool_call) = &mut self.view.entries[index] else {
            return;
        };
        tool_call.status = match end {
            projects::TaskEnd::Completed => acp::ToolCallStatus::Completed,
            _ => acp::ToolCallStatus::Failed,
        };
        tool_call.text = report.into_iter().collect();
        note_end(tool_call);
    }

    fn new(
        runtime: Option<tokio::runtime::Handle>,
        agent_name: SharedString,
        status: ConnectionStatus,
        cwd: PathBuf,
    ) -> (Self, ThreadInbox) {
        let (messages, inbox) = mpsc::unbounded();
        let this = Self {
            view: ThreadView {
                state: ThreadState {
                    agent_name,
                    status,
                    cwd,
                    ..ThreadState::default()
                },
                entries: Vec::new(),
            },
            permission_responders: Vec::new(),
            elicitation_responders: Vec::new(),
            next_elicitation_id: 0,
            next_notice_id: 0,
            connection: None,
            previous_session: None,
            fork_source: None,
            session_login: None,
            session: None,
            pending_title: None,
            queued_prompts: Vec::new(),
            after_turn: VecDeque::new(),
            entries_changed_from: Some(0),
            handoff_in_flight: Vec::new(),
            agent: None,
            turn_started_entries: 0,
            turn_outcome: TurnOutcome::Completed,
            last_message: None,
            mcp_servers: Vec::new(),
            attachments: None,
            terminal_host: None,
            mcp_host: None,
            turn_hook: None,
            turn_cancelled: None,
            stderr_lines: VecDeque::new(),
            opens_session: true,
            session_proves_login: true,
            checked_logged_in: None,
            auth_status_updated: false,
            acp_v2: false,
            key_method: None,
            authenticate_once_connected: None,
            waits_for_login: false,
            defaults: SessionDefaults::default(),
            events: Vec::new(),
            runtime,
            messages,
            generation: next_generation(),
            tasks: JoinSet::new(),
            wire: None,
            process: None,
            adopted_process: None,
            pausing: None,
            pending_session: None,
            has_conversation: false,
            dropping_replay: false,
            conversation_revision: 0,
            working_on_its_own: false,
            own_work_ending: false,
            new_message_due: false,
            subagent_sessions: HashMap::new(),
            stoppable_subagents: HashSet::new(),
            subagent_messages: HashMap::new(),
            subagent_answers: HashSet::new(),
            replay_completed: HashSet::new(),
            runs_in_parent: false,
            agent_state: None,
            awaited_tool_calls: HashSet::new(),
            background_result_due: false,
            background_endings: 0,
            opening_states: HashMap::new(),
            steered_prompts: VecDeque::new(),
            next_steered_prompt: 0,
            steers_with_prompts: false,
            synthesizes_yolo: false,
            synthetic_yolo: false,
        };
        (this, inbox)
    }

    /// Starts with the conversation the server kept ([`Self::transcript`]). Set it right after
    /// starting: the session opens once the agent has connected.
    pub fn restore_transcript(&mut self, transcript: Transcript) {
        if transcript.entries.is_empty() {
            return;
        }
        self.view.entries = transcript.entries;
        self.view.state.plan = transcript.plan;
        self.view.state.plans = transcript.plans;
        self.view.state.finished_turns = transcript.finished_turns;
        self.view.state.prompts_from_agents = transcript.prompts_from_agents;
        self.view.state.task_notices = transcript.task_notices;
        self.view.state.announced_tasks = transcript.announced_tasks;
        self.view.state.sent_times = transcript.sent_times;
        self.view.state.handoffs = transcript.handoffs;
        self.entry_changed(0);
        self.has_conversation = true;
    }

    /// The login the agent reported while the previous session was in use
    /// ([`AgentThreadEvent::SessionLogin`]), to tell whether a session that doesn't load was
    /// lost to an account change. Set it right after starting.
    pub fn set_session_login(&mut self, login: Option<LoginIdentity>) {
        self.session_login = login;
    }

    /// Changes whenever [`Self::transcript`] does, and is `None` while that is.
    pub fn conversation_revision(&self) -> Option<u64> {
        self.has_conversation.then_some(self.conversation_revision)
    }

    /// The conversation for the server to keep, once the thread has all of it: not while its
    /// session is still replaying it.
    pub fn transcript(&self) -> Option<TranscriptRef<'_>> {
        self.has_conversation.then(|| TranscriptRef {
            entries: &self.view.entries,
            plan: &self.view.state.plan,
            plans: &self.view.state.plans,
            finished_turns: &self.view.state.finished_turns,
            prompts_from_agents: &self.view.state.prompts_from_agents,
            task_notices: &self.view.state.task_notices,
            announced_tasks: &self.view.state.announced_tasks,
            sent_times: &self.view.state.sent_times,
            handoffs: &self.view.state.handoffs,
        })
    }

    /// MCP servers for the agent to start with its sessions. Set it right after starting: the
    /// session opens once the agent has connected.
    pub fn set_mcp_servers(&mut self, mcp_servers: Vec<acp::McpServer>) {
        self.mcp_servers = mcp_servers;
    }

    /// Work to do around each turn. Set it right after starting.
    pub fn set_turn_hook(&mut self, hook: TurnHook) {
        self.turn_hook = Some(hook);
    }

    /// Where to keep the images the agent shows, and the ones its history replays. Without it
    /// they show as a plain `@Image`. Set it right after starting.
    pub fn set_attachments(&mut self, attachments: Attachments) {
        self.attachments = Some(attachments);
    }

    /// The thread's queue, which its owner keeps, for clients to see.
    pub fn set_queued_messages(&mut self, messages: Vec<QueuedMessage>, steering: bool) {
        self.view.state.queued_messages = messages;
        self.view.state.steering_queued = steering;
    }

    /// The thread's new worktree or pasture being made, which its owner does, for clients to
    /// see.
    pub fn set_workspace_setup(
        &mut self,
        setup: Option<agentz_protocol::workspace::WorkspaceSetup>,
    ) {
        self.view.state.workspace_setup = setup;
    }

    /// Keeps an image the agent sent, for a message to link to.
    fn keep_image(&self, mime_type: &str, data: &str) -> Option<AttachmentId> {
        let attachments = self.attachments.as_ref()?;
        match attachments.add_base64(mime_type, data) {
            Ok(id) => Some(id),
            Err(error) => {
                log::error!("failed to keep an image from the agent: {error:#}");
                None
            }
        }
    }

    /// [`Self::keep_image`], with the image's size for its caption.
    fn keep_sized_image(
        &self,
        mime_type: &str,
        data: &str,
    ) -> Option<(AttachmentId, Option<ImageSize>)> {
        let attachments = self.attachments.as_ref()?;
        let kept = base64::engine::general_purpose::STANDARD
            .decode(data)
            .context("decoding the image")
            .and_then(|bytes| Ok((attachments.add(mime_type, &bytes)?, image_size(&bytes))));
        match kept {
            Ok(kept) => Some(kept),
            Err(error) => {
                log::error!("failed to keep an image from the agent: {error:#}");
                None
            }
        }
    }

    /// The events since the last call, oldest first.
    pub fn take_events(&mut self) -> Vec<AgentThreadEvent> {
        std::mem::take(&mut self.events)
    }

    fn emit(&mut self, event: AgentThreadEvent) {
        self.events.push(event);
    }

    fn sender(&self) -> MessageSender {
        MessageSender {
            sender: self.messages.clone(),
            generation: self.generation,
        }
    }

    /// Runs `work` in the background and passes its result back through the inbox.
    fn spawn(&mut self, work: impl Future<Output = MessageKind> + Send + 'static) {
        let sender = self.sender();
        self.spawn_task(async move {
            sender.send(work.await).ok();
        });
    }

    fn spawn_task(&mut self, task: impl Future<Output = ()> + Send + 'static) {
        let Some(runtime) = &self.runtime else {
            log::error!("{} can't start background work", self.view.state.agent_name);
            return;
        };
        while self.tasks.try_join_next().is_some() {}
        self.tasks.spawn_on(task, runtime);
    }

    fn connect_agent(&mut self, command: CommandFuture) {
        let cwd = self.view.state.cwd.clone();
        let sender = self.sender();
        let terminal_host = self.terminal_host.clone();
        let mcp_host = self.mcp_host.clone();
        let acp_v2 = self.acp_v2;
        self.spawn_task(async move {
            // The agent's own tasks, which stop the agent when dropped.
            let mut agent_tasks = JoinSet::new();
            let result = async {
                let command = command.await?;
                let connected = connect(
                    command.clone(),
                    cwd,
                    sender.clone(),
                    terminal_host,
                    mcp_host,
                    &mut agent_tasks,
                    acp_v2,
                )
                .await?;
                anyhow::Ok((command, connected))
            }
            .await;
            let connected = result.is_ok();
            sender.send(MessageKind::Connected(result)).ok();
            if connected {
                while agent_tasks.join_next().await.is_some() {}
            }
        });
    }

    /// Applies the result of background work.
    pub fn handle(&mut self, message: ThreadMessage) {
        if message.generation != self.generation {
            match message.kind {
                MessageKind::Incoming(Incoming::Permission(_, responder)) => {
                    cancel_permission(responder)
                }
                MessageKind::Incoming(Incoming::Elicitation(_, responder)) => {
                    cancel_elicitation(responder)
                }
                _ => {}
            }
            return;
        }
        match message.kind {
            MessageKind::Connected(Ok((command, connected))) => {
                self.view.state.command = Some(command);
                // `agy acp` steers on v1: it carries the turn on under the next prompt.
                self.steers_with_prompts = !connected.wire.is_v2()
                    && antigravity_steers_with_prompt(connected.agent_info.as_ref());
                if self.steers_with_prompts {
                    connected.wire.steer_with_prompts();
                }
                self.view.state.supports_steering =
                    connected.wire.is_v2() || self.steers_with_prompts;
                self.wire = Some(connected.wire);
                self.process = Some(connected.process);
                self.connection = Some(connected.connection);
                self.view.state.capabilities = connected.capabilities;
                self.agent_state = None;
                // What the agent before it left running ended with it.
                self.clear_background();
                for prompt in std::mem::take(&mut self.steered_prompts) {
                    if !prompt.taken {
                        self.steering_ended(prompt.steering);
                    }
                }
                self.view.state.auth_methods = connected.auth_methods;
                self.mark_key_method();
                self.view.state.agent_info = connected.agent_info;
                if let Some(status) = connected.auth_status {
                    self.apply_auth_status(status);
                } else if let Some(logged_in) = self.checked_logged_in
                    && self.view.state.logged_in.is_none()
                {
                    self.view.state.logged_in = Some(logged_in);
                }
                if let Some(method_id) = self.authenticate_once_connected.take() {
                    self.view.state.status = ConnectionStatus::AuthRequired;
                    self.authenticate(method_id, None);
                    return;
                }
                if std::mem::take(&mut self.waits_for_login) {
                    self.view.state.status = ConnectionStatus::AuthRequired;
                    self.fail_queued_prompts(FailedMessage::NeedsLogin);
                    return;
                }
                // A login session opens an empty session too: it is how the login
                // status (and the agent's settings) can be learned over ACP.
                self.open_session();
            }
            MessageKind::Connected(Err(error)) => {
                log::error!("failed to start agent: {error:#}");
                self.fail(format!("{error:#}"));
            }
            MessageKind::Incoming(incoming) => self.handle_incoming(incoming),
            MessageKind::Stderr(line) => self.record_stderr(line),
            MessageKind::Exited(message) => {
                // Its id may be reused now.
                if let Some(guard) = &self.adopted_process {
                    guard.0.armed.store(false, Ordering::SeqCst);
                }
                self.fail(message)
            }
            MessageKind::PauseMarker => {
                let parked = self
                    .pausing
                    .as_ref()
                    .and_then(|slot| lock_slot(slot).parked.take());
                if let (Some(parked), Some(wire)) = (parked, &mut self.wire) {
                    wire.park(parked);
                    self.emit(AgentThreadEvent::Paused);
                }
            }
            MessageKind::PauseCalledOff(parked) => {
                if let (Some(wire), Some(runtime)) = (&mut self.wire, &self.runtime) {
                    wire.park(parked);
                    wire.resume(runtime);
                }
            }
            MessageKind::Reconnected(connection) => self.reconnected(connection),
            MessageKind::AnswerMarker => {
                let Some(answer) = self.wire.as_ref().and_then(Wire::taken_answer) else {
                    return;
                };
                let response = prompt_answer(answer);
                let hook = self.turn_hook.clone();
                self.spawn(async move {
                    if let Some(hook) = hook {
                        hook(TurnPoint::Ended).await;
                    }
                    MessageKind::PromptFinished(response)
                });
            }
            MessageKind::SessionOpened { connection, result } => {
                self.session_opened(connection, result)
            }
            MessageKind::Authenticated {
                method_name,
                result,
            } => {
                self.view.state.authenticating = None;
                self.view.state.auth_links.clear();
                self.view.state.auth_code = None;
                self.view.state.login_page = None;
                // Whatever the login asked for is moot once it's over.
                self.cancel_elicitations(|elicitation| {
                    matches!(
                        elicitation.request.scope(),
                        acp::ElicitationScope::Request(_)
                    )
                });
                match result {
                    Ok(()) => {
                        self.auth_status_updated = true;
                        if let Some(method_name) = method_name {
                            self.emit(AgentThreadEvent::LoggedIn(method_name));
                        }
                        self.view.state.auth_description = None;
                        if !self.opens_session {
                            self.view.state.login_notice = Some("Logged in.".into());
                            self.session = None;
                        }
                        if self.session.is_some() {
                            // The session was open when a prompt asked for the login.
                            self.view.state.status = ConnectionStatus::Ready;
                            self.view.state.logged_in = Some(true);
                            self.send_message_that_needed_login();
                        } else {
                            if !self.session_proves_login
                                && !self
                                    .view
                                    .state
                                    .auth_status
                                    .as_ref()
                                    .is_some_and(AuthStatus::is_logged_in)
                            {
                                self.view.state.logged_in = None;
                                self.view.state.auth_status = None;
                                self.checked_logged_in = None;
                            }
                            self.open_session();
                        }
                    }
                    Err(error) => {
                        self.view.state.auth_error = Some(error_message(&error).into());
                    }
                }
            }
            MessageKind::ElicitationCompleted(elicitation_id) => {
                self.view.state.elicitations.retain(|elicitation| {
                    !(elicitation.opened
                        && matches!(&elicitation.request.mode,
                            acp::ElicitationMode::Url(url) if url.elicitation_id == elicitation_id))
                });
            }
            MessageKind::ElicitationCancelled(id) => {
                self.elicitation_responders
                    .retain(|responder| responder.id != id);
                self.view
                    .state
                    .elicitations
                    .retain(|elicitation| elicitation.id != id);
            }
            MessageKind::AuthStatus(status) => {
                self.auth_status_updated = true;
                self.apply_auth_status(status);
            }
            MessageKind::AuthStatusQuery(status) => {
                if !self.auth_status_updated {
                    self.apply_auth_status(status);
                }
            }
            MessageKind::LoggedOut(result) => match result {
                Ok(()) => {
                    self.auth_status_updated = true;
                    self.view.state.auth_error = None;
                    if self
                        .view
                        .state
                        .auth_status
                        .as_ref()
                        .is_some_and(AuthStatus::is_logged_in)
                    {
                        self.view.state.auth_status = None;
                    }
                    self.view.state.logged_in = Some(false);
                    self.checked_logged_in = Some(false);
                    self.emit(AgentThreadEvent::LoggedOut);
                    if self.opens_session {
                        self.view.state.status = ConnectionStatus::AuthRequired;
                    } else {
                        self.view.state.login_notice = Some("Logged out.".into());
                        self.drop_session();
                    }
                }
                Err(error) => {
                    self.view.state.auth_error =
                        Some(format!("Couldn't log out: {}", error_message(&error)).into())
                }
            },
            MessageKind::ConfigOptionSet {
                previous,
                previous_synthetic_yolo,
                result,
            } => match result {
                Ok(response) => {
                    self.view.state.config_options = response.config_options;
                    self.mode_option_reported();
                }
                Err(error) => {
                    log::error!("failed to change an agent setting: {error:?}");
                    self.view.state.config_options = previous;
                    if self.synthesizes_yolo {
                        self.synthetic_yolo = previous_synthetic_yolo;
                        if let Some(mode) = chosen_mode(&self.view.state.config_options) {
                            self.show_mode(&mode);
                        }
                    }
                }
            },
            MessageKind::ModeSet {
                previous_mode,
                previous_synthetic_yolo,
                result,
            } => {
                if let Err(error) = result {
                    log::error!("failed to change the agent's mode: {error:?}");
                    if self.synthesizes_yolo {
                        self.synthetic_yolo = previous_synthetic_yolo;
                        self.show_mode(&previous_mode.0);
                    } else if let Some(modes) = &mut self.view.state.modes {
                        modes.current_mode_id = previous_mode;
                    }
                }
            }
            MessageKind::TitleSet(result) => match result {
                Ok(response) => {
                    let title = response.title.trim();
                    if !title.is_empty() {
                        self.emit(AgentThreadEvent::TitleChanged(title.to_string()));
                    }
                }
                Err(error) => {
                    log::warn!(
                        "the agent didn't take the session's new title: {}",
                        error_message(&error)
                    );
                }
            },
            MessageKind::PromptFinished(result) => {
                self.turn_cancelled = None;
                match result {
                    Ok(response) => {
                        if response.stop_reason == acp::StopReason::Cancelled {
                            self.stop_running_tool_calls();
                            self.turn_outcome = TurnOutcome::Stopped;
                        }
                        self.view.state.last_stop_reason = Some(response.stop_reason);
                        self.last_message = None;
                        // A stopped turn took the message too.
                        if !std::mem::take(&mut self.handoff_in_flight).is_empty() {
                            self.emit(AgentThreadEvent::HandoffSent);
                        }
                    }
                    // Some agents (Claude Agent, OpenCode) open sessions logged out and ask at
                    // the first prompt.
                    Err(error) if is_auth_required(&error) => {
                        self.view.state.status = ConnectionStatus::AuthRequired;
                        self.found_logged_out();
                        self.view.state.auth_description = auth_description(&error);
                        self.message_failed(FailedMessage::NeedsLogin);
                        self.return_handoff();
                        self.turn_outcome = TurnOutcome::Failed;
                    }
                    Err(error) => {
                        log::error!("agent prompt failed: {error:?}");
                        self.view.state.turn_error = Some(error_message(&error).into());
                        self.message_failed(FailedMessage::TurnFailed);
                        self.return_handoff();
                        self.turn_outcome = TurnOutcome::Failed;
                    }
                }
                // A finished turn can't still be waiting on a permission answer. One carried on
                // under a message sent into it can: what the agent asks there may come first.
                if !(self.steers_with_prompts && !self.steered_prompts.is_empty()) {
                    self.cancel_permission_requests();
                    self.cancel_elicitations(|elicitation| {
                        !elicitation.opened
                            && matches!(
                                elicitation.request.scope(),
                                acp::ElicitationScope::Session(_)
                            )
                    });
                }
                if self.turn_goes_on() {
                    self.go_on_past_prompt();
                } else {
                    self.set_working(false);
                    if let Some(message) = self.after_turn.pop_front() {
                        self.send_after(message);
                    }
                }
            }
            MessageKind::ReplayComplete { session } => {
                self.replay_completed.insert(session);
            }
            MessageKind::AgentState {
                session,
                state,
                background,
            } => self.agent_state_reported(session, state, background),
            MessageKind::BackgroundResultOverdue(ending) => {
                if ending == self.background_endings {
                    self.background_result_due = false;
                }
            }
            MessageKind::SteeredTaken { session } => self.steered_prompt_taken(session),
            MessageKind::SteeredPromptFinished { id, result } => {
                self.steered_prompt_finished(id, result)
            }
            // Unless a turn took over meanwhile.
            MessageKind::OwnWorkEnded if self.own_work_ending => self.own_work_ended(),
            MessageKind::OwnWorkEnded => {}
        }
    }

    /// Zed's "Reload Agent": restarts the agent and reopens the session. The thread keeps its
    /// conversation, unless it was still replaying in, when it comes again.
    pub fn reload(&mut self) {
        let Some(command) = self.view.state.command.clone() else {
            return;
        };
        self.restart_with(command, None);
    }

    /// Restarts the agent with `command` in place of the one it runs, as [`Self::reload`] does,
    /// then logs in with `log_in_with` if given: for a login the agent reads from its
    /// environment, which only a new process takes.
    pub fn restart_with(&mut self, command: AgentCommand, log_in_with: Option<acp::AuthMethodId>) {
        // The new agent waits for the old one to close the session it will load.
        let stopping = self.stop_agent();
        self.generation = next_generation();
        self.return_handoff();
        // What a loading session replayed comes again. An agent that asked for a login
        // replayed nothing: its entries are messages that didn't go, which Retry sends.
        if !self.has_conversation && self.view.state.status != ConnectionStatus::AuthRequired {
            self.view.entries.clear();
            self.view.state.finished_turns.clear();
            self.entry_changed(0);
            self.view.state.prompts_from_agents.clear();
            self.view.state.task_notices.clear();
            self.view.state.announced_tasks.clear();
            self.view.state.sent_times.clear();
            self.view.state.handoffs.clear();
            self.view.state.plan.clear();
            self.view.state.plans.clear();
        }
        self.cancel_permission_requests();
        self.cancel_elicitations(|_| true);
        self.queued_prompts.clear();
        self.clear_after_turn();
        self.view.state.auth_error = None;
        self.view.state.auth_description = None;
        self.view.state.auth_status = None;
        self.view.state.logged_in = None;
        self.view.state.authenticating = None;
        self.view.state.auth_links.clear();
        self.view.state.auth_code = None;
        self.view.state.login_page = None;
        self.checked_logged_in = None;
        self.auth_status_updated = false;
        // The restarted agent is asked again, as Zed's reload starts the thread view over: the
        // error was the old one's, and may not hold any more (a limit that has reset). A message
        // that failed keeps its Retry.
        self.view.state.turn_error = None;
        self.view.state.status = ConnectionStatus::Connecting;
        self.authenticate_once_connected = log_in_with;
        self.waits_for_login = false;
        self.set_working(false);
        self.connect_agent(
            async move {
                stopping.await;
                Ok(command)
            }
            .boxed(),
        );
    }

    /// Tells the thread whether opening a session proves the agent is logged in. Agents whose
    /// sessions open while logged out (Claude, Devin) report login via `auth/status` or the
    /// server's status command instead.
    pub fn set_session_proves_login(&mut self, proves_login: bool) {
        self.session_proves_login = proves_login;
    }

    /// Records the result of the server's own login status command. Held until the agent
    /// finishes connecting so login options aren't shown before `auth_methods` arrive.
    pub fn set_logged_in_from_check(&mut self, logged_in: bool) {
        self.checked_logged_in = Some(logged_in);
        if self.connection.is_some() && self.view.state.authenticating.is_none() {
            self.view.state.logged_in = Some(logged_in);
        }
    }

    fn apply_auth_status(&mut self, status: AuthStatus) {
        self.view.state.logged_in = Some(status.is_logged_in());
        self.emit(AgentThreadEvent::AccountReported(status.clone()));
        self.view.state.auth_status = Some(status);
        self.note_session_login();
        // The agent may report its login only after the session opened.
        if self.view.state.lost_history.is_some() {
            self.view.state.lost_history = Some(self.why_history_lost());
        }
    }

    /// Marks `method_id`, a login the agent reads from a variable in its environment, as
    /// taking an API key, so clients ask for one
    /// ([`agentz_protocol::thread::LoginInput::ApiKey`]).
    /// Whoever starts the agent passes the key in that variable.
    pub fn set_key_method(&mut self, method_id: acp::AuthMethodId) {
        self.key_method = Some(method_id);
        self.mark_key_method();
    }

    fn mark_key_method(&mut self) {
        let Some(method_id) = &self.key_method else {
            return;
        };
        for method in &mut self.view.state.auth_methods {
            if let acp::AuthMethod::Agent(method) = method
                && method.id == *method_id
            {
                method
                    .meta
                    .get_or_insert_default()
                    .entry("api-key")
                    .or_insert_with(|| serde_json::json!({}));
            }
        }
    }

    /// Takes the agent out of the thread. The future it returns closes the agent's session
    /// first when it can (see [`Self::close_session`]), then stops the agent.
    fn stop_agent(&mut self) -> BoxFuture<'static, ()> {
        let closing = self.close_session();
        // Dropping these stops the agent process along with its connection.
        let running = (
            std::mem::take(&mut self.tasks),
            self.wire.take(),
            self.adopted_process.take(),
        );
        self.process = None;
        self.pausing = None;
        self.connection = None;
        self.session = None;
        self.end_subagents();
        async move {
            if let Some(closing) = closing {
                closing.await;
            }
            drop(running);
        }
        .boxed()
    }

    /// Forgets the open session, closing it while the agent keeps running.
    fn drop_session(&mut self) {
        if let Some(closing) = self.close_session() {
            self.spawn_task(closing);
        }
        self.session = None;
        // They belong to the session.
        self.end_subagents();
    }

    /// Whether the open session can be closed: the agent supports it and still runs here (it
    /// didn't exit or go to another server), and the connection isn't paused, which would hold
    /// the request back.
    fn can_close_session(&self) -> bool {
        let Some(process) = self
            .process
            .as_ref()
            .or(self.adopted_process.as_ref().map(|guard| &guard.0))
        else {
            return false;
        };
        self.session.is_some()
            && self
                .view
                .state
                .capabilities
                .session_capabilities
                .close
                .is_some()
            && process.armed.load(Ordering::SeqCst)
            && !self.is_paused()
    }

    /// Asks the agent to close the open session, so it stops its work on it and frees it, as
    /// Zed does when a thread goes away. Resolves once the agent answers, or gives up.
    fn close_session(&self) -> Option<BoxFuture<'static, ()>> {
        if !self.can_close_session() {
            return None;
        }
        let session = self.session.as_ref()?;
        let reply = session
            .connection
            .send_request(acp::CloseSessionRequest::new(session.session_id.clone()))
            .block_task();
        Some(
            async move {
                match tokio::time::timeout(CLOSE_SESSION_TIMEOUT, reply).await {
                    Ok(Ok(_)) => {}
                    // A session the agent no longer has is closed already, as Zed takes it.
                    Ok(Err(error))
                        if error.code == agent_client_protocol::ErrorCode::RESOURCE_NOT_FOUND => {}
                    Ok(Err(error)) => log::warn!(
                        "the agent couldn't close its session: {}",
                        error_message(&error)
                    ),
                    Err(_) => log::warn!("the agent didn't close its session in time"),
                }
            }
            .boxed(),
        )
    }

    /// Gives up on the login in flight. Agents' browser logins only return once the user
    /// finishes (or the login expires), and some keep a callback server on a fixed port, so the
    /// agent restarts, as t3code does. A message that failed for want of the login can still be
    /// retried after one.
    pub fn cancel_authentication(&mut self) {
        if self.view.state.authenticating.is_none() {
            return;
        }
        self.restart_keeping_prompts();
    }

    /// [`Self::reload`], keeping the prompts waiting for the session, and the entries that
    /// show them while there's no session to replay them.
    fn restart_keeping_prompts(&mut self) {
        let queued_prompts = std::mem::take(&mut self.queued_prompts);
        // Without a session, the entries are only those prompts: nothing will replay them.
        let conversation = self.session.is_none().then(|| {
            (
                std::mem::take(&mut self.view.entries),
                std::mem::take(&mut self.view.state.prompts_from_agents),
                std::mem::take(&mut self.view.state.task_notices),
                std::mem::take(&mut self.view.state.announced_tasks),
                std::mem::take(&mut self.view.state.sent_times),
                std::mem::take(&mut self.view.state.handoffs),
            )
        });
        self.reload();
        self.queued_prompts = queued_prompts;
        if let Some((
            entries,
            prompts_from_agents,
            task_notices,
            announced_tasks,
            sent_times,
            handoffs,
        )) = conversation
        {
            self.view.entries = entries;
            self.entry_changed(0);
            self.view.state.prompts_from_agents = prompts_from_agents;
            self.view.state.task_notices = task_notices;
            self.view.state.announced_tasks = announced_tasks;
            self.view.state.sent_times = sent_times;
            self.view.state.handoffs = handoffs;
        }
    }

    /// Pauses the connection between messages, to hand the agent to another server with
    /// [`Self::hand_off`]. [`AgentThreadEvent::Paused`] follows once everything the agent sent
    /// before the pause has been handled, so the thread's state is complete. Returns whether
    /// pausing started.
    pub fn pause(&mut self) -> bool {
        if self.pausing.is_some() {
            return false;
        }
        let Some(wire) = &mut self.wire else {
            return false;
        };
        if wire.is_paused() {
            return false;
        }
        let paused = wire.pause();
        let slot = Arc::new(Mutex::new(PauseSlot::default()));
        self.pausing = Some(slot.clone());
        let sender = self.sender();
        self.spawn_task(async move {
            let Some(parked) = paused.await else {
                return;
            };
            let mut pause = lock_slot(&slot);
            if pause.called_off {
                drop(pause);
                sender.send(MessageKind::PauseCalledOff(parked)).ok();
                return;
            }
            let incoming = parked.incoming();
            pause.parked = Some(parked);
            drop(pause);
            // Behind every line the agent sent before the pause, the SDK passes this on last.
            incoming
                .unbounded_send(Ok(marker_line(PAUSE_MARKER_SESSION)))
                .ok();
        });
        true
    }

    /// Whether the connection is paused or pausing: what's sent to the agent waits.
    pub fn is_paused(&self) -> bool {
        self.pausing.is_some() || self.wire.as_ref().is_some_and(Wire::is_paused)
    }

    /// Whether the agent works without a prompt ([`Self::working_on_its_own`]).
    pub fn works_on_its_own(&self) -> bool {
        self.working_on_its_own
    }

    /// Whether the thread could be handed off once paused: its session is open, and it isn't
    /// starting or ending a turn, or waiting on the agent for anything but the turn.
    pub fn can_hand_off(&self) -> bool {
        self.view.state.status == ConnectionStatus::Ready
            && self.session.is_some()
            && (self.process.is_some() || self.adopted_process.is_some())
            && self.queued_prompts.is_empty()
            && self.after_turn.is_empty()
            && self.wire.as_ref().is_some_and(|wire| {
                wire.prompt_in_flight()
                    .is_ok_and(|prompt| prompt.is_some() == self.is_working())
            })
    }

    /// What another server needs to take over the paused agent with [`Self::adopt`]. Fails
    /// when the thread can't be handed off as it is; then [`Self::resume`] it. Until
    /// [`Self::release`], this thread still runs the agent.
    pub fn hand_off(&mut self) -> Result<HandedOffAgent> {
        anyhow::ensure!(self.can_hand_off(), "the agent is busy with something else");
        let session_id = self
            .session
            .as_ref()
            .map(|session| session.session_id.clone())
            .context("the session isn't open")?;
        let pid = self.process.as_ref().map(|process| process.pid);
        let pid = pid.or_else(|| self.adopted_process.as_ref().map(|guard| guard.0.pid));
        let pid = pid.context("the agent's process is unknown")?;
        let wire = self
            .wire
            .as_mut()
            .context("the agent isn't connected")?
            .hand_off()?;
        anyhow::ensure!(
            wire.prompt_id.is_some() == (self.is_working() && !self.working_on_its_own),
            "the turn is starting or ending"
        );
        let mut view = self.view.clone();
        // The new connection is asked again, which shows them again.
        view.state.permission_requests.clear();
        view.state.elicitations.clear();
        Ok(HandedOffAgent {
            snapshot: AgentSnapshot {
                view,
                session_id,
                previous_session: self.previous_session.clone(),
                pending_title: self.pending_title.clone(),
                mcp_servers: self.mcp_servers.clone(),
                defaults: self.defaults.clone(),
                stderr_lines: self.stderr_lines.iter().cloned().collect(),
                pid,
                prompt_id: wire.prompt_id,
                working_on_its_own: self.working_on_its_own,
                subagent_sessions: self.subagent_sessions.clone(),
                stoppable_subagents: self.stoppable_subagents.clone(),
                handoff_in_flight: self.handoff_in_flight.clone(),
                agent: self.agent.clone(),
                unanswered: wire.unanswered,
                stdout_rest: wire.stdout_rest,
                stderr_rest: wire.stderr_rest,
                translator: wire.translator,
                agent_state: self.agent_state,
                awaited_tool_calls: self.awaited_tool_calls.clone(),
            },
            stdin: wire.stdin,
            stdout: wire.stdout,
            stderr: wire.stderr,
        })
    }

    /// Goes on after a pause, as when handing off failed.
    pub fn resume(&mut self) {
        if let Some(slot) = self.pausing.take() {
            let mut pause = lock_slot(&slot);
            pause.called_off = true;
            if let (Some(parked), Some(wire)) = (pause.parked.take(), &mut self.wire) {
                wire.park(parked);
            }
        }
        if let (Some(wire), Some(runtime)) = (&mut self.wire, &self.runtime) {
            wire.resume(runtime);
        }
    }

    /// Leaves the agent running when the thread is dropped: another server took it over.
    pub fn release(&mut self) {
        if let Some(process) = &self.process {
            process.armed.store(false, Ordering::SeqCst);
        }
        if let Some(guard) = &self.adopted_process {
            guard.0.armed.store(false, Ordering::SeqCst);
        }
    }

    /// Takes over an agent another server handed off (see [`Self::hand_off`]): a new
    /// connection on its pipes goes on with the open session and the turn in progress, without
    /// starting the agent again.
    pub fn adopt(
        runtime: tokio::runtime::Handle,
        snapshot: AgentSnapshot,
        stdin: OwnedFd,
        stdout: OwnedFd,
        stderr: OwnedFd,
        terminal_host: Option<TerminalHost>,
        mcp_host: Option<McpHost>,
    ) -> Result<(Self, ThreadInbox)> {
        let process = AgentProcess {
            pid: snapshot.pid,
            armed: Arc::new(AtomicBool::new(true)),
        };
        let (mut this, inbox) = Self::new(
            Some(runtime.clone()),
            snapshot.view.state.agent_name.clone(),
            ConnectionStatus::Connecting,
            snapshot.view.state.cwd.clone(),
        );
        // Stops the agent if adopting fails below.
        this.adopted_process = Some(ProcessGuard(process));
        let is_working = snapshot.view.is_working();
        this.view = snapshot.view;
        // The message to retry stayed with the server it came from.
        this.view.state.failed_message = None;
        this.has_conversation = true;
        // Ready once the new connection is.
        this.view.state.status = ConnectionStatus::Connecting;
        this.previous_session = snapshot.previous_session;
        this.handoff_in_flight = snapshot.handoff_in_flight;
        this.agent = snapshot.agent;
        this.pending_title = snapshot.pending_title;
        this.mcp_servers = snapshot.mcp_servers;
        this.defaults = snapshot.defaults;
        this.stderr_lines = snapshot.stderr_lines.into();
        this.subagent_sessions = snapshot.subagent_sessions;
        this.stoppable_subagents = snapshot.stoppable_subagents;
        this.agent_state = snapshot.agent_state;
        this.awaited_tool_calls = snapshot.awaited_tool_calls;
        this.terminal_host = terminal_host.clone();
        this.mcp_host = mcp_host.clone();
        if is_working {
            this.emit(AgentThreadEvent::WorkingChanged(true));
        }
        this.working_on_its_own = snapshot.working_on_its_own;

        let sender = this.sender();
        let (incoming, incoming_lines) = mpsc::unbounded();
        let (outgoing_lines, outgoing) = mpsc::unbounded();
        let on_stderr = stderr_reporter(sender.clone());
        let on_exit: Arc<dyn Fn() + Send + Sync> = {
            let sender = sender.clone();
            Arc::new(move || {
                sender
                    .send(MessageKind::Exited("The agent exited.".to_string()))
                    .ok();
            })
        };
        let mut wire = Wire::new(
            &runtime,
            stdin,
            stdout,
            stderr,
            (snapshot.stdout_rest, snapshot.stderr_rest),
            incoming,
            outgoing,
            on_stderr,
            Some(on_exit),
            snapshot.translator,
        )?;
        if let Some(id) = &snapshot.prompt_id {
            wire.take_answer(id);
        }
        wire.receive_again(snapshot.unanswered);
        wire.resume(&runtime);
        this.wire = Some(wire);

        let session_id = snapshot.session_id;
        let transport = transport(outgoing_lines, incoming_lines);
        let (connection_future, connection) =
            client_connection(transport, sender, terminal_host, mcp_host);
        let sender = this.sender();
        this.spawn_task(async move {
            let mut connection_tasks = JoinSet::new();
            connection_tasks.spawn(connection_future);
            match connection.await {
                Ok(connection) => {
                    sender.send(MessageKind::Reconnected(connection)).ok();
                }
                Err(_) => {
                    sender
                        .send(MessageKind::Exited(
                            "The agent's connection closed.".to_string(),
                        ))
                        .ok();
                }
            }
            while connection_tasks.join_next().await.is_some() {}
        });
        this.session = None;
        this.pending_session = Some(session_id);
        Ok((this, inbox))
    }

    fn reconnected(&mut self, connection: ConnectionTo<Agent>) {
        let Some(session_id) = self.pending_session.take() else {
            return;
        };
        self.connection = Some(connection.clone());
        self.session = Some(Session {
            connection,
            session_id,
        });
        self.view.state.status = ConnectionStatus::Ready;
        for prompt in std::mem::take(&mut self.queued_prompts) {
            self.send_to_agent(prompt);
        }
    }

    /// Zed's "Reauthenticate": shows the agent's login methods again.
    pub fn reauthenticate(&mut self) {
        if self.view.state.auth_methods.is_empty() || self.connection.is_none() {
            return;
        }
        self.view.state.status = ConnectionStatus::AuthRequired;
        self.view.state.auth_error = None;
        self.view.state.login_notice = None;
    }

    /// Logs out of the agent. A thread then asks to log in again, as in Zed.
    pub fn logout(&mut self) {
        let Some(connection) = self.connection.clone() else {
            return;
        };
        if !self.supports_logout() {
            return;
        }
        let request = connection
            .send_request(acp::LogoutRequest::new())
            .block_task();
        self.view.state.login_notice = None;
        self.spawn(async move { MessageKind::LoggedOut(request.await.map(|_| ())) });
    }

    /// For a connection made from settings: opens a fresh empty session (sending no prompt) to
    /// learn again whether the agent is logged in, e.g. after logging in through a terminal.
    pub fn check_login(&mut self) {
        if self.opens_session || self.connection.is_none() {
            return;
        }
        self.drop_session();
        self.view.state.login_notice = None;
        self.open_session();
    }

    /// Settings for new sessions; see [`SessionDefaults`].
    pub fn set_defaults(&mut self, defaults: SessionDefaults) {
        self.defaults = defaults;
    }

    /// Applies the defaults the session doesn't already match. Values the agent no longer
    /// offers are skipped.
    fn apply_defaults(&mut self) {
        let defaults = self.defaults.clone();
        if let Some(mode) = defaults.mode
            && let Some(modes) = &self.view.state.modes
            && modes.current_mode_id != mode
            && modes
                .available_modes
                .iter()
                .any(|available| available.id == mode)
        {
            self.send_mode(mode);
        }
        for (config_id, value) in defaults.config_options {
            let Some(option) = self
                .view
                .state
                .config_options
                .iter()
                .find(|option| option.id == config_id)
            else {
                continue;
            };
            let applies = match (&option.kind, &value) {
                (
                    acp::SessionConfigKind::Select(select),
                    acp::SessionConfigOptionValue::ValueId { value },
                ) => select.current_value != *value && select_offers(select, value),
                (
                    acp::SessionConfigKind::Boolean(boolean),
                    acp::SessionConfigOptionValue::Boolean { value },
                ) => boolean.current_value != *value,
                _ => false,
            };
            if applies {
                self.send_config_option(config_id, value);
            }
        }
    }

    fn open_session(&mut self) {
        let Some(connection) = self.connection.clone() else {
            return;
        };
        self.view.state.status = ConnectionStatus::Connecting;
        self.view.state.auth_error = None;
        self.end_subagents();
        // The new session's are new.
        self.subagent_sessions.clear();
        self.stoppable_subagents.clear();
        self.subagent_messages.clear();
        self.subagent_answers.clear();
        self.replay_completed.clear();
        self.dropping_replay = self.has_conversation && self.previous_session.is_some();
        self.opening_states.clear();
        let opening = open_session(
            connection.clone(),
            self.view.state.capabilities.clone(),
            self.view.state.cwd.clone(),
            self.previous_session.clone(),
            self.fork_source.clone(),
            self.mcp_servers.clone(),
        );
        self.spawn(async move {
            MessageKind::SessionOpened {
                connection,
                result: opening.await,
            }
        });
    }

    fn session_opened(
        &mut self,
        connection: ConnectionTo<Agent>,
        result: std::result::Result<SessionSetup, agent_client_protocol::Error>,
    ) {
        self.dropping_replay = false;
        let mut opening_states = std::mem::take(&mut self.opening_states);
        match result {
            Ok(setup) => {
                let session = setup.session_id.0.to_string();
                let reported_state = opening_states.remove(&session);
                self.has_conversation = true;
                self.fork_source = None;
                self.view.state.config_options = setup.config_options;
                self.view.state.modes = setup.modes;
                self.synthesizes_yolo = is_antigravity(self.view.state.agent_info.as_ref())
                    && !offers_yolo(
                        self.view.state.modes.as_ref(),
                        &self.view.state.config_options,
                    );
                // A YOLO chosen in an earlier session of the thread goes on in this one: the
                // agent's own mode is `default` in both.
                self.synthetic_yolo &= self.synthesizes_yolo;
                self.offer_synthetic_yolo();
                self.view.state.session_restore = Some(setup.restore);
                self.session = Some(Session {
                    connection,
                    session_id: setup.session_id,
                });
                // A fork holds its source's conversation, so it's worth restoring at once.
                if matches!(
                    setup.restore,
                    SessionRestore::Loaded
                        | SessionRestore::ResumedWithoutHistory
                        | SessionRestore::Forked
                ) {
                    self.remember_session();
                }
                if setup.restore == SessionRestore::Forked {
                    self.drop_fork_handoffs();
                }
                self.view.state.status = ConnectionStatus::Ready;
                if self.session_proves_login
                    && self
                        .view
                        .state
                        .auth_status
                        .as_ref()
                        .is_none_or(AuthStatus::is_logged_in)
                {
                    self.view.state.logged_in = Some(true);
                }
                self.view.state.auth_description = None;
                if setup.restore == SessionRestore::New && self.opens_session {
                    self.apply_defaults();
                }
                // Going on in the new session would have the agent answer without the
                // conversation, unaware of it, so the user decides how it goes on.
                self.view.state.lost_history =
                    (setup.restore == SessionRestore::Unavailable).then(|| self.why_history_lost());
                if self.view.state.lost_history.is_some() {
                    // One that failed before (for want of a login, often) would go there too.
                    if self.view.state.failed_message.is_some() {
                        self.view.state.failed_message = Some(FailedMessage::LostHistory);
                    }
                    self.fail_queued_prompts(FailedMessage::LostHistory);
                    self.set_working(false);
                    return;
                }
                // As in Zed's resume, the state isn't a turn's end: it says what the agent is
                // doing now. Without it the agent's work is unknown, though none of it can have
                // begun in a process started for this thread.
                match reported_state {
                    Some((state, background)) => {
                        self.agent_state_reported(session, state, background)
                    }
                    None if self.is_v2()
                        && matches!(
                            setup.restore,
                            SessionRestore::Loaded | SessionRestore::ResumedWithoutHistory
                        ) =>
                    {
                        log::warn!(
                            "{} resumed session {session} without reporting its current state",
                            self.view.state.agent_name
                        );
                    }
                    None => {}
                }
                for prompt in std::mem::take(&mut self.queued_prompts) {
                    self.send_to_agent(prompt);
                }
                self.send_message_that_needed_login();
            }
            Err(error) if is_auth_required(&error) => {
                self.view.state.status = ConnectionStatus::AuthRequired;
                self.found_logged_out();
                self.view.state.auth_description = auth_description(&error);
                self.fail_queued_prompts(FailedMessage::NeedsLogin);
                self.set_working(false);
            }
            Err(error) => self.fail(format!("starting a session: {}", error_message(&error))),
        }
    }

    /// The agent asked for a login, so whatever logged it in, agentZ or something else, no
    /// longer does.
    fn found_logged_out(&mut self) {
        self.auth_status_updated = true;
        self.checked_logged_in = Some(false);
        if self.view.state.logged_in != Some(false) {
            self.emit(AgentThreadEvent::LoggedOut);
        }
        self.view.state.logged_in = Some(false);
    }

    /// The user's last message didn't get through: it waits for their Retry
    /// ([`Self::retry_message`]).
    fn message_failed(&mut self, reason: FailedMessage) {
        if self.last_message.is_some() {
            self.view.state.failed_message = Some(reason);
        }
    }

    /// Once the agent takes messages again after a login, the message that failed for want of
    /// it goes by itself, as if the user pressed Retry.
    fn send_message_that_needed_login(&mut self) {
        if self.view.state.failed_message == Some(FailedMessage::NeedsLogin) {
            self.retry_message();
        }
    }

    /// The message waiting for the session can't go to it: the agent asked for a login before
    /// its session opened (and the message fails as one the agent asks for a login at does), or
    /// the session has lost the conversation. It's marked failed until the user logs in, and
    /// then goes ([`Self::send_message_that_needed_login`]), or until they retry it.
    fn fail_queued_prompts(&mut self, reason: FailedMessage) {
        // Only one waits: the thread works while it does, and takes no other.
        let Some(parts) = self.queued_prompts.pop() else {
            return;
        };
        self.queued_prompts.clear();
        // The handoffs it would have brought wait in `ThreadState::pending_handoffs` still.
        self.last_message = Some(SentMessage { parts });
        self.message_failed(reason);
    }

    /// Sends the message that didn't get through ([`ThreadState::failed_message`]) again, as it
    /// went, once the agent is ready for it. The thread shows it once. One that failed for the
    /// lost conversation goes to the new session, with the conversation when the server has
    /// added it ([`HandoffSource::NewSession`]), and so do the messages after it.
    pub fn retry_message(&mut self) {
        if self.view.state.failed_message.is_none()
            || self.view.state.status != ConnectionStatus::Ready
            || self.is_working()
        {
            return;
        }
        let Some(message) = self.last_message.take() else {
            return;
        };
        if self.view.state.failed_message == Some(FailedMessage::LostHistory) {
            self.view.state.lost_history = None;
        }
        self.view.state.failed_message = None;
        self.view.state.turn_error = None;
        // The new reply isn't more of what the failed turn said.
        self.new_message_due = true;
        self.send_to_agent(message.parts);
    }

    /// Logs in with one of the agent's own methods, then opens the session. `meta` carries
    /// what the method takes from the user (an API key, a gateway), as the agent reads it.
    pub fn authenticate(&mut self, method_id: acp::AuthMethodId, meta: Option<acp::Meta>) {
        let Some(connection) = self.connection.clone() else {
            return;
        };
        if self.view.state.authenticating.is_some() {
            return;
        }
        let method_name = self
            .view
            .state
            .auth_methods
            .iter()
            .find(|method| *method.id() == method_id)
            .map(|method| SharedString::from(method.name().to_string()));
        let request = connection
            .send_request(acp::AuthenticateRequest::new(method_id.clone()).meta(meta))
            .block_task();
        self.view.state.login_notice = None;
        self.view.state.auth_error = None;
        self.view.state.auth_links.clear();
        self.view.state.auth_code = None;
        self.view.state.login_page = None;
        self.view.state.authenticating = Some(method_id);
        self.spawn(async move {
            MessageKind::Authenticated {
                method_name,
                result: request.await.map(|_| ()),
            }
        });
    }

    /// The conversations to go with the next message ([`ThreadState::pending_handoffs`]).
    pub fn set_handoffs(&mut self, handoffs: Vec<PendingHandoff>) {
        self.view.state.pending_handoffs = handoffs;
    }

    /// Another conversation to go with the next message, in place of a waiting one it replaces
    /// ([`HandoffSource::replaces`]).
    pub fn add_handoff(&mut self, handoff: PendingHandoff) {
        let pending = &mut self.view.state.pending_handoffs;
        pending.retain(|pending| !handoff.source.replaces(&pending.source));
        pending.push(handoff);
    }

    /// Who answers the thread's turns, for their records. Set it right after starting.
    pub fn set_agent(&mut self, agent: ThreadAgent) {
        self.agent = Some(agent);
    }

    /// Goes on without a conversation the next message would have brought: the one made at
    /// `made_at`.
    pub fn drop_handoff(&mut self, made_at: SystemTime) {
        let pending = &mut self.view.state.pending_handoffs;
        let Some(position) = pending
            .iter()
            .position(|handoff| handoff.made_at == made_at)
        else {
            return;
        };
        let handoff = pending.remove(position);
        // Shown at a message that didn't get through, it didn't go there after all.
        self.view
            .state
            .handoffs
            .retain(|mark| mark.made_at != handoff.made_at);
        self.conversation_revision += 1;
        self.emit(AgentThreadEvent::HandoffDropped);
    }

    /// Opens the thread's first session as a fork of `source`, another thread's session (ACP's
    /// `session/fork`), when the agent can fork sessions: the agent then knows that
    /// conversation, so the fork's conversation doesn't go with its first message. Otherwise a
    /// new session opens, and it does. Call it right after starting.
    pub fn fork_session(&mut self, source: acp::SessionId) {
        self.fork_source = Some(source);
    }

    /// The forked session knows the conversation the fork began with.
    fn drop_fork_handoffs(&mut self) {
        let forks: Vec<SystemTime> = self
            .view
            .state
            .pending_handoffs
            .iter()
            .filter(|handoff| matches!(handoff.source, HandoffSource::Fork { .. }))
            .map(|handoff| handoff.made_at)
            .collect();
        for made_at in forks {
            self.drop_handoff(made_at);
        }
    }

    /// The handoffs that went with a prompt the agent didn't take wait for the next message
    /// again, ahead of newer ones, unless one has taken their place.
    fn return_handoff(&mut self) {
        let in_flight = std::mem::take(&mut self.handoff_in_flight);
        let pending = &mut self.view.state.pending_handoffs;
        let returning: Vec<PendingHandoff> = in_flight
            .into_iter()
            .filter(|handoff| {
                !pending
                    .iter()
                    .any(|pending| pending.source.replaces(&handoff.source))
            })
            .collect();
        pending.splice(0..0, returning);
    }

    /// Whether the user has sent a message, or queued one.
    pub fn has_user_message(&self) -> bool {
        self.view
            .entries
            .iter()
            .any(|entry| matches!(entry, Entry::UserMessage(_)))
    }

    /// The agent tried to open a page in a browser, and agentZ's `xdg-open` (or `open`) asked
    /// here first. While it's logging in, through `authenticate` or the connection's login
    /// terminal, the page goes to the clients if `for_clients` (see
    /// [`ThreadState::login_page`]). Otherwise, while its session opens, the page is a login
    /// nobody asked for ([`Self::started_login_unasked`]), and a connection made only to log in
    /// or out opens no page at all. An `Err` leaves the page to the real program.
    pub fn open_login_page(
        &mut self,
        url: SharedString,
        in_terminal_login: bool,
        for_clients: bool,
    ) -> std::result::Result<(), String> {
        let logging_in = self.view.state.authenticating.is_some()
            || self.authenticate_once_connected.is_some()
            || in_terminal_login;
        if !logging_in {
            if self.view.state.status == ConnectionStatus::Connecting {
                self.started_login_unasked();
                return Ok(());
            }
            if !self.opens_session {
                return Ok(());
            }
            return Err(format!("{} isn't logging in", self.view.state.agent_name));
        }
        if !for_clients {
            return Err("login pages open on the agent's machine".into());
        }
        self.view.state.login_page = Some(url);
        Ok(())
    }

    /// The agent opened a page while its session opens, with nobody asking it to log in: a login
    /// it started on its own, which the session waits on (Antigravity's, with a login method in
    /// its settings and none stored, waits minutes on Google's). So it's logged out, and it
    /// starts again without a session, for the user to log in. Messages sent meanwhile go once
    /// the session opens.
    fn started_login_unasked(&mut self) {
        self.found_logged_out();
        // Started again already, or not up yet: once it is, its session opens, and the page
        // comes again.
        if self.waits_for_login || self.view.state.command.is_none() {
            return;
        }
        self.restart_keeping_prompts();
        self.waits_for_login = true;
    }

    /// A terminal login starts over, so the page its last run asked for is moot.
    pub fn terminal_login_started(&mut self) {
        self.view.state.login_page = None;
    }

    /// A terminal login method exited successfully. The agent is restarted to pick up its new
    /// login, as Zed and t3code do, and the session opens again.
    pub fn terminal_login_finished(&mut self, method_id: &acp::AuthMethodId) {
        let method_name = self
            .view
            .state
            .auth_methods
            .iter()
            .find(|method| method.id() == method_id)
            .map(|method| SharedString::from(method.name().to_string()));
        if let Some(method_name) = method_name {
            self.emit(AgentThreadEvent::LoggedIn(method_name));
        }
        if !self.opens_session {
            self.view.state.login_notice = Some("Logged in.".into());
        }
        self.reload();
    }

    /// Tries to open the session again, e.g. after logging in through a terminal.
    pub fn retry_session(&mut self) {
        if self.view.state.status == ConnectionStatus::AuthRequired {
            self.open_session();
        }
    }

    /// Gives the agent the user's new title for the session, when it takes one
    /// (`session/set_title`), as Zed does on a rename. The agent's own titles still follow.
    pub fn set_title(&mut self, title: String) {
        let Some(session) = &self.session else {
            return;
        };
        if self
            .view
            .state
            .capabilities
            .session_capabilities
            .title
            .is_none()
        {
            return;
        }
        let response = session
            .connection
            .send_request(acp::SetSessionTitleRequest::new(
                session.session_id.clone(),
                title,
            ))
            .block_task();
        self.spawn(async move { MessageKind::TitleSet(response.await) });
    }

    pub fn clear_plan(&mut self) {
        self.view.state.plan.clear();
        self.conversation_revision += 1;
    }

    /// Shows the items of the plan by id the agent changed last that has any, as Zed falls
    /// back to the next most recently changed plan when one is removed.
    fn show_latest_plan(&mut self) {
        let items = self
            .view
            .state
            .plans
            .iter()
            .rev()
            .find_map(|plan| match &plan.content {
                PlanContent::Items(items) if !items.is_empty() => Some(items.clone()),
                _ => None,
            })
            .unwrap_or_default();
        self.show_plan(items);
    }

    fn show_plan(&mut self, items: Vec<PlanItem>) {
        self.view.state.plan = items;
        self.conversation_revision += 1;
        if !self.view.entries.contains(&Entry::Plan) {
            self.push_entry(Entry::Plan);
        }
    }

    /// Changes one of the agent's session settings at the user's request, which also makes it
    /// the agent's default. The new value shows immediately and is reverted if the agent
    /// rejects it.
    pub fn set_config_option(
        &mut self,
        config_id: acp::SessionConfigId,
        value: acp::SessionConfigOptionValue,
    ) {
        if self.session.is_none() {
            return;
        }
        self.emit(AgentThreadEvent::ConfigOptionChanged(
            config_id.clone(),
            value.clone(),
        ));
        self.send_config_option(config_id, value);
    }

    fn send_config_option(
        &mut self,
        config_id: acp::SessionConfigId,
        value: acp::SessionConfigOptionValue,
    ) {
        if self.session.is_none() {
            return;
        }
        let previous = self.view.state.config_options.clone();
        let previous_synthetic_yolo = self.synthetic_yolo;
        let mut sent_value = value.clone();
        if self.synthesizes_yolo
            && let acp::SessionConfigOptionValue::ValueId { value: mode } = &value
            && previous
                .iter()
                .any(|option| option.id == config_id && is_mode_option(option))
        {
            self.synthetic_yolo = &*mode.0 == YOLO_MODE;
            if self.synthetic_yolo {
                sent_value = acp::SessionConfigOptionValue::ValueId {
                    value: acp::SessionConfigValueId::new(ANTIGRAVITY_ASKING_MODE),
                };
            }
            self.show_mode(&mode.0);
        }
        if let Some(option) = self
            .view
            .state
            .config_options
            .iter_mut()
            .find(|option| option.id == config_id)
        {
            match (&mut option.kind, &value) {
                (
                    acp::SessionConfigKind::Select(select),
                    acp::SessionConfigOptionValue::ValueId { value },
                ) => {
                    select.current_value = value.clone();
                }
                (
                    acp::SessionConfigKind::Boolean(boolean),
                    acp::SessionConfigOptionValue::Boolean { value },
                ) => {
                    boolean.current_value = *value;
                }
                _ => {}
            }
        }
        let Some(session) = &self.session else {
            return;
        };
        let request = acp::SetSessionConfigOptionRequest::new(
            session.session_id.clone(),
            config_id,
            sent_value,
        );
        let response = session.connection.send_request(request).block_task();
        self.spawn(async move {
            MessageKind::ConfigOptionSet {
                previous,
                previous_synthetic_yolo,
                result: response.await,
            }
        });
    }

    /// Changes the mode at the user's request, which also makes it the agent's default.
    pub fn set_mode(&mut self, mode_id: acp::SessionModeId) {
        if self.session.is_none() || self.view.state.modes.is_none() {
            return;
        }
        self.emit(AgentThreadEvent::ModeChanged(mode_id.clone()));
        self.send_mode(mode_id);
    }

    fn send_mode(&mut self, mode_id: acp::SessionModeId) {
        let Some(session) = &self.session else {
            return;
        };
        let Some(modes) = &mut self.view.state.modes else {
            return;
        };
        let previous_mode = std::mem::replace(&mut modes.current_mode_id, mode_id.clone());
        let session_id = session.session_id.clone();
        let connection = session.connection.clone();
        let previous_synthetic_yolo = self.synthetic_yolo;
        let mut sent_mode = mode_id.clone();
        if self.synthesizes_yolo {
            self.synthetic_yolo = &*mode_id.0 == YOLO_MODE;
            if self.synthetic_yolo {
                sent_mode = acp::SessionModeId::new(ANTIGRAVITY_ASKING_MODE);
            }
            self.show_mode(&mode_id.0);
        }
        let request = acp::SetSessionModeRequest::new(session_id, sent_mode);
        let response = connection.send_request(request).block_task();
        self.spawn(async move {
            MessageKind::ModeSet {
                previous_mode,
                previous_synthetic_yolo,
                result: response.await.map(|_| ()),
            }
        });
    }

    /// Offers agentZ's YOLO beside `agy acp`'s modes, and shows it chosen while it is
    /// ([`Self::synthesizes_yolo`]).
    fn offer_synthetic_yolo(&mut self) {
        if !self.synthesizes_yolo {
            return;
        }
        if let Some(modes) = &mut self.view.state.modes
            && !modes
                .available_modes
                .iter()
                .any(|mode| &*mode.id.0 == YOLO_MODE)
        {
            modes.available_modes.push(
                acp::SessionMode::new(YOLO_MODE, "YOLO").description("Auto-approve all tools"),
            );
        }
        let yolo = acp::SessionConfigValueId::new(YOLO_MODE);
        for option in &mut self.view.state.config_options {
            if !is_mode_option(option) {
                continue;
            }
            if let acp::SessionConfigKind::Select(select) = &mut option.kind
                && !select_offers(select, &yolo)
                && let acp::SessionConfigSelectOptions::Ungrouped(options) = &mut select.options
            {
                options.push(
                    acp::SessionConfigSelectOption::new(YOLO_MODE, "YOLO")
                        .description("Auto-approve all tools"),
                );
            }
        }
        if self.synthetic_yolo {
            self.show_mode(YOLO_MODE);
        }
    }

    /// Shows `mode` as the agent's mode, both in its modes and in its mode selector, which
    /// `agy acp` both has.
    fn show_mode(&mut self, mode: &str) {
        if let Some(modes) = &mut self.view.state.modes
            && modes
                .available_modes
                .iter()
                .any(|offered| &*offered.id.0 == mode)
        {
            modes.current_mode_id = acp::SessionModeId::new(mode);
        }
        let value = acp::SessionConfigValueId::new(mode);
        for option in &mut self.view.state.config_options {
            if !is_mode_option(option) {
                continue;
            }
            if let acp::SessionConfigKind::Select(select) = &mut option.kind
                && select_offers(select, &value)
            {
                select.current_value = value.clone();
            }
        }
    }

    /// The agent reported its mode. While agentZ's YOLO is on, `agy acp` is in `default`, which
    /// still shows as YOLO; a mode it switched to on its own (planning) ends YOLO. Otherwise
    /// its modes and its mode selector show what it reported, which it may report in one only.
    fn agent_mode_reported(&mut self, mode: Option<String>) {
        if !self.synthesizes_yolo {
            return;
        }
        if self.synthetic_yolo
            && mode
                .as_deref()
                .is_some_and(|mode| mode != ANTIGRAVITY_ASKING_MODE && mode != YOLO_MODE)
        {
            self.synthetic_yolo = false;
        }
        self.offer_synthetic_yolo();
        if !self.synthetic_yolo
            && let Some(mode) = mode
        {
            self.show_mode(&mode);
        }
    }

    /// The agent reported its settings, its mode selector among them.
    fn mode_option_reported(&mut self) {
        let mode = chosen_mode(&self.view.state.config_options);
        self.agent_mode_reported(mode);
    }

    pub fn send(&mut self, text: String) {
        self.send_message(vec![MessagePart::Text(text)]);
    }

    /// Sends a message of text and what's mentioned in it.
    pub fn send_message(&mut self, parts: Vec<MessagePart>) {
        let parts = trim_message(parts);
        if parts.is_empty() || self.is_working() || self.runs_in_parent {
            return;
        }
        if !self
            .view
            .entries
            .iter()
            .any(|entry| matches!(entry, Entry::UserMessage(_)))
        {
            self.emit(AgentThreadEvent::FirstPrompt(message_title(&parts)));
        }
        self.view
            .state
            .sent_times
            .push((self.view.entries.len(), SystemTime::now()));
        let index = self.view.entries.len();
        self.push_entry(Entry::UserMessage(message_markdown(&parts)));
        // The conversation shows where each handoff went, from the first message it goes with.
        for handoff in &self.view.state.pending_handoffs {
            if !self
                .view
                .state
                .handoffs
                .iter()
                .any(|mark| mark.made_at == handoff.made_at)
            {
                self.view.state.handoffs.push(HandoffMark {
                    entry: index,
                    source: handoff.source.clone(),
                    made_at: handoff.made_at,
                });
            }
        }
        self.view.state.turn_error = None;
        // A new message takes the place of one that didn't get through.
        self.view.state.failed_message = None;
        self.last_message = None;
        match self.view.state.status {
            ConnectionStatus::Ready if self.view.state.lost_history.is_some() => {
                self.last_message = Some(SentMessage { parts });
                self.message_failed(FailedMessage::LostHistory);
            }
            ConnectionStatus::Ready => self.send_to_agent(parts),
            ConnectionStatus::Connecting => {
                self.queued_prompts.push(parts);
                self.set_working(true);
            }
            // As if the agent had asked for the login at it: the user retries it once logged in.
            ConnectionStatus::AuthRequired => {
                self.last_message = Some(SentMessage { parts });
                self.message_failed(FailedMessage::NeedsLogin);
            }
            ConnectionStatus::Failed(_) => {}
        }
    }

    pub fn steer(&mut self, id: u64, text: String) {
        self.steer_message(id, vec![MessagePart::Text(text)]);
    }

    /// Steers a message an agent wrote into the running turn, marked as coming from it.
    pub fn steer_from(&mut self, id: u64, text: String, from: projects::ThreadCreator) {
        self.steer_message_from(id, vec![MessagePart::Text(text)], Some(from));
    }

    /// Shows a queued message sent into the turn as steering
    /// ([`ThreadState::steering_messages`]) until it shows in the thread, from before its
    /// mentions and images are read. [`Self::steer_message`] sends it, by its id.
    pub fn show_steering(&mut self, message: QueuedMessage) {
        let steering = &mut self.view.state.steering_messages;
        if !steering.iter().any(|shown| shown.id == message.id) {
            steering.push(message);
        }
    }

    /// The steered message went, or it's gone.
    fn steering_ended(&mut self, id: u64) {
        self.view
            .state
            .steering_messages
            .retain(|message| message.id != id);
    }

    /// Sends the queued message `id` into the turn the agent is working on, on ACP v2 or to an
    /// agent that steers with prompts on v1 ([`ThreadState::supports_steering`]), as an
    /// ordinary prompt the agent takes in when it's ready. It shows in the thread once the
    /// agent takes it, and as steering until then. Otherwise on v1 it goes once the turn ends,
    /// and one sent while the agent isn't working goes at once, as [`Self::send_message`]
    /// sends it.
    pub fn steer_message(&mut self, id: u64, parts: Vec<MessagePart>) {
        self.steer_message_from(id, parts, None);
    }

    fn steer_message_from(
        &mut self,
        id: u64,
        parts: Vec<MessagePart>,
        from: Option<projects::ThreadCreator>,
    ) {
        let parts = trim_message(parts);
        if parts.is_empty() || self.runs_in_parent {
            self.steering_ended(id);
            return;
        }
        if !self.is_working() {
            self.steering_ended(id);
            let index = self.view.entries.len();
            self.send_message(parts);
            if let Some(from) = from
                && self.view.entries.len() > index
            {
                self.view.state.prompts_from_agents.push((index, from));
            }
            return;
        }
        let is_v2 = self.is_v2();
        let Some(session) = self
            .session
            .as_ref()
            .filter(|_| is_v2 || self.steers_with_prompts)
        else {
            self.after_turn.push_back(AfterTurn {
                parts,
                steering: Some(id),
                from,
                notice: None,
            });
            return;
        };
        let mut request = acp::PromptRequest::new(
            session.session_id.clone(),
            self.content_blocks(parts.clone()),
        );
        // The mark is for agentZ's v2 translation, which takes it out; a v1 agent would get it.
        if is_v2 {
            request = request.meta(acp::Meta::from_iter([(
                STEERED_PROMPT_META.to_string(),
                true.into(),
            )]));
        }
        let response = session.connection.send_request(request).block_task();
        self.next_steered_prompt += 1;
        let prompt_id = self.next_steered_prompt;
        self.steered_prompts.push_back(SteeredPrompt {
            id: prompt_id,
            steering: id,
            parts,
            from,
            taken: false,
        });
        self.spawn(async move {
            MessageKind::SteeredPromptFinished {
                id: prompt_id,
                result: response.await,
            }
        });
    }

    /// Sends a message once no turn is running.
    pub fn send_after_turn(&mut self, parts: Vec<MessagePart>) {
        self.send_after(AfterTurn {
            parts,
            steering: None,
            from: None,
            notice: None,
        });
    }

    fn send_after(&mut self, message: AfterTurn) {
        if self.is_working() {
            self.after_turn.push_back(message);
            return;
        }
        if let Some(id) = message.steering {
            self.steering_ended(id);
        }
        // A failed agent takes nothing: the server tells it again once it's back.
        if message.notice.is_some() && matches!(self.view.state.status, ConnectionStatus::Failed(_))
        {
            return;
        }
        let index = self.view.entries.len();
        self.send_message(message.parts);
        if self.view.entries.len() > index {
            if let Some(notice) = message.notice {
                self.mark_task_notice(index, notice);
            } else if let Some(from) = message.from {
                self.view.state.prompts_from_agents.push((index, from));
            }
        }
    }

    /// Drops the messages waiting for the turn to end, with the agent they were for. Tasks'
    /// notices among them, and those sent into the turn, are the server's to tell again.
    fn clear_after_turn(&mut self) {
        for message in std::mem::take(&mut self.after_turn) {
            if let Some(id) = message.steering {
                self.steering_ended(id);
            }
        }
    }

    /// Whether the thread has word of `task`'s end to tell the agent: waiting for the turn to
    /// end, or sent into it with no answer yet.
    pub fn holds_task_notice(&self, task: projects::ThreadId) -> bool {
        self.after_turn.iter().any(|message| {
            message
                .notice
                .as_ref()
                .is_some_and(|notice| notice.tasks.contains(&task))
        })
    }

    /// Drops word of `task`'s end that waits for the turn to end, as the agent read it with
    /// `task_status` or sent the task more work. A notice of other tasks too still goes.
    pub fn forget_task_notice(&mut self, task: projects::ThreadId) {
        self.after_turn.retain_mut(|message| {
            let Some(notice) = &mut message.notice else {
                return true;
            };
            notice.tasks.retain(|held| *held != task);
            !notice.tasks.is_empty()
        });
    }

    /// Sends a message an agent wrote, marked as coming from it.
    pub fn send_from(&mut self, text: String, from: projects::ThreadCreator) {
        let index = self.view.entries.len();
        self.send(text);
        if self.view.entries.len() > index {
            self.view.state.prompts_from_agents.push((index, from));
        }
    }

    /// Tells the agent its delegated tasks ended, in a message that isn't shown as the user's.
    pub fn send_task_notice(
        &mut self,
        text: String,
        from: projects::ThreadCreator,
        tasks: Vec<projects::ThreadId>,
    ) {
        self.send_after(AfterTurn {
            parts: vec![MessagePart::Text(text)],
            steering: None,
            from: None,
            notice: Some(TaskNotice { from, tasks }),
        });
    }

    /// Marks the message at `index` as a notice of ended tasks: not the user's, and shown as
    /// the tasks' results.
    fn mark_task_notice(&mut self, index: usize, notice: TaskNotice) {
        self.view
            .state
            .prompts_from_agents
            .push((index, notice.from));
        self.view.state.task_notices.push(index);
        self.view
            .state
            .announced_tasks
            .push((index, notice.tasks.clone()));
        self.emit(AgentThreadEvent::TaskNoticeSent(notice.tasks));
    }

    /// Keeps the open session as the one to restore. A new session is only worth restoring once it
    /// has a prompt: agents don't save empty sessions, so loading one later would fail.
    fn remember_session(&mut self) {
        let Some(session) = &self.session else {
            return;
        };
        if self.previous_session.as_ref() != Some(&session.session_id) {
            let session_id = session.session_id.clone();
            // Later retries should restore this session rather than start another.
            self.previous_session = Some(session_id.clone());
            self.session_login = None;
            self.emit(AgentThreadEvent::SessionStarted(session_id));
        }
        self.note_session_login();
    }

    /// Keeps the login the agent reports while the session to restore is open: an agent that
    /// goes on with a session on another account (Claude Agent, Codex) uses it there from now.
    fn note_session_login(&mut self) {
        let in_use = self
            .session
            .as_ref()
            .is_some_and(|session| self.previous_session.as_ref() == Some(&session.session_id));
        let Some(status) = self
            .view
            .state
            .auth_status
            .as_ref()
            .filter(|status| in_use && status.is_logged_in())
        else {
            return;
        };
        let login = status.identity();
        let is_news = self
            .session_login
            .as_ref()
            .is_none_or(|known| known.differs_from(&login) || known.is_completed_by(&login));
        if is_news {
            self.session_login = Some(login.clone());
            self.emit(AgentThreadEvent::SessionLogin(login));
        }
    }

    /// Why the previous session didn't load: as far as agentZ can tell, because the agent
    /// reports another login than the one that session was used with.
    fn why_history_lost(&self) -> LostHistory {
        let account_changed = self
            .session_login
            .as_ref()
            .zip(self.view.state.auth_status.as_ref())
            .is_some_and(|(known, status)| {
                status.is_logged_in() && known.differs_from(&status.identity())
            });
        if account_changed {
            LostHistory::AccountChanged
        } else {
            LostHistory::Unexplained
        }
    }

    /// The message as the agent takes it.
    fn content_blocks(&self, parts: Vec<MessagePart>) -> Vec<acp::ContentBlock> {
        let capabilities = &self.view.state.capabilities.prompt_capabilities;
        parts
            .into_iter()
            .filter_map(|part| {
                part.into_content_block(capabilities.embedded_context, capabilities.image)
            })
            .collect()
    }

    fn send_to_agent(&mut self, parts: Vec<MessagePart>) {
        self.remember_session();
        if self.session.is_none() {
            return;
        }
        let mut prompt = self.content_blocks(parts.clone());
        let handoffs = std::mem::take(&mut self.view.state.pending_handoffs);
        let embedded = self
            .view
            .state
            .capabilities
            .prompt_capabilities
            .embedded_context;
        // Embedded, the agent tells them from the message: replays show only the message.
        let blocks = handoffs.iter().map(|handoff| {
            if embedded {
                acp::ContentBlock::Resource(acp::EmbeddedResource::new(
                    acp::EmbeddedResourceResource::TextResourceContents(
                        acp::TextResourceContents::new(handoff.text.clone(), "agentz://handoff")
                            .mime_type("text/markdown".to_string()),
                    ),
                ))
            } else {
                acp::ContentBlock::Text(acp::TextContent::new(handoff.text.clone()))
            }
        });
        prompt.splice(0..0, blocks);
        self.handoff_in_flight = handoffs;
        self.last_message = Some(SentMessage { parts });
        let Some(session) = &self.session else {
            return;
        };
        let request = acp::PromptRequest::new(session.session_id.clone(), prompt);
        let connection = session.connection.clone();
        // The prompt's turn ends the work, if the agent was working on its own.
        self.working_on_its_own = false;
        self.own_work_ending = false;
        self.set_working(true);
        let Some(hook) = self.turn_hook.clone() else {
            let response = connection.send_request(request).block_task();
            self.spawn(async move { MessageKind::PromptFinished(response.await) });
            return;
        };
        let cancelled = Arc::new(AtomicBool::new(false));
        self.turn_cancelled = Some(cancelled.clone());
        self.spawn(async move {
            hook(TurnPoint::Starting).await;
            let response = if cancelled.load(Ordering::SeqCst) {
                Ok(acp::PromptResponse::new(acp::StopReason::Cancelled))
            } else {
                connection.send_request(request).block_task().await
            };
            hook(TurnPoint::Ended).await;
            MessageKind::PromptFinished(response)
        });
    }

    /// Asks the agent to stop the current turn.
    pub fn cancel(&mut self) {
        if !self.is_working() || self.runs_in_parent {
            return;
        }
        if let Some(cancelled) = &self.turn_cancelled {
            cancelled.store(true, Ordering::SeqCst);
        }
        if let Some(session) = &self.session {
            if let Err(error) = session
                .connection
                .send_notification(acp::CancelNotification::new(session.session_id.clone()))
            {
                log::error!("failed to cancel the agent's turn: {error:?}");
            }
        } else {
            self.queued_prompts.clear();
            self.set_working(false);
        }
        self.cancel_permission_requests();
        self.cancel_compactions();
        // No prompt's answer will end it, so it ends now. The agent reports what it does next.
        if self.working_on_its_own {
            self.turn_outcome = TurnOutcome::Stopped;
            self.end_own_work();
        }
    }

    /// Notes a change of the agent's mode from `before` on the tool call this turn that asked
    /// for it once the user allowed it, as Claude Agent's ExitPlanMode leaves plan mode.
    fn note_mode_switch(&mut self, before: Option<String>) {
        let (Some(from), Some(to)) = (before, self.view.mode_name()) else {
            return;
        };
        if from == to {
            return;
        }
        let Some(index) = self
            .view
            .entries
            .iter()
            .rev()
            .take_while(|entry| !matches!(entry, Entry::UserMessage(_)))
            .position(|entry| {
                matches!(entry, Entry::ToolCall(tool_call)
                if tool_call.kind == acp::ToolKind::SwitchMode
                    && tool_call.mode_switch.is_none()
                    && tool_call.answer.as_ref().is_some_and(|answer| {
                        matches!(answer, ToolAnswer::Chose(_)) && !answer.is_denied()
                    }))
            })
            .map(|position| self.view.entries.len() - 1 - position)
        else {
            return;
        };
        self.entry_changed(index);
        if let Entry::ToolCall(tool_call) = &mut self.view.entries[index] {
            tool_call.mode_switch = Some(ModeSwitch { from, to });
        }
    }

    /// Ends the tool calls the agent left running when its turn was stopped, as Zed marks them
    /// canceled: an agent may never update them again. A subagent's card ends with its
    /// subthread, and what the agent lists as running in the background goes on (Zed's
    /// `mark_foreground_tool_calls_cancelled`).
    fn stop_running_tool_calls(&mut self) {
        let running: Vec<usize> = self
            .view
            .entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| {
                matches!(entry, Entry::ToolCall(tool_call)
                    if tool_call.is_running() && tool_call.subthread.is_none()
                        && !self.runs_in_background(&tool_call.id))
            })
            .map(|(index, _)| index)
            .collect();
        for index in running {
            self.entry_changed(index);
            if let Entry::ToolCall(tool_call) = &mut self.view.entries[index] {
                tool_call.stopped = true;
                note_end(tool_call);
            }
        }
    }

    /// Whether the agent answered `initialize` with ACP v2.
    fn is_v2(&self) -> bool {
        self.wire.as_ref().is_some_and(Wire::is_v2)
    }

    fn start_own_work(&mut self) {
        log::info!("{} is working without a prompt", self.view.state.agent_name);
        self.working_on_its_own = true;
        // Its reply is a message of its own, not more of the last one.
        self.new_message_due = true;
        self.set_working(true);
        self.reopen_last_turn();
    }

    /// Makes the agent's work of its own part of the turn before it, when nothing came between
    /// them: a turn ends with the user's next message, not each time the agent pauses.
    fn reopen_last_turn(&mut self) {
        let Some(last) = self.view.state.finished_turns.last() else {
            return;
        };
        if last.entries_end != self.view.entries.len() || last.outcome != TurnOutcome::Completed {
            return;
        }
        let Some(last) = self.view.state.finished_turns.pop() else {
            return;
        };
        self.turn_started_entries = last.entries_start;
        // The turn's time is the time it worked, not the pause.
        self.view.state.turn_started_at = SystemTime::now().checked_sub(last.duration);
        self.conversation_revision += 1;
    }

    /// Whether the turn whose prompt was just answered goes on: on ACP v2 the agent reports
    /// that it works on, or has a message sent into the turn to take in. One that steers with
    /// prompts on v1 goes on under the message sent into the turn.
    fn turn_goes_on(&self) -> bool {
        self.session.is_some()
            && self.view.state.status == ConnectionStatus::Ready
            && (self.is_v2() || self.steers_with_prompts)
            && self.goes_on_by_report()
    }

    /// Keeps the thread working past its prompt's answer, as the agent's work of its own, so
    /// what it does next is one turn with this one: one footer, and no idle thread between.
    fn go_on_past_prompt(&mut self) {
        self.working_on_its_own = true;
        self.new_message_due = true;
    }

    /// The agent's work of its own ended. It's a turn, so the owner's work after a turn (a
    /// checkpoint) is done for it too, and then what waited for it goes.
    fn end_own_work(&mut self) {
        log::info!(
            "{}'s work without a prompt ended",
            self.view.state.agent_name
        );
        self.working_on_its_own = false;
        let Some(hook) = self.turn_hook.clone() else {
            self.own_work_ended();
            return;
        };
        self.own_work_ending = true;
        self.spawn(async move {
            hook(TurnPoint::Ended).await;
            MessageKind::OwnWorkEnded
        });
    }

    fn own_work_ended(&mut self) {
        self.own_work_ending = false;
        // As at a prompt's end: no one waits for an answer any more, and an agent that never
        // cancels its request would leave it shown.
        self.cancel_permission_requests();
        self.cancel_elicitations(|elicitation| {
            !elicitation.opened
                && matches!(
                    elicitation.request.scope(),
                    acp::ElicitationScope::Session(_)
                )
        });
        self.set_working(false);
        if let Some(message) = self.after_turn.pop_front() {
            self.send_after(message);
        }
    }

    /// On ACP v2 the thread works as the agent reports: work it starts with no prompt (going on
    /// once a background task ended) is its own, and ends at `idle`. A turn whose prompt was
    /// answered goes on while the agent works on, or has a message sent into the turn to take.
    fn agent_state_reported(
        &mut self,
        session: String,
        state: AgentState,
        background: Option<Vec<Value>>,
    ) {
        if self.session.is_none() {
            if self.view.state.status == ConnectionStatus::Connecting {
                self.opening_states.insert(session, (state, background));
            }
            return;
        }
        if !self.is_own_session(&session) {
            return;
        }
        self.agent_state = Some(state);
        match state {
            AgentState::Running | AgentState::RequiresAction => {
                if !self.is_working() && self.view.state.status == ConnectionStatus::Ready {
                    self.start_own_work();
                }
            }
            AgentState::Idle => {
                if self.working_on_its_own && !self.own_work_ending && !self.goes_on_by_report() {
                    self.end_own_work();
                }
            }
        }
        if let Some(background) = background {
            self.background_reported(&background);
        }
    }

    /// Whether the agent on v2 works on, by what it reported: it's running, or it has yet to
    /// take in a message sent into the turn. One that steers with prompts on v1 works on
    /// until it answered every message sent into the turn, the last of which ends it.
    fn goes_on_by_report(&self) -> bool {
        matches!(
            self.agent_state,
            Some(AgentState::Running | AgentState::RequiresAction)
        ) || self.steered_prompts.iter().any(|prompt| !prompt.taken)
            || (self.steers_with_prompts && !self.steered_prompts.is_empty())
    }

    fn is_own_session(&self, session: &str) -> bool {
        self.session
            .as_ref()
            .is_some_and(|open| &*open.session_id.0 == session)
    }

    /// The agent took in a message sent into its turn: it shows in the thread now, in the
    /// turn it joined, or as a turn of its own once the one before it ended.
    fn steered_prompt_taken(&mut self, session: String) {
        if !self.is_own_session(&session) {
            return;
        }
        let Some(index) = self.steered_prompts.iter().position(|prompt| !prompt.taken) else {
            return;
        };
        self.show_steered_prompt(index);
    }

    /// Shows the message sent into the turn that the agent took in.
    fn show_steered_prompt(&mut self, index: usize) {
        let Some(prompt) = self.steered_prompts.get_mut(index) else {
            return;
        };
        prompt.taken = true;
        let message = message_markdown(&prompt.parts);
        let steering = prompt.steering;
        let from = prompt.from;
        self.steering_ended(steering);
        let entry_index = self.view.entries.len();
        self.view
            .state
            .sent_times
            .push((entry_index, SystemTime::now()));
        self.push_entry(Entry::UserMessage(message));
        if let Some(from) = from {
            self.view
                .state
                .prompts_from_agents
                .push((entry_index, from));
        }
        // The reply to it is a message of its own.
        self.new_message_due = true;
        if !self.is_working() && self.view.state.status == ConnectionStatus::Ready {
            self.start_own_work();
        }
    }

    /// The agent on v2 answered a message sent into its turn. One it took in ends with the
    /// turn it's in, at the agent's `idle`. One it didn't (a stop ends it with `-32800`) goes
    /// once the turn ends, as on v1.
    fn steered_prompt_finished(
        &mut self,
        id: u64,
        result: std::result::Result<acp::PromptResponse, agent_client_protocol::Error>,
    ) {
        let Some(index) = self
            .steered_prompts
            .iter()
            .position(|prompt| prompt.id == id)
        else {
            return;
        };
        if self.steers_with_prompts {
            self.prompt_steered_finished(index, result);
            return;
        }
        let Some(prompt) = self.steered_prompts.remove(index) else {
            return;
        };
        if prompt.taken {
            if let Err(error) = result {
                log::warn!(
                    "the agent's turn with a message sent into it failed: {}",
                    error_message(&error)
                );
            }
            return;
        }
        self.steered_prompt_not_taken(prompt, result);
    }

    /// The agent that steers with prompts on v1 answered a message sent into its turn. It
    /// answers one that carried the turn on once the next message carries it on, or at the
    /// turn's end, which the last one's answer is.
    fn prompt_steered_finished(
        &mut self,
        index: usize,
        result: std::result::Result<acp::PromptResponse, agent_client_protocol::Error>,
    ) {
        let answered = result
            .as_ref()
            .is_ok_and(|response| response.stop_reason != acp::StopReason::Cancelled);
        // Answered before the prompt it was sent into, it was taken in all the same.
        if answered
            && self
                .steered_prompts
                .get(index)
                .is_some_and(|prompt| !prompt.taken)
        {
            self.show_steered_prompt(index);
        }
        let Some(prompt) = self.steered_prompts.remove(index) else {
            return;
        };
        if !prompt.taken {
            self.steered_prompt_not_taken(prompt, result);
            return;
        }
        match result {
            Ok(response) => {
                if response.stop_reason == acp::StopReason::Cancelled {
                    self.stop_running_tool_calls();
                    self.turn_outcome = TurnOutcome::Stopped;
                }
                self.view.state.last_stop_reason = Some(response.stop_reason);
            }
            Err(error) => {
                log::error!(
                    "the agent's turn with a message sent into it failed: {}",
                    error_message(&error)
                );
                self.view.state.turn_error = Some(error_message(&error).into());
                self.turn_outcome = TurnOutcome::Failed;
            }
        }
        if self.working_on_its_own && !self.own_work_ending && !self.goes_on_by_report() {
            self.end_own_work();
        }
    }

    /// A message sent into the turn that the agent didn't take in (a stop ends it with
    /// `-32800`) goes once the turn ends, as on v1.
    fn steered_prompt_not_taken(
        &mut self,
        prompt: SteeredPrompt,
        result: std::result::Result<acp::PromptResponse, agent_client_protocol::Error>,
    ) {
        if let Err(error) = &result {
            log::warn!(
                "the agent didn't take a message into its turn: {}",
                error_message(error)
            );
        }
        let was_working = self.is_working();
        self.send_after(AfterTurn {
            parts: prompt.parts,
            steering: Some(prompt.steering),
            from: prompt.from,
            notice: None,
        });
        if !was_working {
            return;
        }
        // The turn waited for this message only.
        if self.working_on_its_own && !self.own_work_ending && !self.goes_on_by_report() {
            self.end_own_work();
        }
    }

    pub fn respond_to_permission(
        &mut self,
        tool_call_id: &acp::ToolCallId,
        option_id: acp::PermissionOptionId,
    ) {
        // A subagent's tool call is in its subthread, which has no answer to show.
        let chosen = self
            .view
            .permission_request(tool_call_id)
            .filter(|request| request.subagent_card.is_none())
            .and_then(|request| request.options.iter().find(|option| option.id == option_id))
            .cloned();
        if let Some(option) = chosen
            && let Some(tool_call) = self.tool_call_mut(tool_call_id)
        {
            tool_call.answer = Some(ToolAnswer::Chose(option));
        }
        self.view
            .state
            .permission_requests
            .retain(|request| &request.tool_call_id != tool_call_id);
        let Some(index) = self
            .permission_responders
            .iter()
            .position(|(id, _)| id == tool_call_id)
        else {
            return;
        };
        let (_, responder) = self.permission_responders.remove(index);
        if let Err(error) = responder.respond(acp::RequestPermissionResponse::new(
            acp::RequestPermissionOutcome::Selected(acp::SelectedPermissionOutcome::new(option_id)),
        )) {
            log::error!("failed to answer the agent's permission request: {error:?}");
        }
    }

    fn cancel_permission_requests(&mut self) {
        self.view.state.permission_requests.clear();
        for (_, responder) in self.permission_responders.drain(..) {
            cancel_permission(responder);
        }
    }

    /// Answers an elicitation. Accepting a URL keeps it shown, opened, until the agent says
    /// it's done (`elicitation/complete`), as in Zed.
    pub fn respond_to_elicitation(&mut self, id: u64, action: acp::ElicitationAction) {
        let Some(index) = self
            .elicitation_responders
            .iter()
            .position(|responder| responder.id == id)
        else {
            return;
        };
        let ElicitationResponder { responder, .. } = self.elicitation_responders.remove(index);
        let accepted = matches!(action, acp::ElicitationAction::Accept(_));
        let answered = self
            .view
            .state
            .elicitations
            .iter()
            .find(|elicitation| elicitation.id == id)
            .and_then(|elicitation| {
                let acp::ElicitationMode::Form(form) = &elicitation.request.mode else {
                    return None;
                };
                Some((
                    elicitation.tool_call_id()?.clone(),
                    form_answer(&form.requested_schema, &action)?,
                ))
            });
        if let Some((tool_call_id, answer)) = answered
            && let Some(tool_call) = self.tool_call_mut(&tool_call_id)
        {
            tool_call.answer = Some(answer);
        }
        self.view.state.elicitations.retain_mut(|elicitation| {
            if elicitation.id != id {
                return true;
            }
            elicitation.opened = accepted && elicitation.url().is_some();
            elicitation.opened
        });
        if let Err(error) = responder.respond(acp::CreateElicitationResponse::new(action)) {
            log::error!("failed to answer the agent's elicitation: {error:?}");
        }
    }

    /// Hides an opened URL elicitation, which was answered when it was opened.
    pub fn dismiss_elicitation(&mut self, id: u64) {
        self.view
            .state
            .elicitations
            .retain(|elicitation| !(elicitation.id == id && elicitation.opened));
    }

    pub fn dismiss_notice(&mut self, id: u64) {
        self.view.state.notices.retain(|notice| notice.id != id);
    }

    /// Cancels the elicitations that match, and hides them.
    fn cancel_elicitations(&mut self, matches: impl Fn(&Elicitation) -> bool) {
        let mut cancelled = Vec::new();
        self.view.state.elicitations.retain(|elicitation| {
            let keep = !matches(elicitation);
            if !keep {
                cancelled.push(elicitation.id);
            }
            keep
        });
        let (cancel, keep): (Vec<_>, Vec<_>) = std::mem::take(&mut self.elicitation_responders)
            .into_iter()
            .partition(|responder| cancelled.contains(&responder.id));
        self.elicitation_responders = keep;
        for ElicitationResponder { responder, .. } in cancel {
            cancel_elicitation(responder);
        }
    }

    fn set_working(&mut self, working: bool) {
        if working {
            // The agent went on, with the result it was due to bring or with a new prompt.
            self.background_result_due = false;
        }
        if !working {
            self.working_on_its_own = false;
            self.own_work_ending = false;
        }
        if working == self.is_working() {
            return;
        }
        let outcome = std::mem::take(&mut self.turn_outcome);
        if !working
            && let Some(duration) = self
                .view
                .state
                .turn_started_at
                .and_then(|started| started.elapsed().ok())
        {
            self.view.state.finished_turns.push(TurnTime {
                entries_start: self.turn_started_entries.min(self.view.entries.len()),
                entries_end: self.view.entries.len(),
                duration,
                agent: self.agent.clone(),
                model: self.view.model_name(),
                effort: self.view.effort_name(),
                outcome,
            });
            self.conversation_revision += 1;
        }
        if working {
            self.turn_started_entries = self.view.entries.len();
        }
        self.view.state.turn_started_at = working.then(SystemTime::now);
        self.emit(AgentThreadEvent::WorkingChanged(working));
    }

    fn fail(&mut self, error: String) {
        let mut message = error;
        if !self.stderr_lines.is_empty() {
            message.push_str("\n\n");
            message.push_str(&Vec::from(self.stderr_lines.clone()).join("\n"));
        }
        self.view.state.status = ConnectionStatus::Failed(message.into());
        self.session = None;
        self.return_handoff();
        self.end_subagents();
        self.queued_prompts.clear();
        self.clear_after_turn();
        self.view.state.authenticating = None;
        self.view.state.auth_links.clear();
        self.view.state.auth_code = None;
        self.view.state.login_page = None;
        self.cancel_elicitations(|_| true);
        self.clear_background();
        self.set_working(false);
    }

    fn record_stderr(&mut self, line: String) {
        if self.view.state.authenticating.is_some() {
            // Device logins often print the code on the line after the one that mentions it.
            let previous = self.stderr_lines.back().map(String::as_str).unwrap_or("");
            if let Some(code) = login_code(&line).or_else(|| {
                login_code(&format!("{previous}\n{line}")).filter(|code| line.contains(code))
            }) {
                self.view.state.auth_code = Some(code.into());
            }
            for link in login_links(&line) {
                if !self
                    .view
                    .state
                    .auth_links
                    .iter()
                    .any(|known| *known == link)
                {
                    self.view.state.auth_links.push(link.into());
                }
            }
        }
        if self.stderr_lines.len() == STDERR_LINES_KEPT {
            self.stderr_lines.pop_front();
        }
        self.stderr_lines.push_back(line);
    }

    fn handle_incoming(&mut self, incoming: Incoming) {
        match incoming {
            Incoming::Notification(notification) => {
                if let acp::SessionUpdate::SubagentUpdate(update) = &notification.update {
                    self.subagent_update(&notification.session_id, update.clone());
                    return;
                }
                if let Some(&running) = self.subagent_sessions.get(&*notification.session_id.0) {
                    let session = notification.session_id.0.to_string();
                    match notification.update {
                        acp::SessionUpdate::SessionMessage(message) => {
                            // What the subagent sends out of its own session is its answer,
                            // which its subthread shows already.
                            if matches!(
                                &message.sender_session_id,
                                MaybeUndefined::Value(sender) if *sender == notification.session_id
                            ) {
                                self.subagent_answers.insert(message.message_id);
                                return;
                            }
                            if let MaybeUndefined::Value(content) = message.content {
                                self.subagent_prompted(
                                    session,
                                    message.message_id,
                                    message_text(content),
                                );
                            }
                        }
                        acp::SessionUpdate::SessionMessageChunk(chunk) => {
                            if self.subagent_answers.contains(&chunk.message_id) {
                                return;
                            }
                            if self.subagent_messages.get(&session) == Some(&chunk.message_id) {
                                if running {
                                    self.emit(AgentThreadEvent::SubagentUpdate {
                                        session,
                                        update: acp::SessionUpdate::UserMessageChunk(
                                            acp::ContentChunk::new(chunk.content),
                                        ),
                                    });
                                }
                            } else {
                                self.subagent_prompted(
                                    session,
                                    chunk.message_id,
                                    message_text([chunk.content]),
                                );
                            }
                        }
                        // The subthread starts with the prompt, so what the agent sends as the
                        // user's there is only its tools' results.
                        acp::SessionUpdate::UserMessageChunk(_) => {}
                        update => {
                            if running {
                                self.emit(AgentThreadEvent::SubagentUpdate { session, update });
                            }
                        }
                    }
                    return;
                }
                if self.dropping_replay && is_conversation_update(&notification.update) {
                    return;
                }
                self.apply_update(notification.update);
                if let Some(title) = self.pending_title.take() {
                    self.emit(AgentThreadEvent::TitleChanged(title));
                }
            }
            Incoming::Permission(request, responder) => {
                let tool_call_id = request.tool_call.tool_call_id.clone();
                // Permission requests can describe a tool call we haven't been told about yet.
                // A subagent's goes to its subthread, and the request is asked here, at its card.
                let is_subagents = self
                    .subagent_sessions
                    .get(&*request.session_id.0)
                    .is_some_and(|running| *running);
                let subagent_card = if is_subagents {
                    self.emit(AgentThreadEvent::SubagentUpdate {
                        session: request.session_id.0.to_string(),
                        update: acp::SessionUpdate::ToolCallUpdate(request.tool_call.clone()),
                    });
                    Some(subagent_card_id(&request.session_id.0))
                } else {
                    self.apply_tool_call_update(request.tool_call.clone());
                    None
                };
                let title = request.tool_call.fields.title.clone().unwrap_or_default();
                // agentZ's YOLO allows what `agy acp` asks, but its questions are the user's.
                let approval = if self.synthetic_yolo
                    && !tool_call_id.0.starts_with(ANTIGRAVITY_QUESTION_PREFIX)
                {
                    yolo_approval(&request.options)
                } else {
                    None
                };
                self.permission_responders
                    .push((tool_call_id.clone(), responder));
                self.view.state.permission_requests.push(PermissionRequest {
                    tool_call_id: tool_call_id.clone(),
                    title,
                    options: request
                        .options
                        .into_iter()
                        .map(|option| PermissionOption {
                            id: option.option_id,
                            name: option.name,
                            kind: option.kind,
                        })
                        .collect(),
                    subagent_card,
                });
                if let Some(option_id) = approval {
                    self.respond_to_permission(&tool_call_id, option_id);
                }
            }
            Incoming::Elicitation(request, responder) => {
                if let Err(message) = validate_elicitation(&request) {
                    if let Err(error) = responder.respond_with_error(
                        agent_client_protocol::Error::invalid_params().data(message),
                    ) {
                        log::error!("failed to refuse the agent's elicitation: {error:?}");
                    }
                    return;
                }
                let id = self.next_elicitation_id;
                self.next_elicitation_id += 1;
                let (answered, answered_receiver) = oneshot::channel::<()>();
                let cancellation = responder.cancellation();
                let sender = self.sender();
                self.spawn_task(async move {
                    let cancelled = std::pin::pin!(cancellation.cancelled());
                    if let futures::future::Either::Left(_) =
                        futures::future::select(cancelled, answered_receiver).await
                    {
                        sender.send(MessageKind::ElicitationCancelled(id)).ok();
                    }
                });
                self.elicitation_responders.push(ElicitationResponder {
                    id,
                    responder,
                    _answered: answered,
                });
                self.view.state.elicitations.push(Elicitation {
                    id,
                    request,
                    opened: false,
                });
            }
        }
    }

    /// ACP's report on one of the agent's subagents, in the session it runs under: its
    /// announcement, and how its work goes. A subagent that goes idle is done, until the agent
    /// sets it working again.
    fn subagent_update(&mut self, parent: &acp::SessionId, update: acp::SubagentUpdate) {
        let session = update.session_id.0.to_string();
        match update.capabilities {
            MaybeUndefined::Undefined => {}
            MaybeUndefined::Value(capabilities) if capabilities.cancel.is_some() => {
                self.stoppable_subagents.insert(session.clone());
            }
            _ => {
                self.stoppable_subagents.remove(&session);
            }
        }
        // Replayed as the session loads: the subthread is there already.
        if self.replays(parent) {
            self.subagent_sessions.entry(session).or_insert(false);
            return;
        }
        let running = self.subagent_sessions.get(&session) == Some(&true);
        match update.state {
            MaybeUndefined::Value(
                acp::StateUpdate::Running(_) | acp::StateUpdate::RequiresAction(_),
            ) if !running => {
                let parent_session = self
                    .subagent_sessions
                    .contains_key(&*parent.0)
                    .then(|| parent.0.to_string());
                let name = match update.title {
                    MaybeUndefined::Value(title) => Some(title),
                    _ => None,
                };
                self.start_subagent_session(session, parent_session, name, None);
            }
            MaybeUndefined::Value(acp::StateUpdate::Idle(idle)) if running => {
                self.subagent_sessions.insert(session.clone(), false);
                let end = match idle.stop_reason {
                    Some(acp::IdleStopReason::EndTurn) => projects::TaskEnd::Completed,
                    Some(acp::IdleStopReason::Cancelled) => projects::TaskEnd::Cancelled,
                    Some(
                        acp::IdleStopReason::Error(_)
                        | acp::IdleStopReason::MaxTokens
                        | acp::IdleStopReason::MaxTurnRequests
                        | acp::IdleStopReason::Refusal,
                    ) => projects::TaskEnd::Failed,
                    // It stopped with its agent, or for a reason ACP doesn't name yet.
                    _ => projects::TaskEnd::Interrupted,
                };
                self.emit(AgentThreadEvent::SubagentEnded { session, end });
            }
            // Announced with no work, as the subagents a resumed one runs under are.
            _ => {
                self.subagent_sessions.entry(session).or_insert(false);
            }
        }
    }

    /// A message to the subagent in `session` from the agent: a prompt for its subthread. One
    /// that was done works again.
    fn subagent_prompted(&mut self, session: String, message_id: acp::MessageId, prompt: String) {
        if self.replays(&acp::SessionId::new(session.as_str()))
            || self.subagent_messages.get(&session) == Some(&message_id)
        {
            return;
        }
        self.subagent_messages.insert(session.clone(), message_id);
        if self.subagent_sessions.get(&session) != Some(&true) {
            self.start_subagent_session(session.clone(), None, None, None);
        }
        self.emit(AgentThreadEvent::SubagentPrompted { session, prompt });
    }

    /// Whether what comes in `session` is its history as it loads: until the session opens, or
    /// on ACP v2 until the agent says its replay is over, as Zed reads `replay_complete`.
    fn replays(&self, session: &acp::SessionId) -> bool {
        self.view.state.status != ConnectionStatus::Ready
            && !self.replay_completed.contains(&*session.0)
    }

    /// The agent started one of its subagents in `session`, or set one that was done working
    /// again, which goes on in its subthread.
    fn start_subagent_session(
        &mut self,
        session: String,
        parent_session: Option<String>,
        name: Option<String>,
        task: Option<String>,
    ) {
        self.subagent_sessions.insert(session.clone(), true);
        self.emit(AgentThreadEvent::SubagentStarted(Subagent {
            name: name
                .filter(|name| !name.trim().is_empty())
                .unwrap_or_else(|| "Subagent".to_string()),
            stoppable: self.stoppable_subagents.contains(&session),
            session,
            parent_session,
            task,
        }));
    }

    /// Asks the agent to stop the work of the subagent in `session`, if it lets agentZ stop
    /// it. Its end comes as the agent reports it.
    pub fn stop_subagent(&mut self, session: &str) {
        if self.subagent_sessions.get(session) != Some(&true)
            || !self.stoppable_subagents.contains(session)
        {
            return;
        }
        let Some(open) = &self.session else {
            return;
        };
        if let Err(error) = open
            .connection
            .send_notification(acp::CancelNotification::new(acp::SessionId::new(
                session.to_string(),
            )))
        {
            log::error!("failed to stop the agent's subagent: {error:?}");
        }
    }

    /// The subagents still running stop with the agent, or with the session they run under.
    fn end_subagents(&mut self) {
        let mut ended = Vec::new();
        for (session, running) in &mut self.subagent_sessions {
            if std::mem::replace(running, false) {
                ended.push(session.clone());
            }
        }
        for session in ended {
            self.emit(AgentThreadEvent::SubagentEnded {
                session,
                end: projects::TaskEnd::Interrupted,
            });
        }
    }

    fn apply_update(&mut self, update: acp::SessionUpdate) {
        match update {
            acp::SessionUpdate::UserMessageChunk(chunk) => self.append_text(
                chunk.content,
                |text| Entry::UserMessage(text),
                |entry| match entry {
                    Entry::UserMessage(text) => Some(text),
                    _ => None,
                },
            ),
            acp::SessionUpdate::AgentMessageChunk(chunk) => self.append_text(
                chunk.content,
                |text| Entry::AgentMessage(text),
                |entry| match entry {
                    Entry::AgentMessage(text) => Some(text),
                    _ => None,
                },
            ),
            acp::SessionUpdate::AgentThoughtChunk(chunk) => self.append_text(
                chunk.content,
                |text| Entry::AgentThought(text),
                |entry| match entry {
                    Entry::AgentThought(text) => Some(text),
                    _ => None,
                },
            ),
            acp::SessionUpdate::ToolCall(tool_call) => self.upsert_tool_call(tool_call),
            acp::SessionUpdate::ToolCallUpdate(update) => self.apply_tool_call_update(update),
            acp::SessionUpdate::Plan(plan) => {
                self.show_plan(plan_items(plan.entries));
            }
            acp::SessionUpdate::PlanUpdate(update) => {
                let (id, content) = match update.plan {
                    acp::PlanUpdateContent::Items(plan) => {
                        (plan.plan_id, PlanContent::Items(plan_items(plan.entries)))
                    }
                    acp::PlanUpdateContent::Markdown(plan) => (
                        plan.plan_id,
                        PlanContent::Markdown {
                            content: plan.content,
                            path: plan.path.filter(|path| path.is_absolute()),
                        },
                    ),
                    other => {
                        log::warn!("the agent sent a plan agentZ can't read: {other:?}");
                        return;
                    }
                };
                let id = id.0.to_string();
                let plans = &mut self.view.state.plans;
                plans.retain(|plan| plan.id != id);
                plans.push(KeyedPlan { id, content });
                self.show_latest_plan();
            }
            acp::SessionUpdate::PlanRemoved(removed) => {
                let id = &*removed.plan_id.0;
                let plans = &mut self.view.state.plans;
                let count = plans.len();
                plans.retain(|plan| plan.id != id);
                if plans.len() != count {
                    self.show_latest_plan();
                }
            }
            acp::SessionUpdate::ConfigOptionUpdate(update) => {
                let mode = self.view.mode_name();
                self.view.state.config_options = update.config_options;
                self.mode_option_reported();
                self.note_mode_switch(mode);
            }
            acp::SessionUpdate::CurrentModeUpdate(update) => {
                let mode = self.view.mode_name();
                let reported = update.current_mode_id.0.to_string();
                if let Some(modes) = &mut self.view.state.modes {
                    modes.current_mode_id = update.current_mode_id;
                }
                self.agent_mode_reported(Some(reported));
                self.note_mode_switch(mode);
            }
            acp::SessionUpdate::UsageUpdate(update) => {
                self.view.state.usage = Some(ContextUsage {
                    used: update.used,
                    size: update.size,
                });
                if update.cost.is_some() {
                    self.view.state.cost = update.cost;
                }
            }
            acp::SessionUpdate::AvailableCommandsUpdate(update) => {
                self.view.state.available_commands = update.available_commands;
            }
            acp::SessionUpdate::SessionInfoUpdate(update) => {
                if let agent_client_protocol::schema::MaybeUndefined::Value(title) = update.title {
                    self.pending_title = Some(title);
                }
            }
            acp::SessionUpdate::Notice(notice) => {
                let id = self.next_notice_id;
                self.next_notice_id += 1;
                self.view.state.notices.push(SessionNotice {
                    id,
                    severity: notice.severity,
                    title: notice.title,
                    description: notice.description,
                });
            }
            acp::SessionUpdate::CompactionUpdate(update) => self.apply_compaction_update(update),
            acp::SessionUpdate::CompactionSummaryChunk(chunk) => {
                self.append_compaction_summary(chunk)
            }
            _ => {}
        }
    }

    /// Zed's upsert: the first update places the compaction, later ones patch it. A summary
    /// or error left out stays as it was, and `null` clears it.
    fn apply_compaction_update(&mut self, update: acp::CompactionUpdate) {
        use agent_client_protocol::schema::MaybeUndefined;
        let summary = match update.summary {
            MaybeUndefined::Undefined => None,
            MaybeUndefined::Null => Some(String::new()),
            MaybeUndefined::Value(blocks) => Some(
                blocks
                    .into_iter()
                    .filter_map(|block| self.content_markdown(block))
                    .collect::<Vec<_>>()
                    .join("\n\n"),
            ),
        };
        let index = self.compaction_index(&update.compaction_id);
        let mut compaction = match index {
            Some(index) => match &self.view.entries[index] {
                Entry::Compaction(compaction) => compaction.clone(),
                _ => return,
            },
            None => Compaction::new(update.compaction_id),
        };
        compaction.status = update.status;
        if let Some(summary) = summary {
            compaction.summary = summary;
        }
        match update.error {
            MaybeUndefined::Undefined => {}
            MaybeUndefined::Null => compaction.error = None,
            MaybeUndefined::Value(error) => compaction.error = Some(error),
        }
        match index {
            Some(index) => {
                self.view.entries[index] = Entry::Compaction(compaction);
                self.entry_changed(index);
            }
            None => self.push_entry(Entry::Compaction(compaction)),
        }
    }

    /// A piece of a compaction's summary, appended while it runs. An id seen for the first
    /// time starts a compaction there.
    fn append_compaction_summary(&mut self, chunk: acp::CompactionSummaryChunk) {
        let Some(text) = self.content_markdown(chunk.content) else {
            return;
        };
        let Some(index) = self.compaction_index(&chunk.compaction_id) else {
            let mut compaction = Compaction::new(chunk.compaction_id);
            compaction.summary = text;
            self.push_entry(Entry::Compaction(compaction));
            return;
        };
        if let Entry::Compaction(compaction) = &mut self.view.entries[index]
            && compaction.status == acp::CompactionStatus::InProgress
        {
            compaction.summary.push_str(&text);
            self.entry_changed(index);
        }
    }

    fn compaction_index(&self, id: &acp::CompactionId) -> Option<usize> {
        self.view.entries.iter().rposition(
            |entry| matches!(entry, Entry::Compaction(compaction) if &compaction.id == id),
        )
    }

    /// A stopped turn stops its compaction, as Zed marks it canceled.
    fn cancel_compactions(&mut self) {
        for index in 0..self.view.entries.len() {
            if let Entry::Compaction(compaction) = &mut self.view.entries[index]
                && compaction.status == acp::CompactionStatus::InProgress
            {
                compaction.status = acp::CompactionStatus::Cancelled;
                self.entry_changed(index);
            }
        }
    }

    fn append_text(
        &mut self,
        content: acp::ContentBlock,
        new_entry: impl FnOnce(String) -> Entry,
        existing_text: impl FnOnce(&mut Entry) -> Option<&mut String>,
    ) {
        let Some(text) = self.content_markdown(content) else {
            return;
        };
        let continues = !std::mem::take(&mut self.new_message_due);
        if let Some(existing) = self
            .view
            .entries
            .last_mut()
            .filter(|_| continues)
            .and_then(existing_text)
        {
            existing.push_str(&text);
            self.entry_changed(self.view.entries.len() - 1);
        } else {
            self.push_entry(new_entry(text));
        }
    }

    fn upsert_tool_call(&mut self, tool_call: acp::ToolCall) {
        let mut entry = ToolCall {
            raw_input: tool_call.raw_input.as_ref().and_then(raw_input_text),
            ..ToolCall::new(
                tool_call.tool_call_id,
                tool_call.title,
                tool_call.kind,
                tool_call.status,
            )
        };
        set_locations(&mut entry, tool_call.locations);
        self.tool_content(tool_call.content).apply_to(&mut entry);
        number_diffs(&mut entry);
        let live = self.view.state.status == ConnectionStatus::Ready;
        if let Some(existing) = self.tool_call_mut(&entry.id) {
            entry.started_at = existing.started_at;
            entry.duration = existing.duration;
            entry.subthread = existing.subthread;
            entry.answer = existing.answer.take();
            entry.mode_switch = existing.mode_switch.take();
            entry.stopped = existing.stopped;
            entry.can_cancel = existing.can_cancel;
            note_end(&mut entry);
            *existing = entry;
        } else {
            entry.started_at = live.then(SystemTime::now);
            note_end(&mut entry);
            self.push_entry(Entry::ToolCall(entry));
        }
    }

    fn apply_tool_call_update(&mut self, update: acp::ToolCallUpdate) {
        let can_cancel = cancelable(update.meta.as_ref());
        let fields = update.fields;
        // Read before the tool call is borrowed to change, as it keeps the images.
        let content = fields.content.map(|content| self.tool_content(content));
        let Some(existing) = self.tool_call_mut(&update.tool_call_id) else {
            let mut entry = ToolCall {
                raw_input: fields.raw_input.as_ref().and_then(raw_input_text),
                ..ToolCall::new(
                    update.tool_call_id,
                    fields.title.unwrap_or_default(),
                    fields.kind.unwrap_or_default(),
                    fields.status.unwrap_or_default(),
                )
            };
            set_locations(&mut entry, fields.locations.unwrap_or_default());
            if let Some(content) = content {
                content.apply_to(&mut entry);
            }
            entry.can_cancel = can_cancel.unwrap_or(false);
            number_diffs(&mut entry);
            entry.started_at =
                (self.view.state.status == ConnectionStatus::Ready).then(SystemTime::now);
            note_end(&mut entry);
            self.push_entry(Entry::ToolCall(entry));
            return;
        };
        if let Some(title) = fields.title {
            existing.title = title;
        }
        if let Some(kind) = fields.kind {
            existing.kind = kind;
        }
        if let Some(status) = fields.status {
            existing.status = status;
        }
        if let Some(locations) = fields.locations {
            set_locations(existing, locations);
        }
        if let Some(content) = content {
            content.apply_to(existing);
        }
        if let Some(raw_input) = fields.raw_input.as_ref() {
            existing.raw_input = raw_input_text(raw_input);
        }
        if let Some(can_cancel) = can_cancel {
            existing.can_cancel = can_cancel;
        }
        number_diffs(existing);
        note_end(existing);
    }

    /// Asks the agent to cancel a tool call it lets the client cancel ([`ToolCall::can_cancel`]),
    /// as Zed does on ACP v2: background work such as a watcher, without stopping the turn.
    pub fn cancel_tool_call(&mut self, tool_call_id: &acp::ToolCallId) {
        let Some(session) = self.session.as_ref().filter(|_| self.is_v2()) else {
            return;
        };
        let cancelable = self.view.entries.iter().any(|entry| {
            matches!(entry, Entry::ToolCall(tool_call)
                if tool_call.id == *tool_call_id && tool_call.can_cancel && tool_call.is_running())
        });
        if !cancelable {
            return;
        }
        let request = agent_client_protocol::UntypedMessage::new(
            crate::acp_v2::CANCEL_TOOL_CALL,
            serde_json::json!({
                "sessionId": session.session_id,
                "toolCallId": tool_call_id,
            }),
        );
        let response = match request {
            Ok(request) => session.connection.send_request(request).block_task(),
            Err(error) => {
                log::error!("failed to ask the agent to cancel a tool call: {error:?}");
                return;
            }
        };
        self.background_stopping(tool_call_id);
        self.spawn_task(async move {
            if let Err(error) = response.await {
                log::warn!(
                    "the agent didn't cancel the tool call: {}",
                    error_message(&error)
                );
            }
        });
    }

    /// What a tool call shows of its content: text, diffs, terminals, and images, which are
    /// kept for the thread.
    fn tool_content(&self, content: Vec<acp::ToolCallContent>) -> ToolContent {
        let mut tool_content = ToolContent::default();
        for item in content {
            match item {
                acp::ToolCallContent::Content(content) => match content.content {
                    acp::ContentBlock::Text(text) => tool_content.text.push(text.text),
                    acp::ContentBlock::Image(image) => {
                        if let Some((id, size)) =
                            self.keep_sized_image(&image.mime_type, &image.data)
                        {
                            tool_content.images.push(id);
                            tool_content.image_sizes.push(size);
                        }
                    }
                    _ => {}
                },
                acp::ToolCallContent::Diff(diff) => tool_content.diffs.push(FileDiff {
                    path: diff.path,
                    old_text: diff.old_text,
                    new_text: diff.new_text,
                    start_line: None,
                }),
                acp::ToolCallContent::Terminal(terminal) => tool_content
                    .terminals
                    .push(terminal.terminal_id.0.to_string()),
                _ => {}
            }
        }
        tool_content
    }

    /// A replayed or streamed chunk of a message as its entry shows it, mentions as links. The
    /// handoffs a message brought stay hidden.
    fn content_markdown(&self, content: acp::ContentBlock) -> Option<String> {
        match content {
            acp::ContentBlock::Text(text) => Some(text.text),
            acp::ContentBlock::ResourceLink(link) => Some(mention_link(&link.name, &link.uri)),
            acp::ContentBlock::Resource(resource) => {
                let uri = match resource.resource {
                    acp::EmbeddedResourceResource::TextResourceContents(contents) => contents.uri,
                    acp::EmbeddedResourceResource::BlobResourceContents(contents) => contents.uri,
                    _ => return None,
                };
                if uri == "agentz://handoff" {
                    return None;
                }
                let name = url::Url::parse(&uri)
                    .ok()
                    .and_then(|url| url.to_file_path().ok())
                    .map(|path| path_name(&path))
                    .unwrap_or_else(|| uri.rsplit('/').next().unwrap_or(&uri).to_string());
                Some(mention_link(&name, &uri))
            }
            acp::ContentBlock::Image(image) => Some(
                self.keep_image(&image.mime_type, &image.data)
                    .map_or_else(|| "`@Image`".to_string(), |id| id.markdown_link()),
            ),
            _ => None,
        }
    }

    /// The tool call, noted as changed since the caller changes it.
    fn tool_call_mut(&mut self, id: &acp::ToolCallId) -> Option<&mut ToolCall> {
        let index = self.view.entries.iter().rposition(
            |entry| matches!(entry, Entry::ToolCall(tool_call) if &tool_call.id == id),
        )?;
        self.entry_changed(index);
        match &mut self.view.entries[index] {
            Entry::ToolCall(tool_call) => Some(tool_call),
            _ => None,
        }
    }

    fn push_entry(&mut self, entry: Entry) {
        self.entry_changed(self.view.entries.len());
        self.view.entries.push(entry);
    }

    fn entry_changed(&mut self, index: usize) {
        self.conversation_revision += 1;
        self.entries_changed_from = Some(
            self.entries_changed_from
                .map_or(index, |changed_from| changed_from.min(index)),
        );
    }

    /// The first entry that changed since this was last called, if any did.
    pub fn take_entries_changed_from(&mut self) -> Option<usize> {
        self.entries_changed_from.take()
    }
}

/// Whether the update says the client can cancel its tool call, which the v2 translation
/// marks in its `_meta` ([`crate::acp_v2::CANCELABLE_META`]); `None` when it doesn't say.
fn cancelable(meta: Option<&acp::Meta>) -> Option<bool> {
    meta?.get(crate::acp_v2::CANCELABLE_META)?.as_bool()
}

fn plan_items(entries: Vec<acp::PlanEntry>) -> Vec<PlanItem> {
    entries
        .into_iter()
        .map(|entry| PlanItem {
            content: entry.content,
            status: entry.status,
        })
        .collect()
}

fn set_locations(tool_call: &mut ToolCall, locations: Vec<acp::ToolCallLocation>) {
    (tool_call.locations, tool_call.location_lines) = locations
        .into_iter()
        .map(|location| (location.path, location.line))
        .unzip();
}

/// Numbers each diff's lines from where it starts in its file: Claude Agent sends a location
/// for each hunk, in the same order, at the line the hunk starts. A created file starts at its
/// first line.
fn number_diffs(tool_call: &mut ToolCall) {
    let paired = tool_call.diffs.len() == tool_call.locations.len();
    for (index, diff) in tool_call.diffs.iter_mut().enumerate() {
        let located = paired
            .then(|| tool_call.location_lines.get(index).copied().flatten())
            .flatten()
            .filter(|_| tool_call.locations[index] == diff.path);
        diff.start_line = located.or(diff.old_text.is_none().then_some(1));
    }
}

/// Notes how long the tool call ran, once it ended, if it started here.
fn note_end(tool_call: &mut ToolCall) {
    if tool_call.duration.is_none() && !tool_call.is_running() {
        tool_call.duration = tool_call
            .started_at
            .and_then(|started| started.elapsed().ok());
    }
}

/// Whether the update is part of the conversation, which a loading session replays, rather
/// than the session's settings or usage.
fn is_conversation_update(update: &acp::SessionUpdate) -> bool {
    matches!(
        update,
        acp::SessionUpdate::UserMessageChunk(_)
            | acp::SessionUpdate::AgentMessageChunk(_)
            | acp::SessionUpdate::AgentThoughtChunk(_)
            | acp::SessionUpdate::ToolCall(_)
            | acp::SessionUpdate::ToolCallUpdate(_)
            | acp::SessionUpdate::Plan(_)
            | acp::SessionUpdate::PlanUpdate(_)
            | acp::SessionUpdate::PlanRemoved(_)
            | acp::SessionUpdate::CompactionUpdate(_)
            | acp::SessionUpdate::CompactionSummaryChunk(_)
    )
}

/// Formats a tool's raw input the way Zed does: plain values as text, anything else as a
/// pretty-printed JSON code block.
fn raw_input_text(value: &serde_json::Value) -> Option<String> {
    match value {
        serde_json::Value::Null => None,
        serde_json::Value::Bool(value) => Some(value.to_string()),
        serde_json::Value::Number(value) => Some(value.to_string()),
        serde_json::Value::String(value) => Some(value.clone()),
        value => {
            let pretty = serde_json::to_string_pretty(value).unwrap_or_else(|_| value.to_string());
            Some(format!("```json\n{pretty}\n```"))
        }
    }
}

/// A part of a message to the agent: its text, or what the server made of something the user
/// mentioned in it.
#[derive(Clone, Debug, PartialEq)]
pub enum MessagePart {
    Text(String),
    /// A file, with its contents when they're text.
    File {
        path: PathBuf,
        contents: Option<String>,
    },
    Folder(PathBuf),
    /// Another thread's conversation.
    Thread {
        uri: String,
        title: String,
        text: String,
    },
    /// An image kept for the thread, with its bytes in base64.
    Image {
        id: AttachmentId,
        data: String,
    },
}

impl MessagePart {
    /// As Zed sends mentions: a file's contents embedded when the agent takes them, else a link
    /// to it; an image only to an agent that takes images.
    fn into_content_block(self, embedded_context: bool, images: bool) -> Option<acp::ContentBlock> {
        Some(match self {
            MessagePart::Text(text) => acp::ContentBlock::Text(acp::TextContent::new(text)),
            MessagePart::File {
                path,
                contents: Some(contents),
            } if embedded_context => acp::ContentBlock::Resource(acp::EmbeddedResource::new(
                acp::EmbeddedResourceResource::TextResourceContents(
                    acp::TextResourceContents::new(contents, file_uri(&path)),
                ),
            )),
            MessagePart::File { path, .. } | MessagePart::Folder(path) => {
                acp::ContentBlock::ResourceLink(acp::ResourceLink::new(
                    path_name(&path),
                    file_uri(&path),
                ))
            }
            MessagePart::Thread { uri, text, .. } if embedded_context => {
                acp::ContentBlock::Resource(acp::EmbeddedResource::new(
                    acp::EmbeddedResourceResource::TextResourceContents(
                        acp::TextResourceContents::new(text, uri)
                            .mime_type("text/markdown".to_string()),
                    ),
                ))
            }
            MessagePart::Thread { text, .. } => {
                acp::ContentBlock::Text(acp::TextContent::new(text))
            }
            MessagePart::Image { id, data } if images => {
                acp::ContentBlock::Image(acp::ImageContent::new(data, id.mime_type()))
            }
            MessagePart::Image { .. } => return None,
        })
    }
}

/// A message without whitespace around it, and without empty text.
fn trim_message(parts: Vec<MessagePart>) -> Vec<MessagePart> {
    let mut parts: Vec<MessagePart> = parts
        .into_iter()
        .filter(|part| !matches!(part, MessagePart::Text(text) if text.is_empty()))
        .collect();
    if let Some(MessagePart::Text(text)) = parts.first_mut() {
        *text = text.trim_start().to_string();
    }
    if let Some(MessagePart::Text(text)) = parts.last_mut() {
        *text = text.trim_end().to_string();
    }
    parts.retain(|part| !matches!(part, MessagePart::Text(text) if text.is_empty()));
    parts
}

/// A message as the user's entry shows it: each mention as Zed writes one, `[@name](uri)`.
fn message_markdown(parts: &[MessagePart]) -> String {
    parts
        .iter()
        .map(|part| match part {
            MessagePart::Text(text) => text.clone(),
            MessagePart::File { path, .. } | MessagePart::Folder(path) => {
                format!("[@{}]({})", path_name(path), file_uri(path))
            }
            MessagePart::Thread { uri, title, .. } => format!("[@{title}]({uri})"),
            MessagePart::Image { id, .. } => id.markdown_link(),
        })
        .collect()
}

/// A message as plain text, each mention as `@name`, for naming the thread.
fn message_title(parts: &[MessagePart]) -> String {
    parts
        .iter()
        .map(|part| match part {
            MessagePart::Text(text) => text.clone(),
            MessagePart::File { path, .. } | MessagePart::Folder(path) => {
                format!("@{}", path_name(path))
            }
            MessagePart::Thread { title, .. } => format!("@{title}"),
            MessagePart::Image { .. } => "@Image".to_string(),
        })
        .collect()
}

/// As Zed writes one (`MentionUri::to_uri`): percent-encoded, so a path with spaces stays one
/// link in markdown.
fn file_uri(path: &Path) -> String {
    url::Url::from_file_path(path)
        .map_or_else(|()| format!("file://{}", path.display()), String::from)
}

/// A mention from an agent's history as a link. Its URI is parsed again, which percent-encodes
/// one sent with spaces in it (as before `file_uri` encoded them): markdown ends a link at the
/// first space.
fn mention_link(name: &str, uri: &str) -> String {
    let uri = url::Url::parse(uri).map_or_else(|_| uri.to_string(), String::from);
    format!("[@{name}]({uri})")
}

fn path_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

/// A tool call's content, read by [`AgentThread::tool_content`].
#[derive(Default)]
struct ToolContent {
    text: Vec<String>,
    diffs: Vec<FileDiff>,
    terminals: Vec<String>,
    images: Vec<AttachmentId>,
    image_sizes: Vec<Option<ImageSize>>,
}

impl ToolContent {
    /// Replaces the tool call's content, as ACP's updates do.
    fn apply_to(self, tool_call: &mut ToolCall) {
        tool_call.text = self.text;
        tool_call.diffs = self.diffs;
        tool_call.terminals = self.terminals;
        tool_call.images = self.images;
        tool_call.image_sizes = self.image_sizes;
    }
}

/// An image's size, read from its header.
fn image_size(bytes: &[u8]) -> Option<ImageSize> {
    let (width, height) = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?
        .into_dimensions()
        .ok()?;
    Some(ImageSize {
        width,
        height,
        bytes: bytes.len() as u64,
    })
}

fn error_message(error: &agent_client_protocol::Error) -> String {
    match &error.data {
        Some(data) => format!("{} ({data})", error.message),
        None => error.message.clone(),
    }
}

/// Answers a terminal request from an agent that wasn't offered terminals.
fn refuse_terminal_request(request: TerminalRequest) {
    let message = "agentZ doesn't run terminals for this agent";
    let result = match request {
        TerminalRequest::Create(_, responder) => responder.respond_with_internal_error(message),
        TerminalRequest::Output(_, responder) => responder.respond_with_internal_error(message),
        TerminalRequest::WaitForExit(_, responder) => {
            responder.respond_with_internal_error(message)
        }
        TerminalRequest::Kill(_, responder) => responder.respond_with_internal_error(message),
        TerminalRequest::Release(_, responder) => responder.respond_with_internal_error(message),
    };
    if let Err(error) = result {
        log::error!("failed to refuse a terminal request: {error:?}");
    }
}

fn cancel_permission(responder: Responder<acp::RequestPermissionResponse>) {
    responder
        .respond(acp::RequestPermissionResponse::new(
            acp::RequestPermissionOutcome::Cancelled,
        ))
        .ok();
}

fn cancel_elicitation(responder: Responder<acp::CreateElicitationResponse>) {
    responder
        .respond(acp::CreateElicitationResponse::new(
            acp::ElicitationAction::Cancel,
        ))
        .ok();
}

/// Zed's checks: a URL must be web address with a host, and the mode one ACP defines.
fn validate_elicitation(
    request: &acp::CreateElicitationRequest,
) -> std::result::Result<(), String> {
    match &request.mode {
        acp::ElicitationMode::Url(mode) => {
            let url = url::Url::parse(&mode.url)
                .map_err(|error| format!("invalid elicitation URL: {error}"))?;
            if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
                return Err("elicitation URL must use HTTP or HTTPS and include a host".into());
            }
            Ok(())
        }
        acp::ElicitationMode::Form(_) => Ok(()),
        _ => Err("unsupported elicitation mode".into()),
    }
}

/// The agent's message when it asks for a login, unless it's only ACP's stock wording, as
/// Zed decides.
fn auth_description(error: &agent_client_protocol::Error) -> Option<SharedString> {
    let message = error.message.trim();
    (!message.is_empty() && message != acp::ErrorCode::AuthRequired.to_string())
        .then(|| SharedString::from(message.to_string()))
}

/// The login ACP's `auth/status` or `auth/status_update` reports, as agentZ keeps it: the
/// active account (or the only one) gives the email that tells one login from another.
fn auth_status(state: acp::AuthState, accounts: Vec<acp::AuthAccount>) -> Option<AuthStatus> {
    let kind = match state {
        acp::AuthState::Authenticated => "account",
        acp::AuthState::NotRequired => "not_required",
        acp::AuthState::Unauthenticated => "none",
        // Says nothing of the login, which the agent's own status check then tells.
        _ => return None,
    };
    let account = accounts
        .iter()
        .find(|account| account.active == Some(true))
        .or(accounts.first())
        .filter(|_| kind == "account");
    Some(AuthStatus {
        kind: kind.to_string(),
        label: account.map(|account| account.label.clone()),
        account: account.map(|account| agentz_protocol::thread::AuthAccount {
            email: account.email.clone(),
            plan: None,
            organization: account.organization.clone(),
        }),
        detail: account.and_then(|account| account.description.clone()),
    })
}

/// The notification's v2 `state_update`, with the session it came in, if it's one. The
/// translation passes it on as the agent sent it ([`crate::acp_v2`]); v1 has none.
fn agent_state_update(
    notification: &agent_client_protocol::UntypedMessage,
) -> Option<(String, AgentState, Option<Vec<Value>>)> {
    if notification.method != "session/update" {
        return None;
    }
    let update = notification.params.get("update")?;
    if update.get("sessionUpdate")?.as_str()? != "state_update" {
        return None;
    }
    let session = notification.params.get("sessionId")?.as_str()?.to_string();
    // A state v1 can't name yet goes unread.
    let state = serde_json::from_value(update.get("state")?.clone()).ok()?;
    let background = update.get("background").and_then(Value::as_array).cloned();
    Some((session, state, background))
}

/// The session whose history replay is over, from v2's `replay_complete`, which the
/// translation passes on as the agent sent it ([`crate::acp_v2`]); v1 has none.
fn replay_complete(notification: &agent_client_protocol::UntypedMessage) -> Option<String> {
    if notification.method != "session/update" {
        return None;
    }
    let update = notification.params.get("update")?;
    if update.get("sessionUpdate")?.as_str()? != "replay_complete" {
        return None;
    }
    Some(notification.params.get("sessionId")?.as_str()?.to_string())
}

/// The id of the card in the thread for the agent's own subagent running in `session`.
fn subagent_card_id(session: &str) -> acp::ToolCallId {
    acp::ToolCallId::new(format!("subagent:{session}"))
}

/// The text of a message the agent sent one of its subagents.
fn message_text(content: impl IntoIterator<Item = acp::ContentBlock>) -> String {
    content
        .into_iter()
        .filter_map(|block| match block {
            acp::ContentBlock::Text(text) => Some(text.text),
            _ => None,
        })
        .collect()
}

/// Web links in a line the agent printed, except local callback addresses, which only the
/// agent itself can use.
fn login_links(line: &str) -> Vec<String> {
    let mut links = Vec::new();
    let mut rest = line;
    while let Some(start) = rest.find("http") {
        let candidate = &rest[start..];
        let end = candidate
            .find(|character: char| {
                character.is_whitespace()
                    || character.is_control()
                    || matches!(character, '"' | '\'' | '<' | '>' | '`')
            })
            .unwrap_or(candidate.len());
        let link = candidate[..end].trim_end_matches(['.', ',', ';', ':', ')', ']', '}']);
        rest = &candidate[end.max(4)..];
        let Ok(url) = url::Url::parse(link) else {
            continue;
        };
        let is_local = match url.host() {
            Some(url::Host::Domain(domain)) => domain == "localhost",
            Some(url::Host::Ipv4(address)) => address.is_loopback(),
            Some(url::Host::Ipv6(address)) => address.is_loopback(),
            None => true,
        };
        if matches!(url.scheme(), "http" | "https") && !is_local {
            links.push(link.to_string());
        }
    }
    links
}

/// Spawns the agent and wires up and initializes the ACP connection. The agent's process and
/// transport run in `agent_tasks`, and report through `sender`. With `acp_v2`, the agent is
/// asked for ACP v2, and one that refuses it is started again on v1, as Zed's `AcpConnection`
/// does; otherwise it's asked for v1 only.
async fn connect(
    command: AgentCommand,
    cwd: PathBuf,
    sender: MessageSender,
    terminal_host: Option<TerminalHost>,
    mcp_host: Option<McpHost>,
    agent_tasks: &mut JoinSet<()>,
    acp_v2: bool,
) -> Result<Connected> {
    if !acp_v2 {
        return connect_with(
            &command,
            &cwd,
            &sender,
            terminal_host,
            mcp_host,
            agent_tasks,
            Translator::v1(),
            Arc::new(AtomicBool::new(true)),
        )
        .await?
        .context("the agent refused ACP v1");
    }
    let reports_exit = Arc::new(AtomicBool::new(true));
    let asked = connect_with(
        &command,
        &cwd,
        &sender,
        terminal_host.clone(),
        mcp_host.clone(),
        agent_tasks,
        Translator::asking(),
        reports_exit.clone(),
    )
    .await?;
    if let Some(connected) = asked {
        return Ok(connected);
    }
    log::info!(
        "{} refused ACP v2; starting it again on v1",
        command.path.display()
    );
    // The first process isn't the thread's agent: its end isn't the agent's.
    reports_exit.store(false, Ordering::SeqCst);
    agent_tasks.abort_all();
    while agent_tasks.join_next().await.is_some() {}
    connect_with(
        &command,
        &cwd,
        &sender,
        terminal_host,
        mcp_host,
        agent_tasks,
        Translator::v1(),
        Arc::new(AtomicBool::new(true)),
    )
    .await?
    .context("the agent refused ACP v1")
}

/// [`connect`] with one process, or `None` when the agent refused v2 with `-32022` or gave a
/// v2 reply that couldn't be read.
#[allow(clippy::too_many_arguments)]
async fn connect_with(
    command: &AgentCommand,
    cwd: &Path,
    sender: &MessageSender,
    terminal_host: Option<TerminalHost>,
    mcp_host: Option<McpHost>,
    agent_tasks: &mut JoinSet<()>,
    translator: Translator,
    reports_exit: Arc<AtomicBool>,
) -> Result<Option<Connected>> {
    // Stopped by `ProcessGuard` rather than on drop, so a handed-off agent can outlive this
    // process. In a group of its own, so what it starts stops with it.
    let mut process_command = tokio::process::Command::new(&command.path);
    for variable in &command.env_remove {
        process_command.env_remove(variable);
    }
    let mut child = process_command
        .args(&command.args)
        .envs(&command.env)
        .current_dir(cwd)
        .process_group(0)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| format!("starting {}", command.path.display()))?;
    let process = AgentProcess {
        pid: child.id().context("the agent exited at once")?,
        armed: Arc::new(AtomicBool::new(true)),
    };
    let guard = ProcessGuard(process.clone());
    let stdin = child.stdin.take().context("agent has no stdin")?;
    let stdout = child.stdout.take().context("agent has no stdout")?;
    let stderr = child.stderr.take().context("agent has no stderr")?;
    agent_tasks.spawn({
        let sender = sender.clone();
        async move {
            let message = match child.wait().await {
                Ok(status) => format!("The agent exited ({status})."),
                Err(error) => format!("The agent stopped: {error}"),
            };
            // Its id may be reused now.
            guard.0.armed.store(false, Ordering::SeqCst);
            if reports_exit.load(Ordering::SeqCst) {
                sender.send(MessageKind::Exited(message)).ok();
            }
        }
    });

    let (incoming, incoming_lines) = mpsc::unbounded();
    let (outgoing_lines, outgoing) = mpsc::unbounded();
    let runtime = tokio::runtime::Handle::current();
    let mut wire = Wire::new(
        &runtime,
        stdin.into_owned_fd()?,
        stdout.into_owned_fd()?,
        stderr.into_owned_fd()?,
        (Vec::new(), Vec::new()),
        incoming,
        outgoing,
        stderr_reporter(sender.clone()),
        None,
        translator,
    )?;
    wire.resume(&runtime);

    let supports_terminals = terminal_host.is_some();
    let transport = transport(outgoing_lines, incoming_lines);
    let (connection_future, connection) =
        client_connection(transport, sender.clone(), terminal_host, mcp_host);
    agent_tasks.spawn(connection_future);
    let connection = connection
        .await
        .map_err(|_| anyhow!("the agent closed the connection before it was ready"))?;

    let version = env!("CARGO_PKG_VERSION");
    let initialize = connection
        .send_request(
            acp::InitializeRequest::new(ProtocolVersion::V1)
                .client_capabilities(client_capabilities(supports_terminals))
                .client_info(acp::Implementation::new("agentZ", version)),
        )
        .block_task();
    let initialize_response = match initialize.await {
        Ok(response) => response,
        Err(error) if refuses_v2(&error) || is_invalid_v2_initialize(&error) => return Ok(None),
        Err(error) => {
            return Err(anyhow!(error_message(&error))).context("initializing the agent");
        }
    };
    anyhow::ensure!(
        initialize_response.protocol_version >= ProtocolVersion::V1,
        "the agent speaks an unsupported ACP version"
    );
    let auth_status = if initialize_response.agent_capabilities.auth.status.is_some() {
        query_auth_status(&connection, sender, agent_tasks).await
    } else {
        None
    };
    Ok(Some(Connected {
        connection,
        capabilities: initialize_response.agent_capabilities,
        auth_status,
        auth_methods: initialize_response.auth_methods,
        agent_info: initialize_response.agent_info,
        wire,
        process,
    }))
}

/// Asks an agent that advertises it for its login (`auth/status`), as Zed does before opening
/// a session. If it doesn't answer within [`AUTH_STATUS_TIMEOUT`], the session opens without
/// waiting and the response is still delivered once it arrives (unless superseded by a
/// notification or login transition).
async fn query_auth_status(
    connection: &ConnectionTo<Agent>,
    sender: &MessageSender,
    agent_tasks: &mut JoinSet<()>,
) -> Option<AuthStatus> {
    let mut request = Box::pin(
        connection
            .send_request(acp::AuthStatusRequest::new())
            .block_task(),
    );
    match tokio::time::timeout(AUTH_STATUS_TIMEOUT, &mut request).await {
        Ok(Ok(response)) => auth_status(response.state, response.accounts),
        Ok(Err(error)) => {
            log::warn!("auth/status failed: {}", error_message(&error));
            None
        }
        Err(_) => {
            log::info!(
                "auth/status took longer than {AUTH_STATUS_TIMEOUT:?}; waiting in background"
            );
            let sender = sender.clone();
            agent_tasks.spawn(async move {
                match request.await {
                    Ok(response) => {
                        if let Some(status) = auth_status(response.state, response.accounts) {
                            sender.send(MessageKind::AuthStatusQuery(status)).ok();
                        }
                    }
                    Err(error) => log::warn!("auth/status failed: {}", error_message(&error)),
                }
            });
            None
        }
    }
}

/// Whether the agent refused ACP v2 and takes v1 (Zed's `v1_only_mismatch`).
fn refuses_v2(error: &agent_client_protocol::Error) -> bool {
    if i32::from(error.code) != crate::acp_v2::UNSUPPORTED_VERSION {
        return false;
    }
    let Some(data) = error.data.as_ref() else {
        return false;
    };
    let Some(supported) = data.get("supported").and_then(Value::as_array) else {
        return false;
    };
    data.get("requested").and_then(Value::as_u64) == Some(2)
        && supported
            .iter()
            .all(|value| value.as_u64().is_some_and(|version| version > 0))
        && supported.iter().any(|value| value.as_u64() == Some(1))
        && !supported.iter().any(|value| value.as_u64() == Some(2))
}

/// Whether the agent's reply to a v2 `initialize` couldn't be read as v2, so it's started again
/// on v1 ([`crate::acp_v2::INVALID_V2_INITIALIZE`]).
fn is_invalid_v2_initialize(error: &agent_client_protocol::Error) -> bool {
    error
        .data
        .as_ref()
        .and_then(|data| data.get(crate::acp_v2::INVALID_V2_INITIALIZE))
        .is_some()
}

/// What agentZ supports, as Zed's `client_capabilities_for_agent` says it.
fn client_capabilities(supports_terminals: bool) -> acp::ClientCapabilities {
    acp::ClientCapabilities::new()
        .terminal(supports_terminals)
        // The server runs terminal logins itself (`TerminalKey::Login`). Agents offer them
        // only to clients that say so: Claude Agent offers no login at all otherwise. The
        // `_meta` flag below is the older form, as Zed sends it. `gateway` asks for the
        // methods that log in through an LLM gateway (Claude Agent, Codex), which take a
        // base URL and headers in `authenticate`'s `_meta`.
        .auth(
            acp::AuthCapabilities::new()
                .terminal(true)
                .meta(acp::Meta::from_iter([("gateway".to_string(), true.into())])),
        )
        // Notices and compaction updates, which Zed shows behind its ACP beta setting.
        .session(
            acp::ClientSessionCapabilities::new()
                .config_options(
                    acp::SessionConfigOptionsCapabilities::new()
                        .boolean(acp::BooleanConfigOptionCapabilities::new()),
                )
                .notices(acp::NoticeCapabilities::new())
                .compaction(acp::CompactionCapabilities::new()),
        )
        .elicitation(
            acp::ElicitationCapabilities::new()
                .form(acp::ElicitationFormCapabilities::new())
                .url(acp::ElicitationUrlCapabilities::new()),
        )
        // ACP's subagent sessions: an agent runs each of its subagents in a session of its own.
        .subagents(acp::SubagentCapabilities::new())
        // Plans by id (`plan_update` and `plan_removed`), as Zed takes them.
        .plan(acp::PlanCapabilities::new())
        .meta(acp::Meta::from_iter([(
            "terminal-auth".to_string(),
            true.into(),
        )]))
}

type Transport = agent_client_protocol::Lines<
    futures::sink::SinkMapErr<mpsc::UnboundedSender<String>, fn(mpsc::SendError) -> std::io::Error>,
    mpsc::UnboundedReceiver<std::io::Result<String>>,
>;

/// Lines over the channels the wire passes them through.
fn transport(
    outgoing: mpsc::UnboundedSender<String>,
    incoming: mpsc::UnboundedReceiver<std::io::Result<String>>,
) -> Transport {
    let to_io_error: fn(mpsc::SendError) -> std::io::Error = std::io::Error::other;
    agent_client_protocol::Lines::new(outgoing.sink_map_err(to_io_error), incoming)
}

/// The client side of an ACP connection on `transport`. Run the future for as long as the
/// connection lasts; the connection itself arrives once it's set up.
fn client_connection(
    transport: Transport,
    sender: MessageSender,
    terminal_host: Option<TerminalHost>,
    mcp_host: Option<McpHost>,
) -> (
    BoxFuture<'static, ()>,
    oneshot::Receiver<ConnectionTo<Agent>>,
) {
    let (connection_sender, connection_receiver) = oneshot::channel();
    let host = move |request: TerminalRequest| match &terminal_host {
        Some(host) => host(request),
        None => refuse_terminal_request(request),
    };
    let host = Arc::new(host);
    let notification_sender = sender.clone();
    let elicitation_sender = sender.clone();
    let completion_sender = sender.clone();
    let auth_status_sender = sender.clone();
    let state_sender = sender.clone();
    let permission_sender = sender;
    let (create_host, output_host, wait_host, kill_host, release_host) = (
        host.clone(),
        host.clone(),
        host.clone(),
        host.clone(),
        host.clone(),
    );
    let connection_future = Client
        .v1()
        .name("agentZ")
        // Before the typed updates, which can't read these and would drop them.
        .on_receive_notification(
            async move |notification: agent_client_protocol::UntypedMessage, connection| {
                if let Some(session) = replay_complete(&notification) {
                    state_sender
                        .send(MessageKind::ReplayComplete { session })
                        .ok();
                    return Ok(agent_client_protocol::Handled::Yes);
                }
                if let Some((session, state, background)) = agent_state_update(&notification) {
                    state_sender
                        .send(MessageKind::AgentState {
                            session,
                            state,
                            background,
                        })
                        .ok();
                    return Ok(agent_client_protocol::Handled::Yes);
                }
                if notification.method == PROMPT_TAKEN_NOTIFICATION {
                    if let Some(session) =
                        notification.params.get("sessionId").and_then(Value::as_str)
                    {
                        state_sender
                            .send(MessageKind::SteeredTaken {
                                session: session.to_string(),
                            })
                            .ok();
                    }
                    return Ok(agent_client_protocol::Handled::Yes);
                }
                Ok(agent_client_protocol::Handled::No {
                    message: (notification, connection),
                    retry: false,
                })
            },
            agent_client_protocol::on_receive_notification!(),
        )
        .on_receive_notification(
            async move |notification: acp::SessionNotification, _connection| {
                let message = match &*notification.session_id.0 {
                    PAUSE_MARKER_SESSION => MessageKind::PauseMarker,
                    ANSWER_MARKER_SESSION => MessageKind::AnswerMarker,
                    _ => MessageKind::Incoming(Incoming::Notification(notification)),
                };
                notification_sender.send(message).ok();
                Ok(())
            },
            agent_client_protocol::on_receive_notification!(),
        )
        .on_receive_notification(
            async move |notification: acp::CompleteElicitationNotification, _connection| {
                completion_sender
                    .send(MessageKind::ElicitationCompleted(
                        notification.elicitation_id,
                    ))
                    .ok();
                Ok(())
            },
            agent_client_protocol::on_receive_notification!(),
        )
        .on_receive_notification(
            async move |notification: acp::AuthStatusUpdateNotification, _connection| {
                if let Some(status) = auth_status(notification.state, notification.accounts) {
                    auth_status_sender
                        .send(MessageKind::AuthStatus(status))
                        .ok();
                }
                Ok(())
            },
            agent_client_protocol::on_receive_notification!(),
        )
        // Extension notifications no handler above takes, which ACP lets a client ignore.
        .on_receive_notification(
            async move |_notification: agent_client_protocol::UntypedMessage, _connection| Ok(()),
            agent_client_protocol::on_receive_notification!(),
        )
        .on_receive_request(
            async move |request: acp::CreateElicitationRequest,
                        responder: Responder<acp::CreateElicitationResponse>,
                        _connection| {
                if let Err(message) = elicitation_sender.send(MessageKind::Incoming(
                    Incoming::Elicitation(request, responder),
                )) && let MessageKind::Incoming(Incoming::Elicitation(_, responder)) = *message
                {
                    cancel_elicitation(responder);
                }
                Ok(())
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |request: acp::RequestPermissionRequest,
                        responder: Responder<acp::RequestPermissionResponse>,
                        _connection| {
                if let Err(message) = permission_sender.send(MessageKind::Incoming(
                    Incoming::Permission(request, responder),
                )) && let MessageKind::Incoming(Incoming::Permission(_, responder)) = *message
                {
                    responder.respond(acp::RequestPermissionResponse::new(
                        acp::RequestPermissionOutcome::Cancelled,
                    ))?;
                }
                Ok(())
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |request: acp::CreateTerminalRequest, responder, _connection| {
                create_host(TerminalRequest::Create(request, responder));
                Ok(())
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |request: acp::TerminalOutputRequest, responder, _connection| {
                output_host(TerminalRequest::Output(request, responder));
                Ok(())
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |request: acp::WaitForTerminalExitRequest, responder, _connection| {
                wait_host(TerminalRequest::WaitForExit(request, responder));
                Ok(())
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |request: acp::KillTerminalRequest, responder, _connection| {
                kill_host(TerminalRequest::Kill(request, responder));
                Ok(())
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |request: acp::ReleaseTerminalRequest, responder, _connection| {
                release_host(TerminalRequest::Release(request, responder));
                Ok(())
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |request: acp::MessageMcpRequest,
                        responder: Responder<acp::MessageMcpResponse>,
                        _connection| {
                match &mcp_host {
                    Some(host) => host(request, responder),
                    None => responder.respond_with_error(agent_client_protocol::Error::new(
                        agent_client_protocol::mcp_server::MCP_SERVER_UNAVAILABLE,
                        "agentZ declared no MCP servers on this connection",
                    ))?,
                }
                Ok(())
            },
            agent_client_protocol::on_receive_request!(),
        )
        .connect_with(
            transport,
            move |connection: ConnectionTo<Agent>| async move {
                connection_sender.send(connection).ok();
                // Keep the connection open until the transport closes.
                futures::future::pending::<Result<(), agent_client_protocol::Error>>().await
            },
        );
    let connection_future = async move {
        if let Err(error) = connection_future.await {
            log::error!("ACP connection error: {error:?}");
        }
    }
    .boxed();
    (connection_future, connection_receiver)
}

/// Keeps the agent's last stderr lines for errors, and logs them.
fn stderr_reporter(sender: MessageSender) -> Arc<dyn Fn(String) + Send + Sync> {
    Arc::new(move |line: String| {
        let line = without_terminal_escapes(&line);
        log::warn!("agent stderr: {line}");
        sender.send(MessageKind::Stderr(line)).ok();
    })
}

/// Agents color their stderr for a terminal even through a pipe (OpenCode's errors start with
/// a red bold "Error:"), and the codes would show as text in an error.
fn without_terminal_escapes(line: &str) -> String {
    let mut plain = String::with_capacity(line.len());
    let mut characters = line.chars().peekable();
    while let Some(character) = characters.next() {
        if character != '\x1b' {
            plain.push(character);
            continue;
        }
        match characters.next() {
            // A control sequence, such as a color: parameters up to a final byte.
            Some('[') => {
                for character in characters.by_ref() {
                    if ('\x40'..='\x7e').contains(&character) {
                        break;
                    }
                }
            }
            // An operating system command, such as a hyperlink: up to BEL or ESC \.
            Some(']') => {
                while let Some(character) = characters.next() {
                    if character == '\x07' {
                        break;
                    }
                    if character == '\x1b' && characters.peek() == Some(&'\\') {
                        characters.next();
                        break;
                    }
                }
            }
            // Character set selections and the like: intermediates, then a final byte.
            Some(character) if ('\x20'..='\x2f').contains(&character) => {
                for character in characters.by_ref() {
                    if !('\x20'..='\x2f').contains(&character) {
                        break;
                    }
                }
            }
            _ => {}
        }
    }
    plain
}

/// The answer to a prompt, as the SDK would have parsed it.
fn prompt_answer(
    answer: Value,
) -> std::result::Result<acp::PromptResponse, agent_client_protocol::Error> {
    if let Some(error) = answer.get("error") {
        return Err(
            serde_json::from_value(error.clone()).unwrap_or_else(|error| {
                agent_client_protocol::Error::internal_error().data(error.to_string())
            }),
        );
    }
    serde_json::from_value(answer.get("result").cloned().unwrap_or(Value::Null))
        .map_err(|error| agent_client_protocol::Error::internal_error().data(error.to_string()))
}

fn lock_slot(slot: &Mutex<PauseSlot>) -> std::sync::MutexGuard<'_, PauseSlot> {
    slot.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

struct Connected {
    connection: ConnectionTo<Agent>,
    capabilities: acp::AgentCapabilities,
    /// What the agent answered `auth/status` with, before its session opens.
    auth_status: Option<AuthStatus>,
    auth_methods: Vec<acp::AuthMethod>,
    agent_info: Option<acp::Implementation>,
    wire: Wire,
    process: AgentProcess,
}

struct SessionSetup {
    session_id: acp::SessionId,
    config_options: Vec<acp::SessionConfigOption>,
    modes: Option<acp::SessionModeState>,
    restore: SessionRestore,
}

/// Opens the thread's session: loads or resumes
/// `previous_session` when the agent supports it (in that order, like Zed), or else forks
/// `fork_source` when the agent can, otherwise starts a new one.
async fn open_session(
    connection: ConnectionTo<Agent>,
    capabilities: acp::AgentCapabilities,
    cwd: PathBuf,
    previous_session: Option<acp::SessionId>,
    fork_source: Option<acp::SessionId>,
    mcp_servers: Vec<acp::McpServer>,
) -> std::result::Result<SessionSetup, agent_client_protocol::Error> {
    let mcp_servers = servers_the_agent_takes(&capabilities.mcp_capabilities, mcp_servers);
    open_session_with(
        connection,
        capabilities,
        cwd,
        previous_session,
        fork_source,
        mcp_servers,
    )
    .await
}

/// Every agent takes stdio servers; HTTP and SSE ones only go to agents that announce them, as
/// ACP asks. So do servers on the ACP connection itself, each in place of the stdio server of
/// its name (the `mcp-bridge` to the same tools), which goes to the agents that don't take them.
fn servers_the_agent_takes(
    capabilities: &acp::McpCapabilities,
    mcp_servers: Vec<acp::McpServer>,
) -> Vec<acp::McpServer> {
    let over_acp: HashSet<String> = mcp_servers
        .iter()
        .filter_map(|server| match server {
            acp::McpServer::Acp(server) if capabilities.acp => Some(server.name.clone()),
            _ => None,
        })
        .collect();
    mcp_servers
        .into_iter()
        .filter(|server| match server {
            acp::McpServer::Http(_) => capabilities.http,
            acp::McpServer::Sse(_) => capabilities.sse,
            acp::McpServer::Acp(_) => capabilities.acp,
            acp::McpServer::Stdio(server) => !over_acp.contains(&server.name),
            _ => true,
        })
        .collect()
}

async fn open_session_with(
    connection: ConnectionTo<Agent>,
    capabilities: acp::AgentCapabilities,
    cwd: PathBuf,
    previous_session: Option<acp::SessionId>,
    fork_source: Option<acp::SessionId>,
    mcp_servers: Vec<acp::McpServer>,
) -> std::result::Result<SessionSetup, agent_client_protocol::Error> {
    let had_previous_session = previous_session.is_some();
    if let Some(session_id) = previous_session {
        if capabilities.load_session {
            let loading = connection
                .send_request(
                    acp::LoadSessionRequest::new(session_id.clone(), cwd.clone())
                        .mcp_servers(mcp_servers.clone()),
                )
                .block_task();
            match loading.await {
                Ok(response) => {
                    return Ok(SessionSetup {
                        session_id,
                        config_options: response.config_options.unwrap_or_default(),
                        modes: response.modes,
                        restore: SessionRestore::Loaded,
                    });
                }
                Err(error) if is_auth_required(&error) => return Err(error),
                Err(error) => {
                    log::warn!(
                        "couldn't load session {session_id}: {}",
                        error_message(&error)
                    )
                }
            }
        } else if capabilities.session_capabilities.resume.is_some() {
            let resuming = connection
                .send_request(
                    acp::ResumeSessionRequest::new(session_id.clone(), cwd.clone())
                        .mcp_servers(mcp_servers.clone()),
                )
                .block_task();
            match resuming.await {
                Ok(response) => {
                    return Ok(SessionSetup {
                        session_id,
                        config_options: response.config_options.unwrap_or_default(),
                        modes: response.modes,
                        restore: SessionRestore::ResumedWithoutHistory,
                    });
                }
                Err(error) if is_auth_required(&error) => return Err(error),
                Err(error) => {
                    log::warn!(
                        "couldn't resume session {session_id}: {}",
                        error_message(&error)
                    )
                }
            }
        }
    } else if let Some(source) = fork_source
        && capabilities.session_capabilities.fork.is_some()
    {
        match connection
            .send_request(
                acp::ForkSessionRequest::new(source.clone(), cwd.clone())
                    .mcp_servers(mcp_servers.clone()),
            )
            .block_task()
            .await
        {
            // Going on in the source's own session would mix the two threads' conversations.
            Ok(response) if response.session_id != source => {
                return Ok(SessionSetup {
                    session_id: response.session_id,
                    config_options: response.config_options.unwrap_or_default(),
                    modes: response.modes,
                    restore: SessionRestore::Forked,
                });
            }
            Ok(_) => log::warn!("forking session {source} gave back the same session"),
            Err(error) if is_auth_required(&error) => return Err(error),
            Err(error) => {
                log::warn!("couldn't fork session {source}: {}", error_message(&error))
            }
        }
    }

    let new_session = connection
        .send_request(acp::NewSessionRequest::new(cwd).mcp_servers(mcp_servers))
        .block_task()
        .await?;
    Ok(SessionSetup {
        session_id: new_session.session_id,
        config_options: new_session.config_options.unwrap_or_default(),
        modes: new_session.modes,
        restore: if had_previous_session {
            SessionRestore::Unavailable
        } else {
            SessionRestore::New
        },
    })
}

/// `agy acp`'s name in `initialize`.
const ANTIGRAVITY_AGENT_NAME: &str = "antigravity-acp";
/// The mode Antigravity's CLI has and `agy acp` (1.5) refuses. agentZ offers it there itself
/// ([`AgentThread::synthesizes_yolo`]), as t3code does.
const YOLO_MODE: &str = "yolo";
/// The mode `agy acp` is in while agentZ's YOLO answers its requests: it asks before acting,
/// and can be switched from without a new session.
const ANTIGRAVITY_ASKING_MODE: &str = "default";
/// Antigravity's own questions come as permission requests with tool call ids like this,
/// and their choices are answers, not approvals (t3code's `isAntigravityUserInputRequest`).
const ANTIGRAVITY_QUESTION_PREFIX: &str = "interaction_";
/// `agy acp` 1.5.0 steers a running turn with the next prompt; 1.4 queues it.
const ANTIGRAVITY_PROMPT_STEERING_RELEASE: [u64; 3] = [1, 5, 0];

fn is_antigravity(agent_info: Option<&acp::Implementation>) -> bool {
    agent_info.is_some_and(|info| info.name == ANTIGRAVITY_AGENT_NAME)
}

/// The version `agy acp` reports, as `1.5.2`, `v1.5.2` or `agy_acp_server_1.5.2` (t3code's
/// `parseAntigravityVersion`).
fn antigravity_version(version: &str) -> Option<[u64; 3]> {
    fn number(digits: &str) -> Option<u64> {
        if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        digits.parse().ok()
    }
    let version = version.trim();
    let version = version
        .strip_prefix("agy_acp_server_")
        .or_else(|| version.strip_prefix('v'))
        .unwrap_or(version);
    let mut parts = version.splitn(3, '.');
    let major = number(parts.next()?)?;
    let minor = number(parts.next()?)?;
    let rest = parts.next()?;
    let end = rest
        .find(|character: char| !character.is_ascii_digit())
        .unwrap_or(rest.len());
    let patch = number(&rest[..end])?;
    Some([major, minor, patch])
}

/// Whether the agent is `agy acp` that steers a running turn with the next prompt, on ACP v1.
fn antigravity_steers_with_prompt(agent_info: Option<&acp::Implementation>) -> bool {
    agent_info
        .filter(|info| info.name == ANTIGRAVITY_AGENT_NAME)
        .and_then(|info| antigravity_version(&info.version))
        .is_some_and(|version| version >= ANTIGRAVITY_PROMPT_STEERING_RELEASE)
}

/// Whether the option is the agent's mode selector.
fn is_mode_option(option: &acp::SessionConfigOption) -> bool {
    option.category == Some(acp::SessionConfigOptionCategory::Mode) || &*option.id.0 == "mode"
}

/// Whether the agent offers YOLO itself, as a mode or in its mode selector.
fn offers_yolo(
    modes: Option<&acp::SessionModeState>,
    config_options: &[acp::SessionConfigOption],
) -> bool {
    let yolo = acp::SessionConfigValueId::new(YOLO_MODE);
    modes.is_some_and(|modes| {
        modes
            .available_modes
            .iter()
            .any(|mode| &*mode.id.0 == YOLO_MODE)
    }) || config_options.iter().filter(|option| is_mode_option(option)).any(|option| {
        matches!(&option.kind, acp::SessionConfigKind::Select(select) if select_offers(select, &yolo))
    })
}

/// The mode the agent's mode selector has chosen.
fn chosen_mode(config_options: &[acp::SessionConfigOption]) -> Option<String> {
    config_options.iter().find_map(|option| match &option.kind {
        acp::SessionConfigKind::Select(select) if is_mode_option(option) => {
            Some(select.current_value.0.to_string())
        }
        _ => None,
    })
}

/// The option agentZ's YOLO answers a permission request with: allowed this once, since
/// "always" can leave a rule with the agent that outlasts YOLO.
fn yolo_approval(options: &[acp::PermissionOption]) -> Option<acp::PermissionOptionId> {
    [
        acp::PermissionOptionKind::AllowOnce,
        acp::PermissionOptionKind::AllowAlways,
    ]
    .into_iter()
    .find_map(|kind| {
        options
            .iter()
            .find(|option| option.kind == kind)
            .map(|option| option.option_id.clone())
    })
}

fn is_auth_required(error: &agent_client_protocol::Error) -> bool {
    error.code == acp::ErrorCode::AuthRequired
}

/// Pages of `session/list` read at most, in case an agent keeps handing out new cursors.
const MAX_SESSION_LIST_PAGES: usize = 100;

/// How long listing an agent's sessions may take, starting the agent included.
const LIST_SESSIONS_TIMEOUT: Duration = Duration::from_secs(60);
const AGENT_INFO_TIMEOUT: Duration = Duration::from_secs(30);
const STDERR_DRAIN: Duration = Duration::from_millis(200);

/// What an agent says about the sessions it keeps, from ACP's `session/list`.
#[derive(Debug)]
pub enum SessionListing {
    Listed(Vec<acp::SessionInfo>),
    /// The agent doesn't advertise `sessionCapabilities.list`.
    Unsupported,
    /// The agent wants a login first.
    LoggedOut,
}

/// Starts the agent only to initialize it, for what it says it is (ACP's `agentInfo`), and
/// stops it. An agent that doesn't start fails with the last lines it printed.
pub async fn agent_info(
    command: AgentCommand,
    acp_v2: bool,
) -> Result<Option<acp::Implementation>> {
    let (messages, mut inbox) = mpsc::unbounded();
    let sender = MessageSender {
        sender: messages,
        generation: 0,
    };
    // Stops the agent when dropped.
    let mut agent_tasks = JoinSet::new();
    let connecting = connect(
        command,
        std::env::temp_dir(),
        sender,
        None,
        None,
        &mut agent_tasks,
        acp_v2,
    );
    let deadline = tokio::time::sleep(AGENT_INFO_TIMEOUT);
    tokio::pin!(connecting, deadline);
    let mut stderr = VecDeque::new();
    let mut failure = None;
    loop {
        tokio::select! {
            connected = &mut connecting, if failure.is_none() => match connected {
                Ok(connected) => return Ok(connected.agent_info),
                Err(error) => {
                    failure = Some(error);
                    deadline.as_mut().reset(tokio::time::Instant::now() + STDERR_DRAIN);
                }
            },
            Some(message) = inbox.next() => match message.kind {
                MessageKind::Stderr(line) => {
                    if stderr.len() == STDERR_LINES_KEPT {
                        stderr.pop_front();
                    }
                    stderr.push_back(line);
                }
                // An agent that exits before it reads `initialize` leaves the request
                // unanswered. What it printed last may still be on its way.
                MessageKind::Exited(exited) if failure.is_none() => {
                    failure = Some(anyhow!(exited));
                    deadline.as_mut().reset(tokio::time::Instant::now() + STDERR_DRAIN);
                }
                _ => {}
            },
            () = &mut deadline => break,
        }
    }
    let error = failure.unwrap_or_else(|| anyhow!("the agent didn't answer `initialize` in time"));
    let printed = Vec::from(stderr).join("\n");
    if printed.trim().is_empty() {
        return Err(error);
    }
    Err(anyhow!("{error:#}\n\n{}", printed.trim()))
}

/// The agent's sessions, every page of them, as Zed's thread import collects them. The agent
/// starts only for this, in a scratch directory, and stops afterwards.
pub async fn list_sessions(command: CommandFuture, acp_v2: bool) -> Result<SessionListing> {
    tokio::time::timeout(LIST_SESSIONS_TIMEOUT, async {
        let command = command.await?;
        // Nothing listens: the agent has no session to report on, and a request it sends is
        // turned down.
        let (messages, _) = mpsc::unbounded();
        let sender = MessageSender {
            sender: messages,
            generation: 0,
        };
        // Stops the agent when dropped.
        let mut agent_tasks = JoinSet::new();
        let connected = connect(
            command,
            std::env::temp_dir(),
            sender,
            None,
            None,
            &mut agent_tasks,
            acp_v2,
        )
        .await?;
        if connected.capabilities.session_capabilities.list.is_none() {
            return Ok(SessionListing::Unsupported);
        }
        let mut sessions = Vec::new();
        let mut cursor: Option<String> = None;
        for _ in 0..MAX_SESSION_LIST_PAGES {
            let response = connected
                .connection
                .send_request(acp::ListSessionsRequest::new().cursor(cursor.clone()))
                .block_task()
                .await;
            let response = match response {
                Ok(response) => response,
                Err(error) if is_auth_required(&error) => return Ok(SessionListing::LoggedOut),
                Err(error) => return Err(anyhow!(error_message(&error))),
            };
            sessions.extend(response.sessions);
            match response.next_cursor {
                Some(next) if Some(&next) != cursor.as_ref() => cursor = Some(next),
                _ => break,
            }
        }
        Ok(SessionListing::Listed(sessions))
    })
    .await
    .map_err(|_| anyhow!("the agent didn't list its sessions in time"))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mentions_of_paths_with_spaces_stay_one_link() {
        let path = PathBuf::from("/Users/me/Desktop/Screen Recording 1.mov");
        assert_eq!(
            message_markdown(&[
                MessagePart::Text("look at ".into()),
                MessagePart::File {
                    path,
                    contents: None,
                },
            ]),
            "look at [@Screen Recording 1.mov](file:///Users/me/Desktop/Screen%20Recording%201.mov)"
        );
        assert_eq!(
            mention_link("a b.md", "file:///tmp/a b.md"),
            "[@a b.md](file:///tmp/a%20b.md)"
        );
        assert_eq!(
            mention_link("hello there", "agentz://thread/7"),
            "[@hello there](agentz://thread/7)"
        );
    }

    #[test]
    fn diff_line_counts() {
        let diff = FileDiff {
            path: PathBuf::from("a.rs"),
            old_text: Some("a\nb\nc\nd\n".into()),
            new_text: "a\nB\nB2\nc\nd\n".into(),
            start_line: None,
        };
        assert_eq!(diff.line_counts(), (2, 1));
        assert_eq!(diff.changed_lines(), (vec!["b"], vec!["B", "B2"]));
        assert_eq!(
            diff.hunk(1),
            vec![
                (DiffLineKind::Context, "a"),
                (DiffLineKind::Removed, "b"),
                (DiffLineKind::Added, "B"),
                (DiffLineKind::Added, "B2"),
                (DiffLineKind::Context, "c"),
            ]
        );
        let created = FileDiff {
            path: PathBuf::from("b.rs"),
            old_text: None,
            new_text: "x\ny\n".into(),
            start_line: None,
        };
        assert_eq!(created.line_counts(), (2, 0));
    }

    #[test]
    fn diffs_are_numbered_from_their_locations() {
        let diff = |path: &str, old_text: Option<&str>| FileDiff {
            path: PathBuf::from(path),
            old_text: old_text.map(str::to_string),
            new_text: "x\n".into(),
            start_line: None,
        };
        let mut edit = ToolCall {
            diffs: vec![diff("/a.rs", Some("y\n")), diff("/a.rs", Some("z\n"))],
            ..ToolCall::new(
                acp::ToolCallId::new("edit"),
                "Edit".into(),
                acp::ToolKind::Edit,
                acp::ToolCallStatus::Completed,
            )
        };
        set_locations(
            &mut edit,
            vec![
                acp::ToolCallLocation::new("/a.rs").line(12),
                acp::ToolCallLocation::new("/a.rs").line(40),
            ],
        );
        number_diffs(&mut edit);
        let starts = |tool_call: &ToolCall| -> Vec<Option<u32>> {
            tool_call.diffs.iter().map(|diff| diff.start_line).collect()
        };
        assert_eq!(starts(&edit), [Some(12), Some(40)]);

        // Unpaired, only a created file's lines are known.
        edit.diffs.push(diff("/b.rs", None));
        number_diffs(&mut edit);
        assert_eq!(starts(&edit), [None, None, Some(1)]);
    }

    #[test]
    fn stderr_loses_terminal_escapes() {
        assert_eq!(
            without_terminal_escapes("\x1b[91m\x1b[1mError: \x1b[0mUnexpected error"),
            "Error: Unexpected error"
        );
        assert_eq!(
            without_terminal_escapes(
                "Open \x1b]8;;https://example.com/login\x1b\\the page\x1b]8;;\x07 \x1b(Bnow"
            ),
            "Open the page now"
        );
        assert_eq!(without_terminal_escapes("plain ✓"), "plain ✓");
    }

    /// A thread under test, with its inbox pumped by [`Self::wait_until`].
    struct TestThread {
        thread: AgentThread,
        inbox: ThreadInbox,
        events: Vec<AgentThreadEvent>,
    }

    impl TestThread {
        fn new((thread, inbox): (AgentThread, ThreadInbox)) -> Self {
            Self {
                thread,
                inbox,
                events: Vec::new(),
            }
        }

        fn update(&mut self, change: impl FnOnce(&mut AgentThread)) {
            change(&mut self.thread);
            self.events.extend(self.thread.take_events());
        }

        async fn wait_until(&mut self, done: impl Fn(&AgentThread) -> bool) {
            self.wait_up_to(Duration::from_secs(5), done).await
        }

        /// Lets the thread hear what the agent says for a while.
        async fn handle_messages_for(&mut self, duration: Duration) {
            tokio::time::timeout(duration, async {
                loop {
                    let message = self.inbox.next().await.expect("the inbox closed");
                    self.thread.handle(message);
                    self.events.extend(self.thread.take_events());
                }
            })
            .await
            .ok();
        }

        async fn wait_up_to(&mut self, timeout: Duration, done: impl Fn(&AgentThread) -> bool) {
            let waited = tokio::time::timeout(timeout, async {
                while !done(&self.thread) {
                    let message = self.inbox.next().await.expect("the inbox closed");
                    self.thread.handle(message);
                    self.events.extend(self.thread.take_events());
                }
            })
            .await;
            if waited.is_err() {
                panic!("timed out; status {:?}", self.thread.status());
            }
        }
    }

    fn mock_agent(args: &[String]) -> Option<AgentCommand> {
        let Some(python) = which_python() else {
            eprintln!("skipping: python3 not found");
            return None;
        };
        let script = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("test_support/mock_agent.py");
        let mut command_args = vec![script.to_string_lossy().into_owned()];
        command_args.extend(args.iter().cloned());
        Some(AgentCommand {
            path: python,
            args: command_args,
            env: Default::default(),
            env_remove: Vec::new(),
        })
    }

    fn ready(command: AgentCommand) -> CommandFuture {
        futures::future::ready(Ok(command)).boxed()
    }

    fn start(command: AgentCommand, previous_session: Option<acp::SessionId>) -> TestThread {
        start_asking(command, previous_session, true)
    }

    fn start_asking(
        command: AgentCommand,
        previous_session: Option<acp::SessionId>,
        acp_v2: bool,
    ) -> TestThread {
        TestThread::new(AgentThread::start(
            tokio::runtime::Handle::current(),
            "Mock".into(),
            ready(command),
            std::env::temp_dir(),
            previous_session,
            None,
            None,
            acp_v2,
        ))
    }

    /// Logging in and out from settings, against `test_support/mock_agent.py`.
    #[tokio::test(flavor = "multi_thread")]
    async fn logs_in_and_out_of_a_login_session() {
        let Some(command) = mock_agent(&[]) else {
            return;
        };
        let mut login = TestThread::new(AgentThread::start_for_login_session(
            tokio::runtime::Handle::current(),
            "Mock".into(),
            ready(command),
            true,
        ));

        login
            .wait_until(|login| login.status() == &ConnectionStatus::Ready)
            .await;
        assert!(login.thread.supports_logout());
        // The terminal, browser and gateway logins are offered because the client says it
        // takes them.
        let methods: Vec<&str> = login
            .thread
            .auth_methods()
            .iter()
            .map(|method| &*method.id().0)
            .collect();
        assert_eq!(
            methods,
            [
                "mock-login",
                "mock-terminal-login",
                "mock-browser-login",
                "mock-api-key",
                "mock-gateway"
            ]
        );
        assert_eq!(
            login.thread.logged_in(),
            Some(true),
            "the mock opens sessions freely"
        );
        assert_eq!(login.thread.config_options().len(), 4);
        login
            .wait_until(|login| login.auth_status().is_some())
            .await;
        let status = login.thread.auth_status().expect("a status");
        assert!(status.is_logged_in());
        assert_eq!(
            status
                .account
                .as_ref()
                .and_then(|account| account.email.as_deref()),
            Some("mock@example.com")
        );

        login.update(|login| login.authenticate(acp::AuthMethodId::new("mock-login"), None));
        login
            .wait_until(|login| {
                login.login_notice().is_some() && login.status() == &ConnectionStatus::Ready
            })
            .await;
        assert_eq!(
            login.thread.login_notice().map(|n| n.as_ref()),
            Some("Logged in.")
        );
        assert_eq!(login.thread.logged_in(), Some(true));
        assert!(
            login
                .events
                .iter()
                .any(|event| matches!(event, AgentThreadEvent::LoggedIn(_)))
        );

        login.update(|login| login.logout());
        login
            .wait_until(|login| {
                login.login_notice().map(|n| n.as_ref()) == Some("Logged out.")
                    && login
                        .auth_status()
                        .is_some_and(|status| !status.is_logged_in())
            })
            .await;
        assert_eq!(login.thread.logged_in(), Some(false));

        login.update(|login| login.check_login());
        login
            .wait_until(|login| login.status() == &ConnectionStatus::AuthRequired)
            .await;
        assert_eq!(login.thread.logged_in(), Some(false));
        login.update(|login| login.authenticate(acp::AuthMethodId::new("mock-login"), None));
        login
            .wait_until(|login| login.logged_in() == Some(true))
            .await;
    }

    /// An agent whose sessions open while it's logged out (like Claude Agent) reports
    /// `unauthenticated` via `auth/status`; opening the empty session must not overwrite that to
    /// logged in.
    #[tokio::test(flavor = "multi_thread")]
    async fn opens_logged_out_session_without_claiming_logged_in() {
        let Some(mut command) = mock_agent(&[]) else {
            return;
        };
        let dir = tempfile::tempdir().expect("temp dir");
        let login_file = dir.path().join("login");
        command.env.insert(
            "MOCK_LOGIN_FILE".into(),
            login_file.to_string_lossy().into_owned(),
        );
        command
            .env
            .insert("MOCK_OPENS_LOGGED_OUT".into(), "1".into());
        let mut login = TestThread::new(AgentThread::start_for_login_session(
            tokio::runtime::Handle::current(),
            "Mock".into(),
            ready(command),
            true,
        ));
        login
            .wait_until(|login| login.status() == &ConnectionStatus::Ready)
            .await;
        assert_eq!(login.thread.logged_in(), Some(false));
        assert!(
            login
                .thread
                .auth_status()
                .is_some_and(|status| !status.is_logged_in())
        );

        login.update(|login| login.authenticate(acp::AuthMethodId::new("mock-login"), None));
        login
            .wait_until(|login| login.logged_in() == Some(true))
            .await;
    }

    /// agentZ's tools go on the ACP connection to agents that take MCP servers there, and
    /// through the stdio bridge to the others; the user's servers go to either.
    #[test]
    fn servers_on_the_acp_connection_replace_their_stdio_bridge() {
        let servers = vec![
            acp::McpServer::Acp(acp::McpServerAcp::new("agentz", "token")),
            acp::McpServer::Stdio(acp::McpServerStdio::new("agentz", "/bin/agentz-server")),
            acp::McpServer::Stdio(acp::McpServerStdio::new("github", "/bin/gh")),
        ];
        let names = |capabilities: acp::McpCapabilities| {
            servers_the_agent_takes(&capabilities, servers.clone())
                .iter()
                .map(|server| match server {
                    acp::McpServer::Acp(server) => format!("{} (acp)", server.name),
                    acp::McpServer::Stdio(server) => server.name.clone(),
                    _ => "other".to_string(),
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(
            names(acp::McpCapabilities::new().acp(true)),
            ["agentz (acp)", "github"]
        );
        assert_eq!(names(acp::McpCapabilities::new()), ["agentz", "github"]);
    }

    fn user_messages(thread: &AgentThread) -> Vec<String> {
        thread
            .entries()
            .iter()
            .filter_map(|entry| match entry {
                Entry::UserMessage(text) => Some(text.to_string()),
                _ => None,
            })
            .collect()
    }

    fn last_agent_message(thread: &AgentThread) -> Option<String> {
        thread.entries().iter().rev().find_map(|entry| match entry {
            Entry::AgentMessage(text) => Some(text.to_string()),
            _ => None,
        })
    }

    /// Stopping an agent stops what it started with it.
    #[tokio::test(flavor = "multi_thread")]
    async fn stops_what_the_agent_started_with_it() {
        let Some(mut command) = mock_agent(&[]) else {
            return;
        };
        let dir = tempfile::tempdir().expect("temp dir");
        let pid_file = dir.path().join("worker");
        command.env.insert(
            "MOCK_CHILD_PID_FILE".into(),
            pid_file.to_string_lossy().into_owned(),
        );
        let mut thread = start(command, None);
        thread
            .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
            .await;
        let pid: libc::pid_t = std::fs::read_to_string(&pid_file)
            .expect("the worker's pid")
            .parse()
            .expect("a pid");
        // SAFETY: signal 0 only checks that the process exists.
        let is_running = || unsafe { libc::kill(pid, 0) } == 0;
        assert!(is_running());

        drop(thread);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while is_running() && std::time::Instant::now() < deadline {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        assert!(!is_running(), "the worker outlived its agent");
    }

    /// A message the agent doesn't take into its turn goes as the next prompt once the turn
    /// ends.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_steering_message_on_v1_goes_after_the_turn() {
        let Some(command) = mock_agent(&[]) else {
            return;
        };
        let mut thread = start(command, None);
        thread
            .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
            .await;
        assert!(!thread.thread.state.supports_steering);
        thread.update(|thread| thread.send("permission".into()));
        let tool_call_id = acp::ToolCallId::new("call-2");
        thread
            .wait_until(|thread| thread.permission_request(&tool_call_id).is_some())
            .await;
        thread.update(|thread| {
            thread.show_steering(QueuedMessage {
                id: 1,
                prompt: agentz_protocol::PromptPart::text("later"),
            });
            thread.steer(1, "later".into());
        });
        thread
            .wait_until(|thread| !thread.after_turn.is_empty())
            .await;
        // It shows once it's sent, and as steering until then.
        assert_eq!(user_messages(&thread.thread), ["permission"]);
        assert_eq!(thread.thread.state.steering_messages.len(), 1);
        thread.update(|thread| {
            let allow = acp::PermissionOptionId::new("allow");
            thread.respond_to_permission(&tool_call_id, allow);
        });
        thread
            .wait_until(|thread| {
                !thread.is_working() && last_agent_message(thread).as_deref() == Some("Echo: later")
            })
            .await;
        assert_eq!(user_messages(&thread.thread), ["permission", "later"]);
        assert!(thread.thread.state.steering_messages.is_empty());
    }

    fn agent_messages(thread: &AgentThread) -> Vec<String> {
        thread
            .entries()
            .iter()
            .filter_map(|entry| match entry {
                Entry::AgentMessage(text) => Some(text.to_string()),
                _ => None,
            })
            .collect()
    }

    fn v2_mock_agent(args: &[String]) -> Option<AgentCommand> {
        let mut command = mock_agent(args)?;
        command.env.insert("MOCK_ACP_V2".into(), "1".into());
        Some(command)
    }

    /// An agent that answers v2 is spoken to in v2. Its turn ends at its `idle`, not at the
    /// prompt's answer, and its echo of the prompt doesn't show the prompt twice.
    #[tokio::test(flavor = "multi_thread")]
    async fn speaks_acp_v2_with_an_agent_that_does() {
        let Some(command) = v2_mock_agent(&[]) else {
            return;
        };
        let mut thread = start(command, None);
        thread
            .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
            .await;
        assert!(thread.thread.is_v2());
        assert!(thread.thread.state.supports_steering);
        assert!(thread.thread.supports_logout());
        assert_eq!(thread.thread.config_options().len(), 4);
        assert_eq!(
            thread.thread.agent_state,
            Some(AgentState::Idle),
            "the state it reported before `session/new` named the session is kept"
        );

        thread.update(|thread| thread.send("hello".into()));
        thread
            .wait_until(|thread| {
                !thread.is_working() && thread.agent_state == Some(AgentState::Idle)
            })
            .await;
        assert_eq!(agent_text(&thread.thread), "Echo: hello");
        assert_eq!(user_messages(&thread.thread), ["hello"]);
        assert_eq!(
            thread.thread.last_stop_reason(),
            Some(&acp::StopReason::EndTurn)
        );
        assert_eq!(thread.thread.state.finished_turns.len(), 1);
    }

    /// With ACP v2 off, an agent that speaks v2 is asked for v1 only, and spoken to in it.
    #[tokio::test(flavor = "multi_thread")]
    async fn asks_for_v1_only_with_acp_v2_off() {
        let Some(command) = v2_mock_agent(&[]) else {
            return;
        };
        let mut thread = start_asking(command, None, false);
        thread
            .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
            .await;
        assert!(!thread.thread.is_v2());
        thread.update(|thread| thread.send("hello".into()));
        thread
            .wait_until(|thread| !thread.is_working() && agent_text(thread) == "Echo: hello")
            .await;
        assert_eq!(user_messages(&thread.thread), ["hello"]);
    }

    /// An agent of v1 only refuses v2 (`-32022`), and a new process of it is spoken to in v1.
    #[tokio::test(flavor = "multi_thread")]
    async fn speaks_v1_with_an_agent_that_refuses_v2() {
        let Some(mut command) = mock_agent(&[]) else {
            return;
        };
        command.env.insert("MOCK_ACP_V2".into(), "reject".into());
        let mut thread = start(command, None);
        thread
            .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
            .await;
        assert!(!thread.thread.is_v2());
        assert!(!thread.thread.state.supports_steering);
        thread.update(|thread| thread.send("hello".into()));
        thread
            .wait_until(|thread| !thread.is_working() && agent_text(thread) == "Echo: hello")
            .await;
        assert_eq!(thread.thread.status(), &ConnectionStatus::Ready);
    }

    /// An agent whose answer to v2's `initialize` says v2 but isn't one (Antigravity 1.5.2's)
    /// is started again on v1, as Zed retries it.
    #[tokio::test(flavor = "multi_thread")]
    async fn speaks_v1_with_an_agent_whose_v2_reply_cant_be_read() {
        let Some(mut command) = mock_agent(&[]) else {
            return;
        };
        command
            .env
            .insert("MOCK_ACP_V2".into(), "mislabeled".into());
        let mut thread = start(command, None);
        thread
            .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
            .await;
        assert!(!thread.thread.is_v2());
        thread.update(|thread| thread.send("hello".into()));
        thread
            .wait_until(|thread| !thread.is_working() && agent_text(thread) == "Echo: hello")
            .await;
    }

    /// On v2 a message sent into the turn is a prompt of its own, which the agent takes in when
    /// it's ready (the mock, as Claude Agent, once the turn ends). It shows then, and the
    /// thread works on until the agent is done with it.
    #[tokio::test(flavor = "multi_thread")]
    async fn steers_a_message_into_a_v2_turn() {
        let Some(command) = v2_mock_agent(&[]) else {
            return;
        };
        let mut thread = start(command, None);
        thread
            .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
            .await;
        thread.update(|thread| thread.send("permission".into()));
        let tool_call_id = acp::ToolCallId::new("call-2");
        thread
            .wait_until(|thread| thread.permission_request(&tool_call_id).is_some())
            .await;
        thread.update(|thread| {
            thread.show_steering(QueuedMessage {
                id: 1,
                prompt: agentz_protocol::PromptPart::text("use tabs"),
            });
            thread.steer(1, "use tabs".into());
        });
        thread.handle_messages_for(Duration::from_millis(300)).await;
        assert_eq!(user_messages(&thread.thread), ["permission"]);
        assert!(thread.thread.after_turn.is_empty());
        assert_eq!(
            thread.thread.state.steering_messages.len(),
            1,
            "it shows as steering until the agent takes it in"
        );

        thread.update(|thread| {
            let allow = acp::PermissionOptionId::new("allow");
            thread.respond_to_permission(&tool_call_id, allow);
        });
        thread
            .wait_until(|thread| {
                !thread.is_working()
                    && last_agent_message(thread).as_deref() == Some("Echo: use tabs")
            })
            .await;
        assert_eq!(user_messages(&thread.thread), ["permission", "use tabs"]);
        assert!(thread.thread.state.steering_messages.is_empty());
        assert_eq!(
            agent_messages(&thread.thread),
            ["Echo: permission", " (chose allow)", "Echo: use tabs"]
        );
        thread.handle_messages_for(Duration::from_millis(300)).await;
        assert!(thread.thread.steered_prompts.is_empty());
        assert!(!thread.thread.is_working());
    }

    /// On v2 a command left running in the background doesn't keep the thread working, as
    /// Claude Agent's dev server did on v1: the agent says its turn ended. The command shows
    /// until it ends, with no Stop (v2 has no request for it), and what the agent goes on with
    /// once it ended is work of its own, until its next `idle`.
    #[tokio::test(flavor = "multi_thread")]
    async fn works_on_its_own_as_a_v2_agent_reports_it() {
        let Some(command) = v2_mock_agent(&[]) else {
            return;
        };
        let mut thread = start(command, None);
        thread
            .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
            .await;
        thread.update(|thread| thread.send("background-task 2".into()));
        thread
            .wait_until(|thread| !thread.is_working() && thread.state.last_stop_reason.is_some())
            .await;
        assert_eq!(thread.thread.state.finished_turns.len(), 1);

        thread
            .wait_up_to(Duration::from_secs(10), |thread| thread.works_on_its_own())
            .await;
        thread
            .wait_until(|thread| {
                !thread.is_working()
                    && last_agent_message(thread).as_deref() == Some("The command finished.")
            })
            .await;
        assert_eq!(user_messages(&thread.thread), ["background-task 2"]);
        assert_eq!(
            agent_messages(&thread.thread),
            ["Started in the background.", "The command finished."]
        );
    }

    /// On v2 the agent lists what it left running. A command that only sleeps is a timer the
    /// agent set to check back, so the thread waits for it, and then for what the agent goes on
    /// with once it ended, until its `idle`.
    #[tokio::test(flavor = "multi_thread")]
    async fn waits_for_a_timer_the_agent_left_running_on_v2() {
        let Some(command) = v2_mock_agent(&[]) else {
            return;
        };
        let mut thread = start(command, None);
        thread
            .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
            .await;
        thread.update(|thread| thread.send("background-task 2".into()));
        thread
            .wait_until(|thread| !thread.is_working() && thread.state.last_stop_reason.is_some())
            .await;
        let tasks = &thread.thread.state.background_tasks;
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0].kind, BackgroundTaskKind::Shell);
        assert_eq!(tasks[0].name.as_ref(), "sleep 2");
        assert!(tasks[0].awaited && tasks[0].can_stop);
        assert!(thread.thread.is_waiting());
        // A stopped turn leaves it running.
        let tool_call_id = tasks[0].tool_call_id.clone().expect("its tool call");
        assert!(thread.thread.runs_in_background(&tool_call_id));

        thread
            .wait_up_to(Duration::from_secs(10), |thread| {
                thread.state.background_tasks.is_empty()
            })
            .await;
        // Ended, it's due to bring its result.
        assert!(thread.thread.is_waiting());
        thread
            .wait_up_to(Duration::from_secs(10), |thread| {
                !thread.is_working()
                    && last_agent_message(thread).as_deref() == Some("The command finished.")
            })
            .await;
        assert!(!thread.thread.is_waiting());
        assert!(!thread.thread.has_background_work());
    }

    /// A command the agent leaves running, such as a dev server, doesn't hold the thread until
    /// the agent says it waits for it (`agentz_background_wait`), by the task id it was told
    /// or with none. Stop cancels it.
    #[tokio::test(flavor = "multi_thread")]
    async fn waits_for_a_command_once_the_agent_says_so_on_v2() {
        let Some(command) = v2_mock_agent(&[]) else {
            return;
        };
        let mut thread = start(command, None);
        thread
            .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
            .await;
        thread.update(|thread| thread.send("background-task 60 server".into()));
        thread
            .wait_until(|thread| !thread.is_working() && !thread.state.background_tasks.is_empty())
            .await;
        assert!(!thread.thread.is_waiting());
        assert!(thread.thread.has_background_work());

        let mut wait = BackgroundWait::default();
        thread.update(|thread| wait = thread.await_background(&["task-9".into()], true));
        assert!(wait.matched.is_empty());
        assert!(!thread.thread.is_waiting());

        thread.update(|thread| {
            wait = thread.await_background(&["task-1".into(), "task-9".into()], true)
        });
        assert_eq!(wait.matched, ["npm run dev"]);
        assert_eq!(wait.unmatched, ["task-9"]);
        assert!(thread.thread.is_waiting());

        thread.update(|thread| wait = thread.await_background(&[], false));
        assert_eq!(wait.matched, ["npm run dev"]);
        assert!(!thread.thread.is_waiting());
        thread.update(|thread| wait = thread.await_background(&[], true));
        assert!(thread.thread.is_waiting());

        let tool_call_id = thread.thread.state.background_tasks[0]
            .tool_call_id
            .clone()
            .expect("its tool call");
        thread.update(|thread| thread.cancel_tool_call(&tool_call_id));
        assert!(thread.thread.state.background_tasks[0].stopping);
        thread
            .wait_until(|thread| thread.state.background_tasks.is_empty())
            .await;
        // Stopped, it brings nothing: the agent doesn't go on, and the thread is done.
        assert!(!thread.thread.is_waiting());
        assert!(!thread.thread.is_working());
    }

    /// On v2 a session loads by resuming it with its replay, which shows as v1's does.
    #[tokio::test(flavor = "multi_thread")]
    async fn loads_a_v2_session_with_its_replay() {
        let history_dir = tempfile::tempdir().expect("temp dir");
        let history_file = history_dir
            .path()
            .join("history.json")
            .to_string_lossy()
            .into_owned();
        let Some(command) = v2_mock_agent(&[history_file]) else {
            return;
        };
        let mut first = start(command.clone(), None);
        first
            .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
            .await;
        first.update(|thread| thread.send("hello".into()));
        first
            .wait_until(|thread| !thread.is_working() && agent_text(thread) == "Echo: hello")
            .await;
        let session = first
            .thread
            .session
            .as_ref()
            .map(|session| session.session_id.clone());
        drop(first);

        let mut thread = start(command, session);
        thread
            .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
            .await;
        assert!(thread.thread.is_v2());
        assert_eq!(user_messages(&thread.thread), ["hello"]);
        assert_eq!(agent_text(&thread.thread), "Echo: hello");
        // The state it reports before the resume's answer, which isn't a turn's end.
        assert_eq!(thread.thread.agent_state, Some(AgentState::Idle));
        assert!(!thread.thread.is_working());
        assert!(thread.thread.state.finished_turns.is_empty());
        thread.update(|thread| thread.send("next".into()));
        thread
            .wait_until(|thread| {
                !thread.is_working() && last_agent_message(thread).as_deref() == Some("Echo: next")
            })
            .await;
        assert_eq!(user_messages(&thread.thread), ["hello", "next"]);
    }

    /// The subthread the server makes of what the thread heard of the subagent in `session`.
    fn subthread_of(events: &[AgentThreadEvent], session: &str) -> AgentThread {
        let from = || projects::ThreadCreator::Thread(projects::ThreadId(1));
        let mut subthread = AgentThread::subagent("Mock".into(), std::env::temp_dir());
        for event in events {
            match event {
                AgentThreadEvent::SubagentStarted(subagent) if subagent.session == session => {
                    subthread.start_subagent(subagent.task.clone().map(|task| (task, from())))
                }
                AgentThreadEvent::SubagentPrompted {
                    session: prompted,
                    prompt,
                } if prompted == session => {
                    subthread.start_subagent(Some((prompt.clone(), from())))
                }
                AgentThreadEvent::SubagentUpdate {
                    session: updated,
                    update,
                } if updated == session => subthread.apply_subagent_update(update.clone()),
                AgentThreadEvent::SubagentEnded { session: ended, .. } if ended == session => {
                    subthread.end_subagent()
                }
                _ => {}
            }
        }
        subthread
    }

    fn subagents_started(thread: &TestThread) -> Vec<Subagent> {
        thread
            .events
            .iter()
            .filter_map(|event| match event {
                AgentThreadEvent::SubagentStarted(subagent) => Some(subagent.clone()),
                _ => None,
            })
            .collect()
    }

    fn subagents_ended(thread: &TestThread) -> Vec<(String, projects::TaskEnd)> {
        thread
            .events
            .iter()
            .filter_map(|event| match event {
                AgentThreadEvent::SubagentEnded { session, end } => Some((session.clone(), *end)),
                _ => None,
            })
            .collect()
    }

    /// An agent that implements ACP's subagent sessions announces each subagent with
    /// `subagent_update` and sends its prompt as a message in its session, whole or streamed:
    /// the subthread starts with that prompt, and the subagent ends once it's idle.
    #[tokio::test(flavor = "multi_thread")]
    async fn runs_acps_subagent_sessions() {
        let Some(command) = mock_agent(&[]) else {
            return;
        };
        let mut thread = start(command, None);
        thread
            .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
            .await;
        thread.update(|thread| thread.send("subagents standard 0".into()));
        thread
            .wait_until(|thread| {
                !thread.is_working()
                    && last_agent_message(thread).as_deref() == Some("Both subagents are done.")
            })
            .await;
        assert_eq!(user_messages(&thread.thread), ["subagents standard 0"]);
        assert!(
            !thread
                .thread
                .entries()
                .iter()
                .any(|entry| matches!(entry, Entry::ToolCall(_)))
        );

        let started = subagents_started(&thread);
        let names: Vec<&str> = started
            .iter()
            .map(|subagent| subagent.name.as_str())
            .collect();
        assert_eq!(
            names,
            [
                "Find where the login view is drawn",
                "Find how Add Account logs in"
            ]
        );
        assert!(started.iter().all(|subagent| subagent.task.is_none()
            && subagent.stoppable
            && subagent.parent_session.is_none()));
        assert_eq!(
            subagents_ended(&thread),
            started
                .iter()
                .map(|subagent| (subagent.session.clone(), projects::TaskEnd::Completed))
                .collect::<Vec<_>>()
        );

        let expected = [
            (
                "Find the code that draws the login view in a thread.",
                vec![
                    "Search for \"render_centered\"",
                    "Read crates/app/src/agent_login.rs",
                    "Read crates/app/src/agent_view.rs",
                ],
                "The thread's login is drawn by `AgentLogin::render_centered` in \
                 `crates/app/src/agent_login.rs`.",
            ),
            (
                "Find how the Add Account dialog logs an account in.",
                vec![
                    "Search for \"LoginLayout::Dialog\"",
                    "Read crates/app/src/settings_page.rs",
                ],
                "Add Account shows the same login in `LoginLayout::Dialog`.",
            ),
        ];
        for (subagent, (prompt, steps, report)) in started.iter().zip(expected) {
            let subthread = subthread_of(&thread.events, &subagent.session);
            assert!(!subthread.is_working());
            assert_eq!(user_messages(&subthread), [prompt]);
            let titles: Vec<&str> = subthread
                .entries()
                .iter()
                .filter_map(|entry| match entry {
                    Entry::ToolCall(tool_call) => Some(tool_call.title.as_str()),
                    _ => None,
                })
                .collect();
            assert_eq!(titles, steps);
            assert_eq!(last_agent_message(&subthread).as_deref(), Some(report));
        }
    }

    /// A subagent that was done works again once its agent sends it another message, in the
    /// same session.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_subagent_sent_another_message_works_again() {
        let Some(command) = mock_agent(&[]) else {
            return;
        };
        let mut thread = start(command, None);
        thread
            .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
            .await;
        thread.update(|thread| thread.send("subagents standard resume 0".into()));
        thread
            .wait_until(|thread| {
                !thread.is_working()
                    && last_agent_message(thread).as_deref() == Some("Both subagents are done.")
            })
            .await;
        let started = subagents_started(&thread);
        assert_eq!(started.len(), 3);
        let first = started[0].session.clone();
        assert_eq!(started[2].session, first);
        let ended: Vec<String> = subagents_ended(&thread)
            .into_iter()
            .map(|(session, end)| {
                assert_eq!(end, projects::TaskEnd::Completed);
                session
            })
            .collect();
        assert_eq!(
            ended,
            [first.clone(), started[1].session.clone(), first.clone()]
        );
        let subthread = subthread_of(&thread.events, &first);
        assert!(!subthread.is_working());
        assert_eq!(
            user_messages(&subthread),
            [
                "Find the code that draws the login view in a thread.",
                "Find where it's styled too."
            ]
        );
        assert_eq!(
            last_agent_message(&subthread).as_deref(),
            Some("It's styled in the same file.")
        );
    }

    /// A subagent its agent lets agentZ stop stops with `session/cancel` for its session,
    /// and the turn goes on.
    #[tokio::test(flavor = "multi_thread")]
    async fn stops_a_subagent_its_agent_lets_stop() {
        let Some(command) = mock_agent(&[]) else {
            return;
        };
        let mut thread = start(command, None);
        thread
            .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
            .await;
        thread.update(|thread| thread.send("subagent-stop".into()));
        thread
            .wait_until(|thread| !thread.subagent_messages.is_empty())
            .await;
        let started = subagents_started(&thread);
        assert_eq!(started.len(), 1);
        assert!(started[0].stoppable);
        assert!(thread.thread.is_working());
        let session = started[0].session.clone();
        thread.update(|thread| thread.stop_subagent(&session));
        thread
            .wait_until(|thread| {
                !thread.is_working()
                    && last_agent_message(thread).as_deref() == Some("The subagent stopped.")
            })
            .await;
        assert_eq!(
            subagents_ended(&thread),
            [(session.clone(), projects::TaskEnd::Cancelled)]
        );
        let subthread = subthread_of(&thread.events, &session);
        assert_eq!(
            user_messages(&subthread),
            ["Search the whole disk for Rust files."]
        );
    }
    /// A subagent's permission request is asked in the thread, while its tool call goes to
    /// the subagent's subthread.
    #[tokio::test(flavor = "multi_thread")]
    async fn asks_a_subagents_permission_in_the_thread() {
        let Some(command) = mock_agent(&[]) else {
            return;
        };
        let mut thread = start(command, None);
        thread
            .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
            .await;
        thread.update(|thread| thread.send("subagents permission".into()));
        thread
            .wait_until(|thread| !thread.state.permission_requests.is_empty())
            .await;
        let request = thread.thread.state.permission_requests[0].clone();
        assert_eq!(request.title, "Edit .env");
        assert_eq!(
            thread.thread.orphan_permission_requests().count(),
            1,
            "the tool call is the subagent's"
        );
        let session = thread.events.iter().find_map(|event| match event {
            AgentThreadEvent::SubagentUpdate {
                session,
                update: acp::SessionUpdate::ToolCallUpdate(update),
            } if update.tool_call_id == request.tool_call_id => Some(session.clone()),
            _ => None,
        });
        let session = session.expect("the tool call goes to the subagent's subthread");
        assert_eq!(request.subagent_card, Some(subagent_card_id(&session)));
        thread.update(|thread| {
            thread
                .respond_to_permission(&request.tool_call_id, acp::PermissionOptionId::new("allow"))
        });
        thread
            .wait_until(|thread| {
                !thread.is_working()
                    && last_agent_message(thread).as_deref() == Some("Both subagents are done.")
            })
            .await;
        assert!(
            !thread
                .thread
                .entries()
                .iter()
                .any(|entry| matches!(entry, Entry::ToolCall(_)))
        );
    }

    /// A browser login that asks the client to open a URL, as Codex's device code login does,
    /// after the agent's own message asked for a login.
    #[tokio::test(flavor = "multi_thread")]
    async fn logs_in_through_a_url_the_agent_asks_to_open() {
        let Some(mut command) = mock_agent(&[]) else {
            return;
        };
        let login_dir = tempfile::tempdir().expect("temp dir");
        let login_file = login_dir.path().join("logged-in");
        command.env.insert(
            "MOCK_LOGIN_FILE".into(),
            login_file.to_string_lossy().into_owned(),
        );
        let mut thread = start(command, None);
        thread
            .wait_until(|thread| thread.status() == &ConnectionStatus::AuthRequired)
            .await;
        assert_eq!(
            thread.thread.auth_description().map(|text| text.as_ref()),
            Some("Your code: MOCK-1234\n\nClick Log In.")
        );

        thread.update(|thread| {
            thread.authenticate(acp::AuthMethodId::new("mock-browser-login"), None)
        });
        assert!(thread.thread.is_authenticating());
        thread
            .wait_until(|thread| !thread.elicitations().is_empty())
            .await;
        let elicitation = thread.thread.elicitations()[0].clone();
        assert_eq!(
            elicitation.url(),
            Some("https://example.com/device?code=MOCK-1234")
        );
        assert!(matches!(
            elicitation.request.scope(),
            acp::ElicitationScope::Request(_)
        ));

        thread.update(|thread| {
            thread.respond_to_elicitation(
                elicitation.id,
                acp::ElicitationAction::Accept(acp::ElicitationAcceptAction::new()),
            )
        });
        thread
            .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
            .await;
        assert!(!thread.thread.is_authenticating());
        assert!(thread.thread.elicitations().is_empty());
        assert_eq!(thread.thread.logged_in(), Some(true));
        assert_eq!(thread.thread.auth_description(), None);
        assert!(thread.events.iter().any(
            |event| matches!(event, AgentThreadEvent::LoggedIn(name) if name == "Log in with a browser")
        ));
    }

    /// Cancelling a login that waits on the user restarts the agent, which asks again.
    #[tokio::test(flavor = "multi_thread")]
    async fn cancels_a_login_in_progress() {
        let Some(mut command) = mock_agent(&[]) else {
            return;
        };
        let login_dir = tempfile::tempdir().expect("temp dir");
        command.env.insert(
            "MOCK_LOGIN_FILE".into(),
            login_dir
                .path()
                .join("logged-in")
                .to_string_lossy()
                .into_owned(),
        );
        let mut thread = start(command, None);
        thread
            .wait_until(|thread| thread.status() == &ConnectionStatus::AuthRequired)
            .await;
        thread.update(|thread| thread.send("hello".into()));
        thread.update(|thread| {
            thread.authenticate(acp::AuthMethodId::new("mock-browser-login"), None)
        });
        thread
            .wait_until(|thread| !thread.elicitations().is_empty())
            .await;

        thread.update(AgentThread::cancel_authentication);
        assert!(!thread.thread.is_authenticating());
        assert!(thread.thread.elicitations().is_empty());
        assert_eq!(thread.thread.status(), &ConnectionStatus::Connecting);
        thread
            .wait_until(|thread| thread.status() == &ConnectionStatus::AuthRequired)
            .await;
        // The message that failed for want of the login is kept, with when it was sent.
        assert_eq!(
            thread.thread.entries(),
            [Entry::UserMessage("hello".into())]
        );
        assert!(thread.thread.sent_time(0).is_some());
        assert_eq!(
            thread.thread.failed_message(),
            Some(FailedMessage::NeedsLogin)
        );
        // Logging in sends it.
        thread.update(|thread| thread.authenticate(acp::AuthMethodId::new("mock-login"), None));
        thread
            .wait_until(|thread| !thread.is_working() && agent_text(thread) == "Echo: hello")
            .await;
    }

    /// A message the agent asks for a login at, as Claude Agent asks in a session it opened
    /// logged out, fails. Once logged in, it goes by itself, and the thread shows it once.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_message_that_needed_a_login_is_sent_after_one() {
        let Some(mut command) = mock_agent(&[]) else {
            return;
        };
        let login_dir = tempfile::tempdir().expect("temp dir");
        command.env.insert(
            "MOCK_LOGIN_FILE".into(),
            login_dir
                .path()
                .join("logged-in")
                .to_string_lossy()
                .into_owned(),
        );
        command
            .env
            .insert("MOCK_OPENS_LOGGED_OUT".into(), "1".into());
        let mut thread = start(command, None);
        thread
            .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
            .await;
        thread.update(|thread| thread.send("hello".into()));
        thread
            .wait_until(|thread| {
                !thread.is_working() && thread.failed_message() == Some(FailedMessage::NeedsLogin)
            })
            .await;
        assert_eq!(thread.thread.status(), &ConnectionStatus::AuthRequired);
        // Not until the agent is ready for it.
        thread.update(AgentThread::retry_message);
        assert!(!thread.thread.is_working());

        thread.update(|thread| thread.authenticate(acp::AuthMethodId::new("mock-login"), None));
        thread
            .wait_until(|thread| !thread.is_working() && agent_text(thread) == "Echo: hello")
            .await;
        assert_eq!(thread.thread.failed_message(), None);
        assert_eq!(user_messages(&thread.thread), ["hello"]);
    }

    /// A message sent while the session opens fails when the agent asks for a login to open
    /// it, as one it asks at does, and goes once the user has logged in.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_message_waiting_for_a_session_fails_when_it_needs_a_login() {
        let Some(mut command) = mock_agent(&[]) else {
            return;
        };
        let login_dir = tempfile::tempdir().expect("temp dir");
        command.env.insert(
            "MOCK_LOGIN_FILE".into(),
            login_dir
                .path()
                .join("logged-in")
                .to_string_lossy()
                .into_owned(),
        );
        let mut thread = start(command, None);
        thread.update(|thread| thread.send("hello".into()));
        assert!(thread.thread.is_working());
        thread
            .wait_until(|thread| thread.status() == &ConnectionStatus::AuthRequired)
            .await;
        assert!(!thread.thread.is_working());
        assert_eq!(
            thread.thread.failed_message(),
            Some(FailedMessage::NeedsLogin)
        );

        thread.update(|thread| thread.authenticate(acp::AuthMethodId::new("mock-login"), None));
        thread
            .wait_until(|thread| !thread.is_working() && agent_text(thread) == "Echo: hello")
            .await;
        assert_eq!(user_messages(&thread.thread), ["hello"]);
    }

    /// A turn that fails, as on a lost connection, keeps its message and error, and Retry sends
    /// the message again. A reload keeps the message but not the error, which was the old
    /// agent's.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_failed_turn_is_retried() {
        let history_dir = tempfile::tempdir().expect("temp dir");
        let history_file = history_dir
            .path()
            .join("history.json")
            .to_string_lossy()
            .into_owned();
        // The reloaded agent loads the session.
        let Some(command) = mock_agent(&[history_file]) else {
            return;
        };
        let mut thread = start(command, None);
        thread
            .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
            .await;
        thread.update(|thread| thread.send("network-error".into()));
        thread
            .wait_until(|thread| {
                !thread.is_working() && thread.failed_message() == Some(FailedMessage::TurnFailed)
            })
            .await;
        assert_eq!(
            thread.thread.turn_error().map(|error| error.as_ref()),
            Some("API Error: Connection error.")
        );

        thread.update(AgentThread::reload);
        thread
            .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
            .await;
        assert_eq!(
            thread.thread.failed_message(),
            Some(FailedMessage::TurnFailed)
        );
        assert_eq!(thread.thread.turn_error(), None);

        // The restarted mock fails it once more, then takes it.
        thread.update(AgentThread::retry_message);
        assert_eq!(thread.thread.turn_error(), None);
        assert_eq!(thread.thread.failed_message(), None);
        thread
            .wait_until(|thread| {
                !thread.is_working() && thread.failed_message() == Some(FailedMessage::TurnFailed)
            })
            .await;
        thread.update(AgentThread::retry_message);
        thread
            .wait_until(|thread| {
                !thread.is_working()
                    && last_agent_message(thread).is_some_and(|text| text.contains("Echo"))
            })
            .await;
        assert_eq!(thread.thread.failed_message(), None);
        assert_eq!(thread.thread.turn_error(), None);
        assert_eq!(user_messages(&thread.thread), ["network-error"]);
        // Each try's reply is its own.
        assert_eq!(
            agent_messages(&thread.thread),
            ["Let me", "Let me", "Echo: network-error"]
        );
    }

    /// Logins that take something from the user pass it in `authenticate`'s `_meta`.
    #[tokio::test(flavor = "multi_thread")]
    async fn api_key_and_gateway_logins_pass_what_the_user_entered() {
        let Some(mut command) = mock_agent(&[]) else {
            return;
        };
        let login_dir = tempfile::tempdir().expect("temp dir");
        command.env.insert(
            "MOCK_LOGIN_FILE".into(),
            login_dir
                .path()
                .join("logged-in")
                .to_string_lossy()
                .into_owned(),
        );
        let mut thread = start(command, None);
        thread
            .wait_until(|thread| thread.status() == &ConnectionStatus::AuthRequired)
            .await;

        thread.update(|thread| thread.authenticate(acp::AuthMethodId::new("mock-api-key"), None));
        thread
            .wait_until(|thread| thread.auth_error().is_some())
            .await;
        assert!(
            thread
                .thread
                .auth_error()
                .is_some_and(|error| error.contains("No API key given"))
        );
        assert_eq!(thread.thread.status(), &ConnectionStatus::AuthRequired);

        let meta = |key: &str, value: Value| acp::Meta::from_iter([(key.to_string(), value)]);
        thread.update(|thread| {
            thread.authenticate(
                acp::AuthMethodId::new("mock-gateway"),
                Some(meta("gateway", serde_json::json!({}))),
            )
        });
        thread
            .wait_until(|thread| {
                thread
                    .auth_error()
                    .is_some_and(|error| error.contains("No gateway given"))
            })
            .await;
        thread.update(|thread| {
            thread.authenticate(
                acp::AuthMethodId::new("mock-api-key"),
                Some(meta("api-key", serde_json::json!({"apiKey": "sk-mock"}))),
            )
        });
        thread
            .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
            .await;
    }

    /// A form the agent asks to fill in during a turn.
    #[tokio::test(flavor = "multi_thread")]
    async fn answers_a_form_elicitation() {
        let Some(command) = mock_agent(&[]) else {
            return;
        };
        let mut thread = start(command, None);
        thread
            .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
            .await;
        thread.update(|thread| thread.send("form".into()));
        thread
            .wait_until(|thread| !thread.elicitations().is_empty())
            .await;
        let elicitation = thread.thread.elicitations()[0].clone();
        let acp::ElicitationMode::Form(form) = &elicitation.request.mode else {
            panic!("expected a form, got {:?}", elicitation.request.mode);
        };
        assert_eq!(form.requested_schema.properties.len(), 4);
        let content: std::collections::BTreeMap<_, _> = [
            (
                "name".to_string(),
                acp::ElicitationContentValue::String("Ada".into()),
            ),
            (
                "times".to_string(),
                acp::ElicitationContentValue::Integer(2),
            ),
        ]
        .into_iter()
        .collect();
        thread.update(|thread| {
            thread.respond_to_elicitation(
                elicitation.id,
                acp::ElicitationAction::Accept(
                    acp::ElicitationAcceptAction::new().content(content),
                ),
            )
        });
        thread.wait_until(|thread| !thread.is_working()).await;
        assert!(thread.thread.elicitations().is_empty());
        assert_eq!(
            agent_text(&thread.thread),
            r#"Form: accept {"name": "Ada", "times": 2}"#
        );
    }

    fn tool_call_answer(thread: &ThreadView, title: &str) -> Option<ToolAnswer> {
        thread.entries().iter().find_map(|entry| match entry {
            Entry::ToolCall(tool_call) if tool_call.title == title => tool_call.answer.clone(),
            _ => None,
        })
    }

    /// Claude Agent's question, a form tied to its "Asking for your input" tool call: the
    /// answer stays on the tool call, naming the question by its header, as the user's choice
    /// and their own words.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_questions_answer_stays_on_its_tool_call() {
        let Some(command) = mock_agent(&[]) else {
            return;
        };
        let mut thread = start(command, None);
        thread
            .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
            .await;
        thread.update(|thread| thread.send("question".into()));
        thread
            .wait_until(|thread| !thread.elicitations().is_empty())
            .await;
        let elicitation = thread.thread.elicitations()[0].clone();
        assert!(elicitation.tool_call_id().is_some());
        let content: std::collections::BTreeMap<_, _> = [
            (
                "question_0".to_string(),
                acp::ElicitationContentValue::String("Design round first (Recommended)".into()),
            ),
            (
                "question_0_custom".to_string(),
                acp::ElicitationContentValue::String("keep Zed's icons".into()),
            ),
        ]
        .into_iter()
        .collect();
        thread.update(|thread| {
            thread.respond_to_elicitation(
                elicitation.id,
                acp::ElicitationAction::Accept(
                    acp::ElicitationAcceptAction::new().content(content),
                ),
            )
        });
        thread.wait_until(|thread| !thread.is_working()).await;
        assert_eq!(
            tool_call_answer(&thread.thread, "Asking for your input"),
            Some(ToolAnswer::Answered {
                asked: Some("Approach".into()),
                answers: vec!["Design round first, keep Zed's icons".into()],
            })
        );
    }

    /// The permission option chosen stays on its tool call, and a No ends it failed.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_permissions_answer_stays_on_its_tool_call() {
        let Some(command) = mock_agent(&[]) else {
            return;
        };
        let mut thread = start(command, None);
        thread
            .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
            .await;
        for (option, kind) in [
            ("allow-with-updates", acp::PermissionOptionKind::AllowAlways),
            ("reject", acp::PermissionOptionKind::RejectOnce),
        ] {
            thread.update(|thread| thread.send("run-tests".into()));
            thread
                .wait_until(|thread| !thread.state.permission_requests.is_empty())
                .await;
            let tool_call_id = thread.thread.state.permission_requests[0]
                .tool_call_id
                .clone();
            thread.update(|thread| {
                thread.respond_to_permission(&tool_call_id, acp::PermissionOptionId::new(option))
            });
            thread.wait_until(|thread| !thread.is_working()).await;
            let tool_call = thread
                .thread
                .entries()
                .iter()
                .find_map(|entry| match entry {
                    Entry::ToolCall(tool_call) if tool_call.id == tool_call_id => Some(tool_call),
                    _ => None,
                })
                .expect("the tool call");
            let Some(ToolAnswer::Chose(chosen)) = &tool_call.answer else {
                panic!("expected a choice, got {:?}", tool_call.answer);
            };
            assert_eq!(chosen.kind, kind);
            assert_eq!(
                tool_call.answer.as_ref().is_some_and(ToolAnswer::is_denied),
                tool_call.status == acp::ToolCallStatus::Failed
            );
        }
    }

    /// New sessions start with the agent's saved defaults, against `test_support/mock_agent.py`.
    #[tokio::test(flavor = "multi_thread")]
    async fn applies_defaults_to_new_sessions() {
        let Some(command) = mock_agent(&[]) else {
            return;
        };
        let mut thread = start(command, None);
        thread.update(|thread| {
            thread.set_defaults(SessionDefaults {
                mode: None,
                config_options: vec![
                    (
                        acp::SessionConfigId::new("model"),
                        acp::SessionConfigOptionValue::value_id("opus"),
                    ),
                    (
                        acp::SessionConfigId::new("fast"),
                        acp::SessionConfigOptionValue::boolean(true),
                    ),
                    // No longer offered by the agent, so it's skipped.
                    (
                        acp::SessionConfigId::new("effort"),
                        acp::SessionConfigOptionValue::value_id("extreme"),
                    ),
                ],
            })
        });
        let current = |thread: &AgentThread, id: &str| {
            thread
                .config_options()
                .iter()
                .find(|option| option.id.0.as_ref() == id)
                .map(|option| match &option.kind {
                    acp::SessionConfigKind::Select(select) => select.current_value.0.to_string(),
                    acp::SessionConfigKind::Boolean(boolean) => boolean.current_value.to_string(),
                    _ => String::new(),
                })
        };
        thread
            .wait_until(|thread| {
                thread.status() == &ConnectionStatus::Ready
                    && current(thread, "model").as_deref() == Some("opus")
                    && current(thread, "fast").as_deref() == Some("true")
            })
            .await;
        assert_eq!(current(&thread.thread, "effort").as_deref(), Some("medium"));
    }

    /// Zed's Log Out and Reload Agent on a thread, against `test_support/mock_agent.py`.
    #[tokio::test(flavor = "multi_thread")]
    async fn logs_out_and_reloads_a_thread() {
        let Some(command) = mock_agent(&[]) else {
            return;
        };
        let mut thread = start(command, None);

        thread
            .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
            .await;
        thread.update(|thread| thread.logout());
        thread
            .wait_until(|thread| thread.status() == &ConnectionStatus::AuthRequired)
            .await;
        thread.update(|thread| thread.authenticate(acp::AuthMethodId::new("mock-login"), None));
        thread
            .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
            .await;

        thread.update(|thread| thread.reload());
        assert_eq!(thread.thread.status(), &ConnectionStatus::Connecting);
        thread
            .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
            .await;
    }

    /// Runs the real process and protocol plumbing against `test_support/mock_agent.py`.
    #[tokio::test(flavor = "multi_thread")]
    async fn talks_to_a_real_agent_process() {
        let Some(command) = mock_agent(&[]) else {
            return;
        };
        let mut thread = start(command, None);

        thread
            .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
            .await;
        thread.update(|thread| thread.send("hello".into()));
        thread
            .wait_until(|thread| !thread.is_working() && thread.entries().len() >= 3)
            .await;
        let entries = thread.thread.entries();
        assert_eq!(entries[0], Entry::UserMessage("hello".into()));
        assert_eq!(entries[1], Entry::AgentMessage("Echo: hello".into()));
        assert!(matches!(&entries[2], Entry::ToolCall(call) if call.title == "Read README.md"));
        // The message's time and the turn's length show in the thread.
        assert!(thread.thread.sent_time(0).is_some());
        assert_eq!(thread.thread.sent_time(1), None);
        assert!(thread.thread.turn_time(1).is_some());
        assert_eq!(
            thread.thread.last_stop_reason(),
            Some(&acp::StopReason::EndTurn)
        );
        assert!(thread.events.iter().any(
            |event| matches!(event, AgentThreadEvent::FirstPrompt(prompt) if prompt == "hello")
        ));

        let ids: Vec<_> = thread
            .thread
            .config_options()
            .iter()
            .map(|option| option.id.0.to_string())
            .collect();
        assert_eq!(ids, vec!["mode", "model", "effort", "fast"]);
        thread.update(|thread| {
            thread.set_config_option(
                acp::SessionConfigId::new("model"),
                acp::SessionConfigOptionValue::value_id("opus"),
            )
        });
        let model_is = |thread: &AgentThread, expected: &str| {
            thread.config_options().iter().any(|option| {
                option.id.0.as_ref() == "model"
                    && matches!(&option.kind, acp::SessionConfigKind::Select(select)
                        if select.current_value.0.as_ref() == expected)
            })
        };
        assert!(model_is(&thread.thread, "opus"));
        thread.wait_until(|thread| model_is(thread, "opus")).await;

        thread.update(|thread| thread.send("permission".into()));
        let tool_call_id = acp::ToolCallId::new("call-2");
        thread
            .wait_until(|thread| thread.permission_request(&tool_call_id).is_some())
            .await;
        thread.update(|thread| {
            let request = thread.permission_request(&tool_call_id).expect("request");
            assert_eq!(request.options.len(), 2);
            let allow = request.options[0].id.clone();
            thread.respond_to_permission(&tool_call_id, allow);
        });
        thread.wait_until(|thread| !thread.is_working()).await;
        let last_message = thread
            .thread
            .entries()
            .iter()
            .rev()
            .find_map(|entry| match entry {
                Entry::AgentMessage(text) => Some(text.clone()),
                _ => None,
            });
        assert_eq!(
            last_message.as_deref(),
            Some("Echo: permission (chose allow)")
        );
    }

    /// A thread closes its session before its agent stops: when reloading, before the new agent
    /// opens one, and when the thread goes away.
    #[tokio::test(flavor = "multi_thread")]
    async fn closes_its_session_before_the_agent_stops() {
        let Some(mut command) = mock_agent(&[]) else {
            return;
        };
        let closed_dir = tempfile::tempdir().expect("temp dir");
        let closed_file = closed_dir.path().join("closed");
        command.env.insert(
            "MOCK_CLOSED_FILE".into(),
            closed_file.to_string_lossy().into_owned(),
        );
        let closed = || std::fs::read_to_string(&closed_file).unwrap_or_default();
        let mut thread = start(command, None);
        thread
            .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
            .await;
        assert_eq!(closed(), "");

        thread.update(AgentThread::reload);
        thread
            .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
            .await;
        assert_eq!(closed(), "session-1\n");

        drop(thread);
        let waited = tokio::time::timeout(Duration::from_secs(5), async {
            while closed() != "session-1\nsession-1\n" {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await;
        assert!(waited.is_ok(), "closed: {:?}", closed());
    }

    /// A second thread given the first one's session id gets the conversation replayed.
    #[tokio::test(flavor = "multi_thread")]
    async fn reloads_previous_session() {
        let history_dir = tempfile::tempdir().expect("temp dir");
        let history_file = history_dir
            .path()
            .join("history.json")
            .to_string_lossy()
            .into_owned();
        let Some(command) = mock_agent(&[history_file]) else {
            return;
        };
        let saved_sessions = |thread: &TestThread| -> Vec<acp::SessionId> {
            thread
                .events
                .iter()
                .filter_map(|event| match event {
                    AgentThreadEvent::SessionStarted(session_id) => Some(session_id.clone()),
                    _ => None,
                })
                .collect()
        };

        let mut first = start(command.clone(), None);
        first
            .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
            .await;
        // Agents don't keep a session without a prompt, so it isn't worth restoring yet.
        assert!(saved_sessions(&first).is_empty());
        first.update(|thread| thread.send("hello".into()));
        first
            .wait_until(|thread| !thread.is_working() && thread.entries().len() >= 3)
            .await;
        assert_eq!(saved_sessions(&first), [acp::SessionId::new("session-1")]);
        assert_eq!(first.thread.session_restore(), Some(SessionRestore::New));

        let mut second = start(command, Some(acp::SessionId::new("session-1")));
        second
            .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
            .await;
        assert_eq!(
            second.thread.session_restore(),
            Some(SessionRestore::Loaded)
        );
        assert_eq!(
            second.thread.entries()[0],
            Entry::UserMessage("hello".into())
        );
        assert_eq!(
            second.thread.entries()[1],
            Entry::AgentMessage("Echo: hello".into())
        );
    }

    /// A thread given another's session to fork opens a fork of it when the agent can fork
    /// sessions, which knows that conversation and is worth restoring at once. When forking
    /// fails, a new session opens.
    #[tokio::test(flavor = "multi_thread")]
    async fn forks_the_session_it_was_given_when_the_agent_can() {
        let history_dir = tempfile::tempdir().expect("temp dir");
        let history_file = history_dir
            .path()
            .join("history.json")
            .to_string_lossy()
            .into_owned();
        let Some(mut command) = mock_agent(&[history_file]) else {
            return;
        };
        command.env.insert("MOCK_FORK".into(), "1".into());
        let mut source = start(command.clone(), None);
        source
            .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
            .await;
        source.update(|thread| thread.send("hello".into()));
        source
            .wait_until(|thread| !thread.is_working() && thread.entries().len() >= 2)
            .await;

        let mut fork = start(command.clone(), None);
        fork.update(|thread| thread.fork_session(acp::SessionId::new("session-1")));
        fork.wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
            .await;
        assert_eq!(fork.thread.session_restore(), Some(SessionRestore::Forked));
        assert!(fork.events.iter().any(|event| matches!(
            event,
            AgentThreadEvent::SessionStarted(session_id) if &*session_id.0 == "session-1-fork"
        )));
        fork.update(|thread| thread.send("recall".into()));
        fork.wait_until(|thread| !thread.is_working() && last_agent_message(thread).is_some())
            .await;
        assert_eq!(
            last_agent_message(&fork.thread).as_deref(),
            Some("Remembered: hello")
        );

        command.env.insert("MOCK_FORK".into(), "fail".into());
        let mut unforked = start(command, None);
        unforked.update(|thread| thread.fork_session(acp::SessionId::new("session-1")));
        unforked
            .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
            .await;
        assert_eq!(unforked.thread.session_restore(), Some(SessionRestore::New));
    }

    /// An agent that resumes sessions but can't load them goes on in the previous session,
    /// which it doesn't replay; one that does both loads it, which replays it. When resuming
    /// fails, a new session opens without the conversation.
    #[tokio::test(flavor = "multi_thread")]
    async fn resumes_the_previous_session_when_the_agent_cant_load_it() {
        let Some(mut command) = mock_agent(&[]) else {
            return;
        };
        command.env.insert("MOCK_RESUME".into(), "1".into());
        let session = Some(acp::SessionId::new("session-1"));
        let mut resumed = start(command.clone(), session.clone());
        resumed
            .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
            .await;
        assert_eq!(
            resumed.thread.session_restore(),
            Some(SessionRestore::ResumedWithoutHistory)
        );
        // It goes on in the session it had rather than starting another.
        assert!(
            !resumed
                .events
                .iter()
                .any(|event| matches!(event, AgentThreadEvent::SessionStarted(_)))
        );
        assert!(resumed.thread.entries().is_empty());
        resumed.update(|thread| thread.send("hello".into()));
        resumed
            .wait_until(|thread| !thread.is_working() && last_agent_message(thread).is_some())
            .await;
        assert_eq!(
            last_agent_message(&resumed.thread).as_deref(),
            Some("Echo: hello")
        );
        drop(resumed);

        let history_dir = tempfile::tempdir().expect("temp dir");
        let history_file = history_dir
            .path()
            .join("history.json")
            .to_string_lossy()
            .into_owned();
        let Some(mut recording) = mock_agent(&[history_file]) else {
            return;
        };
        recording.env = command.env.clone();
        let mut first = start(recording.clone(), None);
        first
            .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
            .await;
        first.update(|thread| thread.send("hello".into()));
        first
            .wait_until(|thread| !thread.is_working() && thread.entries().len() >= 3)
            .await;
        let mut loaded = start(recording, session.clone());
        loaded
            .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
            .await;
        assert_eq!(
            loaded.thread.session_restore(),
            Some(SessionRestore::Loaded)
        );
        assert_eq!(
            loaded.thread.entries()[0],
            Entry::UserMessage("hello".into())
        );

        command.env.insert("MOCK_RESUME".into(), "fail".into());
        let mut unresumed = start(command, session);
        unresumed
            .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
            .await;
        assert_eq!(
            unresumed.thread.session_restore(),
            Some(SessionRestore::Unavailable)
        );
    }

    /// A session that doesn't load leaves the new one without the conversation: messages fail
    /// rather than go to an agent that doesn't know it, until the user sends one anyway. When
    /// the agent is logged in to another account than the session ran on, the thread says so.
    #[tokio::test(flavor = "multi_thread")]
    async fn holds_messages_when_the_conversation_is_lost() {
        let history_dir = tempfile::tempdir().expect("temp dir");
        let history_file = history_dir
            .path()
            .join("history.json")
            .to_string_lossy()
            .into_owned();
        let Some(mut command) = mock_agent(&[history_file]) else {
            return;
        };
        let home = tempfile::tempdir().expect("temp dir");
        command.env.insert(
            "MOCK_HOME".into(),
            home.path().to_string_lossy().into_owned(),
        );
        let email = home.path().join("email");
        std::fs::write(&email, "a@example.com").expect("written");
        let session_logins = |thread: &TestThread| -> Vec<LoginIdentity> {
            thread
                .events
                .iter()
                .filter_map(|event| match event {
                    AgentThreadEvent::SessionLogin(login) => Some(login.clone()),
                    _ => None,
                })
                .collect()
        };
        let login = |email: &str| LoginIdentity {
            kind: "account".into(),
            key: Some(email.into()),
        };

        let mut first = start(command.clone(), None);
        first
            .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
            .await;
        first.update(|thread| thread.send("hello".into()));
        first
            .wait_until(|thread| !thread.is_working() && thread.entries().len() >= 3)
            .await;
        assert_eq!(session_logins(&first), [login("a@example.com")]);

        let session = Some(acp::SessionId::new("session-1"));
        let mut same = start(command.clone(), session.clone());
        same.update(|thread| thread.set_session_login(Some(login("a@example.com"))));
        same.wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
            .await;
        assert_eq!(same.thread.session_restore(), Some(SessionRestore::Loaded));
        assert_eq!(same.thread.lost_history(), None);
        drop(same);

        std::fs::write(&email, "b@example.com").expect("written");
        let mut other = start(command, session);
        other.update(|thread| thread.set_session_login(Some(login("a@example.com"))));
        // Sent while the session opens, it waits for it.
        other.update(|thread| thread.send("go on".into()));
        other
            .wait_until(|thread| {
                thread.failed_message() == Some(FailedMessage::LostHistory)
                    && thread.lost_history() == Some(LostHistory::AccountChanged)
            })
            .await;
        assert_eq!(
            other.thread.session_restore(),
            Some(SessionRestore::Unavailable)
        );
        assert!(!other.thread.is_working());
        other.update(|thread| thread.send("are you there?".into()));
        assert_eq!(
            other.thread.failed_message(),
            Some(FailedMessage::LostHistory)
        );
        assert!(!other.thread.is_working());
        assert!(session_logins(&other).is_empty());

        other.update(AgentThread::retry_message);
        other
            .wait_until(|thread| {
                !thread.is_working()
                    && thread
                        .entries()
                        .contains(&Entry::AgentMessage("Echo: are you there?".into()))
            })
            .await;
        assert_eq!(other.thread.failed_message(), None);
        assert_eq!(other.thread.lost_history(), None);
        assert_eq!(session_logins(&other), [login("b@example.com")]);
        other.update(|thread| thread.send("next".into()));
        other
            .wait_until(|thread| {
                !thread.is_working()
                    && thread
                        .entries()
                        .contains(&Entry::AgentMessage("Echo: next".into()))
            })
            .await;
        let replies: Vec<&Entry> = other
            .thread
            .entries()
            .iter()
            .filter(|entry| matches!(entry, Entry::AgentMessage(_)))
            .collect();
        assert_eq!(
            replies,
            [
                &Entry::AgentMessage("Echo: are you there?".into()),
                &Entry::AgentMessage("Echo: next".into())
            ]
        );
    }

    /// A thread started with its transcript shows it, and drops what the agent replays of it as
    /// the session loads, as when the agent reloads. One that has none yet keeps the replay.
    #[tokio::test(flavor = "multi_thread")]
    async fn keeps_its_transcript_over_the_replay() {
        let history_dir = tempfile::tempdir().expect("temp dir");
        let history_file = history_dir
            .path()
            .join("history.json")
            .to_string_lossy()
            .into_owned();
        let Some(command) = mock_agent(&[history_file]) else {
            return;
        };
        let mut first = start(command.clone(), None);
        assert_eq!(first.thread.conversation_revision(), None);
        first
            .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
            .await;
        first.update(|thread| thread.send("hello".into()));
        first
            .wait_until(|thread| !thread.is_working() && thread.entries().len() >= 3)
            .await;
        let transcript =
            Transcript::from(first.thread.transcript().expect("the whole conversation"));
        assert_eq!(transcript.entries, first.thread.entries());
        assert_eq!(transcript.finished_turns.len(), 1);
        assert!(transcript.sent_times.iter().any(|(index, _)| *index == 0));

        // Only the end of a long conversation comes back from some agents: the thread keeps
        // the start the agent no longer replays.
        let mut kept = transcript.clone();
        kept.entries
            .insert(0, Entry::AgentMessage("From before the replay".into()));
        let session = Some(acp::SessionId::new("session-1"));
        let mut second = start(command.clone(), session.clone());
        second.update(|thread| thread.restore_transcript(kept.clone()));
        assert_eq!(second.thread.entries(), kept.entries);
        assert!(second.thread.conversation_revision().is_some());
        second
            .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
            .await;
        assert_eq!(
            second.thread.session_restore(),
            Some(SessionRestore::Loaded)
        );
        assert_eq!(second.thread.entries(), kept.entries);
        assert_eq!(
            second.thread.transcript().map(Transcript::from),
            Some(kept.clone())
        );

        second.update(AgentThread::reload);
        second
            .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
            .await;
        assert_eq!(second.thread.entries(), kept.entries);

        let mut replayed = start(command, session);
        replayed
            .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
            .await;
        // A replayed tool call has no times: it didn't run here.
        let untimed = |entries: &[Entry]| -> Vec<Entry> {
            entries
                .iter()
                .cloned()
                .map(|mut entry| {
                    if let Entry::ToolCall(tool_call) = &mut entry {
                        tool_call.started_at = None;
                        tool_call.duration = None;
                    }
                    entry
                })
                .collect()
        };
        assert_eq!(replayed.thread.entries(), untimed(&transcript.entries));
    }

    /// Every page of an agent's sessions is listed, and a thread opened with a listed session
    /// loads that session's conversation. Agents that can't list, or want a login, say so.
    #[tokio::test(flavor = "multi_thread")]
    async fn lists_an_agents_sessions() {
        let Some(mut command) = mock_agent(&[]) else {
            return;
        };
        let unsupported = list_sessions(ready(command.clone()), true)
            .await
            .expect("listing");
        assert!(matches!(unsupported, SessionListing::Unsupported));

        let sessions_dir = tempfile::tempdir().expect("temp dir");
        let sessions_file = sessions_dir.path().join("sessions.json");
        let sessions: Vec<Value> = (1..=5)
            .map(|number| {
                serde_json::json!({
                    "sessionId": format!("listed-{number}"),
                    "cwd": format!("/projects/{}", number % 2),
                    "title": format!("Session {number}"),
                    "history": [{"sessionUpdate": "agent_message_chunk",
                                 "content": {"type": "text", "text": format!("Earlier {number}")}}],
                })
            })
            .collect();
        std::fs::write(&sessions_file, serde_json::to_vec(&sessions).expect("json"))
            .expect("writing sessions");
        command.env.insert(
            "MOCK_SESSIONS_FILE".into(),
            sessions_file.to_string_lossy().into_owned(),
        );
        let SessionListing::Listed(listed) = list_sessions(ready(command.clone()), true)
            .await
            .expect("listing")
        else {
            panic!("the mock agent lists its sessions");
        };
        let ids: Vec<&str> = listed
            .iter()
            .map(|session| &*session.session_id.0)
            .collect();
        assert_eq!(
            ids,
            ["listed-1", "listed-2", "listed-3", "listed-4", "listed-5"]
        );
        assert_eq!(listed[1].cwd, PathBuf::from("/projects/0"));
        assert_eq!(listed[1].title.as_deref(), Some("Session 2"));

        let mut thread = start(command.clone(), Some(acp::SessionId::new("listed-3")));
        thread
            .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
            .await;
        assert_eq!(
            thread.thread.entries(),
            [Entry::AgentMessage("Earlier 3".into())]
        );

        command.env.insert(
            "MOCK_LOGIN_FILE".into(),
            sessions_dir
                .path()
                .join("logged-in")
                .to_string_lossy()
                .into_owned(),
        );
        let logged_out = list_sessions(ready(command), true).await.expect("listing");
        assert!(matches!(logged_out, SessionListing::LoggedOut));
    }

    /// Pauses the thread, hands its agent to a new thread as another server would, and
    /// drops the old one.
    async fn hand_to_new_thread(mut old: TestThread) -> TestThread {
        old.update(|thread| assert!(thread.pause(), "pausing starts"));
        old.wait_until(|thread| thread.wire.as_ref().is_some_and(Wire::is_paused))
            .await;
        assert!(
            old.events
                .iter()
                .any(|event| matches!(event, AgentThreadEvent::Paused))
        );
        let handed_off = old.thread.hand_off().expect("the thread can be handed off");
        old.thread.release();
        // As the snapshot crosses to the other server.
        let snapshot: AgentSnapshot =
            serde_json::from_str(&serde_json::to_string(&handed_off.snapshot).unwrap()).unwrap();
        drop(old);
        TestThread::new(
            AgentThread::adopt(
                tokio::runtime::Handle::current(),
                snapshot,
                handed_off.stdin,
                handed_off.stdout,
                handed_off.stderr,
                None,
                None,
            )
            .expect("the agent is adopted"),
        )
    }

    fn agent_text(thread: &AgentThread) -> String {
        thread
            .entries()
            .iter()
            .filter_map(|entry| match entry {
                Entry::AgentMessage(text) => Some(text.as_str()),
                _ => None,
            })
            .collect()
    }

    /// A turn streaming when its agent is handed off goes on and ends on the new connection.
    #[tokio::test(flavor = "multi_thread")]
    async fn hands_off_a_turn_in_progress() {
        let Some(mut command) = mock_agent(&[]) else {
            return;
        };
        let closed_dir = tempfile::tempdir().expect("temp dir");
        let closed_file = closed_dir.path().join("closed");
        command.env.insert(
            "MOCK_CLOSED_FILE".into(),
            closed_file.to_string_lossy().into_owned(),
        );
        let mut thread = start(command, None);
        thread
            .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
            .await;
        thread.update(|thread| thread.send("slow".into()));
        thread
            .wait_until(|thread| agent_text(thread).contains("One"))
            .await;
        assert!(thread.thread.can_hand_off());

        let mut thread = hand_to_new_thread(thread).await;
        assert!(thread.thread.is_working(), "the turn goes on");
        thread.wait_until(|thread| !thread.is_working()).await;
        assert!(
            thread
                .events
                .iter()
                .any(|event| matches!(event, AgentThreadEvent::WorkingChanged(true)))
        );
        assert_eq!(agent_text(&thread.thread), "One two three four five");
        assert_eq!(
            thread.thread.last_stop_reason(),
            Some(&acp::StopReason::EndTurn)
        );

        // The new connection works like any other.
        thread.update(|thread| thread.send("hello".into()));
        thread.wait_until(|thread| !thread.is_working()).await;
        assert!(agent_text(&thread.thread).ends_with("Echo: hello"));
        // The thread that handed the agent off left its session open.
        assert_eq!(
            std::fs::read_to_string(&closed_file).unwrap_or_default(),
            ""
        );
    }

    /// An agent on v2 is handed off with what's in flight on v2: the turn streaming goes on,
    /// and ends at its `idle`, on the new connection.
    #[tokio::test(flavor = "multi_thread")]
    async fn hands_off_a_v2_turn_in_progress() {
        let Some(command) = v2_mock_agent(&[]) else {
            return;
        };
        let mut thread = start(command, None);
        thread
            .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
            .await;
        thread.update(|thread| thread.send("slow".into()));
        thread
            .wait_until(|thread| agent_text(thread).contains("One"))
            .await;
        assert!(thread.thread.can_hand_off());

        let mut thread = hand_to_new_thread(thread).await;
        assert!(thread.thread.is_working(), "the turn goes on");
        thread.wait_until(|thread| !thread.is_working()).await;
        assert!(thread.thread.is_v2());
        assert_eq!(agent_text(&thread.thread), "One two three four five");
        assert_eq!(
            thread.thread.last_stop_reason(),
            Some(&acp::StopReason::EndTurn)
        );
        thread.update(|thread| thread.send("hello".into()));
        thread.wait_until(|thread| !thread.is_working()).await;
        assert!(agent_text(&thread.thread).ends_with("Echo: hello"));
        assert_eq!(user_messages(&thread.thread), ["slow", "hello"]);
    }
    /// A permission request the agent waits on is asked again on the new connection, which
    /// answers it.
    #[tokio::test(flavor = "multi_thread")]
    async fn hands_off_a_waiting_permission_request() {
        let Some(command) = mock_agent(&[]) else {
            return;
        };
        let mut thread = start(command, None);
        thread
            .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
            .await;
        thread.update(|thread| thread.send("permission".into()));
        thread
            .wait_until(|thread| !thread.state.permission_requests.is_empty())
            .await;

        let mut thread = hand_to_new_thread(thread).await;
        thread
            .wait_until(|thread| !thread.state.permission_requests.is_empty())
            .await;
        assert_eq!(thread.thread.state.permission_requests.len(), 1);
        thread.update(|thread| {
            thread.respond_to_permission(
                &acp::ToolCallId::new("call-2"),
                acp::PermissionOptionId::new("allow"),
            )
        });
        thread.wait_until(|thread| !thread.is_working()).await;
        assert!(
            agent_text(&thread.thread).ends_with("(chose allow)"),
            "{:?} {:?} {:?}",
            thread.thread.entries(),
            thread.thread.turn_error(),
            thread.thread.status()
        );
    }

    /// A pause that's called off loses nothing.
    #[tokio::test(flavor = "multi_thread")]
    async fn resumes_after_a_pause() {
        let Some(command) = mock_agent(&[]) else {
            return;
        };
        let mut thread = start(command, None);
        thread
            .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
            .await;
        thread.update(|thread| thread.send("slow".into()));
        thread
            .wait_until(|thread| agent_text(thread).contains("One"))
            .await;
        thread.update(|thread| assert!(thread.pause()));
        thread
            .wait_until(|thread| thread.wire.as_ref().is_some_and(Wire::is_paused))
            .await;
        thread.update(AgentThread::resume);
        assert!(!thread.thread.is_paused());
        thread.wait_until(|thread| !thread.is_working()).await;
        assert_eq!(agent_text(&thread.thread), "One two three four five");
    }

    fn which_python() -> Option<PathBuf> {
        let path = std::env::var_os("PATH")?;
        std::env::split_paths(&path)
            .map(|dir| dir.join("python3"))
            .find(|candidate| candidate.is_file())
    }

    #[test]
    fn streams_updates_into_entries() {
        let mut thread = AgentThread::failed("Test".into(), "not started");
        let chunk = |text: &str| {
            acp::ContentChunk::new(acp::ContentBlock::Text(acp::TextContent::new(text)))
        };
        thread.apply_update(acp::SessionUpdate::AgentMessageChunk(chunk("Hel")));
        thread.apply_update(acp::SessionUpdate::AgentMessageChunk(chunk("lo")));
        thread.apply_update(acp::SessionUpdate::ToolCall(
            acp::ToolCall::new("call-1", "Read src/main.rs").kind(acp::ToolKind::Read),
        ));
        thread.apply_update(acp::SessionUpdate::ToolCallUpdate(
            acp::ToolCallUpdate::new(
                "call-1",
                acp::ToolCallUpdateFields::new().status(acp::ToolCallStatus::Completed),
            ),
        ));
        thread.apply_update(acp::SessionUpdate::AgentMessageChunk(chunk("Done")));

        assert_eq!(thread.entries().len(), 3);
        assert_eq!(thread.entries()[0], Entry::AgentMessage("Hello".into()));
        match &thread.entries()[1] {
            Entry::ToolCall(tool_call) => {
                assert_eq!(tool_call.title, "Read src/main.rs");
                assert_eq!(tool_call.status, acp::ToolCallStatus::Completed);
            }
            other => panic!("expected a tool call, got {other:?}"),
        }
        assert_eq!(thread.entries()[2], Entry::AgentMessage("Done".into()));
    }

    /// The agent's notices stay, repeats included, until each is dismissed.
    #[test]
    fn keeps_notices_until_dismissed() {
        let mut thread = AgentThread::failed("Test".into(), "not started");
        let notice = |title: &str| {
            acp::SessionUpdate::Notice(acp::Notice::new(acp::NoticeSeverity::Warning, title))
        };
        thread.apply_update(notice("MCP server unavailable"));
        thread.apply_update(notice("MCP server unavailable"));
        assert_eq!(thread.notices().len(), 2);
        let first = thread.notices()[0].id;
        thread.dismiss_notice(first);
        assert_eq!(thread.notices().len(), 1);
        assert_ne!(thread.notices()[0].id, first);
        assert!(thread.entries().is_empty());
    }

    /// A compaction stays where its first update came; later updates and summary pieces patch
    /// it, and a stop cancels it.
    #[test]
    fn compaction_updates_patch_their_entry() {
        let mut thread = AgentThread::failed("Test".into(), "not started");
        let text = |text: &str| acp::ContentBlock::Text(acp::TextContent::new(text));
        thread.apply_update(acp::SessionUpdate::CompactionUpdate(
            acp::CompactionUpdate::new("compaction-1", acp::CompactionStatus::InProgress),
        ));
        assert!(thread.is_compacting());
        thread.apply_update(acp::SessionUpdate::AgentMessageChunk(
            acp::ContentChunk::new(text("Done")),
        ));
        for piece in ["Kept ", "the plan."] {
            thread.apply_update(acp::SessionUpdate::CompactionSummaryChunk(
                acp::CompactionSummaryChunk::new("compaction-1", text(piece)),
            ));
        }
        thread.apply_update(acp::SessionUpdate::CompactionUpdate(
            acp::CompactionUpdate::new("compaction-1", acp::CompactionStatus::Completed),
        ));
        assert!(!thread.is_compacting());
        assert_eq!(thread.entries().len(), 2);
        match &thread.entries()[0] {
            Entry::Compaction(compaction) => {
                assert_eq!(compaction.status, acp::CompactionStatus::Completed);
                assert_eq!(compaction.summary, "Kept the plan.");
                assert_eq!(compaction.error, None);
            }
            other => panic!("expected a compaction, got {other:?}"),
        }

        thread.apply_update(acp::SessionUpdate::CompactionUpdate(
            acp::CompactionUpdate::new("compaction-2", acp::CompactionStatus::InProgress),
        ));
        thread.cancel_compactions();
        assert!(matches!(
            &thread.entries()[2],
            Entry::Compaction(compaction) if compaction.status == acp::CompactionStatus::Cancelled
        ));
    }

    /// An agent that's told agentZ takes notices and compaction updates sends them.
    #[tokio::test(flavor = "multi_thread")]
    async fn shows_the_agents_notices_and_compactions() {
        let Some(command) = mock_agent(&[]) else {
            return;
        };
        let mut thread = start(command, None);
        thread
            .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
            .await;
        thread.update(|thread| thread.send("notice".into()));
        thread
            .wait_until(|thread| !thread.is_working() && thread.notices().len() == 2)
            .await;
        let notices = thread.thread.notices();
        assert_eq!(notices[0].title, "MCP server unavailable");
        assert_eq!(
            notices[1].severity,
            acp::NoticeSeverity::Other("maintenance".into())
        );

        thread.update(|thread| thread.send("/compact".into()));
        thread
            .wait_until(|thread| {
                !thread.is_working()
                    && thread.entries().iter().any(|entry| {
                        matches!(entry, Entry::Compaction(compaction)
                            if compaction.status == acp::CompactionStatus::Completed)
                    })
            })
            .await;
        let compaction = thread
            .thread
            .entries()
            .iter()
            .find_map(|entry| match entry {
                Entry::Compaction(compaction) => Some(compaction.clone()),
                _ => None,
            })
            .expect("a compaction");
        assert_eq!(
            compaction.summary,
            "The user wants a checkout page. The cart summary is done."
        );
    }

    fn antigravity_mock_agent(version: &str) -> Option<AgentCommand> {
        let mut command = mock_agent(&[])?;
        command
            .env
            .insert("MOCK_ANTIGRAVITY".into(), version.into());
        Some(command)
    }

    fn has_tool_call(thread: &AgentThread, id: &acp::ToolCallId) -> bool {
        thread
            .entries()
            .iter()
            .any(|entry| matches!(entry, Entry::ToolCall(tool_call) if &tool_call.id == id))
    }

    fn current_mode(thread: &AgentThread) -> Option<String> {
        thread
            .modes()
            .map(|modes| modes.current_mode_id.0.to_string())
    }

    fn mode_option_choices(thread: &AgentThread) -> Vec<String> {
        thread
            .config_options()
            .iter()
            .filter(|option| is_mode_option(option))
            .flat_map(|option| match &option.kind {
                acp::SessionConfigKind::Select(select) => match &select.options {
                    acp::SessionConfigSelectOptions::Ungrouped(options) => options
                        .iter()
                        .map(|choice| choice.value.0.to_string())
                        .collect(),
                    _ => Vec::new(),
                },
                _ => Vec::new(),
            })
            .collect()
    }

    /// Sends a prompt and waits for the turn it starts to end with `reply`.
    async fn finish_turn(thread: &mut TestThread, prompt: &str, reply: &str) {
        thread.update(|thread| thread.send(prompt.into()));
        wait_for_reply(thread, reply).await;
    }

    /// Waits for the turn to end with `reply`. The mock's replies end the same tool call, so
    /// one can go on with the message before it.
    async fn wait_for_reply(thread: &mut TestThread, reply: &str) {
        thread
            .wait_until(|thread| {
                !thread.is_working()
                    && last_agent_message(thread).is_some_and(|message| message.ends_with(reply))
            })
            .await;
    }

    #[test]
    fn reads_antigravity_versions() {
        assert_eq!(antigravity_version("1.5.2"), Some([1, 5, 2]));
        assert_eq!(antigravity_version(" v1.5.0-beta.1 "), Some([1, 5, 0]));
        assert_eq!(
            antigravity_version("agy_acp_server_1.4.10"),
            Some([1, 4, 10])
        );
        assert_eq!(antigravity_version("1.5"), None);
        assert_eq!(antigravity_version("+1.5.0"), None);
        assert_eq!(antigravity_version("unknown"), None);
        let agy = |version: &str| acp::Implementation::new(ANTIGRAVITY_AGENT_NAME, version);
        assert!(antigravity_steers_with_prompt(Some(&agy("1.5.0"))));
        assert!(antigravity_steers_with_prompt(Some(&agy(
            "agy_acp_server_2.0.0"
        ))));
        assert!(!antigravity_steers_with_prompt(Some(&agy("1.4.9"))));
        assert!(!antigravity_steers_with_prompt(Some(&agy(
            "agy_acp_server_1.1.1"
        ))));
        assert!(!antigravity_steers_with_prompt(Some(
            &acp::Implementation::new("mock-agent", "1.5.0")
        )));
        assert!(!antigravity_steers_with_prompt(None));
    }

    /// Agents write files themselves: `agy acp` sends its edits as diffs only to a client that
    /// doesn't write them (t3code keeps `writeTextFile` off for it too).
    #[test]
    fn leaves_writing_files_to_the_agent() {
        assert!(!client_capabilities(true).fs.write_text_file);
    }

    /// `agy acp` has no YOLO mode, so agentZ offers one: the agent stays in `default`, which
    /// asks before acting, and agentZ allows what it asks, but not its questions.
    #[tokio::test(flavor = "multi_thread")]
    async fn offers_yolo_to_antigravity() {
        let Some(command) = antigravity_mock_agent("1.5.2") else {
            return;
        };
        let mut thread = start(command, None);
        thread
            .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
            .await;
        let modes: Vec<String> = thread
            .thread
            .modes()
            .map(|modes| {
                modes
                    .available_modes
                    .iter()
                    .map(|mode| mode.id.0.to_string())
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(modes, ["default", "accept-edits", "auto", "plan", "yolo"]);
        assert_eq!(
            mode_option_choices(&thread.thread),
            ["default", "accept-edits", "auto", "plan", "yolo"]
        );

        thread.update(|thread| thread.set_mode(acp::SessionModeId::new("yolo")));
        assert!(thread.events.iter().any(|event| matches!(
            event,
            AgentThreadEvent::ModeChanged(mode) if &*mode.0 == "yolo"
        )));
        // The agent's reports of its `default` mode leave YOLO shown.
        finish_turn(&mut thread, "mode", "Mode: default").await;
        assert!(thread.thread.synthetic_yolo);
        assert_eq!(current_mode(&thread.thread).as_deref(), Some("yolo"));
        assert_eq!(
            chosen_mode(thread.thread.config_options()).as_deref(),
            Some("yolo")
        );
        assert_eq!(thread.thread.mode_name().as_deref(), Some("YOLO"));

        finish_turn(&mut thread, "permission", " (chose allow)").await;
        assert!(thread.thread.state.permission_requests.is_empty());

        // Antigravity's own question is the user's to answer.
        thread.update(|thread| thread.send("interaction".into()));
        let question = acp::ToolCallId::new("interaction_1");
        thread
            .wait_until(|thread| thread.permission_request(&question).is_some())
            .await;
        thread.update(|thread| {
            thread.respond_to_permission(&question, acp::PermissionOptionId::new("sqlite"))
        });
        wait_for_reply(&mut thread, " (chose sqlite)").await;

        // A mode of the agent's own ends YOLO.
        thread.update(|thread| thread.set_mode(acp::SessionModeId::new("plan")));
        finish_turn(&mut thread, "mode", "Mode: plan").await;
        assert!(!thread.thread.synthetic_yolo);
        assert_eq!(current_mode(&thread.thread).as_deref(), Some("plan"));
        assert_eq!(
            chosen_mode(thread.thread.config_options()).as_deref(),
            Some("plan")
        );
        thread.update(|thread| thread.send("permission".into()));
        let tool_call_id = acp::ToolCallId::new("call-2");
        thread
            .wait_until(|thread| thread.permission_request(&tool_call_id).is_some())
            .await;
        thread.update(|thread| {
            thread.respond_to_permission(&tool_call_id, acp::PermissionOptionId::new("deny"))
        });
        wait_for_reply(&mut thread, " (chose deny)").await;

        // And so does its mode selector.
        thread.update(|thread| {
            thread.set_config_option(
                acp::SessionConfigId::new("mode"),
                acp::SessionConfigOptionValue::value_id("yolo"),
            )
        });
        finish_turn(&mut thread, "mode", "Mode: default").await;
        assert!(thread.thread.synthetic_yolo);
        assert_eq!(current_mode(&thread.thread).as_deref(), Some("yolo"));
        assert_eq!(
            chosen_mode(thread.thread.config_options()).as_deref(),
            Some("yolo")
        );
        thread.update(|thread| {
            thread.set_config_option(
                acp::SessionConfigId::new("mode"),
                acp::SessionConfigOptionValue::value_id("accept-edits"),
            )
        });
        finish_turn(&mut thread, "mode", "Mode: accept-edits").await;
        assert!(!thread.thread.synthetic_yolo);
        assert_eq!(
            current_mode(&thread.thread).as_deref(),
            Some("accept-edits")
        );
    }

    /// A saved YOLO default applies to a new session of `agy acp`, as agentZ's own mode.
    #[tokio::test(flavor = "multi_thread")]
    async fn applies_a_yolo_default_to_antigravity() {
        for defaults in [
            SessionDefaults {
                mode: Some(acp::SessionModeId::new("yolo")),
                config_options: Vec::new(),
            },
            SessionDefaults {
                mode: None,
                config_options: vec![(
                    acp::SessionConfigId::new("mode"),
                    acp::SessionConfigOptionValue::value_id("yolo"),
                )],
            },
        ] {
            let Some(command) = antigravity_mock_agent("1.5.2") else {
                return;
            };
            let mut thread = start(command, None);
            thread.update(|thread| thread.set_defaults(defaults));
            thread
                .wait_until(|thread| {
                    thread.status() == &ConnectionStatus::Ready && thread.synthetic_yolo
                })
                .await;
            finish_turn(&mut thread, "mode", "Mode: default").await;
            assert_eq!(current_mode(&thread.thread).as_deref(), Some("yolo"));
            finish_turn(&mut thread, "permission", " (chose allow)").await;
        }
    }

    /// Only `agy acp` gets agentZ's YOLO.
    #[tokio::test(flavor = "multi_thread")]
    async fn offers_no_yolo_to_other_agents() {
        let Some(command) = mock_agent(&[]) else {
            return;
        };
        let mut thread = start(command, None);
        thread
            .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
            .await;
        assert!(!thread.thread.synthesizes_yolo);
        assert_eq!(mode_option_choices(&thread.thread), ["default", "plan"]);
    }

    /// `agy acp` 1.5 steers a running turn on ACP v1 with the next prompt: it answers the
    /// running prompt and carries the turn on under the new one. That's one turn, with the
    /// message shown where it was taken in.
    #[tokio::test(flavor = "multi_thread")]
    async fn steers_a_message_into_an_antigravity_turn_on_v1() {
        let Some(command) = antigravity_mock_agent("agy_acp_server_1.5.2") else {
            return;
        };
        let mut thread = start(command, None);
        thread
            .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
            .await;
        assert!(!thread.thread.is_v2());
        assert!(thread.thread.state.supports_steering);
        thread.update(|thread| thread.send("running".into()));
        let running = acp::ToolCallId::new("running-1");
        thread
            .wait_until(|thread| has_tool_call(thread, &running))
            .await;
        for (id, text) in [(1, "running"), (2, "hello")] {
            thread.update(|thread| {
                thread.show_steering(QueuedMessage {
                    id,
                    prompt: agentz_protocol::PromptPart::text(text),
                });
                thread.steer(id, text.into());
            });
            assert!(thread.thread.after_turn.is_empty());
            let shown = id as usize + 1;
            thread
                .wait_until(|thread| user_messages(thread).len() == shown)
                .await;
        }
        // Without agentZ's mark for v2, which the echo would name.
        thread
            .wait_until(|thread| {
                !thread.is_working() && last_agent_message(thread).as_deref() == Some("Echo: hello")
            })
            .await;
        assert_eq!(
            user_messages(&thread.thread),
            ["running", "running", "hello"]
        );
        assert!(thread.thread.state.steering_messages.is_empty());
        assert!(thread.thread.steered_prompts.is_empty());
        assert_eq!(thread.thread.state.finished_turns.len(), 1);
        assert_eq!(
            thread.thread.last_stop_reason(),
            Some(&acp::StopReason::EndTurn)
        );
        // Each message shows before what the agent did under it.
        let entries = thread.thread.entries();
        let hello = entries
            .iter()
            .position(|entry| matches!(entry, Entry::UserMessage(text) if text == "hello"));
        let echo = entries
            .iter()
            .position(|entry| matches!(entry, Entry::AgentMessage(text) if text == "Echo: hello"));
        assert!(hello < echo, "{hello:?} {echo:?}");
        thread.handle_messages_for(Duration::from_millis(300)).await;
        assert!(!thread.thread.is_working());
    }

    /// `agy acp` before 1.5 queues a prompt sent into a running turn, so the message goes once
    /// the turn ends, as on any agent of v1.
    #[tokio::test(flavor = "multi_thread")]
    async fn steers_no_message_into_an_older_antigravity_turn() {
        let Some(command) = antigravity_mock_agent("1.4.0") else {
            return;
        };
        let mut thread = start(command, None);
        thread
            .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
            .await;
        assert!(!thread.thread.state.supports_steering);
        thread.update(|thread| thread.send("running".into()));
        let running = acp::ToolCallId::new("running-1");
        thread
            .wait_until(|thread| has_tool_call(thread, &running))
            .await;
        thread.update(|thread| {
            thread.show_steering(QueuedMessage {
                id: 1,
                prompt: agentz_protocol::PromptPart::text("hello"),
            });
            thread.steer(1, "hello".into());
        });
        assert_eq!(thread.thread.after_turn.len(), 1);
        thread.update(AgentThread::cancel);
        thread
            .wait_until(|thread| {
                !thread.is_working() && last_agent_message(thread).as_deref() == Some("Echo: hello")
            })
            .await;
        assert_eq!(user_messages(&thread.thread), ["running", "hello"]);
        assert!(thread.thread.state.steering_messages.is_empty());
    }
}
