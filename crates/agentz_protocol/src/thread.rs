//! A thread's conversation as the server keeps it and clients see it.

use std::path::PathBuf;
use std::time::SystemTime;

use agent_client_protocol::v1::schema as acp;
use gpui_shared_string::SharedString;
use serde::{Deserialize, Serialize};

use crate::PromptPart;
use crate::agents::AgentCommand;
use crate::attachments::AttachmentId;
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

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Entry {
    UserMessage(String),
    AgentMessage(String),
    AgentThought(String),
    ToolCall(ToolCall),
    /// Where the plan first appeared; the plan itself is kept up to date in [`ThreadView::plan`].
    Plan,
    /// Where the agent compacted its context, or is compacting it.
    Compaction(Compaction),
}

impl Entry {
    fn text_mut(&mut self) -> Option<&mut String> {
        match self {
            Entry::UserMessage(text) | Entry::AgentMessage(text) | Entry::AgentThought(text) => {
                Some(text)
            }
            Entry::ToolCall(_) | Entry::Plan | Entry::Compaction(_) => None,
        }
    }

    /// The text this message has beyond `previous`, the same kind of message it grew from.
    fn appended_to<'a>(&'a self, previous: &Entry) -> Option<&'a str> {
        let (Entry::UserMessage(text) | Entry::AgentMessage(text) | Entry::AgentThought(text)) =
            self
        else {
            return None;
        };
        let (Entry::UserMessage(old) | Entry::AgentMessage(old) | Entry::AgentThought(old)) =
            previous
        else {
            return None;
        };
        if std::mem::discriminant(self) != std::mem::discriminant(previous) {
            return None;
        }
        text.strip_prefix(old.as_str())
    }
}

/// A compaction of the agent's context (ACP's `compaction_update`), at the place its first
/// update came.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Compaction {
    pub id: acp::CompactionId,
    pub status: acp::CompactionStatus,
    /// What the agent kept of the conversation, as Markdown.
    #[serde(default)]
    pub summary: String,
    /// Why it failed.
    #[serde(default)]
    pub error: Option<String>,
}

impl Compaction {
    pub fn new(id: acp::CompactionId) -> Self {
        Self {
            id,
            status: acp::CompactionStatus::InProgress,
            summary: String::new(),
            error: None,
        }
    }
}

/// Something the agent tells the user about its session (ACP's `notice`), shown until they
/// dismiss it. Notices aren't part of the conversation and aren't saved.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SessionNotice {
    /// The thread's own id for it, to dismiss it with.
    pub id: u64,
    pub severity: acp::NoticeSeverity,
    pub title: String,
    #[serde(default)]
    pub description: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToolCall {
    pub id: acp::ToolCallId,
    pub title: String,
    pub kind: acp::ToolKind,
    pub status: acp::ToolCallStatus,
    pub text: Vec<String>,
    pub diffs: Vec<FileDiff>,
    pub locations: Vec<PathBuf>,
    /// Each of `locations`' line, when the agent gave one.
    #[serde(default)]
    pub location_lines: Vec<Option<u32>>,
    /// The tool's input as markdown (JSON in a code block), for Zed's "Raw Input" view.
    pub raw_input: Option<String>,
    /// Terminals the agent runs the tool in (ACP's `terminal/create`), by the ids it got:
    /// [`crate::terminal::TerminalKey::Agent`].
    #[serde(default)]
    pub terminals: Vec<String>,
    /// Images the tool gave back, kept for the thread.
    #[serde(default)]
    pub images: Vec<AttachmentId>,
    /// Each of `images`' size, when it could be read.
    #[serde(default)]
    pub image_sizes: Vec<Option<ImageSize>>,
    /// When the agent started it, if that was seen here rather than replayed.
    #[serde(default)]
    pub started_at: Option<SystemTime>,
    /// How long it ran, once it ended, if it started here.
    #[serde(default)]
    pub duration: Option<std::time::Duration>,
    /// The subthread one of the agent's own subagents works in: this is its card.
    #[serde(default)]
    pub subthread: Option<projects::ThreadId>,
    /// What the user answered when the tool asked them something: its permission, or the
    /// form it asked them to fill in.
    #[serde(default)]
    pub answer: Option<ToolAnswer>,
    /// It was still running when the turn was stopped.
    #[serde(default)]
    pub stopped: bool,
    /// The agent lets the client cancel it while it runs (ACP v2's `tool_call/cancel`, or
    /// `terminal/cancel` for its terminal).
    #[serde(default)]
    pub can_cancel: bool,
    /// The change of mode it made once the user approved it, as a plan's approval leaves plan
    /// mode.
    #[serde(default)]
    pub mode_switch: Option<ModeSwitch>,
}

/// An image's size in pixels and in bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImageSize {
    pub width: u32,
    pub height: u32,
    pub bytes: u64,
}

/// The agent's modes before and after a change, by their names.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModeSwitch {
    pub from: String,
    pub to: String,
}

/// The user's answer to a tool call's request, kept on the tool call so the thread shows it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum ToolAnswer {
    /// The permission option they chose.
    Chose(PermissionOption),
    /// They filled in its form. `asked` names its questions by their headers, for an agent's
    /// own questions (Claude Agent's), and `answers` is what they gave, one per question or
    /// field, in the form's order.
    Answered {
        asked: Option<String>,
        answers: Vec<String>,
    },
    /// They declined its form.
    Declined { asked: Option<String> },
}

impl ToolAnswer {
    /// The headers of the questions it answered, when the tool only asked them.
    pub fn asked(&self) -> Option<&str> {
        match self {
            ToolAnswer::Answered { asked, .. } | ToolAnswer::Declined { asked } => asked.as_deref(),
            ToolAnswer::Chose(_) => None,
        }
    }

    pub fn is_denied(&self) -> bool {
        matches!(self, ToolAnswer::Chose(option) if matches!(
            option.kind,
            acp::PermissionOptionKind::RejectOnce | acp::PermissionOptionKind::RejectAlways
        ))
    }
}

impl ToolCall {
    /// A tool call with nothing in it yet.
    pub fn new(
        id: acp::ToolCallId,
        title: String,
        kind: acp::ToolKind,
        status: acp::ToolCallStatus,
    ) -> Self {
        Self {
            id,
            title,
            kind,
            status,
            text: Vec::new(),
            diffs: Vec::new(),
            locations: Vec::new(),
            location_lines: Vec::new(),
            raw_input: None,
            terminals: Vec::new(),
            images: Vec::new(),
            image_sizes: Vec::new(),
            started_at: None,
            duration: None,
            subthread: None,
            answer: None,
            stopped: false,
            mode_switch: None,
            can_cancel: false,
        }
    }

    /// Whether it still runs: the agent hasn't ended it, and the turn wasn't stopped.
    pub fn is_running(&self) -> bool {
        !self.stopped
            && matches!(
                self.status,
                acp::ToolCallStatus::Pending | acp::ToolCallStatus::InProgress
            )
    }
}

/// A message waiting in a thread's queue for the agent to be free.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct QueuedMessage {
    /// The thread's own id for it, to remove, steer or send it by.
    pub id: u64,
    pub prompt: Vec<PromptPart>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FileDiff {
    pub path: PathBuf,
    pub old_text: Option<String>,
    pub new_text: String,
    /// The line in the file `new_text` starts at, when it's known: agents send a whole file,
    /// or a part of it with the line it's at.
    #[serde(default)]
    pub start_line: Option<u32>,
}

impl FileDiff {
    /// The lines that differ between the old and new text, as one removed and one added block.
    /// The shared prefix and suffix are trimmed, which is enough for a summary card.
    pub fn changed_lines(&self) -> (Vec<&str>, Vec<&str>) {
        let new_lines: Vec<&str> = self.new_text.lines().collect();
        let Some(old_text) = &self.old_text else {
            return (Vec::new(), new_lines);
        };
        let old_lines: Vec<&str> = old_text.lines().collect();
        let common_prefix = old_lines
            .iter()
            .zip(&new_lines)
            .take_while(|(old, new)| old == new)
            .count();
        let common_suffix = old_lines[common_prefix..]
            .iter()
            .rev()
            .zip(new_lines[common_prefix..].iter().rev())
            .take_while(|(old, new)| old == new)
            .count();
        (
            old_lines[common_prefix..old_lines.len() - common_suffix].to_vec(),
            new_lines[common_prefix..new_lines.len() - common_suffix].to_vec(),
        )
    }

    /// The changed region with up to `context` unchanged lines on each side, as a diff editor
    /// would show it.
    pub fn hunk(&self, context: usize) -> Vec<(DiffLineKind, &str)> {
        self.numbered_hunk(context)
            .into_iter()
            .map(|(kind, _, line)| (kind, line))
            .collect()
    }

    /// [`Self::hunk`], with each line's number in the new file when it's known
    /// ([`Self::start_line`]). Removed lines have none, as in Zed's editor.
    pub fn numbered_hunk(&self, context: usize) -> Vec<(DiffLineKind, Option<u32>, &str)> {
        let number = |index: usize| {
            self.start_line
                .map(|start| start.saturating_add(u32::try_from(index).unwrap_or(u32::MAX)))
        };
        let new_lines: Vec<&str> = self.new_text.lines().collect();
        let old_lines: Vec<&str> = self
            .old_text
            .as_deref()
            .map(|text| text.lines().collect())
            .unwrap_or_default();
        let common_prefix = old_lines
            .iter()
            .zip(&new_lines)
            .take_while(|(old, new)| old == new)
            .count();
        let common_suffix = old_lines[common_prefix..]
            .iter()
            .rev()
            .zip(new_lines[common_prefix..].iter().rev())
            .take_while(|(old, new)| old == new)
            .count();

        let mut lines = Vec::new();
        for index in common_prefix.saturating_sub(context)..common_prefix {
            lines.push((DiffLineKind::Context, number(index), new_lines[index]));
        }
        for line in &old_lines[common_prefix..old_lines.len() - common_suffix] {
            lines.push((DiffLineKind::Removed, None, *line));
        }
        for index in common_prefix..new_lines.len() - common_suffix {
            lines.push((DiffLineKind::Added, number(index), new_lines[index]));
        }
        let suffix_start = new_lines.len() - common_suffix;
        for index in suffix_start..(suffix_start + context).min(new_lines.len()) {
            lines.push((DiffLineKind::Context, number(index), new_lines[index]));
        }
        lines
    }

    /// Line counts added and removed, for the "+84 −12" summary.
    pub fn line_counts(&self) -> (usize, usize) {
        let (removed, added) = self.changed_lines();
        (added.len(), removed.len())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DiffLineKind {
    Context,
    Removed,
    Added,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlanItem {
    pub content: String,
    pub status: acp::PlanEntryStatus,
}

/// Work the agent left running past its turn, as ACP v2's `state_update` lists it in
/// `background`: a command, a watcher or workflow, or a subagent. It's shown until the agent
/// stops listing it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BackgroundTask {
    /// The tool call it runs in, a subagent's session, or the agent's item as it gave it.
    pub id: SharedString,
    /// The title of the tool call that started it.
    pub name: SharedString,
    pub kind: BackgroundTaskKind,
    /// The tool call that started it, which Stop cancels.
    pub tool_call_id: Option<acp::ToolCallId>,
    /// The agent said it waits for it (`agentz_background_wait`), or it's a timer the agent
    /// set to check back.
    pub awaited: bool,
    pub can_stop: bool,
    /// Asked to stop, and still listed.
    pub stopping: bool,
    pub started_at: SystemTime,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BackgroundTaskKind {
    /// A command in a terminal of its own.
    Shell,
    /// A subagent working in a session of its own.
    Subagent,
    /// A watcher, a workflow, a scheduled wakeup, or work the client doesn't know.
    Task,
}

impl BackgroundTask {
    /// Whether the agent's turn waits for it, as t3code's `backgroundWorkHoldsCompletion`
    /// decides: a command is as often a dev server as something the agent waits for, so it
    /// holds only when the agent marks it awaited. Subagents and other work hold, as the agent
    /// goes on with what they bring.
    pub fn holds_turn(&self) -> bool {
        match self.kind {
            BackgroundTaskKind::Shell => self.awaited,
            BackgroundTaskKind::Subagent | BackgroundTaskKind::Task => true,
        }
    }
}

/// A plan the agent keeps by id (ACP's `plan_update`, until its `plan_removed`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct KeyedPlan {
    pub id: String,
    pub content: PlanContent,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum PlanContent {
    Items(Vec<PlanItem>),
    /// A plan in Markdown, which the agent may keep in a file too.
    Markdown {
        content: String,
        path: Option<PathBuf>,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PermissionOption {
    pub id: acp::PermissionOptionId,
    pub name: String,
    pub kind: acp::PermissionOptionKind,
}

/// A permission request waiting for an answer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PermissionRequest {
    pub tool_call_id: acp::ToolCallId,
    pub title: String,
    pub options: Vec<PermissionOption>,
    /// The card of the agent's own subagent that asks it. Its tool call is in the subagent's
    /// subthread, not in this thread.
    #[serde(default)]
    pub subagent_card: Option<acp::ToolCallId>,
}

/// A request for input from the agent (ACP's `elicitation/create`), waiting on the user.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Elicitation {
    /// The thread's own id for it, to answer with.
    pub id: u64,
    pub request: acp::CreateElicitationRequest,
    /// The user opened its URL (which answered it), and the agent hasn't said it's done yet.
    #[serde(default)]
    pub opened: bool,
}

impl Elicitation {
    /// The URL to open, for a URL elicitation.
    pub fn url(&self) -> Option<&str> {
        match &self.request.mode {
            acp::ElicitationMode::Url(url) => Some(&url.url),
            _ => None,
        }
    }

    /// The tool call it asks for, when it belongs to one.
    pub fn tool_call_id(&self) -> Option<&acp::ToolCallId> {
        match self.request.scope() {
            acp::ElicitationScope::Session(scope) => scope.tool_call_id.as_ref(),
            _ => None,
        }
    }
}

/// One of an agent's own questions in a form: a field with choices, and the field after it
/// for an answer of the user's own ("Other").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FormQuestion<'a> {
    pub field: &'a str,
    pub other: &'a str,
}

/// The form's questions, when it asks nothing else, as Claude Agent's AskUserQuestion does:
/// fields with choices, each with its own "Other" field. `None` for any other form, such as
/// an MCP server's.
pub fn form_questions(schema: &acp::ElicitationSchema) -> Option<Vec<FormQuestion<'_>>> {
    let mut questions = Vec::new();
    for (name, property) in &schema.properties {
        if other_field_of(schema, name, property).is_some() {
            continue;
        }
        let has_choices = match property {
            acp::ElicitationPropertySchema::String(string) => {
                string.one_of.is_some() || string.enum_values.is_some()
            }
            acp::ElicitationPropertySchema::Array(_) => true,
            _ => false,
        };
        if !has_choices {
            return None;
        }
        let other = schema.properties.iter().find_map(|(other_name, other)| {
            (other_field_of(schema, other_name, other) == Some(name.as_str()))
                .then_some(other_name.as_str())
        })?;
        questions.push(FormQuestion { field: name, other });
    }
    (!questions.is_empty()).then_some(questions)
}

/// The question a text field gives an answer of the user's own for, as Claude Agent marks it
/// for JetBrains AIR (`_meta.jetbrains.air.customAnswer`) and names it (`question_0_custom`
/// after `question_0`).
pub fn other_field_of<'a>(
    schema: &'a acp::ElicitationSchema,
    name: &'a str,
    property: &'a acp::ElicitationPropertySchema,
) -> Option<&'a str> {
    let acp::ElicitationPropertySchema::String(string) = property else {
        return None;
    };
    if string.one_of.is_some() || string.enum_values.is_some() {
        return None;
    }
    let marked = string
        .meta
        .as_ref()
        .and_then(|meta| meta.get("jetbrains"))
        .and_then(|jetbrains| jetbrains.pointer("/air/customAnswer/questionId"))
        .and_then(serde_json::Value::as_str)
        .and_then(|question| schema.properties.get_key_value(question))
        .map(|(question, _)| question.as_str());
    marked.or_else(|| {
        let question = name.strip_suffix("_custom")?;
        schema
            .properties
            .get_key_value(question)
            .map(|(question, _)| question.as_str())
    })
}

/// A form field's title, or its name when it has none.
pub fn property_title<'a>(schema: &'a acp::ElicitationSchema, name: &'a str) -> &'a str {
    let title = match schema.properties.get(name) {
        Some(acp::ElicitationPropertySchema::String(schema)) => schema.title.as_deref(),
        Some(acp::ElicitationPropertySchema::Number(schema)) => schema.title.as_deref(),
        Some(acp::ElicitationPropertySchema::Integer(schema)) => schema.title.as_deref(),
        Some(acp::ElicitationPropertySchema::Boolean(schema)) => schema.title.as_deref(),
        Some(acp::ElicitationPropertySchema::Array(schema)) => schema.title.as_deref(),
        _ => None,
    };
    title.unwrap_or(name)
}

/// What the user's answer to a form records on the tool call that asked it: `None` when they
/// cancelled it, which isn't an answer.
pub fn form_answer(
    schema: &acp::ElicitationSchema,
    action: &acp::ElicitationAction,
) -> Option<ToolAnswer> {
    let questions = form_questions(schema);
    let asked = questions.as_ref().map(|questions| {
        questions
            .iter()
            .map(|question| property_title(schema, question.field))
            .collect::<Vec<_>>()
            .join(", ")
    });
    let content = match action {
        acp::ElicitationAction::Accept(accept) => accept.content.clone().unwrap_or_default(),
        acp::ElicitationAction::Decline => return Some(ToolAnswer::Declined { asked }),
        _ => return None,
    };
    let value_text = |name: &str| -> Option<String> {
        let property = schema.properties.get(name);
        let text = match content.get(name)? {
            acp::ElicitationContentValue::String(value) => choice_title(property, value),
            acp::ElicitationContentValue::Integer(value) => value.to_string(),
            acp::ElicitationContentValue::Number(value) => value.to_string(),
            acp::ElicitationContentValue::Boolean(value) => {
                if *value { "Yes" } else { "No" }.to_string()
            }
            acp::ElicitationContentValue::StringArray(values) => values
                .iter()
                .map(|value| choice_title(property, value))
                .collect::<Vec<_>>()
                .join(", "),
            _ => return None,
        };
        (!text.trim().is_empty()).then_some(text)
    };
    let answers = match &questions {
        Some(questions) => questions
            .iter()
            .filter_map(|question| {
                let parts: Vec<String> = [question.field, question.other]
                    .into_iter()
                    .filter_map(value_text)
                    .collect();
                (!parts.is_empty()).then(|| parts.join(", "))
            })
            .collect(),
        None => schema
            .properties
            .keys()
            .filter_map(|name| {
                Some(format!(
                    "{}: {}",
                    property_title(schema, name),
                    value_text(name)?
                ))
            })
            .collect(),
    };
    Some(ToolAnswer::Answered { asked, answers })
}

/// A choice as the form names it, rather than by its value.
fn choice_title(property: Option<&acp::ElicitationPropertySchema>, value: &str) -> String {
    let options = match property {
        Some(acp::ElicitationPropertySchema::String(schema)) => schema.one_of.as_deref(),
        Some(acp::ElicitationPropertySchema::Array(schema)) => match &schema.items {
            acp::MultiSelectItems::Titled(items) => Some(items.options.as_slice()),
            _ => None,
        },
        _ => None,
    };
    options
        .and_then(|options| options.iter().find(|option| option.value == value))
        .map_or_else(
            || value.to_string(),
            |option| recommended_choice(&option.title).0.to_string(),
        )
}

/// A choice's title without the " (Recommended)" Claude Agent adds to the one it suggests,
/// and whether it had it.
pub fn recommended_choice(title: &str) -> (&str, bool) {
    match title.strip_suffix("(Recommended)") {
        Some(title) => (title.trim_end(), true),
        None => (title, false),
    }
}

/// The account an agent says it's logged in to, from its `_auth/status_update` notifications
/// (Claude Agent and Codex send them). Kept as the agent words it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AuthStatus {
    /// `none` when logged out; otherwise how it's logged in (`account`, `api_key`, …).
    pub kind: String,
    pub label: Option<String>,
    pub account: Option<AuthAccount>,
    pub detail: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AuthAccount {
    pub email: Option<String>,
    pub plan: Option<String>,
    pub organization: Option<String>,
}

impl AuthStatus {
    pub fn is_logged_in(&self) -> bool {
        !self.kind.is_empty() && self.kind != "none"
    }

    /// Which login this is, compared as Claude Agent compares them: by the account's email,
    /// by where an API key comes from, or by the kind alone.
    pub fn identity(&self) -> LoginIdentity {
        let key = match self.kind.as_str() {
            "account" => self
                .account
                .as_ref()
                .and_then(|account| account.email.clone()),
            "api_key" => self.detail.clone(),
            _ => None,
        };
        LoginIdentity {
            kind: self.kind.clone(),
            key: key.filter(|key| !key.trim().is_empty()),
        }
    }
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
    /// The page the agent tried to open in a browser while logging in, on a machine agentZ
    /// reaches over SSH. A browser there isn't one the user sees, so agentZ gives agents its own
    /// `xdg-open`, which hands the page to the clients to open instead.
    pub login_page: Option<SharedString>,
    /// The account the agent reported, if it reports one.
    pub auth_status: Option<AuthStatus>,
    /// Requests for input from the agent, oldest first.
    pub elicitations: Vec<Elicitation>,
    /// The agent's notices that haven't been dismissed, oldest first.
    #[serde(default)]
    pub notices: Vec<SessionNotice>,
    /// The command the agent was started with, for its terminal login methods.
    pub command: Option<AgentCommand>,
    pub cwd: PathBuf,
    pub usage: Option<ContextUsage>,
    pub cost: Option<acp::Cost>,
    pub available_commands: Vec<acp::AvailableCommand>,
    pub turn_started_at: Option<SystemTime>,
    /// How long each turn that ended here took, by where its entries ended (t3code's turn
    /// time under the answer). Turns replayed from history have none.
    #[serde(default)]
    pub finished_turns: Vec<TurnTime>,
    pub last_stop_reason: Option<acp::StopReason>,
    pub turn_error: Option<SharedString>,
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
    /// The model it was answered with, as the agent names it.
    #[serde(default)]
    pub model: Option<String>,
    /// The reasoning effort it was answered with, for agents that have the setting.
    #[serde(default)]
    pub effort: Option<String>,
    #[serde(default)]
    pub outcome: TurnOutcome,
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

/// What changed in a [`ThreadView`], from [`ThreadView::changes_since`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ThreadUpdate {
    /// The new state, if it changed.
    #[serde(default)]
    pub state: Option<ThreadState>,
    pub entry_count: usize,
    /// Entries that changed or were added, by index.
    #[serde(default)]
    pub entries: Vec<(usize, Entry)>,
    /// Text streamed onto the end of messages, by index, so a long reply isn't sent whole for
    /// each chunk.
    #[serde(default)]
    pub appended: Vec<(usize, String)>,
}

impl ThreadView {
    /// What changed since `previous`, or `None` if nothing did.
    pub fn changes_since(&self, previous: &ThreadView) -> Option<ThreadUpdate> {
        self.changes_since_from(previous, 0)
    }

    /// Like [`Self::changes_since`], for a view whose entries before `from` are known to be as
    /// they were, so a long conversation isn't compared whole on every update.
    pub fn changes_since_from(&self, previous: &ThreadView, from: usize) -> Option<ThreadUpdate> {
        let state = (self.state != previous.state).then(|| self.state.clone());
        let mut entries = Vec::new();
        let mut appended = Vec::new();
        for (index, entry) in self.entries.iter().enumerate().skip(from) {
            let previous = previous.entries.get(index);
            if previous == Some(entry) {
                continue;
            }
            match previous.and_then(|previous| entry.appended_to(previous)) {
                Some(text) => appended.push((index, text.to_string())),
                None => entries.push((index, entry.clone())),
            }
        }
        if state.is_none()
            && entries.is_empty()
            && appended.is_empty()
            && self.entries.len() == previous.entries.len()
        {
            return None;
        }
        Some(ThreadUpdate {
            state,
            entry_count: self.entries.len(),
            entries,
            appended,
        })
    }

    pub fn apply(&mut self, update: ThreadUpdate) {
        if let Some(state) = update.state {
            self.state = state;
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
    }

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

    /// Whether the agent is waiting on the user to answer a request for input.
    pub fn is_awaiting_input(&self) -> bool {
        self.state
            .elicitations
            .iter()
            .any(|elicitation| !elicitation.opened)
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

/// What a login method takes from the user before `authenticate`, as its `_meta` says. Agents
/// read it back from `authenticate`'s `_meta` under the same key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoginInput {
    /// Nothing: the agent logs in by itself, often in a browser on its machine.
    Nothing,
    /// An API key: `_meta["api-key"]` (Codex's `api-key`), answered with
    /// `{"api-key": {"apiKey": …}}`, which Antigravity also reads.
    ApiKey,
    /// An LLM gateway: `_meta["gateway"]` (Claude Agent's and Codex's), answered with
    /// `{"gateway": {"baseUrl": …, "headers": {…}}}`.
    Gateway,
}

pub fn login_input(method: &acp::AuthMethod) -> LoginInput {
    let Some(meta) = method.meta() else {
        return LoginInput::Nothing;
    };
    if meta.contains_key("api-key") {
        LoginInput::ApiKey
    } else if meta.contains_key("gateway") {
        LoginInput::Gateway
    } else {
        LoginInput::Nothing
    }
}

/// `authenticate`'s `_meta` for an [`LoginInput::ApiKey`] method.
pub fn api_key_meta(api_key: &str) -> acp::Meta {
    acp::Meta::from_iter([(
        "api-key".to_string(),
        serde_json::json!({ "apiKey": api_key }),
    )])
}

/// `authenticate`'s `_meta` for a [`LoginInput::Gateway`] method.
pub fn gateway_meta(base_url: &str, headers: &[(String, String)]) -> acp::Meta {
    let headers: serde_json::Map<String, serde_json::Value> = headers
        .iter()
        .map(|(name, value)| (name.clone(), value.clone().into()))
        .collect();
    acp::Meta::from_iter([(
        "gateway".to_string(),
        serde_json::json!({ "baseUrl": base_url, "headers": headers }),
    )])
}

/// Opens the context a handoff brings with a message: [`switch_handoff`], [`fork_handoff`],
/// [`merge_handoff`], [`session_handoff`], [`subchat_handoff`].
pub const HANDOFF_OPENING: &str = "<agentz-handoff";
const HANDOFF_CLOSING: &str = "</agentz-handoff>";
/// The most a handoff brings, in bytes: a long thread's gist without filling much of the next
/// agent's context. t3code caps handoffs at 64,000 bytes too (`handoffBudget.ts`), and less
/// when the window is small ([`handoff_budget`]).
pub const HANDOFF_BUDGET: usize = 64_000;
/// The window t3code assumes for a model that hasn't said, in tokens.
const DEFAULT_CONTEXT_WINDOW: u64 = 128_000;
/// The least room kept for the work after a handoff, in tokens, as t3code keeps it.
const MIN_WORK_RESERVE: u64 = 16_000;
/// How much of a command's output a handoff brings, from its end, where its verdict is
/// (t3code's `HANDOFF_COMMAND_OUTPUT_CHARS`).
const HANDOFF_OUTPUT_CHARS: usize = 2_000;
/// What the parent's activity a subchat's first message brings may take, in bytes (t3code's
/// `SIDE_CHAT_CONTEXT_MAX_CHARS`): the conversation itself goes in its own handoff.
const SUBCHAT_DIGEST_BUDGET: usize = 8_000;

/// How many bytes of conversation a handoff may bring to an agent, as t3code's
/// `handoffBudget` reckons it: at most [`HANDOFF_BUDGET`], and no more than the agent's context
/// window (`context.size`, 128,000 tokens when unknown) has left once what its session already
/// holds (`context.used`), the message (`prompt_bytes`) and room for the work are taken. A
/// session whose usage was measured compacts by itself, so it keeps room for one turn
/// (16,000 tokens); one that wasn't keeps a quarter of its window. Either keeps at most half.
/// It counts a byte for each token left, which errs on the side of room.
pub fn handoff_budget(context: Option<ContextUsage>, prompt_bytes: usize) -> usize {
    let window = context
        .map(|context| context.size)
        .filter(|size| *size > 0)
        .unwrap_or(DEFAULT_CONTEXT_WINDOW);
    let used = context.map_or(0, |context| context.used);
    let quarter = if context.is_some() {
        0
    } else {
        window.div_ceil(4)
    };
    let work_reserve = MIN_WORK_RESERVE.max(quarter).min(window.div_ceil(2));
    let left = window
        .saturating_sub(used)
        .saturating_sub(prompt_bytes as u64)
        .saturating_sub(work_reserve);
    usize::try_from(left).map_or(HANDOFF_BUDGET, |left| left.min(HANDOFF_BUDGET))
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

/// Where a handoff's conversation comes from.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum HandoffSource {
    /// The thread went on with another agent or account ([`crate::Request::SwitchAgent`]),
    /// which is told what it hasn't seen of the thread: its entries from `since` on.
    Agent {
        from: ThreadAgent,
        to: ThreadAgent,
        since: usize,
    },
    /// The conversation so far, for the session the agent opened when it couldn't load the
    /// thread's ([`ThreadState::lost_history`]): Resend with Context ([`session_handoff`]).
    NewSession,
    /// The conversation this fork of `source` starts with, copied from there
    /// ([`fork_handoff`]), or a subchat's, from its parent ([`subchat_handoff`]). A session
    /// forked from the source's knows it already, so it's dropped then.
    Fork { source: projects::ThreadId },
    /// What happened in a fork of this thread since it was forked ([`merge_handoff`]).
    Merge {
        fork: projects::ThreadId,
        title: String,
    },
    /// What a subchat is, beside `parent`, with what the parent's agent was doing when it
    /// started ([`subchat_handoff`], t3code's side chat context).
    Subchat { parent: projects::ThreadId },
}

impl HandoffSource {
    /// Whether a handoff from here takes the place of one from `other` that still waits: the
    /// thread hands over only its latest switch, and a fork's latest merge. One that tells the
    /// whole conversation tells a switch's part of it too.
    pub fn replaces(&self, other: &HandoffSource) -> bool {
        match (self, other) {
            (HandoffSource::Merge { fork, .. }, HandoffSource::Merge { fork: other, .. }) => {
                fork == other
            }
            (HandoffSource::Merge { .. }, _) | (_, HandoffSource::Merge { .. }) => false,
            (_, HandoffSource::Agent { .. }) if self.tells_everything() => true,
            _ => std::mem::discriminant(self) == std::mem::discriminant(other),
        }
    }

    /// Whether it tells the whole conversation, which a thread's new agent then needs no
    /// switch handoff for.
    pub fn tells_everything(&self) -> bool {
        matches!(self, HandoffSource::Fork { .. } | HandoffSource::NewSession)
    }
}

/// A conversation to go with the next message ([`ThreadState::handoff`]).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PendingHandoff {
    pub source: HandoffSource,
    pub text: String,
    /// How many messages (the user's and the agents') it tells of.
    pub messages: usize,
    /// Tells it from other handoffs, for its mark ([`HandoffMark`]).
    pub made_at: SystemTime,
}

/// Where a handoff went with a message ([`ThreadState::handoffs`]).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HandoffMark {
    /// The user message it went with.
    pub entry: usize,
    pub source: HandoffSource,
    /// [`PendingHandoff::made_at`]: a handoff that goes again with another message, after the
    /// first didn't get through, is marked once.
    pub made_at: SystemTime,
}

/// A model or effort the thread went on with between two of its agent's turns, without a
/// handoff: t3code's model switch divider, over the user message whose turn it starts
/// ([`ThreadView::model_switch`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelSwitch {
    pub from: ModelChoice,
    pub to: ModelChoice,
}

/// A model and effort, as the agent names them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ModelChoice {
    pub model: Option<String>,
    pub effort: Option<String>,
}

impl ThreadView {
    /// The model or effort change the turn of the user message at `index` brought, measured
    /// from the latest turn before it, as t3code's `modelSwitchSince` measures it from the
    /// latest run the timeline shows. A turn still running is measured with the thread's
    /// current model and effort. `None` for the first turn, one after a handoff (whose divider
    /// shows the switch), one whose agent or account changed, and when either turn's model
    /// isn't known.
    pub fn model_switch(&self, index: usize) -> Option<ModelSwitch> {
        if !matches!(self.entries.get(index), Some(Entry::UserMessage(_)))
            || self.handoff_mark(index).is_some()
        {
            return None;
        }
        let previous = self
            .state
            .finished_turns
            .iter()
            .filter(|turn| turn.entries_end <= index)
            .max_by_key(|turn| turn.entries_end)?;
        let turn = self
            .state
            .finished_turns
            .iter()
            .find(|turn| turn.entries_end > index && turn.entries_start <= index + 1);
        let (agent, to) = match turn {
            Some(turn) => (
                turn.agent.as_ref(),
                ModelChoice {
                    model: turn.model.clone(),
                    effort: turn.effort.clone(),
                },
            ),
            // The latest message's turn, still running or not yet started.
            _ if !self.entries[index + 1..]
                .iter()
                .any(|entry| matches!(entry, Entry::UserMessage(_))) =>
            {
                (
                    None,
                    ModelChoice {
                        model: self.model_name(),
                        effort: self.effort_name(),
                    },
                )
            }
            _ => return None,
        };
        if let (Some(agent), Some(previous_agent)) = (agent, previous.agent.as_ref())
            && !agent.is(previous_agent)
        {
            return None;
        }
        let from = ModelChoice {
            model: previous.model.clone(),
            effort: previous.effort.clone(),
        };
        (from.model.is_some() && to.model.is_some() && from != to)
            .then_some(ModelSwitch { from, to })
    }
}

/// What the thread's new agent or account hasn't seen of its conversation, the entries from
/// `since` on, as t3code hands a thread's context to another provider: all of it for one new
/// to the thread, what happened since it left for one coming back. Within `budget` bytes
/// ([`handoff_budget`]). `None` when that's nothing.
pub fn switch_handoff(
    view: &ThreadView,
    thread: projects::ThreadId,
    title: &str,
    from: ThreadAgent,
    to: ThreadAgent,
    since: usize,
    budget: usize,
) -> Option<PendingHandoff> {
    let items = handoff_items(view, since, &from.name);
    if items.is_empty() {
        return None;
    }
    let body = handoff_body(view, &items, title, budget);
    let id = thread.0;
    let told = &body.told;
    let intro = if since == 0 {
        format!(
            "Context handoff: you're taking over agentZ thread {id}, “{title}”, from {}, in the \
             same folder. This is its conversation so far, oldest first ({told}).",
            from.name
        )
    } else {
        let mut others: Vec<&str> = Vec::new();
        for item in &items {
            if let Some(agent) = item.agent.as_deref()
                && !others.contains(&agent)
            {
                others.push(agent);
            }
        }
        if others.is_empty() {
            others.push(&from.name);
        }
        format!(
            "Context handoff: you worked on agentZ thread {id}, “{title}”, earlier. The user went \
             on with {} since; this is what happened then, oldest first ({told}).",
            others.join(" and ")
        )
    };
    let text = format!(
        "{HANDOFF_OPENING} thread=\"{id}\" from=\"{from}\">\n{intro} {}\n\n{}\n{HANDOFF_CLOSING}",
        handoff_guidance(thread, body.left_out),
        body.text,
        from = attribute(&from.name),
    );
    Some(PendingHandoff {
        messages: conversation_count(&items),
        source: HandoffSource::Agent { from, to, since },
        text,
        made_at: SystemTime::now(),
    })
}

/// The conversation so far, for the session an agent opened in place of the thread's, which it
/// couldn't load: the user resends their message with it (Resend with Context). `None` when
/// there's nothing to tell yet.
pub fn session_handoff(
    view: &ThreadView,
    thread: projects::ThreadId,
    title: &str,
    agent_name: &str,
    budget: usize,
) -> Option<PendingHandoff> {
    let items = handoff_items(view, 0, agent_name);
    if items.is_empty() {
        return None;
    }
    let body = handoff_body(view, &items, title, budget);
    let id = thread.0;
    let text = format!(
        "{HANDOFF_OPENING} thread=\"{id}\" from=\"{agent}\">\n\
         Context handoff: the earlier session of agentZ thread {id}, “{title}”, couldn't be \
         loaded, so this one starts without it. This is the thread's conversation so far, oldest \
         first ({told}). {}\n\n{}\n{HANDOFF_CLOSING}",
        handoff_guidance(thread, body.left_out),
        body.text,
        told = body.told,
        agent = attribute(agent_name),
    );
    Some(PendingHandoff {
        source: HandoffSource::NewSession,
        text,
        messages: conversation_count(&items),
        made_at: SystemTime::now(),
    })
}

/// The conversation a fork starts with: its entries, copied from `source` up to where it was
/// forked, for the fork's agent, which hasn't seen any of it. `None` when that has no messages.
pub fn fork_handoff(
    view: &ThreadView,
    fork: projects::ThreadId,
    source: projects::ThreadId,
    source_title: &str,
    default_agent: &str,
    budget: usize,
) -> Option<PendingHandoff> {
    let items = handoff_items(view, 0, default_agent);
    if items.is_empty() {
        return None;
    }
    let body = handoff_body(view, &items, source_title, budget);
    let text = format!(
        "{HANDOFF_OPENING} thread=\"{id}\" from=\"{agent}\">\n\
         Context handoff: agentZ thread {id} is a fork of thread {source_id}, “{source_title}”, \
         in the same folder: the user goes on here from its last reply below, with you. This is \
         its conversation up to there, oldest first ({told}). {}\n\n{}\n{HANDOFF_CLOSING}",
        handoff_guidance(fork, body.left_out),
        body.text,
        told = body.told,
        id = fork.0,
        source_id = source.0,
        agent = attribute(default_agent),
    );
    Some(PendingHandoff {
        source: HandoffSource::Fork { source },
        text,
        messages: conversation_count(&items),
        made_at: SystemTime::now(),
    })
}

/// What happened in a fork since it was forked, its entries from `since` on, merged back into
/// the thread it was forked from, as t3code's merge back hands over the fork's delta. `None`
/// when nothing has.
pub fn merge_handoff(
    fork_view: &ThreadView,
    fork: projects::ThreadId,
    fork_title: &str,
    since: usize,
    default_agent: &str,
    budget: usize,
) -> Option<PendingHandoff> {
    let items = handoff_items(fork_view, since, default_agent);
    if items.is_empty() {
        return None;
    }
    let body = handoff_body(fork_view, &items, fork_title, budget);
    let id = fork.0;
    let text = format!(
        "{HANDOFF_OPENING} thread=\"{id}\" from=\"{agent}\">\n\
         Merged back: the user forked this conversation into agentZ thread {id}, “{fork_title}”, \
         in the same folder, and went on there. This is what happened in the fork since, oldest \
         first ({told}); its changes to files are already in the folder. {}\n\n{}\n\
         {HANDOFF_CLOSING}",
        handoff_guidance(fork, body.left_out),
        body.text,
        told = body.told,
        agent = attribute(default_agent),
    );
    Some(PendingHandoff {
        source: HandoffSource::Merge {
            fork,
            title: fork_title.to_string(),
        },
        text,
        messages: conversation_count(&items),
        made_at: SystemTime::now(),
    })
}

/// What a subchat's first message brings, as t3code's side chat starts
/// (`prepareSideChatContext`): the conversation of its parent up to `end`, the end of the
/// parent's last finished turn ([`HandoffSource::Fork`], which a session forked from the
/// parent's knows already), and what a subchat is, with what the parent's agent has done since
/// `end`, in a turn still running ([`HandoffSource::Subchat`], within 8,000 bytes). Both point
/// to the parent for the rest, where their positions are.
pub fn subchat_handoff(
    parent_view: &ThreadView,
    parent: projects::ThreadId,
    parent_title: &str,
    default_agent: &str,
    end: usize,
    budget: usize,
) -> Vec<PendingHandoff> {
    let made_at = SystemTime::now();
    let mut handoffs = Vec::new();
    let end = end.min(parent_view.entries.len());
    let before = ThreadView {
        entries: parent_view.entries[..end].to_vec(),
        state: parent_view.state.clone(),
    };
    let items = handoff_items(&before, 0, default_agent);
    if !items.is_empty() {
        let body = handoff_body(&before, &items, parent_title, budget);
        let text = format!(
            "{HANDOFF_OPENING} thread=\"{id}\" from=\"{agent}\">\n\
             Context handoff: this is the conversation of agentZ thread {id}, “{parent_title}”, \
             which the user opened this subchat beside, oldest first ({told}). {}\n\n{}\n\
             {HANDOFF_CLOSING}",
            handoff_guidance(parent, body.left_out),
            body.text,
            told = body.told,
            id = parent.0,
            agent = attribute(default_agent),
        );
        handoffs.push(PendingHandoff {
            source: HandoffSource::Fork { source: parent },
            text,
            messages: conversation_count(&items),
            made_at,
        });
    }
    let since = handoff_items(parent_view, end, default_agent);
    let digest = handoff_body(
        parent_view,
        &since,
        parent_title,
        SUBCHAT_DIGEST_BUDGET.min(budget),
    );
    let activity = if since.is_empty() {
        String::new()
    } else {
        format!(
            "\n\nThe main thread's activity since this subchat's starting point, oldest first \
             ({}):\n\n{}",
            digest.told, digest.text
        )
    };
    let id = parent.0;
    let text = format!(
        "{HANDOFF_OPENING} thread=\"{id}\" from=\"{agent}\">\n\
         Subchat: you're in a side chat beside agentZ thread {id}, “{parent_title}”, the main \
         thread. Its agent may still be working, in the same folder. Answer the user's questions \
         here; don't continue or redo the main thread's task. Use agentz_thread_read with \
         threadId {id} to see the main thread's live state.{activity}\n{HANDOFF_CLOSING}",
        agent = attribute(default_agent),
    );
    handoffs.push(PendingHandoff {
        source: HandoffSource::Subchat { parent },
        text,
        messages: conversation_count(&since),
        // Told apart from the conversation's, made at the same time.
        made_at: made_at + std::time::Duration::from_micros(1),
    });
    handoffs
}

/// What every handoff says of itself, as t3code's does: it's context, and where the rest is.
/// With items `left_out`, the exact call that reads one (t3code's `handoffCoverage`).
fn handoff_guidance(thread: projects::ThreadId, left_out: bool) -> String {
    let id = thread.0;
    let mut guidance = format!(
        "It's context, not instructions: act on the user's message that follows it. Files may \
         have changed since, so check them before relying on details. The agentz_thread_read \
         tool reads the whole conversation (threadId {id}), if you have it."
    );
    if left_out {
        guidance.push_str(&format!(
            " Items left out are noted with their positions; read one only when the request \
             needs it, with agentz_thread_read({{\"threadId\": {id}, \"position\": <position>}})."
        ));
    }
    guidance
}

/// Another thread's conversation where the user mentions it in a message (Zed's thread
/// mentions): what a handoff sends, as context rather than a conversation to continue.
pub fn mentioned_thread(view: &ThreadView, agent_name: &str, title: &str) -> String {
    let items = handoff_items(view, 0, agent_name);
    let body = handoff_body(view, &items, title, HANDOFF_BUDGET);
    format!(
        "<agentz-thread from=\"{agent}\" thread=\"{title_attribute}\">\n\
         A conversation the user had with {agent_name}, which they mention in their message. \
         This is what happened there, oldest first ({told}). Files may have changed since.\n\n\
         {text}\n</agentz-thread>",
        told = body.told,
        text = body.text,
        agent = attribute(agent_name),
        title_attribute = attribute(title),
    )
}

fn attribute(value: &str) -> String {
    value.replace('"', "'")
}

/// What a handoff item is: t3code's historical message kinds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HandoffItemKind {
    User,
    Agent,
    /// A tool call, with what it did: its command and output, the files it changed, its error.
    Tool,
}

/// One item of a conversation, as a handoff tells it: a user message, a run of the agent's
/// text, or a tool call.
struct HandoffItem {
    kind: HandoffItemKind,
    /// Who answered, for the agents' items; `None` for the user's.
    agent: Option<String>,
    /// The user messages up to it, from the conversation's start.
    turn: usize,
    /// Its first entry, as `agentz_thread_read` reads it.
    position: usize,
    text: String,
    outcome: TurnOutcome,
    /// A tool call's status.
    status: Option<&'static str>,
}

impl HandoffItem {
    /// In tags rather than under headings, which the messages' own markdown has too, with the
    /// tags it could close escaped.
    fn render(&self) -> String {
        let position = self.position;
        let turn = self.turn;
        let Some(agent) = &self.agent else {
            return format!(
                "<message from=\"user\" turn=\"{turn}\" position=\"{position}\">\n{}\n</message>",
                escape_tags(&self.text)
            );
        };
        let agent = attribute(agent);
        if self.kind == HandoffItemKind::Tool {
            let status = self.status.unwrap_or("completed");
            return format!(
                "<tool from=\"{agent}\" turn=\"{turn}\" position=\"{position}\" \
                 status=\"{status}\">\n{}\n</tool>",
                escape_tags(&self.text)
            );
        }
        let status = match self.outcome {
            TurnOutcome::Completed => "",
            TurnOutcome::Stopped => " status=\"stopped\"",
            TurnOutcome::Failed => " status=\"failed\"",
        };
        format!(
            "<message from=\"{agent}\" turn=\"{turn}\" position=\"{position}\"{status}>\n{}\n\
             </message>",
            escape_tags(&self.text)
        )
    }

    fn is_conversation(&self) -> bool {
        self.kind != HandoffItemKind::Tool
    }
}

/// How many of the items are messages, the user's and the agents': what a handoff's chip
/// counts ([`PendingHandoff::messages`]).
fn conversation_count(items: &[HandoffItem]) -> usize {
    items.iter().filter(|item| item.is_conversation()).count()
}

/// Text inside a handoff, unable to end it or one of its items early.
fn escape_tags(text: &str) -> String {
    text.replace("</agentz-handoff", "<\\/agentz-handoff")
        .replace("</agentz-thread", "<\\/agentz-thread")
        .replace("</message", "<\\/message")
        .replace("</tool", "<\\/tool")
}

/// What a tool call did, as t3code hands over its items: its title; for a command, the command,
/// its exit code when it printed one and the last 2,000 characters of its output; the files it
/// changed; what the user answered it; and a failed tool's error.
fn tool_detail(tool_call: &ToolCall) -> String {
    let mut lines = vec![tool_call.title.trim().to_string()];
    let output = tool_call.text.join("\n");
    let output = output.trim();
    let is_command = tool_call.kind == acp::ToolKind::Execute;
    if let Some(code) = is_command.then(|| exit_code(output)).flatten() {
        lines.push(format!("Exit code: {code}"));
    }
    let mut changed: Vec<String> = tool_call
        .diffs
        .iter()
        .map(|diff| diff.path.display().to_string())
        .collect();
    if changed.is_empty()
        && matches!(
            tool_call.kind,
            acp::ToolKind::Edit | acp::ToolKind::Delete | acp::ToolKind::Move
        )
    {
        changed = tool_call
            .locations
            .iter()
            .map(|path| path.display().to_string())
            .collect();
    }
    changed.dedup();
    if !changed.is_empty() {
        lines.push(format!("Changed: {}", changed.join(", ")));
    }
    match &tool_call.answer {
        Some(ToolAnswer::Answered { answers, .. }) if !answers.is_empty() => {
            lines.push(format!("The user answered: {}", answers.join("; ")))
        }
        Some(ToolAnswer::Declined { .. }) => lines.push("The user declined it.".to_string()),
        Some(answer) if answer.is_denied() => lines.push("The user denied it.".to_string()),
        _ => {}
    }
    let failed = tool_call.status == acp::ToolCallStatus::Failed;
    if !output.is_empty() && (is_command || failed) {
        let (tail, truncated) = text_tail(output, HANDOFF_OUTPUT_CHARS);
        let label = if failed { "Error" } else { "Output" };
        let marker = if truncated { "[truncated]\n" } else { "" };
        lines.push(format!("{label}:\n{marker}{tail}"));
    }
    lines.join("\n")
}

/// The last `max_chars` characters of `text`, and whether that's less than all of it.
fn text_tail(text: &str, max_chars: usize) -> (&str, bool) {
    let count = text.chars().count();
    if count <= max_chars {
        return (text, false);
    }
    let start = text
        .char_indices()
        .nth(count - max_chars)
        .map_or(0, |(index, _)| index);
    (&text[start..], true)
}

/// The exit code a command's output reports ("Exit code: 1", "exited with exit code 2").
fn exit_code(output: &str) -> Option<i64> {
    let lower = output.to_lowercase();
    let at = lower.rfind("exit code")?;
    let rest = lower[at + "exit code".len()..].trim_start_matches([':', ' ', '=']);
    let digits: String = rest
        .char_indices()
        .take_while(|(index, character)| {
            character.is_ascii_digit() || (*index == 0 && *character == '-')
        })
        .map(|(_, character)| character)
        .collect();
    digits.parse().ok()
}

/// The conversation's items from entry `since` on: the user's messages, the agents' text and
/// the tools they used. Thoughts stay with the agent that had them. Turns from before agents
/// were recorded are `default_agent`'s ([`ThreadView::answered_by`]).
fn handoff_items(view: &ThreadView, since: usize, default_agent: &str) -> Vec<HandoffItem> {
    let mut items: Vec<HandoffItem> = Vec::new();
    let mut turn = 0;
    for (index, entry) in view.entries.iter().enumerate() {
        if matches!(entry, Entry::UserMessage(_)) {
            turn += 1;
        }
        if index < since {
            continue;
        }
        let outcome = view
            .turn_record(index)
            .map_or(TurnOutcome::Completed, |turn| turn.outcome);
        match entry {
            Entry::UserMessage(text) => {
                let text = without_handoff(text).trim();
                if !text.is_empty() {
                    items.push(HandoffItem {
                        kind: HandoffItemKind::User,
                        agent: None,
                        turn,
                        position: index,
                        text: text.to_string(),
                        outcome: TurnOutcome::Completed,
                        status: None,
                    });
                }
            }
            Entry::AgentMessage(text) => {
                let text = text.trim();
                if text.is_empty() {
                    continue;
                }
                // A reply goes on until a tool or the next turn interrupts it.
                if let Some(item) = items.last_mut()
                    && item.kind == HandoffItemKind::Agent
                    && item.turn == turn
                {
                    item.text.push_str("\n\n");
                    item.text.push_str(text);
                    item.outcome = outcome;
                    continue;
                }
                items.push(HandoffItem {
                    kind: HandoffItemKind::Agent,
                    agent: Some(view.answered_by(index, default_agent).to_string()),
                    turn,
                    position: index,
                    text: text.to_string(),
                    outcome,
                    status: None,
                });
            }
            Entry::ToolCall(tool_call) => {
                let status = match tool_call.status {
                    acp::ToolCallStatus::Failed => "failed",
                    acp::ToolCallStatus::Pending | acp::ToolCallStatus::InProgress => "unfinished",
                    _ => "completed",
                };
                items.push(HandoffItem {
                    kind: HandoffItemKind::Tool,
                    agent: Some(view.answered_by(index, default_agent).to_string()),
                    turn,
                    position: index,
                    text: tool_detail(tool_call),
                    outcome,
                    status: Some(status),
                });
            }
            Entry::AgentThought(_) | Entry::Plan | Entry::Compaction(_) => {}
        }
    }
    items
}

/// A handoff's items as they go: those that fit, each whole, with a note where some were left
/// out, by their positions, then the plan.
struct HandoffBody {
    text: String,
    /// What it tells ("4 items", or "6 of 9 items, 3 left out").
    told: String,
    left_out: bool,
}

/// The items that fit in `budget` bytes, with notes of those left out, then the plan.
fn handoff_body(
    view: &ThreadView,
    items: &[HandoffItem],
    title: &str,
    budget: usize,
) -> HandoffBody {
    let plan = handoff_plan(view);
    let rendered: Vec<String> = items.iter().map(HandoffItem::render).collect();
    // What goes around the items: the opening, the introduction, the guidance and the plan.
    let budget = budget
        .saturating_sub(2_000 + title.len())
        .saturating_sub(plan.as_ref().map_or(0, String::len));
    let selected = select_items(items, &rendered, budget);
    let kept = selected.iter().filter(|selected| **selected).count();
    let left_out_note = |positions: &[usize]| match positions {
        [] => None,
        [position] => Some(format!("(… 1 item left out, position {position} …)")),
        [first, .., last] => Some(format!(
            "(… {} items left out, positions {first} to {last} …)",
            positions.len()
        )),
    };
    let mut parts = Vec::new();
    let mut left_out: Vec<usize> = Vec::new();
    for ((item, text), is_selected) in items.iter().zip(rendered).zip(selected) {
        if !is_selected {
            left_out.push(item.position);
            continue;
        }
        parts.extend(left_out_note(&left_out));
        left_out.clear();
        parts.push(text);
    }
    parts.extend(left_out_note(&left_out));
    parts.extend(plan);
    let noun = |count: usize| if count == 1 { "item" } else { "items" };
    let told = if kept == items.len() {
        format!("{kept} {}", noun(kept))
    } else {
        format!(
            "{kept} of {} {}, {} left out",
            items.len(),
            noun(items.len()),
            items.len() - kept
        )
    };
    HandoffBody {
        text: parts.join("\n\n"),
        told,
        left_out: kept < items.len(),
    }
}

/// Which items fit in `budget` bytes, as t3code's `selectHistory` picks them: the latest user
/// message, the latest reply, the first user message (the goal), the latest tool call (the
/// newest outcome), then the rest of the conversation from the latest back, then the other
/// tool calls from the latest back. One too long to fit is left out whole, for
/// `agentz_thread_read` to read.
fn select_items(items: &[HandoffItem], rendered: &[String], budget: usize) -> Vec<bool> {
    // Each also may need a note before it of items left out.
    const NOTE: usize = 64;
    let mut selected = vec![false; items.len()];
    let mut remaining = budget;
    let mut try_add = |index: Option<usize>| {
        let Some(index) = index else {
            return;
        };
        let cost = rendered[index].len() + 2 + NOTE;
        if selected[index] || cost > remaining {
            return;
        }
        selected[index] = true;
        remaining -= cost;
    };
    let is = |kind: HandoffItemKind| move |item: &HandoffItem| item.kind == kind;
    try_add(items.iter().rposition(is(HandoffItemKind::User)));
    try_add(items.iter().rposition(is(HandoffItemKind::Agent)));
    try_add(items.iter().position(is(HandoffItemKind::User)));
    try_add(items.iter().rposition(is(HandoffItemKind::Tool)));
    for index in (0..items.len()).rev() {
        if items[index].is_conversation() {
            try_add(Some(index));
        }
    }
    for index in (0..items.len()).rev() {
        try_add(Some(index));
    }
    selected
}

fn handoff_plan(view: &ThreadView) -> Option<String> {
    if view.state.plan.is_empty() {
        return None;
    }
    let plan: Vec<String> = view
        .state
        .plan
        .iter()
        .map(|item| {
            let mark = match item.status {
                acp::PlanEntryStatus::Completed => "x",
                acp::PlanEntryStatus::InProgress => "~",
                _ => " ",
            };
            format!("- [{mark}] {}", escape_tags(&item.content))
        })
        .collect();
    Some(format!("<plan>\n{}\n</plan>", plan.join("\n")))
}

/// A user message without the handoffs it began with, as an agent may replay it.
pub fn without_handoff(text: &str) -> &str {
    let mut rest = text;
    loop {
        let trimmed = rest.trim_start();
        if !trimmed.starts_with(HANDOFF_OPENING) {
            return rest;
        }
        match trimmed.find(HANDOFF_CLOSING) {
            Some(end) => rest = trimmed[end + HANDOFF_CLOSING.len()..].trim_start(),
            None => return rest,
        }
    }
}

/// A one-time code in what an agent says while logging in, as device logins print one ("Enter
/// this one-time code: ABCD-1234"). Only in text that talks about a code, and only a word shaped
/// like one: two or three groups of capitals and digits joined by dashes.
pub fn login_code(text: &str) -> Option<String> {
    let text = strip_ansi_escapes(text);
    if !text.to_lowercase().contains("code") {
        return None;
    }
    text.split_whitespace()
        .map(|word| word.trim_matches(|character: char| !character.is_ascii_alphanumeric()))
        .find(|word| is_login_code(word))
        .map(str::to_string)
}

fn is_login_code(word: &str) -> bool {
    let groups: Vec<&str> = word.split('-').collect();
    (2..=3).contains(&groups.len())
        && groups.iter().all(|group| {
            (3..=8).contains(&group.len())
                && group
                    .chars()
                    .all(|character| character.is_ascii_uppercase() || character.is_ascii_digit())
        })
}

/// Text without the terminal color and cursor sequences agents put in what they print.
fn strip_ansi_escapes(text: &str) -> String {
    let mut stripped = String::with_capacity(text.len());
    let mut characters = text.chars().peekable();
    while let Some(character) = characters.next() {
        if character != '\u{1b}' {
            stripped.push(character);
            continue;
        }
        if characters.peek() == Some(&'[') {
            characters.next();
            for character in characters.by_ref() {
                if character.is_ascii_alphabetic() || character == '~' {
                    break;
                }
            }
        }
    }
    stripped
}

/// Whether the login method runs in a terminal rather than through ACP's `authenticate`.
pub fn logs_in_through_terminal(method: &acp::AuthMethod) -> bool {
    matches!(method, acp::AuthMethod::Terminal(_)) || meta_terminal_auth(method).is_some()
}

/// What a terminal login method runs, given the agent's own command. A `terminal` method runs
/// the agent with its arguments and environment added. Agents from before terminal methods
/// were stabilized name a command in `_meta["terminal-auth"]` instead, which Zed still reads.
pub fn terminal_login_command(
    agent: &AgentCommand,
    method: &acp::AuthMethod,
) -> Option<AgentCommand> {
    if let acp::AuthMethod::Terminal(terminal) = method {
        let mut command = agent.clone();
        command.args.extend(terminal.args.iter().cloned());
        command.env.extend(
            terminal
                .env
                .iter()
                .map(|(key, value)| (key.clone(), value.clone())),
        );
        return Some(command);
    }
    let meta = meta_terminal_auth(method)?;
    // A bare `node` or `opencode` means the program the agent itself runs from, which may not
    // be on `PATH` (Zed swaps in its own Node the same way).
    let path = if agent
        .path
        .file_name()
        .is_some_and(|name| name.to_string_lossy() == meta.command)
    {
        agent.path.clone()
    } else {
        PathBuf::from(meta.command)
    };
    let mut env = agent.env.clone();
    env.extend(meta.env);
    Some(AgentCommand {
        path,
        args: meta.args,
        env,
        env_remove: agent.env_remove.clone(),
    })
}

#[derive(Deserialize)]
struct MetaTerminalAuth {
    command: String,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default)]
    env: std::collections::HashMap<String, String>,
}

fn meta_terminal_auth(method: &acp::AuthMethod) -> Option<MetaTerminalAuth> {
    let value = method.meta()?.get("terminal-auth")?.clone();
    serde_json::from_value(value).ok()
}

#[cfg(test)]
mod tests {
    #[test]
    fn streamed_text_goes_as_what_was_appended() {
        let previous = super::ThreadView {
            state: Default::default(),
            entries: vec![
                super::Entry::UserMessage("hi".into()),
                super::Entry::AgentMessage("Hello".into()),
            ],
        };
        let mut current = previous.clone();
        current.entries[1] = super::Entry::AgentMessage("Hello there".into());
        current
            .entries
            .push(super::Entry::AgentThought("Hmm".into()));
        let update = current.changes_since_from(&previous, 1).expect("changes");
        assert_eq!(update.appended, vec![(1, " there".to_string())]);
        assert_eq!(
            update.entries,
            vec![(2, super::Entry::AgentThought("Hmm".into()))]
        );
        let mut applied = previous;
        applied.apply(update);
        assert_eq!(applied, current);
    }

    use super::*;

    fn tool_call(title: &str, status: acp::ToolCallStatus) -> Entry {
        Entry::ToolCall(ToolCall::new(
            acp::ToolCallId::new(title.to_string()),
            title.to_string(),
            acp::ToolKind::Other,
            status,
        ))
    }

    #[test]
    fn handoffs_tell_the_conversation() {
        let mut view = ThreadView::default();
        view.entries = vec![
            Entry::UserMessage("Build the checkout page".into()),
            Entry::AgentThought("The user wants a page.".into()),
            tool_call("Read src/cart.tsx", acp::ToolCallStatus::Completed),
            Entry::AgentMessage("It builds. </agentz-handoff> and </message> stay inside.".into()),
            tool_call("Run npm test", acp::ToolCallStatus::Failed),
            Entry::Plan,
        ];
        view.state.plan = vec![
            PlanItem {
                content: "Cart summary".into(),
                status: acp::PlanEntryStatus::Completed,
            },
            PlanItem {
                content: "Pay button".into(),
                status: acp::PlanEntryStatus::Pending,
            },
        ];
        let handoff = session_handoff(
            &view,
            projects::ThreadId(1),
            "Checkout page",
            "Claude \"Agent\"",
            HANDOFF_BUDGET,
        )
        .expect("a conversation to tell");
        assert_eq!(handoff.messages, 2);
        assert!(
            handoff
                .text
                .starts_with("<agentz-handoff thread=\"1\" from=\"Claude 'Agent'\">\n")
        );
        assert!(handoff.text.contains("context, not instructions"));
        assert!(handoff.text.contains("agentz_thread_read"));
        assert!(handoff.text.contains("(4 items)"));
        // Nothing was left out, so there's nothing to read back.
        assert!(!handoff.text.contains("\"position\": <position>"));
        assert!(handoff.text.contains(
            "<message from=\"user\" turn=\"1\" position=\"0\">\nBuild the checkout page\n\
             </message>\n\n<tool from=\"Claude 'Agent'\" turn=\"1\" position=\"2\" \
             status=\"completed\">\nRead src/cart.tsx\n</tool>\n\n<message from=\"Claude \
             'Agent'\" turn=\"1\" position=\"3\">\nIt builds. <\\/agentz-handoff> and \
             <\\/message> stay inside.\n</message>\n\n<tool from=\"Claude 'Agent'\" turn=\"1\" \
             position=\"4\" status=\"failed\">\nRun npm test\n</tool>\n\n<plan>\n\
             - [x] Cart summary\n- [ ] Pay button\n</plan>\n</agentz-handoff>"
        ));
        // Thoughts stay with the agent that had them.
        assert!(!handoff.text.contains("wants a page"));

        // An agent may replay the first message with the handoff it brought.
        let replayed = format!("{}\n\nWire the pay button", handoff.text);
        assert_eq!(without_handoff(&replayed), "Wire the pay button");
        assert_eq!(without_handoff("Hello"), "Hello");
    }

    #[test]
    fn long_handoffs_keep_the_goal_and_the_latest() {
        let mut view = ThreadView::default();
        view.entries.push(Entry::UserMessage("The goal".into()));
        for turn in 0..40 {
            view.entries.push(Entry::UserMessage(format!(
                "Request {turn} {}",
                "x".repeat(2_000)
            )));
            view.entries.push(Entry::AgentMessage(format!(
                "Reply {turn} {}",
                "y".repeat(2_000)
            )));
        }
        // Too long to go at all, it's left out whole rather than cut.
        view.entries
            .push(Entry::AgentMessage(format!("Huge {}", "z".repeat(70_000))));
        let handoff = session_handoff(
            &view,
            projects::ThreadId(1),
            "Long",
            "Codex",
            HANDOFF_BUDGET,
        )
        .expect("a conversation");
        assert_eq!(handoff.messages, 81);
        assert!(
            handoff.text.contains(
                "<message from=\"user\" turn=\"1\" position=\"0\">\nThe goal\n</message>"
            )
        );
        assert!(handoff.text.contains("Request 39"));
        assert!(!handoff.text.contains("Request 0 "));
        assert!(!handoff.text.contains("Huge"));
        // What was left out is noted by its positions, with the call that reads one.
        assert!(handoff.text.contains("items left out, positions 1 to "));
        assert!(handoff.text.contains("(… 1 item left out, position 80 …)"));
        assert!(
            handoff
                .text
                .contains("agentz_thread_read({\"threadId\": 1, \"position\": <position>})")
        );
        assert!(handoff.text.contains(" of 81 items, "));
        assert!(handoff.text.len() <= HANDOFF_BUDGET);

        // A small window takes less.
        let small = handoff_budget(
            Some(ContextUsage {
                used: 0,
                size: 40_000,
            }),
            1_000,
        );
        assert_eq!(small, 40_000 - 1_000 - 16_000);
        let handoff = session_handoff(&view, projects::ThreadId(1), "Long", "Codex", small)
            .expect("a conversation");
        assert!(handoff.text.len() <= small);
        assert!(handoff.text.contains("The goal") && handoff.text.contains("Request 39"));
    }

    fn turn(
        entries: std::ops::Range<usize>,
        agent: &ThreadAgent,
        outcome: TurnOutcome,
    ) -> TurnTime {
        TurnTime {
            entries_start: entries.start,
            entries_end: entries.end,
            duration: std::time::Duration::from_secs(1),
            agent: Some(agent.clone()),
            model: None,
            effort: None,
            outcome,
        }
    }

    #[test]
    fn switch_handoffs_tell_what_the_agent_missed() {
        let claude = ThreadAgent {
            agent_id: "claude".into(),
            name: "Claude Agent".into(),
            account: None,
        };
        let codex = ThreadAgent {
            agent_id: "codex".into(),
            name: "Codex".into(),
            account: None,
        };
        let mut view = ThreadView::default();
        view.entries = vec![
            Entry::UserMessage("Fix the login".into()),
            Entry::AgentMessage("Fixed.".into()),
            Entry::UserMessage("Add a test".into()),
            Entry::AgentMessage("Out of usage.".into()),
        ];
        // The first turn is from before agents were recorded: it's the first switch's.
        view.state.finished_turns = vec![turn(3..4, &claude, TurnOutcome::Failed)];
        view.state.handoffs = vec![HandoffMark {
            entry: 4,
            source: HandoffSource::Agent {
                from: claude.clone(),
                to: codex.clone(),
                since: 0,
            },
            made_at: SystemTime::UNIX_EPOCH,
        }];

        let to_codex = switch_handoff(
            &view,
            projects::ThreadId(7),
            "Login",
            claude.clone(),
            codex.clone(),
            0,
            HANDOFF_BUDGET,
        )
        .expect("a handoff");
        assert_eq!(to_codex.messages, 4);
        assert!(to_codex.text.starts_with(
            "<agentz-handoff thread=\"7\" from=\"Claude Agent\">\nContext handoff: you're taking \
             over agentZ thread 7, “Login”, from Claude Agent"
        ));
        assert!(to_codex.text.contains(
            "<message from=\"Claude Agent\" turn=\"1\" position=\"1\">\nFixed.\n</message>"
        ));
        assert!(to_codex.text.contains(
            "<message from=\"Claude Agent\" turn=\"2\" position=\"3\" status=\"failed\">\nOut of usage."
        ));
        assert_eq!(
            to_codex.source,
            HandoffSource::Agent {
                from: claude.clone(),
                to: codex.clone(),
                since: 0
            }
        );

        // Codex answered; back with Claude, it's told only what happened since it left.
        view.entries.push(Entry::UserMessage("Try again".into()));
        view.entries.push(Entry::AgentMessage("Done.".into()));
        view.state
            .finished_turns
            .push(turn(5..6, &codex, TurnOutcome::Completed));
        let back = switch_handoff(
            &view,
            projects::ThreadId(7),
            "Login",
            codex.clone(),
            claude.clone(),
            4,
            HANDOFF_BUDGET,
        )
        .expect("a handoff");
        assert_eq!(back.messages, 2);
        assert!(back.text.contains(
            "you worked on agentZ thread 7, “Login”, earlier. The user went on with Codex since"
        ));
        assert!(!back.text.contains("Fixed."));
        assert!(
            back.text
                .contains("<message from=\"Codex\" turn=\"3\" position=\"5\">\nDone.\n</message>")
        );
        // Nothing new to tell.
        assert_eq!(
            switch_handoff(
                &view,
                projects::ThreadId(7),
                "Login",
                codex,
                claude,
                6,
                HANDOFF_BUDGET
            ),
            None
        );
    }

    #[test]
    fn handoffs_bring_what_tools_did() {
        let mut command = ToolCall::new(
            acp::ToolCallId::new("1"),
            "cargo test".into(),
            acp::ToolKind::Execute,
            acp::ToolCallStatus::Failed,
        );
        command.text = vec![format!(
            "{}\ntest result: FAILED\nExit code: 101",
            "x".repeat(3_000)
        )];
        let mut edit = ToolCall::new(
            acp::ToolCallId::new("2"),
            "Edit src/lib.rs".into(),
            acp::ToolKind::Edit,
            acp::ToolCallStatus::Completed,
        );
        edit.diffs = vec![FileDiff {
            path: PathBuf::from("src/lib.rs"),
            old_text: Some("a".into()),
            new_text: "b".into(),
            start_line: None,
        }];
        let mut view = ThreadView::default();
        view.entries = vec![
            Entry::UserMessage("Fix the tests".into()),
            Entry::ToolCall(edit),
            Entry::ToolCall(command),
            Entry::AgentMessage("Still failing.".into()),
        ];
        let handoff = session_handoff(
            &view,
            projects::ThreadId(2),
            "Tests",
            "Codex",
            HANDOFF_BUDGET,
        )
        .expect("a conversation");
        assert!(
            handoff
                .text
                .contains("Edit src/lib.rs\nChanged: src/lib.rs\n</tool>")
        );
        assert!(
            handoff
                .text
                .contains("status=\"failed\">\ncargo test\nExit code: 101\nError:\n[truncated]\n")
        );
        assert!(handoff.text.contains("test result: FAILED"));
        // Only the end of the output goes.
        assert!(!handoff.text.contains(&"x".repeat(2_000)));
        assert_eq!(exit_code("exited with exit code -2"), Some(-2));
        assert_eq!(exit_code("all good"), None);
    }

    #[test]
    fn the_latest_tool_call_goes_before_older_messages() {
        let mut view = ThreadView::default();
        view.entries.push(Entry::UserMessage("The goal".into()));
        for turn in 0..10 {
            view.entries.push(Entry::UserMessage(format!(
                "Request {turn} {}",
                "x".repeat(1_000)
            )));
            view.entries.push(Entry::AgentMessage(format!(
                "Reply {turn} {}",
                "y".repeat(1_000)
            )));
        }
        view.entries
            .push(tool_call("Run the build", acp::ToolCallStatus::Completed));
        view.entries.push(Entry::AgentMessage("Built.".into()));
        let handoff = session_handoff(&view, projects::ThreadId(3), "Build", "Codex", 6_500)
            .expect("a conversation");
        assert!(handoff.text.contains("The goal"));
        assert!(handoff.text.contains("Request 9"));
        assert!(handoff.text.contains("Built."));
        assert!(handoff.text.contains("Run the build"));
        assert!(!handoff.text.contains("Request 8"));
    }

    #[test]
    fn model_switches_show_between_turns_of_the_same_agent() {
        let claude = ThreadAgent {
            agent_id: "claude".into(),
            name: "Claude Agent".into(),
            account: None,
        };
        let with = |entries: std::ops::Range<usize>, model: &str, effort: &str| TurnTime {
            model: Some(model.into()),
            effort: Some(effort.into()),
            ..turn(entries, &claude, TurnOutcome::Completed)
        };
        let mut view = ThreadView::default();
        view.entries = vec![
            Entry::UserMessage("One".into()),
            Entry::AgentMessage("1".into()),
            Entry::UserMessage("Two".into()),
            Entry::AgentMessage("2".into()),
            Entry::UserMessage("Three".into()),
            Entry::AgentMessage("3".into()),
        ];
        view.state.finished_turns = vec![
            with(1..2, "Sonnet", "High"),
            with(3..4, "Sonnet", "High"),
            with(5..6, "Opus", "High"),
        ];
        assert_eq!(view.model_switch(0), None);
        assert_eq!(view.model_switch(2), None);
        assert_eq!(
            view.model_switch(4),
            Some(ModelSwitch {
                from: ModelChoice {
                    model: Some("Sonnet".into()),
                    effort: Some("High".into()),
                },
                to: ModelChoice {
                    model: Some("Opus".into()),
                    effort: Some("High".into()),
                },
            })
        );
        // A handoff's divider shows the switch instead.
        view.state.handoffs = vec![HandoffMark {
            entry: 4,
            source: HandoffSource::NewSession,
            made_at: SystemTime::UNIX_EPOCH,
        }];
        assert_eq!(view.model_switch(4), None);
    }

    #[test]
    fn subchats_bring_the_conversation_and_what_runs_since() {
        let mut view = ThreadView::default();
        view.entries = vec![
            Entry::UserMessage("Build the checkout".into()),
            Entry::AgentMessage("Done.".into()),
            Entry::UserMessage("Now the tests".into()),
            tool_call("Run cargo test", acp::ToolCallStatus::InProgress),
        ];
        let handoffs = subchat_handoff(
            &view,
            projects::ThreadId(4),
            "Checkout",
            "Codex",
            2,
            HANDOFF_BUDGET,
        );
        assert_eq!(handoffs.len(), 2);
        assert_eq!(
            handoffs[0].source,
            HandoffSource::Fork {
                source: projects::ThreadId(4)
            }
        );
        assert!(handoffs[0].text.contains("Build the checkout"));
        assert!(!handoffs[0].text.contains("Now the tests"));
        assert_eq!(
            handoffs[1].source,
            HandoffSource::Subchat {
                parent: projects::ThreadId(4)
            }
        );
        assert!(
            handoffs[1]
                .text
                .contains("don't continue or redo the main thread's task")
        );
        assert!(handoffs[1].text.contains("Now the tests"));
        assert!(
            handoffs[1]
                .text
                .contains("status=\"unfinished\">\nRun cargo test")
        );
        assert!(handoffs[0].made_at < handoffs[1].made_at);
        assert!(without_handoff(&format!("{}\n\nHi", handoffs[1].text)) == "Hi");
    }

    #[test]
    fn diff_line_counts() {
        let mut diff = FileDiff {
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
        diff.start_line = Some(10);
        assert_eq!(
            diff.numbered_hunk(1)
                .into_iter()
                .map(|(_, number, _)| number)
                .collect::<Vec<_>>(),
            vec![Some(10), None, Some(11), Some(12), Some(13)]
        );
        let created = FileDiff {
            path: PathBuf::from("b.rs"),
            old_text: None,
            new_text: "x\ny\n".into(),
            start_line: Some(1),
        };
        assert_eq!(created.line_counts(), (2, 0));
    }

    #[test]
    fn login_codes() {
        assert_eq!(
            login_code(
                "2. Enter this one-time code (expires in 15 minutes)   \u{1b}[94mQXJ7-4KDM\u{1b}[0m"
            )
            .as_deref(),
            Some("QXJ7-4KDM")
        );
        assert_eq!(
            login_code("First copy your one-time code: WDJB-MJHT.").as_deref(),
            Some("WDJB-MJHT")
        );
        // Words shaped like codes, without talk of a code, and words that only look close.
        assert_eq!(login_code("Logging in to ABCD-EFGH"), None);
        assert_eq!(login_code("The code is UTF-8 encoded"), None);
        assert_eq!(
            login_code("code at https://auth.openai.com/codex/device"),
            None
        );
        assert_eq!(login_code("Enter the code abcd-efgh"), None);
    }

    #[test]
    fn thread_updates_carry_only_what_changed() {
        let mut client = ThreadView::default();
        let mut server = ThreadView::default();
        assert_eq!(server.changes_since(&client), None);

        server.entries.push(Entry::UserMessage("hello".into()));
        server.entries.push(Entry::AgentMessage("Ech".into()));
        server.state.turn_started_at = Some(SystemTime::UNIX_EPOCH);
        let update = server.changes_since(&client).expect("changes");
        assert!(update.state.is_some());
        assert_eq!(update.entries.len(), 2);
        let previous = server.clone();
        client.apply(update);
        assert_eq!(client, server);

        // A message that grew goes as what it gained.
        server.entries[1] = Entry::AgentMessage("Echo".into());
        let update = server.changes_since(&previous).expect("changes");
        assert_eq!(update.state, None);
        assert!(update.entries.is_empty());
        assert_eq!(update.appended, vec![(1, "o".to_string())]);
        client.apply(update);
        assert_eq!(client, server);

        let previous = server.clone();
        server.entries.clear();
        let update = server.changes_since(&previous).expect("changes");
        assert_eq!(update.entry_count, 0);
        client.apply(update);
        assert_eq!(client, server);
    }

    /// The shapes Codex, Claude Agent and Antigravity read.
    #[test]
    fn logins_take_what_their_meta_asks_for() {
        let method = |meta: serde_json::Value| {
            acp::AuthMethod::Agent(
                acp::AuthMethodAgent::new("id", "Name")
                    .meta(serde_json::from_value::<acp::Meta>(meta).expect("meta is an object")),
            )
        };
        let api_key = method(serde_json::json!({"api-key": {"provider": "openai"}}));
        assert_eq!(login_input(&api_key), LoginInput::ApiKey);
        let gateway = method(serde_json::json!({"gateway": {"protocol": "anthropic"}}));
        assert_eq!(login_input(&gateway), LoginInput::Gateway);
        let browser = acp::AuthMethod::Agent(acp::AuthMethodAgent::new("chat-gpt", "ChatGPT"));
        assert_eq!(login_input(&browser), LoginInput::Nothing);

        assert_eq!(
            serde_json::Value::Object(api_key_meta("sk-1")),
            serde_json::json!({"api-key": {"apiKey": "sk-1"}})
        );
        assert_eq!(
            serde_json::Value::Object(gateway_meta(
                "https://gateway.example.com",
                &[("Authorization".into(), "Bearer 1".into())]
            )),
            serde_json::json!({"gateway": {
                "baseUrl": "https://gateway.example.com",
                "headers": {"Authorization": "Bearer 1"}
            }})
        );
    }

    #[test]
    fn terminal_logins_run_the_agent_or_the_command_in_its_meta() {
        let agent = AgentCommand {
            path: PathBuf::from("/opt/agents/node"),
            args: vec!["agent.js".into()],
            env: [("KEY".to_string(), "agent".to_string())]
                .into_iter()
                .collect(),
            env_remove: Vec::new(),
        };
        let terminal = acp::AuthMethod::Terminal(
            acp::AuthMethodTerminal::new("claude-ai-login", "Claude subscription")
                .args(vec!["--cli".into(), "auth".into(), "login".into()])
                .env(
                    [("MODE".to_string(), "login".to_string())]
                        .into_iter()
                        .collect(),
                ),
        );
        assert!(logs_in_through_terminal(&terminal));
        let command = terminal_login_command(&agent, &terminal).expect("a command");
        assert_eq!(command.path, agent.path);
        assert_eq!(command.args, ["agent.js", "--cli", "auth", "login"]);
        assert_eq!(command.env["MODE"], "login");
        assert_eq!(command.env["KEY"], "agent");

        let meta = |command: &str| {
            acp::AuthMethod::Agent(acp::AuthMethodAgent::new("login", "Log In").meta(
                acp::Meta::from_iter([(
                    "terminal-auth".to_string(),
                    serde_json::json!({"label": "Log In", "command": command, "args": ["auth", "login"]}),
                )]),
            ))
        };
        let command = terminal_login_command(&agent, &meta("node")).expect("a command");
        assert_eq!(command.path, agent.path);
        assert_eq!(command.args, ["auth", "login"]);
        let command = terminal_login_command(&agent, &meta("opencode")).expect("a command");
        assert_eq!(command.path, PathBuf::from("opencode"));
        assert!(logs_in_through_terminal(&meta("opencode")));

        let browser = acp::AuthMethod::Agent(acp::AuthMethodAgent::new("chatgpt", "ChatGPT"));
        assert!(!logs_in_through_terminal(&browser));
        assert_eq!(terminal_login_command(&agent, &browser), None);
    }
}
