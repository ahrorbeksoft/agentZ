//! What a server sends a client of a thread it watches as the thread changes: only the fields of
//! its state that changed ([`StateChange`]), the entries that are new or changed, text streamed
//! onto messages, and what a running tool call's output gained ([`ToolCallEdit`]). A long
//! thread's state is tens of kilobytes (its settings, commands, turns and handoffs), and a long
//! command's output as much, so neither goes whole with each chunk the agent streams.

use std::borrow::Cow;
use std::path::PathBuf;
use std::time::SystemTime;

use agent_client_protocol::v1::schema as acp;
use gpui_shared_string::SharedString;
use serde::{Deserialize, Serialize};

use super::{
    AgentUpdate, AuthStatus, BackgroundTask, ConnectionStatus, ContextUsage, EditMark, Elicitation,
    ElidedBody, Entry, FailedMessage, HandoffMark, KeyedPlan, LostHistory, MadeSkill, MessageMark,
    ModelChoice, PendingHandoff, PermissionRequest, PlanItem, QueuedMessage, SecretRequest,
    SessionNotice, SessionRestore, SetupCard, TextEdit, TextsEdit, ThreadState, ThreadView,
    ToolCall, TurnModelChange, TurnTime,
};
use crate::agents::AgentCommand;
use projects::ThreadCreator;

/// What changed in a [`ThreadView`], from [`ThreadView::changes_since`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ThreadUpdate {
    /// The fields of the state that changed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub state: Vec<StateChange>,
    pub entry_count: usize,
    /// Entries that changed or were added, by index.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub entries: Vec<(usize, Entry)>,
    /// Text streamed onto the end of messages, by index, so a long reply isn't sent whole for
    /// each chunk.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub appended: Vec<(usize, String)>,
    /// Tool calls that changed, by index: what their output gained, and the rest of the call
    /// only when that changed too.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tool_calls: Vec<(usize, ToolCallEdit)>,
    /// What's left out of the calls the client holds cut short ([`super::window`]), by
    /// index, where that changed: `None` once the client holds the call whole.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub elided: Vec<(usize, Option<ElidedBody>)>,
    /// The client's copy's revision once it has this update ([`crate::Request::ResumeThread`]);
    /// 0 where the server keeps no revision.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub revision: u64,
}

fn is_zero(value: &u64) -> bool {
    *value == 0
}

impl ThreadUpdate {
    /// Whether it only carries what streams while the agent works: text onto messages, a
    /// running tool's output, and the context's usage and cost. Such updates can wait a moment
    /// to go together; anything else (an entry, a request, a turn's end) goes at once.
    pub fn only_streams(&self, previous_entry_count: usize) -> bool {
        self.entry_count == previous_entry_count
            && self.entries.is_empty()
            && self.tool_calls.iter().all(|(_, edit)| edit.call.is_none())
            && self
                .state
                .iter()
                .all(|change| matches!(change, StateChange::Usage(_) | StateChange::Cost(_)))
    }

    /// Whether it changes nothing in a copy of `previous_entry_count` entries.
    pub fn is_empty(&self, previous_entry_count: usize) -> bool {
        self.state.is_empty()
            && self.entries.is_empty()
            && self.appended.is_empty()
            && self.tool_calls.is_empty()
            && self.elided.is_empty()
            && self.entry_count == previous_entry_count
    }

    /// Whether the agent's settings (its config options or modes) changed.
    pub fn changes_settings(&self) -> bool {
        self.state.iter().any(|change| {
            matches!(
                change,
                StateChange::ConfigOptions(_) | StateChange::Modes(_)
            )
        })
    }

    /// The entries it changes, by index.
    pub fn changed_entries(&self) -> impl Iterator<Item = usize> + '_ {
        self.entries
            .iter()
            .map(|(index, _)| *index)
            .chain(self.appended.iter().map(|(index, _)| *index))
            .chain(self.tool_calls.iter().map(|(index, _)| *index))
            .chain(self.elided.iter().map(|(index, _)| *index))
    }
}

/// A list's change: the first `keep` items stay, and `items` follow them. Lists in a thread's
/// state grow at their end (its turns, handoffs, sent times), so most changes add an item or
/// change the last.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ListChange<T> {
    pub keep: usize,
    pub items: Vec<T>,
}

impl<T: Clone + PartialEq> ListChange<T> {
    fn between(old: &[T], new: &[T]) -> Self {
        let keep = old
            .iter()
            .zip(new)
            .take_while(|(old, new)| old == new)
            .count();
        Self {
            keep,
            items: new[keep..].to_vec(),
        }
    }

    fn apply(self, list: &mut Vec<T>) {
        if self.keep > list.len() {
            log::error!("a thread update kept more of a list than it has");
        }
        list.truncate(self.keep);
        list.extend(self.items);
    }
}

/// Lists every field of [`ThreadState`], `value` ones sent whole (`boxed` in a box, for a
/// large one), `list` ones as a [`ListChange`] of their items (`turns` of those a copy holds,
/// from `turns_from`), and makes [`StateChange`] of them.
macro_rules! state_changes {
    ($($kind:ident $variant:ident $field:ident: $type:ty,)*) => {
        /// One field of a [`ThreadState`] that changed, with its new value.
        #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
        pub enum StateChange {
            $($variant(state_changes!(@type $kind $type)),)*
        }

        impl ThreadState {
            /// The fields that changed since `previous`.
            pub fn changes_since(&self, previous: &ThreadState) -> Vec<StateChange> {
                self.changes_since_held(previous, 0)
            }

            /// The fields that changed since `previous`, a copy that holds the finished turns
            /// from `turns_from` on ([`ThreadView::held_turns_from`]).
            pub fn changes_since_held(
                &self,
                previous: &ThreadState,
                turns_from: usize,
            ) -> Vec<StateChange> {
                // Every field is named, so one added to the state can't be left out here.
                let ThreadState { $($field),* } = self;
                let mut changes = Vec::new();
                $(
                    if state_changes!(@differs $kind $field, previous.$field, turns_from) {
                        changes.push(StateChange::$variant(
                            state_changes!(@change $kind $field, &previous.$field, turns_from),
                        ));
                    }
                )*
                changes
            }

            pub fn apply_change(&mut self, change: StateChange) {
                match change {
                    $(StateChange::$variant(value) => {
                        state_changes!(@apply $kind self.$field, value)
                    })*
                }
            }
        }
    };
    (@type value $type:ty) => { $type };
    (@type list $type:ty) => { ListChange<$type> };
    (@type turns $type:ty) => { ListChange<$type> };
    (@type boxed $type:ty) => { Box<$type> };
    // The finished turns a copy holds are those from `$from` on.
    (@differs turns $field:ident, $previous:expr, $from:expr) => {
        $field[$from.min($field.len())..] != $previous[..]
    };
    (@differs $kind:ident $field:ident, $previous:expr, $from:expr) => { *$field != $previous };
    (@change value $field:ident, $previous:expr, $from:expr) => { $field.clone() };
    (@change list $field:ident, $previous:expr, $from:expr) => {
        ListChange::between($previous, $field)
    };
    (@change turns $field:ident, $previous:expr, $from:expr) => {
        ListChange::between($previous, &$field[$from.min($field.len())..])
    };
    (@change boxed $field:ident, $previous:expr, $from:expr) => { Box::new($field.clone()) };
    (@apply value $target:expr, $value:ident) => { $target = $value };
    (@apply list $target:expr, $value:ident) => { $value.apply(&mut $target) };
    (@apply turns $target:expr, $value:ident) => { $value.apply(&mut $target) };
    (@apply boxed $target:expr, $value:ident) => { $target = *$value };
}

state_changes! {
    value AgentName agent_name: SharedString,
    value Status status: ConnectionStatus,
    list Plan plan: PlanItem,
    list Plans plans: KeyedPlan,
    value ConfigOptions config_options: Vec<acp::SessionConfigOption>,
    value OpeningChoices opening_choices: Option<super::SessionDefaults>,
    value Modes modes: Option<acp::SessionModeState>,
    value SessionRestore session_restore: Option<SessionRestore>,
    value LostHistory lost_history: Option<LostHistory>,
    list PermissionRequests permission_requests: PermissionRequest,
    boxed Capabilities capabilities: acp::AgentCapabilities,
    value SupportsSteering supports_steering: bool,
    value AuthMethods auth_methods: Vec<acp::AuthMethod>,
    value AuthError auth_error: Option<SharedString>,
    value AuthDescription auth_description: Option<SharedString>,
    value Authenticating authenticating: Option<acp::AuthMethodId>,
    list AuthLinks auth_links: SharedString,
    value AuthCode auth_code: Option<SharedString>,
    list PendingHandoffs pending_handoffs: PendingHandoff,
    list Handoffs handoffs: HandoffMark,
    list AgentUpdates agent_updates: AgentUpdate,
    list McpSignInCards mcp_sign_in_cards: crate::mcp_sign_in::McpSignInCard,
    list Edits edits: EditMark,
    value LoginPage login_page: Option<SharedString>,
    value AuthStatus auth_status: Option<AuthStatus>,
    list Elicitations elicitations: Elicitation,
    list SecretRequests secret_requests: SecretRequest,
    list Notices notices: SessionNotice,
    list SetupCards setup_cards: SetupCard,
    value PromptSuggestion prompt_suggestion: Option<SharedString>,
    value Command command: Option<AgentCommand>,
    value Cwd cwd: PathBuf,
    value Usage usage: Option<ContextUsage>,
    value Cost cost: Option<acp::Cost>,
    value AvailableCommands available_commands: Vec<acp::AvailableCommand>,
    value TurnStartedAt turn_started_at: Option<SystemTime>,
    value TurnStartedEntries turn_started_entries: usize,
    value TurnStartedOn turn_started_on: Option<ModelChoice>,
    list TurnModelChanges turn_model_changes: TurnModelChange,
    turns FinishedTurns finished_turns: TurnTime,
    value LastStopReason last_stop_reason: Option<acp::StopReason>,
    value TurnError turn_error: Option<SharedString>,
    value VerificationUrl verification_url: Option<SharedString>,
    value FailedMessage failed_message: Option<FailedMessage>,
    value LoginNotice login_notice: Option<SharedString>,
    value AgentInfo agent_info: Option<acp::Implementation>,
    value LoggedIn logged_in: Option<bool>,
    list PromptsFromAgents prompts_from_agents: (usize, ThreadCreator),
    list TaskNotices task_notices: usize,
    list AnnouncedTasks announced_tasks: (usize, Vec<projects::ThreadId>),
    list SentTimes sent_times: (usize, SystemTime),
    list QueuedMessages queued_messages: QueuedMessage,
    value SteeringQueued steering_queued: bool,
    list MessageMarks message_marks: MessageMark,
    list SteeringMessages steering_messages: QueuedMessage,
    list BackgroundTasks background_tasks: BackgroundTask,
    value WorkspaceSetup workspace_setup: Option<crate::workspace::WorkspaceSetup>,
    list MadeSkills made_skills: MadeSkill,
}

/// What changed in a tool call: what its output (`text`), the messages kept of it (`sent`) and
/// its input gained, and the rest of it only if that changed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToolCallEdit {
    /// The call as it is now but for `text`, `sent` and `raw_input`, which stay as they were
    /// but for their edits: set when anything else in it changed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub call: Option<Box<ToolCall>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<TextsEdit>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sent: Option<TextsEdit>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw_input: Option<RawInputChange>,
}

/// A change of a tool call's input.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum RawInputChange {
    Set(Option<String>),
    Edit(TextEdit),
}

impl ToolCallEdit {
    /// The change from `old` to `new`, the same call.
    fn between(old: &ToolCall, new: &ToolCall) -> Self {
        let rest_changed = without_streams(old) != without_streams(new);
        Self {
            call: rest_changed.then(|| Box::new(without_streams(new))),
            text: (old.text != new.text).then(|| TextsEdit::between(&old.text, &new.text)),
            sent: (old.sent != new.sent).then(|| TextsEdit::between(&old.sent, &new.sent)),
            raw_input: (old.raw_input != new.raw_input).then(|| {
                match (&old.raw_input, &new.raw_input) {
                    (Some(old), Some(new)) => RawInputChange::Edit(TextEdit::between(old, new)),
                    (_, new) => RawInputChange::Set(new.clone()),
                }
            }),
        }
    }

    fn apply(self, tool_call: &mut ToolCall) -> anyhow::Result<()> {
        let mut changed = match self.call {
            Some(call) => ToolCall {
                text: std::mem::take(&mut tool_call.text),
                sent: std::mem::take(&mut tool_call.sent),
                raw_input: tool_call.raw_input.take(),
                ..*call
            },
            None => tool_call.clone(),
        };
        if let Some(edit) = self.text {
            edit.apply(&mut changed.text)?;
        }
        if let Some(edit) = self.sent {
            edit.apply(&mut changed.sent)?;
        }
        match self.raw_input {
            Some(RawInputChange::Set(raw_input)) => changed.raw_input = raw_input,
            Some(RawInputChange::Edit(edit)) => match &mut changed.raw_input {
                Some(raw_input) => edit.apply(raw_input)?,
                None => anyhow::bail!("an edit of a tool call's input it doesn't have"),
            },
            None => {}
        }
        *tool_call = changed;
        Ok(())
    }
}

/// The call without what streams into it, which [`ToolCallEdit`] sends as edits.
fn without_streams(tool_call: &ToolCall) -> ToolCall {
    ToolCall {
        text: Vec::new(),
        sent: Vec::new(),
        raw_input: None,
        ..tool_call.clone()
    }
}

impl ThreadView {
    /// What changed since `previous`, or `None` if nothing did.
    pub fn changes_since(&self, previous: &ThreadView) -> Option<ThreadUpdate> {
        self.changes_since_from(previous, 0)
    }

    /// Like [`Self::changes_since`], for a view whose entries before `from` are known to be as
    /// they were, so a long conversation isn't compared whole on every update.
    pub fn changes_since_from(&self, previous: &ThreadView, from: usize) -> Option<ThreadUpdate> {
        let update =
            self.changes_shown(previous, from, 0, |_, entry, _| Some(Cow::Borrowed(entry)));
        (!update.is_empty(previous.entries.len())).then_some(update)
    }

    /// The changes since `previous` of each entry as `shown` gives it to the copy that holds
    /// `previous` (given the entry and what the copy holds of it), or of none where it gives
    /// `None`. The copy holds the finished turns from `turns_from` on.
    pub(super) fn changes_shown<'a>(
        &'a self,
        previous: &ThreadView,
        from: usize,
        turns_from: usize,
        mut shown: impl FnMut(usize, &'a Entry, Option<&Entry>) -> Option<Cow<'a, Entry>>,
    ) -> ThreadUpdate {
        let state = self.state.changes_since_held(&previous.state, turns_from);
        let mut entries = Vec::new();
        let mut appended = Vec::new();
        let mut tool_calls = Vec::new();
        for (index, entry) in self.entries.iter().enumerate().skip(from) {
            let held = previous.entries.get(index);
            let Some(entry) = shown(index, entry, held) else {
                continue;
            };
            let entry = entry.as_ref();
            let Some(previous) = held else {
                entries.push((index, entry.clone()));
                continue;
            };
            if previous == entry {
                continue;
            }
            if let Some(text) = entry.appended_to(previous) {
                appended.push((index, text.to_string()));
                continue;
            }
            match (previous, entry) {
                (Entry::ToolCall(previous), Entry::ToolCall(tool_call))
                    if previous.id == tool_call.id =>
                {
                    tool_calls.push((index, ToolCallEdit::between(previous, tool_call)));
                }
                _ => entries.push((index, entry.clone())),
            }
        }
        ThreadUpdate {
            state,
            entry_count: self.entries.len(),
            entries,
            appended,
            tool_calls,
            elided: Vec::new(),
            revision: 0,
        }
    }

    pub fn apply(&mut self, update: ThreadUpdate) {
        for change in update.state {
            self.state.apply_change(change);
        }
        self.entries.truncate(update.entry_count);
        for (index, entry) in update.entries {
            if index < self.entries.len() {
                self.entries[index] = entry;
            } else if index == self.entries.len() {
                self.entries.push(entry);
            } else {
                log::error!("thread update skipped entries before {index}");
            }
        }
        for (index, text) in update.appended {
            match self.entries.get_mut(index).and_then(Entry::text_mut) {
                Some(existing) => existing.push_str(&text),
                None => log::error!("thread update appended to entry {index}, which has no text"),
            }
        }
        for (index, edit) in update.tool_calls {
            match self.entries.get_mut(index) {
                Some(Entry::ToolCall(tool_call)) => {
                    if let Err(error) = edit.apply(tool_call) {
                        log::error!("thread update's edit of tool call {index}: {error:#}");
                    }
                }
                _ => log::error!("thread update edited entry {index}, which is no tool call"),
            }
        }
    }
}
