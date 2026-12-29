//! A thread's conversation as the server keeps it and clients see it.

mod edits;
mod elicitation;
mod entries;
mod file_diff;
mod handoff;
mod login;
mod markdown;
mod message_text;
mod model_switch;
mod secret_request;
mod setup_card;
mod text_edit;
mod update;
pub mod web_results;
mod window;

pub use edits::{EditMark, ReplacedPart, replaced_message_count};
pub use elicitation::{
    Elicitation, FormQuestion, PermissionOption, PermissionRequest, form_answer, form_questions,
    other_field_of, property_title, recommended_choice,
};
pub use entries::{
    BackgroundTask, BackgroundTaskKind, Compaction, Entry, ImageSize, KeyedPlan, MessageMark,
    ModeSwitch, PlanContent, PlanItem, QueuedMessage, SessionNotice, ToolAnswer, ToolCall,
    ToolLink,
};
pub use file_diff::{DiffLineKind, FileDiff};
pub use handoff::{
    HANDOFF_BUDGET, HANDOFF_OPENING, HandoffMark, HandoffSource, PendingHandoff, compacted_handoff,
    edit_handoff, fork_handoff, handoff_budget, mentioned_thread, merge_handoff, session_handoff,
    subchat_handoff, switch_handoff, without_handoff,
};
pub use login::{
    AuthAccount, AuthStatus, LoginInput, api_key_meta, gateway_meta, login_code, login_input,
    logs_in_through_terminal, terminal_login_command,
};
pub use markdown::thread_markdown;
pub use message_text::{is_slash_command, trim_message_start, trim_message_text};
pub use model_switch::{ModelChoice, ModelSwitch, TurnModelChange, note_model_change};
pub use secret_request::{
    SECRET_ANSWER_FAILED, SECRET_NOT_STORED, SECRET_REQUEST_ANSWERED, SECRET_REQUEST_ENDED,
    SECRET_REQUEST_GONE, SecretAnswer, SecretField, SecretRequest, SecretStatus, SecretValue,
    is_web_address, secret_answer_error,
};
pub use setup_card::{SetupAnswer, SetupCard, SetupKind};
pub use text_edit::{TextEdit, TextsEdit};
pub use update::{ListChange, RawInputChange, StateChange, ThreadUpdate, ToolCallEdit};
pub use window::{
    ElidedBody, EntryPage, HeldBodies, INLINE_BODY_BYTES, ThreadWindow, TurnOutline, WINDOW_BYTES,
    WINDOW_ENTRIES, hold_bodies, hold_calls, hold_page, hold_page_turns, hold_update, hold_window,
    preview_entry,
};

use std::path::PathBuf;
use std::time::SystemTime;

use agent_client_protocol::v1::schema as acp;
use gpui_shared_string::SharedString;
use serde::{Deserialize, Serialize};

use crate::agents::AgentCommand;
use projects::ThreadCreator;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum ConnectionStatus {
    #[default]
    Connecting,
    /// The agent is running but needs the user to log in before a session can start.
    AuthRequired,
    Ready,
    Failed(SharedString),
}

/// Context-window usage reported by the agent.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ContextUsage {
    pub used: u64,
    pub size: u64,
}

/// What tells one login from another: see [`AuthStatus::identity`].
pub use projects::LoginIdentity;

/// How the thread's ACP session was set up when the agent started.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SessionRestore {
    /// A brand-new conversation.
    New,
    /// The previous session was loaded and the agent replayed its history.
    Loaded,
    /// The previous session continues, but the agent can't show its earlier messages.
    ResumedWithoutHistory,
    /// The previous session couldn't be restored, so a new one was started.
    Unavailable,
    /// A fork of the session of the thread it was forked from (ACP's `session/fork`): the
    /// agent knows that conversation, which it doesn't replay.
    Forked,
}

/// Why the thread's new session is without its conversation ([`ThreadState::lost_history`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LostHistory {
    /// The agent is logged in to another account than the one the session was used with.
    AccountChanged,
    /// The agent didn't say why.
    Unexplained,
}

/// Settings applied to new sessions (not to loaded ones), as Zed's per-agent defaults are.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SessionDefaults {
    pub mode: Option<acp::SessionModeId>,
    pub config_options: Vec<(acp::SessionConfigId, acp::SessionConfigOptionValue)>,
}

/// Everything about a thread except its entries, which are sent separately because they grow.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ThreadState {
    pub agent_name: SharedString,
    pub status: ConnectionStatus,
    /// The plan shown: the items of the agent's plan (ACP's `plan`), or of the plan by id it
    /// changed last ([`Self::plans`]).
    pub plan: Vec<PlanItem>,
    /// The agent's plans by id, the one it changed last at the end.
    pub plans: Vec<KeyedPlan>,
    /// Settings the agent exposes for this session (model, effort, mode, …).
    pub config_options: Vec<acp::SessionConfigOption>,
    /// What the session is being set to as it opens, until it's all in: the thread's own last
    /// choices, or its account's defaults. Meanwhile `config_options` is still the agent's own
    /// (its default model, and that model's efforts), which isn't what the thread runs on, so
    /// clients show these over it.
    #[serde(default)]
    pub opening_choices: Option<SessionDefaults>,
    /// Session modes from agents that predate config options.
    pub modes: Option<acp::SessionModeState>,
    pub session_restore: Option<SessionRestore>,
    /// The previous session couldn't be restored, so the agent doesn't know the conversation.
    /// Messages fail ([`FailedMessage::LostHistory`]) rather than go to it, until the user
    /// resends one with the conversation ([`crate::Request::RetryMessage`]).
    pub lost_history: Option<LostHistory>,
    pub permission_requests: Vec<PermissionRequest>,
    pub capabilities: acp::AgentCapabilities,
    /// Whether the agent takes messages into a running turn: on ACP v2, a prompt sent while
    /// one runs, which the agent takes in when it's ready.
    pub supports_steering: bool,
    pub auth_methods: Vec<acp::AuthMethod>,
    pub auth_error: Option<SharedString>,
    /// What the agent said when it asked for a login, if more than "authentication
    /// required": Factory Droid gives its pairing code here.
    pub auth_description: Option<SharedString>,
    /// The login method whose `authenticate` is in flight. Browser logins wait in it until
    /// the user finishes in the browser.
    pub authenticating: Option<acp::AuthMethodId>,
    /// Links the agent printed while logging in. They are how to finish when the agent's
    /// machine can't open a browser itself (a remote machine).
    pub auth_links: Vec<SharedString>,
    /// A one-time code the agent printed while logging in, to enter on the page it links to
    /// (a device login).
    pub auth_code: Option<SharedString>,
    /// The conversations to go with the next message, in the order they go, while they wait for
    /// one: what the thread's new agent or account hasn't seen ([`HandoffSource::Agent`]), the
    /// conversation a fork starts with or a new session couldn't load, and forks merged back.
    /// Each stays until the agent takes a message with it.
    #[serde(default)]
    pub pending_handoffs: Vec<PendingHandoff>,
    /// Where handoffs went with messages, in order: the conversation shows each one there.
    #[serde(default)]
    pub handoffs: Vec<HandoffMark>,
    /// Where the agent was updated, in order: the conversation shows a divider at each.
    #[serde(default)]
    pub agent_updates: Vec<AgentUpdate>,
    /// The MCP sign-in cards the conversation shows, each anchored after the tool call
    /// whose request needs it (design/mcp-auth topics 3+4).
    #[serde(default)]
    pub mcp_sign_in_cards: Vec<crate::mcp_sign_in::McpSignInCard>,
    /// Where the user edited an earlier message and the conversation from it on was replaced,
    /// in order. What each replaced stays on the server ([`ReplacedPart`]).
    #[serde(default)]
    pub edits: Vec<EditMark>,
    /// The page the agent tried to open in a browser while logging in, on a machine agentZ
    /// reaches over SSH. A browser there isn't one the user sees, so agentZ gives agents its own
    /// `xdg-open`, which hands the page to the clients to open instead.
    pub login_page: Option<SharedString>,
    /// The account the agent reported, if it reports one.
    pub auth_status: Option<AuthStatus>,
    /// Requests for input from the agent, oldest first.
    pub elicitations: Vec<Elicitation>,
    /// Secrets the agent asked for with `request_secret`, oldest first: the pending ones show
    /// as cards, the rest as their tool calls' outcomes. None holds a value.
    #[serde(default)]
    pub secret_requests: Vec<SecretRequest>,
    /// The agent's notices that haven't been dismissed, oldest first.
    #[serde(default)]
    pub notices: Vec<SessionNotice>,
    /// Cards the server raised for the user to answer, open until `outcome` folds them
    /// ([`SetupCard`], answered by [`crate::Request::AnswerSetupCard`]).
    #[serde(default)]
    pub setup_cards: Vec<SetupCard>,
    /// The message the agent predicts the user sends next, offered in the empty composer
    /// (ACP's `prompt_suggestions_update`, t3code's prompt suggestion). Not saved, as an
    /// agent doesn't replay it: the next turn withdraws it.
    #[serde(default)]
    pub prompt_suggestion: Option<SharedString>,
    /// The command the agent was started with, for its terminal login methods.
    pub command: Option<AgentCommand>,
    pub cwd: PathBuf,
    pub usage: Option<ContextUsage>,
    pub cost: Option<acp::Cost>,
    pub available_commands: Vec<acp::AvailableCommand>,
    pub turn_started_at: Option<SystemTime>,
    /// How many entries there were when the turn in progress started: the user messages after
    /// them were sent into it ([`ThreadView::steered_messages`]).
    #[serde(default)]
    pub turn_started_entries: usize,
    /// The model and effort the turn in progress started on, which it's named by while it
    /// runs and once it ends (`design/composer-subthreads`, topic 5 A).
    #[serde(default)]
    pub turn_started_on: Option<ModelChoice>,
    /// The user's changes of the model or effort while the turn in progress runs, in order:
    /// a divider where each was made. They go with its record once it ends
    /// ([`TurnTime::model_changes`]).
    #[serde(default)]
    pub turn_model_changes: Vec<TurnModelChange>,
    /// How long each turn that ended here took, by where its entries ended (t3code's turn
    /// time under the answer). Turns replayed from history have none.
    #[serde(default)]
    pub finished_turns: Vec<TurnTime>,
    pub last_stop_reason: Option<acp::StopReason>,
    pub turn_error: Option<SharedString>,
    /// A validated Google account verification link when Antigravity stopped a turn asking for
    /// one (`VALIDATION_REQUIRED`), so the app can offer a "Verify Google Account" button.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verification_url: Option<SharedString>,
    /// The user's last message didn't get through, and Retry sends it again
    /// ([`crate::Request::RetryMessage`]).
    pub failed_message: Option<FailedMessage>,
    /// The outcome of the last log in or out on a connection made only for that.
    pub login_notice: Option<SharedString>,
    /// What the agent says about itself when it starts.
    pub agent_info: Option<acp::Implementation>,
    /// Whether the agent let a session open (logged in) or asked for a login. ACP has no way to
    /// ask directly, so this is the closest status there is. `None` until known.
    pub logged_in: Option<bool>,
    /// User messages that an agent sent (through MCP or the CLI) rather than the user, by
    /// entry index, in order. A list rather than a map: integer map keys don't survive serde's
    /// buffering of the protocol's untagged fallbacks.
    pub prompts_from_agents: Vec<(usize, ThreadCreator)>,
    /// User messages that tell the agent its delegated tasks ended, by entry index, in order.
    /// They go in the user's place, as nothing else starts a turn while an agent is idle, but
    /// they aren't the user's, so they aren't shown.
    #[serde(default)]
    pub task_notices: Vec<usize>,
    /// The delegated tasks each task notice announces, by its entry index, in order, so the
    /// app can show their results with it. A list for the same reason as
    /// `prompts_from_agents`.
    #[serde(default)]
    pub announced_tasks: Vec<(usize, Vec<projects::ThreadId>)>,
    /// When each user message sent here went, by entry index, in order (t3code's time under
    /// the message). Messages replayed from history have none.
    #[serde(default)]
    pub sent_times: Vec<(usize, SystemTime)>,
    /// Messages waiting for the agent to be free, first to go first. The server keeps them
    /// across restarts of the app and of itself.
    #[serde(default)]
    pub queued_messages: Vec<QueuedMessage>,
    /// The first queued message steers: the turn ends once the agent's current step is done,
    /// and it goes then.
    #[serde(default)]
    pub steering_queued: bool,
    /// The user's latest messages that clients gave ids, and those the agent hasn't taken in
    /// yet, oldest first ([`MessageMark`]): a few read ones, so a client sees its own land,
    /// and every unread one.
    #[serde(default)]
    pub message_marks: Vec<MessageMark>,
    /// Queued messages sent into the agent's turn that it hasn't taken in yet, oldest first.
    /// The queue shows them as steering until they show in the thread.
    #[serde(default)]
    pub steering_messages: Vec<QueuedMessage>,
    /// What the agent left running past its turn, oldest first (ACP v2's `background`).
    #[serde(default)]
    pub background_tasks: Vec<BackgroundTask>,
    /// The thread's worktree or pasture being made, holding its first message until the agent
    /// starts there.
    #[serde(default)]
    pub workspace_setup: Option<crate::workspace::WorkspaceSetup>,
    /// Skills the agent left in its account's folder during turns, each with its "made the
    /// skill" notice until it's adopted or dismissed (design/skills-sharing topic 2 B).
    #[serde(default)]
    pub made_skills: Vec<MadeSkill>,
}

/// A skill an agent made during a turn, and where its notice sits.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MadeSkill {
    /// The entries' count when the turn that made it ended: its notice anchors after the
    /// turn's last entry.
    pub entry: usize,
    pub skill: crate::skills::FoundSkill,
}

/// A thread's state and entries, with the read API both the server's thread and the clients'
/// copies offer.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ThreadView {
    pub state: ThreadState,
    pub entries: Vec<Entry>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurnTime {
    /// The number of entries when it started: its entries come after. 0 on turns from before
    /// it was recorded.
    #[serde(default)]
    pub entries_start: usize,
    /// The number of entries when it ended: its entries come before.
    pub entries_end: usize,
    pub duration: std::time::Duration,
    /// Who answered it. Missing on turns from before it was recorded.
    #[serde(default)]
    pub agent: Option<ThreadAgent>,
    /// The model it started on, as the agent names it.
    #[serde(default)]
    pub model: Option<String>,
    /// The reasoning effort it started on, for agents that have the setting.
    #[serde(default)]
    pub effort: Option<String>,
    /// The user's changes of the model or effort while it ran, in order: `model` and `effort`
    /// are what it started on, and the last change's `to` what it ended on.
    #[serde(default)]
    pub model_changes: Vec<TurnModelChange>,
    #[serde(default)]
    pub outcome: TurnOutcome,
    /// When it ended, for how long it went on after a message sent into it. Missing on turns
    /// from before it was recorded.
    #[serde(default)]
    pub ended_at: Option<SystemTime>,
    /// What it failed with, for a [`TurnOutcome::Failed`] one. Missing on turns from before
    /// it was recorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<FailedTurn>,
}

/// What a turn failed with, kept in its record so the conversation says it where the reply
/// stopped (`design/small-and-wide`, topic 37 A).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FailedTurn {
    pub kind: projects::TurnFailure,
    /// The error, in the agent's own words.
    pub message: String,
    /// Where the user verifies their Google account, when that's what it takes
    /// ([`ThreadState::verification_url`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verification_url: Option<String>,
}

/// How a turn ended.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TurnOutcome {
    #[default]
    Completed,
    /// The user stopped it.
    Stopped,
    /// The agent's prompt failed ([`ThreadState::turn_error`]).
    Failed,
    /// The agent refused to respond (ACP's stop reason `refusal`).
    Refused,
    /// The agent stopped at its output-token limit (ACP's `max_tokens`).
    OutputLimit,
}

/// Where the thread's agent started again on a new version of itself, for the conversation's
/// divider: after the entries before `entry`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentUpdate {
    pub entry: usize,
    pub agent_id: String,
    pub name: String,
    pub version: String,
}

/// An agent on one of its accounts, as a thread goes on with it: who answered a turn, and
/// whom a handoff went from and to.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ThreadAgent {
    pub agent_id: String,
    pub name: String,
    /// `None` is the External account.
    pub account: Option<projects::AccountId>,
}

impl ThreadAgent {
    /// Whether it's the same agent on the same account.
    pub fn is(&self, other: &ThreadAgent) -> bool {
        self.agent_id == other.agent_id && self.account == other.account
    }
}

impl ThreadView {
    /// The record of the turn that `index` belongs to, if it ended here.
    pub fn turn_record(&self, index: usize) -> Option<&TurnTime> {
        self.state
            .finished_turns
            .iter()
            .find(|turn| turn.entries_end > index)
            .filter(|turn| turn.entries_start <= index)
    }

    /// The conversation before the entry at `end`, as one of its own: those entries and what's
    /// said of them, with nothing of the session or of a turn still running.
    pub fn before(&self, end: usize) -> ThreadView {
        fn kept<T: Clone>(items: &[T], keeps: impl Fn(&T) -> bool) -> Vec<T> {
            items.iter().filter(|item| keeps(item)).cloned().collect()
        }
        let state = &self.state;
        ThreadView {
            entries: self.entries[..end].to_vec(),
            state: ThreadState {
                finished_turns: kept(&state.finished_turns, |turn| turn.entries_end <= end),
                prompts_from_agents: kept(&state.prompts_from_agents, |(entry, _)| *entry < end),
                task_notices: kept(&state.task_notices, |entry| *entry < end),
                announced_tasks: kept(&state.announced_tasks, |(entry, _)| *entry < end),
                sent_times: kept(&state.sent_times, |(entry, _)| *entry < end),
                handoffs: kept(&state.handoffs, |mark| mark.entry < end),
                agent_updates: kept(&state.agent_updates, |mark| mark.entry < end),
                ..ThreadState::default()
            },
        }
    }

    /// The user messages sent into a turn while it ran (steered), by entry index, in order:
    /// those after a turn's first entry, ended or running. Turns from before their first
    /// entry was recorded have none.
    pub fn steered_messages(&self) -> Vec<usize> {
        (0..self.entries.len())
            .filter(|index| self.is_steered_message(*index))
            .collect()
    }

    /// Whether the entry at `index` is one of [`Self::steered_messages`].
    pub fn is_steered_message(&self, index: usize) -> bool {
        let start = self.state.turn_started_entries;
        matches!(self.entries.get(index), Some(Entry::UserMessage(_)))
            && ((start > 0 && index >= start && self.is_working())
                || self
                    .turn_record(index)
                    .is_some_and(|turn| turn.entries_start > 0))
    }

    /// How long the turn that `index` belongs to took, if it ended here.
    pub fn turn_time(&self, index: usize) -> Option<std::time::Duration> {
        self.turn_record(index).map(|turn| turn.duration)
    }

    /// The handoff that went with the user message at `index`, if one did.
    pub fn handoff_mark(&self, index: usize) -> Option<&HandoffMark> {
        self.handoff_marks(index).next()
    }

    /// The handoffs that went with the user message at `index`, in the order they went.
    pub fn handoff_marks(&self, index: usize) -> impl Iterator<Item = &HandoffMark> {
        self.state
            .handoffs
            .iter()
            .filter(move |mark| mark.entry == index)
    }

    /// The name of the agent that answered at `index`: the turn's, or for turns from before
    /// agents were recorded, the agent the first switch went from, or else `default`.
    fn answered_by<'a>(&'a self, index: usize, default: &'a str) -> &'a str {
        if let Some(agent) = self.turn_record(index).and_then(|turn| turn.agent.as_ref()) {
            return &agent.name;
        }
        self.state
            .handoffs
            .iter()
            .find_map(|mark| match &mark.source {
                HandoffSource::Agent { from, .. } if mark.entry > index => Some(from.name.as_str()),
                _ => None,
            })
            .unwrap_or(default)
    }
}

impl ThreadView {
    pub fn agent_name(&self) -> &SharedString {
        &self.state.agent_name
    }

    /// The agent that sent the user message at `index`, if one did.
    pub fn prompt_sender(&self, index: usize) -> Option<ThreadCreator> {
        self.state
            .prompts_from_agents
            .iter()
            .find(|(prompt_index, _)| *prompt_index == index)
            .map(|(_, sender)| *sender)
    }

    /// Whether the user message at `index` only tells the agent its delegated tasks ended.
    pub fn is_task_notice(&self, index: usize) -> bool {
        self.state.task_notices.contains(&index)
    }

    /// The delegated tasks the task notice at `index` announces, in the order it names them.
    pub fn announced_tasks(&self, index: usize) -> &[projects::ThreadId] {
        self.state
            .announced_tasks
            .iter()
            .find(|(notice, _)| *notice == index)
            .map_or(&[], |(_, tasks)| tasks.as_slice())
    }

    /// When the user message at `index` was sent, if it was sent here.
    pub fn sent_time(&self, index: usize) -> Option<SystemTime> {
        self.state
            .sent_times
            .iter()
            .find(|(message_index, _)| *message_index == index)
            .map(|(_, time)| *time)
    }

    pub fn status(&self) -> &ConnectionStatus {
        &self.state.status
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn plan(&self) -> &[PlanItem] {
        &self.state.plan
    }

    pub fn session_restore(&self) -> Option<SessionRestore> {
        self.state.session_restore
    }

    pub fn lost_history(&self) -> Option<LostHistory> {
        self.state.lost_history
    }

    /// Whether messages waiting to go (queued ones, finished tasks') wait for the user: a
    /// message failed for the lost conversation, and Resend with Context is theirs to press.
    /// Until one has failed, the next goes, and fails to be that message.
    pub fn waits_for_resend(&self) -> bool {
        self.state.lost_history.is_some() && self.state.failed_message.is_some()
    }

    pub fn config_options(&self) -> &[acp::SessionConfigOption] {
        &self.state.config_options
    }

    /// What the session is being set to while it opens ([`ThreadState::opening_choices`]).
    pub fn opening_choices(&self) -> Option<&SessionDefaults> {
        self.state.opening_choices.as_ref()
    }

    pub fn modes(&self) -> Option<&acp::SessionModeState> {
        self.state.modes.as_ref()
    }

    /// Whether the agent advertises ACP's logout method.
    pub fn supports_logout(&self) -> bool {
        self.state.capabilities.auth.logout.is_some()
    }

    pub fn supports_images(&self) -> bool {
        self.state.capabilities.prompt_capabilities.image
    }

    pub fn auth_methods(&self) -> &[acp::AuthMethod] {
        &self.state.auth_methods
    }

    pub fn auth_error(&self) -> Option<&SharedString> {
        self.state.auth_error.as_ref()
    }

    pub fn auth_description(&self) -> Option<&SharedString> {
        self.state.auth_description.as_ref()
    }

    /// The login method being authenticated, while `authenticate` is in flight.
    pub fn authenticating(&self) -> Option<&acp::AuthMethod> {
        let method_id = self.state.authenticating.as_ref()?;
        self.state
            .auth_methods
            .iter()
            .find(|method| method.id() == method_id)
    }

    pub fn is_authenticating(&self) -> bool {
        self.state.authenticating.is_some()
    }

    pub fn auth_links(&self) -> &[SharedString] {
        &self.state.auth_links
    }

    pub fn auth_code(&self) -> Option<&SharedString> {
        self.state.auth_code.as_ref()
    }

    pub fn login_page(&self) -> Option<&SharedString> {
        self.state.login_page.as_ref()
    }

    pub fn pending_handoffs(&self) -> &[PendingHandoff] {
        &self.state.pending_handoffs
    }

    pub fn workspace_setup(&self) -> Option<&crate::workspace::WorkspaceSetup> {
        self.state.workspace_setup.as_ref()
    }

    /// Whether something waits for the user's yes: an agent's permission request, or one of
    /// agentZ's own cards that asks to allow a change or a pairing.
    pub fn is_pending_approval(&self) -> bool {
        self.pending_approvals() > 0
    }

    /// How many yeses it waits for.
    pub fn pending_approvals(&self) -> usize {
        self.state.permission_requests.len() + self.open_approval_cards()
    }

    /// Whether one of agentZ's own cards waits for a yes. Its call answers `waiting_for_user`
    /// within a minute, so it may stay open past the turn, as a sign-in's does.
    pub fn has_open_approval_card(&self) -> bool {
        self.open_approval_cards() > 0
    }

    fn open_approval_cards(&self) -> usize {
        self.open_setup_cards()
            .filter(|card| card.kind.asks_approval())
            .count()
    }

    /// Whether the agent is waiting on the user to answer a request for input — a
    /// question it asked, a sign-in, a secret, or a tool call held on an MCP sign-in's card.
    pub fn is_awaiting_input(&self) -> bool {
        self.is_held_by_input()
            || self
                .open_setup_cards()
                .any(|card| !card.kind.asks_approval())
            || self.has_pending_secret_request()
    }

    fn open_setup_cards(&self) -> impl Iterator<Item = &SetupCard> {
        self.state
            .setup_cards
            .iter()
            .filter(|card| card.outcome.is_none())
    }

    /// Whether the agent goes no further until the user answers a request for input. A setup
    /// or secret card that waits isn't one: its call answers `waiting_for_user` within a
    /// minute, and the agent goes on with other work beside the card.
    pub fn is_held_by_input(&self) -> bool {
        self.state
            .elicitations
            .iter()
            .any(|elicitation| !elicitation.opened)
            || self.state.mcp_sign_in_cards.iter().any(|card| card.waiting)
    }

    /// Whether a secret card waits for the user, which counts as awaiting input
    /// (design/secrets topic 13 A).
    pub fn has_pending_secret_request(&self) -> bool {
        self.state
            .secret_requests
            .iter()
            .any(SecretRequest::is_pending)
    }

    pub fn secret_requests(&self) -> &[SecretRequest] {
        &self.state.secret_requests
    }

    pub fn auth_status(&self) -> Option<&AuthStatus> {
        self.state.auth_status.as_ref()
    }

    pub fn elicitations(&self) -> &[Elicitation] {
        &self.state.elicitations
    }

    pub fn notices(&self) -> &[SessionNotice] {
        &self.state.notices
    }

    pub fn prompt_suggestion(&self) -> Option<&SharedString> {
        self.state.prompt_suggestion.as_ref()
    }

    /// Whether the agent is compacting its context, which is its work while it does.
    pub fn is_compacting(&self) -> bool {
        self.entries.iter().any(|entry| {
            matches!(entry, Entry::Compaction(compaction)
                if compaction.status == acp::CompactionStatus::InProgress)
        })
    }

    /// What happened on the last log in or out of a login session.
    pub fn login_notice(&self) -> Option<&SharedString> {
        self.state.login_notice.as_ref()
    }

    pub fn agent_info(&self) -> Option<&acp::Implementation> {
        self.state.agent_info.as_ref()
    }

    /// Whether the agent is logged in, as far as ACP can tell; see [`ThreadState::logged_in`].
    pub fn logged_in(&self) -> Option<bool> {
        self.state.logged_in
    }

    pub fn cwd(&self) -> &PathBuf {
        &self.state.cwd
    }

    pub fn context_usage(&self) -> Option<ContextUsage> {
        self.state.usage
    }

    pub fn cost(&self) -> Option<&acp::Cost> {
        self.state.cost.as_ref()
    }

    pub fn available_commands(&self) -> &[acp::AvailableCommand] {
        &self.state.available_commands
    }

    pub fn is_working(&self) -> bool {
        self.state.turn_started_at.is_some()
    }

    pub fn turn_started_at(&self) -> Option<SystemTime> {
        self.state.turn_started_at
    }

    pub fn turn_error(&self) -> Option<&SharedString> {
        self.state.turn_error.as_ref()
    }

    pub fn verification_url(&self) -> Option<&SharedString> {
        self.state.verification_url.as_ref()
    }

    pub fn failed_message(&self) -> Option<FailedMessage> {
        self.state.failed_message
    }

    pub fn last_stop_reason(&self) -> Option<&acp::StopReason> {
        self.state.last_stop_reason.as_ref()
    }

    pub fn permission_request(&self, tool_call_id: &acp::ToolCallId) -> Option<&PermissionRequest> {
        self.state
            .permission_requests
            .iter()
            .find(|request| &request.tool_call_id == tool_call_id)
    }

    /// The permission request of the agent's own subagent whose card is `card`.
    pub fn subagent_permission_request(
        &self,
        card: &acp::ToolCallId,
    ) -> Option<&PermissionRequest> {
        self.state
            .permission_requests
            .iter()
            .find(|request| request.subagent_card.as_ref() == Some(card))
    }

    /// Permission requests whose tool call isn't shown as an entry, nor a subagent's card.
    pub fn orphan_permission_requests(&self) -> impl Iterator<Item = &PermissionRequest> {
        self.state.permission_requests.iter().filter(|request| {
            !self.entries.iter().any(|entry| {
                matches!(entry, Entry::ToolCall(tool_call) if tool_call.id == request.tool_call_id
                    || request.subagent_card.as_ref() == Some(&tool_call.id))
            })
        })
    }

    /// The display name of the model the agent's model selector currently has chosen.
    pub fn model_name(&self) -> Option<String> {
        self.chosen_option_name(acp::SessionConfigOptionCategory::Model)
    }

    /// The display name of the effort the agent's reasoning selector currently has chosen.
    pub fn effort_name(&self) -> Option<String> {
        self.chosen_option_name(acp::SessionConfigOptionCategory::ThoughtLevel)
    }

    /// The display name of the agent's current mode, from its mode selector or its modes.
    pub fn mode_name(&self) -> Option<String> {
        self.chosen_option_name(acp::SessionConfigOptionCategory::Mode)
            .or_else(|| {
                let modes = self.state.modes.as_ref()?;
                modes
                    .available_modes
                    .iter()
                    .find(|mode| mode.id == modes.current_mode_id)
                    .map(|mode| mode.name.clone())
            })
    }

    /// The display name of what the agent's selector of `category` currently has chosen.
    fn chosen_option_name(&self, category: acp::SessionConfigOptionCategory) -> Option<String> {
        self.state.config_options.iter().find_map(|option| {
            if option.category.as_ref() != Some(&category) {
                return None;
            }
            let acp::SessionConfigKind::Select(select) = &option.kind else {
                return None;
            };
            let current = &select.current_value;
            let name = match &select.options {
                acp::SessionConfigSelectOptions::Ungrouped(options) => options
                    .iter()
                    .find(|choice| choice.value == *current)
                    .map(|choice| choice.name.clone()),
                acp::SessionConfigSelectOptions::Grouped(groups) => groups
                    .iter()
                    .flat_map(|group| &group.options)
                    .find(|choice| choice.value == *current)
                    .map(|choice| choice.name.clone()),
                _ => None,
            };
            Some(name.unwrap_or_else(|| current.0.to_string()))
        })
    }

    /// The command to run in a terminal for one of the agent's terminal login methods.
    pub fn terminal_auth_command(&self, method_id: &acp::AuthMethodId) -> Option<AgentCommand> {
        let command = self.state.command.as_ref()?;
        let method = self
            .state
            .auth_methods
            .iter()
            .find(|method| method.id() == method_id)?;
        terminal_login_command(command, method)
    }
}

/// Why the user's last message didn't get through ([`ThreadState::failed_message`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FailedMessage {
    /// The agent asked for a login instead of taking it.
    NeedsLogin,
    /// The agent's turn on it ended with [`ThreadState::turn_error`].
    TurnFailed,
    /// It would have gone to a session without the conversation ([`ThreadState::lost_history`]).
    LostHistory,
}

#[cfg(test)]
mod tests;
