//! One conversation with an ACP agent: starts the agent process, runs an ACP session in the
//! project folder, and keeps the conversation (messages, tool calls, plan, permission
//! requests) as it streams in.
//!
//! The connection setup follows Zed's `agent_servers::acp`. Plain Rust on tokio, so the server
//! can own it: the agent's process, the SDK's handlers and requests in flight report back as
//! [`ThreadMessage`]s, which the thread's owner passes to [`AgentThread::handle`]. What the
//! owner should hear about queues up as [`AgentThreadEvent`]s.

mod acp_v2;
mod antigravity_outcome;
mod attachments;
mod background_work;
mod blocked_actions;
mod choices;
mod client_handlers;
mod connection;
mod cursors;
mod failures;
mod hand_off;
mod inbox;
mod instructions;
mod interrupted_sessions;
#[cfg(unix)]
mod left_running;
#[cfg(windows)]
#[path = "left_running/windows.rs"]
mod left_running;
mod logins;
mod message_marks;
mod message_parts;
mod modes;
mod own_work;
mod permissions;
mod process;
mod prompt_answers;
mod quota;
mod secret_requests;
mod session_listing;
mod sessions;
mod steering;
mod subagents;
mod tool_calls;
mod transcripts;
mod turns;
mod unprompted_work;
mod updates;
mod wire;

pub use attachments::{AttachmentWriter, Attachments};
pub use background_work::BackgroundWait;
pub use client_handlers::without_terminal_escapes;
pub use instructions::DeliveredInstructions;
#[cfg(unix)]
pub use left_running::end_left_running;
pub use message_parts::MessagePart;
pub use modes::never_asks;
pub use permissions::REMOVAL_CHECK_VARIABLE;
pub use quota::{QUOTA_EXCEEDED, QuotaExceeded, parse_time as parse_quota_time};
pub use secret_requests::{HIDDEN, names_request_secret};
pub use session_listing::{
    SessionDeletion, SessionListing, agent_info, delete_sessions, list_sessions,
};
pub use subagents::{Subagent, subagent_card_session};
pub use transcripts::{Transcript, TranscriptRef};

use std::collections::{HashMap, HashSet, VecDeque};

use cursors::{CursorNotice, PendingRewind, SessionCursors};
use std::future::Future;
#[cfg(unix)]
use std::os::fd::OwnedFd;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use agent_client_protocol::Agent;
use agent_client_protocol::v1::schema as acp;
use agent_client_protocol::v1::{ConnectionTo, Responder};
pub use agentz_protocol::thread::{
    AgentUpdate, AuthStatus, BackgroundTask, BackgroundTaskKind, Compaction, ConnectionStatus,
    ContextUsage, Elicitation, Entry, FailedMessage, FailedTurn, FileDiff, HandoffMark,
    HandoffSource, ImageSize, KeyedPlan, LoginIdentity, LostHistory, MadeSkill, ModeSwitch,
    PendingHandoff, PermissionOption, PermissionRequest, PlanContent, PlanItem, QueuedMessage,
    ReplacedPart, SessionDefaults, SessionNotice, SessionRestore, ThreadAgent, ThreadState,
    ThreadView, ToolAnswer, ToolCall, TurnOutcome, TurnTime,
};
use anyhow::Result;
use futures::channel::{mpsc, oneshot};
use futures::future::BoxFuture;
use gpui_shared_string::SharedString;
use registry::AgentCommand;
pub use registry::CommandFuture;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::task::JoinSet;

use crate::acp_v2::Translator;
use crate::blocked_actions::BlockedAction;
use crate::interrupted_sessions::InterruptedSession;
// `background_work` names subagents' cards by `crate::subagent_card_id`.
use crate::subagents::subagent_card_id;
use crate::wire::{Parked, Wire};

const STDERR_LINES_KEPT: usize = 20;

/// How long an agent may take to answer `auth/status` before the session opens without it,
/// as in Zed.
const AUTH_STATUS_TIMEOUT: Duration = Duration::from_millis(200);

/// How long an agent may take to close its session before it's stopped anyway.
const CLOSE_SESSION_TIMEOUT: Duration = Duration::from_secs(3);

/// How long an agent may take to answer its prompt once asked to stop the turn, before the
/// turn ends without the answer. Zed ends it at once; an agent that's still retrying a request
/// it can't make (Claude Agent while the network is down) may not answer at all.
pub const STOP_TIMEOUT: Duration = Duration::from_secs(5);

/// How long after background work the agent waited for ended it may take to go on with
/// its result, as Claude Agent does once it's woken, before the thread counts as done.
const BACKGROUND_RESULT_GRACE: Duration = Duration::from_secs(15);

pub enum AgentThreadEvent {
    /// The agent started or finished working on a prompt.
    WorkingChanged(bool),
    /// The user's last message didn't get through ([`ThreadState::failed_message`]), in a turn
    /// or without one.
    MessageFailed,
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
    /// What the session actually reports its model and its effort choices as: the answer to a
    /// session's opening, a setting the agent confirmed, or a change it announced — never the
    /// optimistic view a change writes first, whose model is already new while its efforts are
    /// still the old one's. `changed` says the model itself is new since the last report, not
    /// just its offers. `restoring` says the session's own settings are still landing on
    /// another model, so this one isn't what the session stays on.
    ModelReported {
        model: String,
        /// The effort select's choices as (value, name), empty when the model has none.
        efforts: Vec<(String, String)>,
        changed: bool,
        restoring: bool,
    },
    /// The user changed the session's mode; Zed keeps it as the agent's default.
    ModeChanged(acp::SessionModeId),
    /// The session entered Plan mode from this mode, by the user's choice or the agent's, or
    /// left Plan mode (`None`).
    ModeBeforePlan(Option<String>),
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
    /// Follows [`Self::LoggedOut`] when agentZ logged it out: the account's login is gone, for
    /// its other agents too.
    LogoutDone,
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
    /// The agent pushed a snapshot of its account's quota (`quota/status_update`).
    QuotaUpdated(Vec<acp::QuotaPool>),
}

/// Work the owner does around every turn, such as taking checkpoints. The turn waits for it:
/// the prompt goes to the agent once [`TurnPoint::Starting`] is done, and the thread stops
/// working once [`TurnPoint::Ended`] is.
pub type TurnHook = Arc<dyn Fn(TurnPoint) -> BoxFuture<'static, ()> + Send + Sync>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TurnPoint {
    /// A turn starts, on the user message at `message`, if it's on one.
    Starting {
        message: Option<usize>,
    },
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
/// blocking: a tool call answers later, its progress sent on the connection meanwhile.
pub type McpHost = Arc<
    dyn Fn(acp::MessageMcpRequest, Responder<acp::MessageMcpResponse>, ConnectionTo<Agent>)
        + Send
        + Sync,
>;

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
        /// Which change this answers ([`AgentThread::config_changes`]).
        change: u64,
        /// Whether it changes the model.
        model_change: bool,
        previous: Vec<acp::SessionConfigOption>,
        previous_synthetic_yolo: bool,
        result:
            std::result::Result<acp::SetSessionConfigOptionResponse, agent_client_protocol::Error>,
    },
    ModeSet {
        mode: acp::SessionModeId,
        previous_mode: acp::SessionModeId,
        previous_synthetic_yolo: bool,
        result: std::result::Result<(), agent_client_protocol::Error>,
    },
    TitleSet(std::result::Result<acp::SetSessionTitleResponse, agent_client_protocol::Error>),
    /// The answer to the prompt numbered `prompt` ([`AgentThread::prompt_in_flight`]).
    PromptFinished {
        prompt: u64,
        result: std::result::Result<acp::PromptResponse, agent_client_protocol::Error>,
        antigravity_failure: Option<antigravity_outcome::AntigravityTurnFailure>,
    },
    /// The agent hasn't answered the prompt `prompt` [`STOP_TIMEOUT`] after it was asked to
    /// stop its turn.
    StopOverdue {
        prompt: u64,
    },
    /// The turn of the prompt `prompt` ends as stopped, without the agent's answer.
    PromptAbandoned {
        prompt: u64,
    },
    /// The pause's marker made it through the SDK.
    PauseMarker,
    /// The answer to an adopted agent's prompt arrived, after what the agent sent before it.
    AnswerMarker,
    /// A pause that was called off finished; the connection resumes.
    PauseCalledOff(Parked),
    /// An adopted agent's new connection is ready.
    #[cfg(unix)]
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
    /// An agent on ACP v2 couldn't resume the session given.
    ResumeFailed {
        session: String,
    },
    /// The agent called off a request that waits for its session to be resumed.
    WaitingRequestCancelled(u64),
    /// An agent on ACP v2 reported its foreground work in the session given, and the
    /// `background` items it listed, if it listed them.
    AgentState {
        session: String,
        state: AgentState,
        background: Option<Vec<Value>>,
    },
    /// [`BACKGROUND_RESULT_GRACE`] passed since the background work with this count ended.
    BackgroundResultOverdue(u64),
    /// The agent took in a message sent into its turn, in the session given: the one of this
    /// [`SteeredPrompt::id`], or the oldest.
    SteeredTaken {
        session: String,
        prompt: Option<u64>,
    },
    /// An agent on ACP v2 assigned an id to a prompt the thread already inserted locally.
    PromptMessageId {
        session: String,
        message_id: String,
    },
    /// An agent on ACP v2 announced or changed a cursor in the session given, or rewound it.
    CursorNoticed {
        session: String,
        notice: CursorNotice,
    },
    /// A `session/rewind` request completed.
    RewindFinished {
        session: acp::SessionId,
        result: Result<()>,
    },
    /// The agent pushed a snapshot of its quota (`quota/status_update`).
    QuotaUpdated(Vec<acp::QuotaPool>),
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
    /// The id its client gave it ([`ThreadState::message_marks`]).
    message_id: Option<u64>,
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
    /// The user's queued message it is, shown as steering until the agent takes it in
    /// ([`ThreadState::steering_messages`]). agentZ's own messages (tasks' results, agents'
    /// messages) aren't the user's to show there.
    steering: Option<u64>,
    parts: Vec<MessagePart>,
    /// The agent that sent it, when not the user (`prompts_from_agents`).
    from: Option<projects::ThreadCreator>,
    /// The notice of ended tasks it is, marked as one once the agent has it.
    notice: Option<TaskNotice>,
    /// The agent took it in, and it shows in the thread.
    taken: bool,
    /// How many of the agent's waits ended for it ([`AgentThread::message_ends_wait`]).
    waits_ended: u8,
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
    /// The command the agent runs, for its next start and its terminal logins. Never in `view`,
    /// which clients and the transcript get: its environment holds the account's API key or
    /// login token, its exit's password, agentZ's tool credential and whatever secrets the user
    /// gave the agent.
    command: Option<AgentCommand>,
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
    /// Messages sent into the turn before the agent worked on its prompt, which go once it
    /// does ([`Self::prompt_started`]): one sent ahead of the prompt, or taken in before it
    /// (`agy acp` takes the prompts it has in any order), would run before what it steers.
    steers_before_prompt: Vec<AfterTurn>,
    /// The agent has shown work on the turn's prompt since it was sent, or no prompt waits.
    prompt_started: bool,
    /// The first entry that changed since the server last sent this thread's changes, so it
    /// doesn't compare a long conversation's every entry on each update.
    entries_changed_from: Option<usize>,
    /// The handoffs that went with the prompt in flight, taken from
    /// [`ThreadState::pending_handoffs`]. They go back there if the prompt fails, for the next
    /// message to bring.
    handoff_in_flight: Vec<PendingHandoff>,
    /// Who answers the thread's turns, for their records ([`TurnTime::agent`]).
    agent: Option<ThreadAgent>,
    /// The version of its agent the server started it on, to tell once another is installed.
    agent_version: Option<SharedString>,
    /// How the turn ending ended, for its record.
    turn_outcome: TurnOutcome,
    /// What it failed with, when it did.
    turn_failure: Option<FailedTurn>,
    /// The turn running, or about to, is the user's Retry of the last message.
    retrying: bool,
    /// What the last turn's quota-exceeded error said ([`Self::quota_exceeded`]).
    quota_exceeded: Option<QuotaExceeded>,
    /// Announced rewind cursors and ACP message ids for the live session.
    cursors: SessionCursors,
    /// In-flight `session/rewind` waiting for `session_rewound` and its response.
    pending_rewind: Option<PendingRewind>,
    /// The user's last message, as it went to the agent, to send again if it doesn't get
    /// through ([`ThreadState::failed_message`]).
    last_message: Option<SentMessage>,
    /// Given to the agent with every session it opens.
    mcp_servers: Vec<acp::McpServer>,
    /// What each session is told with its first prompt ([`Self::set_instructions`]).
    instructions: Option<String>,
    /// What the agent was told, in which session, kept with the transcript.
    instructions_delivered: Option<DeliveredInstructions>,
    /// Where images the agent shows or replays are kept, for messages to link to.
    attachments: Option<Attachments>,
    terminal_host: Option<TerminalHost>,
    mcp_host: Option<McpHost>,
    turn_hook: Option<TurnHook>,
    /// Set by [`Self::cancel`] for the turn in flight, in case its prompt hasn't gone out yet.
    turn_cancelled: Option<Arc<AtomicBool>>,
    /// The turn started while its prompt waited for the session or its settings
    /// ([`Self::name_waiting_turn`]).
    turn_waits_for_session: bool,
    /// The number of the last prompt sent. An adopted agent's prompt in flight is 0.
    prompts_sent: u64,
    /// The prompt whose answer ends the turn, until it's answered or its turn was ended
    /// without it ([`Self::cancel`]): an answer to any other is too late to count.
    prompt_in_flight: Option<u64>,
    /// Set once the prompt in flight's turn ended without its answer, so the answer, if it
    /// ever comes, takes no checkpoint of its own.
    prompt_abandoned: Option<Arc<AtomicBool>>,
    /// Why the turn being stopped fails, once its prompt is answered ([`Self::fail_turn`]).
    failing_turn: Option<String>,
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
    /// ACP `auth/status` or `auth/status_update` received before `Connected` (for instance, an
    /// `auth/status_update` notification sent right after `initialize` while the initial
    /// `auth/status` request is still in flight), held until `connection` and `auth_methods` are
    /// ready so `authenticate` isn't called and dropped before the connection exists.
    pending_auth_status: Option<AuthStatus>,
    /// Whether an `auth/status_update` or login transition superseded a pending initial
    /// `auth/status` probe.
    auth_status_updated: bool,
    /// The agent is asked for ACP v2 before v1 (Settings › General › Experimental), for each
    /// start of it.
    acp_v2: bool,
    /// The agent is told agentZ takes its predicted next prompts (Settings › General ›
    /// Experimental), for each start of it.
    prompt_suggestions: bool,
    /// The login method that reads a key from the agent's environment, which clients are asked
    /// for ([`Self::set_key_method`]).
    key_method: Option<acp::AuthMethodId>,
    /// A login method that runs the agent's terminal login in its place, with that one
    /// ([`Self::set_terminal_login`]).
    terminal_login: Option<(acp::AuthMethodId, acp::AuthMethodId)>,
    /// The login to start once the restarted agent is up ([`Self::restart_with`]).
    authenticate_once_connected: Option<acp::AuthMethodId>,
    /// The logout asked for while the agent was starting ([`Self::logout`]).
    logout_once_connected: bool,
    /// The restarted agent waits for the user to log in instead of opening a session
    /// ([`Self::started_login_unasked`]).
    waits_for_login: bool,
    defaults: SessionDefaults,
    /// The options the agent listed before this thread's sessions ([`Self::set_listed_options`]).
    listed_options: Vec<acp::SessionConfigOption>,
    /// The session's settings as the thread last had them, kept with its transcript and
    /// applied to each session it opens ([`Self::apply_choices`]).
    choices: Option<SessionDefaults>,
    /// What the user's edits of earlier messages replaced, kept with its transcript: the
    /// view has only where they were ([`ThreadState::edits`]).
    replaced: Vec<ReplacedPart>,
    /// The settings being applied to the session that just opened.
    choices_run: Option<choices::ChoicesRun>,
    /// The model the session last really reported ([`AgentThreadEvent::ModelReported`]), so a
    /// reported change of only its offers doesn't read as a new model. Reset for each session.
    reported_model: Option<String>,
    /// The effort a launch asked for ([`Self::require_launch_effort`]), as the user named it:
    /// once the session's settings settle, the model must be at it or the launch fails.
    required_effort: Option<String>,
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
    /// When the running agent got its first message ([`Self::left_commands_running`]).
    #[cfg(unix)]
    first_prompt_at: Option<u64>,
    /// A pause in progress (see [`Self::pause`]).
    pausing: Option<Arc<Mutex<PauseSlot>>>,
    /// An adopted agent's session, open once its new connection is.
    #[cfg(unix)]
    pending_session: Option<acp::SessionId>,
    /// The thread has its whole conversation: from its [`Transcript`], or since a session
    /// opened. What the agent replays as the session loads again is dropped then, as t3code
    /// drops it.
    has_conversation: bool,
    /// The server is reading what it kept of the conversation, which the session waits for:
    /// opened sooner, the agent's replay would add to entries the read then replaces.
    transcript_pending: bool,
    /// Updates marked while the transcript read was in flight, applied where its entries end.
    pending_agent_updates: Vec<AgentUpdate>,
    /// The session is loading, and what the agent replays is dropped.
    dropping_replay: bool,
    /// A session is opening: what comes in one is its history, until the agent says that's
    /// over ([`Self::replay_completed`]), and the states it reports are for once it's open
    /// ([`Self::opening_states`]).
    opening_session: bool,
    /// The session is active still though the agent failed to resume it, on ACP v2, and what
    /// it asks waits until it's resumed.
    interrupted_session: Option<InterruptedSession>,
    /// Counts changes to what [`Self::transcript`] gives, so the server saves it only when it
    /// changed.
    conversation_revision: u64,
    /// The [`Self::conversation_revision`] the user's last message made.
    user_message_revision: u64,
    /// The agent works without a prompt, as it reports on ACP v2 (`state_update`): going on
    /// once background work it started ended, or past its prompt's answer. It ends at `idle`.
    working_on_its_own: bool,
    /// The agent's work of its own ended, and the owner's work after a turn is being done.
    own_work_ending: bool,
    /// Where the agent's work of its own started, while all it did there is compact its
    /// context ([`AgentThread::end_quiet_work_once_shown`]): the thread doesn't show it working.
    quiet_since: Option<usize>,
    /// The turn the agent's work of its own went on with, kept as it was while that work is
    /// quiet, to put back if it ends quiet.
    reopened_turn: Option<TurnTime>,
    /// The agent's next message starts an entry of its own rather than going on with the last.
    new_message_due: bool,
    /// The streaming message id (ACP `messageId` or Devin's `cognition.ai/streamingMessageId`)
    /// of the entry currently being streamed, so distinct messages/thoughts don't glue together.
    last_chunk_message_id: Option<String>,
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
    /// The sessions whose history an agent on ACP v2 finished replaying (`replay_complete`),
    /// and those of subagents that had none, as they just started: what comes in them next is
    /// live, even before the session's answer.
    replay_completed: HashSet<String>,
    /// The thread is a subagent's ([`Self::subagent`]): it takes no messages, and only the
    /// parent's agent stops it.
    runs_in_parent: bool,
    /// The agent's foreground work as it last reported it, on ACP v2.
    agent_state: Option<AgentState>,
    /// The tool calls whose background work the agent said it waits for
    /// (`agentz_background_wait`), which hold its turn until they end.
    awaited_tool_calls: HashSet<acp::ToolCallId>,
    /// Tool calls recognized as Antigravity's `update_steps` checklist, whose updates feed
    /// the thread's plan and are dropped instead of appearing as tool calls.
    step_plan_tool_calls: HashSet<acp::ToolCallId>,
    /// Background work the agent waited for ended while it was idle, and it's expected to go
    /// on with the result for up to [`BACKGROUND_RESULT_GRACE`].
    background_result_due: bool,
    /// Counts the times background work the agent waited for ended, so only the latest
    /// one's grace ends [`Self::background_result_due`].
    background_endings: u64,
    /// When the agent last showed work with no prompt ([`Self::unprompted_work_at`]).
    unprompted_work_at: Option<std::time::SystemTime>,
    /// That work ended with a result's cost, or the agent said so (v2).
    unprompted_work_ended: bool,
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
    /// Whether a choice made now is this thread's alone ([`Self::choosing_for_this_thread`]).
    chooses_for_this_thread: bool,
    /// What the agent still asks for in a mode that approves everything is allowed without the
    /// user ([`Self::set_approves_in_bypass`]).
    approves_in_bypass: bool,
    /// The mode the agent last said it's in. One the user just chose isn't it before the agent
    /// has taken it ([`Self::is_bypassing`]).
    confirmed_mode: Option<String>,
    /// The tool calls whose permission requests the server before this one had shown the user
    /// as it handed the agent over. They come again, and stay the user's to answer.
    shown_requests: HashSet<acp::ToolCallId>,
    /// What Claude Code blocked by itself since the user last sent something.
    blocked_actions: Vec<BlockedAction>,
    /// Changes to the agent's settings sent so far. The agent's answer to an earlier change
    /// can arrive after a later one was made, and must not undo it.
    config_changes: u64,
}

/// The agent's process id, and whether stopping the thread stops it.
#[derive(Clone)]
struct AgentProcess {
    pid: u32,
    armed: Arc<AtomicBool>,
    /// What it and all it starts carry in their environment ([`left_running`]). None for one
    /// that an older server started.
    #[cfg(unix)]
    mark: Option<String>,
    /// Keeps the job object alive for as long as the process can be stopped through it.
    #[cfg(windows)]
    job: Option<Arc<util::process::JobObject>>,
}

/// Kills the agent when dropped, unless disarmed: once it exited (its id may be reused) or
/// was handed to another server.
struct ProcessGuard(AgentProcess);

impl ProcessGuard {
    /// The agent exited by itself: its id may be reused now, so there's only what it left
    /// running to end.
    fn exited(&self) {
        if self.0.armed.swap(false, Ordering::SeqCst) {
            #[cfg(unix)]
            self.0.end_left_running();
        }
    }
}

impl Drop for ProcessGuard {
    fn drop(&mut self) {
        if self.0.armed.swap(false, Ordering::SeqCst) {
            kill(&self.0);
            #[cfg(unix)]
            self.0.end_left_running();
        }
    }
}

/// Kills the agent with what it started (Zed's `util::process::Child::kill`): agents start
/// tools and MCP servers.
#[cfg(unix)]
fn kill(process: &AgentProcess) {
    let Ok(pid) = libc::pid_t::try_from(process.pid) else {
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

/// Stops the agent's process tree through its job object; taskkill is only the fallback
/// when the process couldn't be assigned to one as it spawned.
#[cfg(windows)]
fn kill(process: &AgentProcess) {
    if let Some(job) = &process.job {
        match job.terminate() {
            Ok(()) => return,
            Err(error) => {
                log::warn!(
                    "failed to stop the agent's job (pid {}): {error:#}",
                    process.pid
                )
            }
        }
    }
    let pid = process.pid;
    match run_taskkill(pid) {
        Ok(output) if output.status.success() => {}
        Ok(output) => log::warn!(
            "failed to stop the agent (pid {pid}): {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ),
        Err(error) => log::warn!("failed to stop the agent (pid {pid}): {error}"),
    }
}

/// The fallback runs in a drop, where there is no async runtime to wait on; it is reachable
/// only when job-object assignment already failed.
#[cfg(windows)]
#[allow(
    clippy::disallowed_methods,
    reason = "a drop can't await a child process"
)]
fn run_taskkill(pid: u32) -> std::io::Result<std::process::Output> {
    std::process::Command::new("taskkill")
        .arg("/PID")
        .arg(pid.to_string())
        .args(["/T", "/F"])
        .output()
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
    /// [`AgentThread::command`]. None from 0.8.3, which had it in `view`.
    #[serde(default)]
    command: Option<AgentCommand>,
    session_id: acp::SessionId,
    previous_session: Option<acp::SessionId>,
    pending_title: Option<String>,
    mcp_servers: Vec<acp::McpServer>,
    defaults: SessionDefaults,
    /// [`AgentThread::choices`].
    #[serde(default)]
    choices: Option<SessionDefaults>,
    /// [`AgentThread::replaced`].
    #[serde(default)]
    replaced: Vec<ReplacedPart>,
    stderr_lines: Vec<String>,
    pid: u32,
    /// [`AgentProcess::mark`].
    #[serde(default)]
    mark: Option<String>,
    /// [`AgentThread::first_prompt_at`].
    #[serde(default)]
    first_prompt_at: Option<u64>,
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
    /// [`AgentThread::instructions_delivered`].
    #[serde(default)]
    instructions_delivered: Option<DeliveredInstructions>,
    /// [`AgentThread::agent`].
    #[serde(default)]
    agent: Option<ThreadAgent>,
    /// [`AgentThread::agent_version`].
    #[serde(default)]
    agent_version: Option<SharedString>,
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
    /// [`AgentThread::step_plan_tool_calls`].
    #[serde(default)]
    step_plan_tool_calls: HashSet<acp::ToolCallId>,
    /// [`AgentThread::steers_with_prompts`].
    #[serde(default)]
    steers_with_prompts: bool,
    /// [`AgentThread::synthesizes_yolo`].
    #[serde(default)]
    synthesizes_yolo: bool,
    /// [`AgentThread::synthetic_yolo`].
    #[serde(default)]
    synthetic_yolo: bool,
    /// [`AgentThread::shown_requests`].
    #[serde(default)]
    shown_requests: HashSet<acp::ToolCallId>,
    /// [`AgentThread::blocked_actions`].
    #[serde(default)]
    blocked_actions: Vec<BlockedAction>,
}

/// A thread's agent, handed to another server: the snapshot and the agent's pipes.
#[cfg(unix)]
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
            command: None,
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
            steers_before_prompt: Vec::new(),
            prompt_started: true,
            entries_changed_from: Some(0),
            handoff_in_flight: Vec::new(),
            agent: None,
            agent_version: None,
            turn_outcome: TurnOutcome::Completed,
            turn_failure: None,
            retrying: false,
            quota_exceeded: None,
            cursors: SessionCursors::default(),
            pending_rewind: None,
            last_message: None,
            mcp_servers: Vec::new(),
            instructions: None,
            instructions_delivered: None,
            attachments: None,
            terminal_host: None,
            mcp_host: None,
            turn_hook: None,
            turn_cancelled: None,
            turn_waits_for_session: false,
            prompts_sent: 0,
            prompt_in_flight: None,
            prompt_abandoned: None,
            failing_turn: None,
            stderr_lines: VecDeque::new(),
            opens_session: true,
            session_proves_login: true,
            checked_logged_in: None,
            pending_auth_status: None,
            auth_status_updated: false,
            acp_v2: false,
            prompt_suggestions: false,
            key_method: None,
            terminal_login: None,
            authenticate_once_connected: None,
            logout_once_connected: false,
            waits_for_login: false,
            defaults: SessionDefaults::default(),
            listed_options: Vec::new(),
            choices: None,
            replaced: Vec::new(),
            choices_run: None,
            reported_model: None,
            required_effort: None,
            events: Vec::new(),
            runtime,
            messages,
            generation: next_generation(),
            tasks: JoinSet::new(),
            wire: None,
            process: None,
            adopted_process: None,
            #[cfg(unix)]
            first_prompt_at: None,
            pausing: None,
            #[cfg(unix)]
            pending_session: None,
            has_conversation: false,
            transcript_pending: false,
            pending_agent_updates: Vec::new(),
            dropping_replay: false,
            opening_session: false,
            interrupted_session: None,
            conversation_revision: 0,
            user_message_revision: 0,
            working_on_its_own: false,
            own_work_ending: false,
            quiet_since: None,
            reopened_turn: None,
            new_message_due: false,
            last_chunk_message_id: None,
            subagent_sessions: HashMap::new(),
            stoppable_subagents: HashSet::new(),
            subagent_messages: HashMap::new(),
            subagent_answers: HashSet::new(),
            replay_completed: HashSet::new(),
            runs_in_parent: false,
            agent_state: None,
            awaited_tool_calls: HashSet::new(),
            step_plan_tool_calls: HashSet::new(),
            background_result_due: false,
            background_endings: 0,
            unprompted_work_at: None,
            unprompted_work_ended: false,
            opening_states: HashMap::new(),
            steered_prompts: VecDeque::new(),
            next_steered_prompt: 0,
            steers_with_prompts: false,
            synthesizes_yolo: false,
            synthetic_yolo: false,
            chooses_for_this_thread: false,
            approves_in_bypass: false,
            confirmed_mode: None,
            shown_requests: HashSet::new(),
            blocked_actions: Vec::new(),
            config_changes: 0,
        };
        (this, inbox)
    }

    /// MCP servers for the agent to start with its sessions. Set it right after starting: the
    /// session opens once the agent has connected.
    pub fn set_mcp_servers(&mut self, mcp_servers: Vec<acp::McpServer>) {
        self.mcp_servers = mcp_servers;
    }

    /// What the agent is asked for from its next start on, as [`Self::start`] takes them: for
    /// an adopted agent, whose snapshot doesn't bring them, as the switches may have changed.
    pub fn set_asks_for(&mut self, acp_v2: bool, prompt_suggestions: bool) {
        self.acp_v2 = acp_v2;
        self.prompt_suggestions = prompt_suggestions;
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

    /// A card the server raised for the user to answer, for clients to see
    /// ([`agentz_protocol::thread::SetupCard`]).
    pub fn raise_setup_card(&mut self, card: agentz_protocol::thread::SetupCard) {
        self.view.state.setup_cards.push(card);
    }

    /// Moves a card's kind to its next step — a login's session once it started, a sign-in's
    /// failure — while it's open. False if there's no open card of that id.
    pub fn update_setup_card(&mut self, id: u64, kind: agentz_protocol::thread::SetupKind) -> bool {
        match self
            .view
            .state
            .setup_cards
            .iter_mut()
            .find(|card| card.id == id)
        {
            Some(card) if card.outcome.is_none() => {
                card.kind = kind;
                true
            }
            _ => false,
        }
    }

    /// Folds the card to `outcome` ("You allowed it", "Not answered", …). False if there's no
    /// open card of that id.
    pub fn answer_setup_card(&mut self, id: u64, outcome: &str) -> bool {
        match self
            .view
            .state
            .setup_cards
            .iter_mut()
            .find(|card| card.id == id)
        {
            Some(card) if card.outcome.is_none() => {
                card.outcome = Some(outcome.to_string());
                true
            }
            _ => false,
        }
    }

    /// The events since the last call, oldest first.
    pub fn take_events(&mut self) -> Vec<AgentThreadEvent> {
        std::mem::take(&mut self.events)
    }

    /// Records a skill the agent left in its account's folder this turn: its notice anchors
    /// after the turn's last entry (design/skills-sharing topic 2 B).
    pub fn made_skill(&mut self, skill: agentz_protocol::skills::FoundSkill) {
        self.view.state.made_skills.push(MadeSkill {
            entry: self.view.entries.len(),
            skill,
        });
    }

    /// Removes the "made the skill" notices for the skill at `path` — adopted or dismissed.
    /// `true` if any went.
    pub fn remove_made_skill(&mut self, path: &std::path::Path) -> bool {
        let had = self.view.state.made_skills.len();
        self.view
            .state
            .made_skills
            .retain(|made| made.skill.path != path);
        had != self.view.state.made_skills.len()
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

    /// Whether the agent answered `initialize` with ACP v2.
    fn is_v2(&self) -> bool {
        self.wire.as_ref().is_some_and(Wire::is_v2)
    }
}

fn error_message(error: &agent_client_protocol::Error) -> String {
    match &error.data {
        Some(data) => format!("{} ({data})", error.message),
        None => error.message.clone(),
    }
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

#[cfg(test)]
mod tests;
