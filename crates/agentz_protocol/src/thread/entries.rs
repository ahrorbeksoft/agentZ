//! The entries of a thread's conversation, and the tool calls and plans in them.

use std::path::PathBuf;
use std::time::SystemTime;

use agent_client_protocol::v1::schema as acp;
use gpui_shared_string::SharedString;
use serde::{Deserialize, Serialize};

use super::{FileDiff, PermissionOption};
use crate::PromptPart;
use crate::attachments::AttachmentId;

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
    /// A client's stand-in for an entry it hasn't fetched yet: a window of a thread sends
    /// only its newest entries ([`super::ThreadWindow`]). Never on the server, nor saved.
    Unloaded,
}

impl Entry {
    pub(super) fn text_mut(&mut self) -> Option<&mut String> {
        match self {
            Entry::UserMessage(text) | Entry::AgentMessage(text) | Entry::AgentThought(text) => {
                Some(text)
            }
            Entry::ToolCall(_) | Entry::Plan | Entry::Compaction(_) | Entry::Unloaded => None,
        }
    }

    /// The text this message has beyond `previous`, the same kind of message it grew from.
    pub(super) fn appended_to<'a>(&'a self, previous: &Entry) -> Option<&'a str> {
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
    /// The agent started it by itself while the thread was idle, as Claude Agent does before
    /// its prompt cache expires.
    #[serde(default)]
    pub idle: bool,
}

impl Compaction {
    pub fn new(id: acp::CompactionId) -> Self {
        Self {
            id,
            status: acp::CompactionStatus::InProgress,
            summary: String::new(),
            error: None,
            idle: false,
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
    /// The agent's own name for the tool, when it says: Claude Agent's
    /// `_meta.claudeCode.toolName` ("Bash"), Devin's `cognition.ai/inferenceToolName` ("exec").
    #[serde(default)]
    pub tool_name: Option<String>,
    /// The folder a command ran in, when the agent says apart from the command (Devin's
    /// `cognition.ai/cwd`).
    #[serde(default)]
    pub folder: Option<String>,
    /// How a command ended, when the agent says apart from its output: Devin's
    /// `terminal_exit`, Claude Agent's on its terminal output, Antigravity's `rawOutput`.
    #[serde(default)]
    pub exit_code: Option<i32>,
    /// The agent's own id for what the call left running in the background, by which it speaks
    /// of it later. Kept from the call's first answer, which its output can take the place of.
    #[serde(default)]
    pub task_id: Option<String>,
    /// Files and pages the tool gave back as links (ACP's `resource_link`).
    #[serde(default)]
    pub links: Vec<ToolLink>,
    /// What the agent sent of the call, each message as JSON, first to last, bounded
    /// ([`ToolCall::SENT_LIMIT`]): for "What the Agent Sent".
    #[serde(default)]
    pub sent: Vec<String>,
}

/// The exit code a line says, when it says nothing else.
fn exit_code_in(line: &str) -> Option<i32> {
    let line = line.trim().trim_start_matches('[').trim_end_matches(']');
    let line = line.to_ascii_lowercase();
    let code = [
        "exit code",
        "exited with code",
        "exited with exit code",
        "process exited with code",
        "command exited with code",
    ]
    .iter()
    .find_map(|words| line.strip_prefix(words))?;
    code.trim_start_matches([':', '=', ' '])
        .trim_end_matches('.')
        .parse()
        .ok()
}

/// A file or page a tool gave back as a link.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolLink {
    pub uri: String,
    /// Its name, as the tool gave it.
    pub name: String,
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
    /// How the command it ran ended: as the agent said apart from the output, or in a line of
    /// the output that says only that. Before it, as Claude Agent's "Exit code 1" and
    /// Antigravity's "Command exited with code 1.", or after it, as Devin's "Exited with code 1"
    /// and agentZ's own "[Process exited with code 1]".
    pub fn command_exit_code(&self) -> Option<i32> {
        let first = |text: &String| {
            text.lines()
                .find(|line| !line.starts_with("```"))
                .and_then(exit_code_in)
        };
        let last = |text: &String| text.lines().rev().find_map(exit_code_in);
        self.exit_code
            .or_else(|| self.text.iter().find_map(first))
            .or_else(|| self.text.iter().rev().find_map(last))
    }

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
            tool_name: None,
            folder: None,
            exit_code: None,
            task_id: None,
            links: Vec::new(),
            sent: Vec::new(),
        }
    }

    /// The most of what the agent sent kept on a call, in bytes: a call's first messages and
    /// its last, each cut short, so a long command's output doesn't grow the transcript.
    pub const SENT_LIMIT: usize = 24 * 1024;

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
    /// The id the client that sent it gave it ([`crate::Request::QueueMessage`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message_id: Option<u64>,
}

/// Why a message stays in the queue though it was to be sent ([`super::ThreadState::queue_refusal`]).
/// The server tries it again by itself after a while, and at once on Send Now or anything else
/// the user does with the queue.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueueRefusal {
    /// The [`QueuedMessage::id`].
    pub message: u64,
    /// A few words, to show under it.
    pub reason: SharedString,
}

/// Where one of the user's messages a client gave an id ([`crate::Request::Prompt`]) is, for
/// that client to show its own copy until the thread shows it, and for "Not read yet" under
/// one the agent hasn't taken in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessageMark {
    pub id: u64,
    /// The entry it is, once the thread shows it; `None` while the server holds it for the
    /// agent (what it mentions being read, or a turn to end).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry: Option<usize>,
    /// The agent has taken it in.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub read: bool,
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
