//! The pieces a row is drawn from: a call's state, sentences, results, spans, thread and
//! terminal lines, subjects and labels, and the words they're made of.

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::thread::ToolCall;
use projects::{ThreadId, TurnFailure};
use serde_json::Value;
use ui::utils::capitalize;

use super::text_in;
use crate::project_store::ThreadStatus;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CallState {
    Running,
    Done,
    Failed,
}

impl CallState {
    fn of(status: &acp::ToolCallStatus) -> Self {
        match status {
            acp::ToolCallStatus::Pending | acp::ToolCallStatus::InProgress => Self::Running,
            acp::ToolCallStatus::Failed => Self::Failed,
            _ => Self::Done,
        }
    }

    /// [`Self::of`] its status, where a call cut off by a stopped turn or denied by the user
    /// didn't happen either.
    pub fn of_call(tool_call: &ToolCall) -> Self {
        if tool_call.stopped && !matches!(tool_call.status, acp::ToolCallStatus::Completed) {
            return Self::Failed;
        }
        if tool_call
            .answer
            .as_ref()
            .is_some_and(agentz_protocol::thread::ToolAnswer::is_denied)
        {
            return Self::Failed;
        }
        Self::of(&tool_call.status)
    }
}

pub(super) struct Verbs {
    pub(super) base: String,
    pub(super) present: String,
    pub(super) past: String,
}

/// What one of agentZ's tools did: "Started a subthread:" and its title, with the thread it
/// made, which the row opens.
#[derive(Debug, PartialEq)]
pub struct Sentence {
    pub verb: String,
    pub subject: Option<Subject>,
    /// A second part after the subject, with the word that joins it: "into" and the terminal
    /// typed into.
    pub object: Option<(String, Subject)>,
    pub opens: Option<ThreadId>,
    /// Where in Settings what a catalog call changed shows, once it's done.
    pub setting: Option<agentz_protocol::setup::SettingsPlace>,
}

/// What came of one of agentZ's tools, after its sentence ([`OwnTool::result`]).
#[derive(Debug, PartialEq)]
pub enum OwnResult {
    Words(String),
    /// The lines a thread changed.
    Changes {
        added: u64,
        removed: u64,
    },
}

/// A part of what an opened row of agentZ's tools shows ([`OwnTool::view`]).
#[derive(Debug, PartialEq)]
pub enum OwnPart {
    /// A line of words, cut to the row's width.
    Line(Vec<Span>),
    Thread(ThreadLine),
    /// What a command or a terminal printed, in the code font.
    Printed(String),
    /// A message, as written.
    Prose(String),
    /// A file a thread changed, with its lines added and removed.
    File {
        path: String,
        added: u64,
        removed: u64,
    },
}

#[derive(Debug, PartialEq)]
pub struct Span {
    pub text: String,
    pub style: SpanStyle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpanStyle {
    /// A name, brighter than the line.
    Bright,
    Plain,
    /// Where something is, dimmer than the line.
    Dim,
    /// A branch or a command, in the code font.
    Code,
    Error,
}

impl Span {
    fn styled(text: impl Into<String>, style: SpanStyle) -> Self {
        Self {
            text: text.into(),
            style,
        }
    }

    pub(super) fn bright(text: impl Into<String>) -> Self {
        Self::styled(text, SpanStyle::Bright)
    }

    pub(super) fn plain(text: impl Into<String>) -> Self {
        Self::styled(text, SpanStyle::Plain)
    }

    pub(super) fn dim(text: impl Into<String>) -> Self {
        Self::styled(text, SpanStyle::Dim)
    }

    pub(super) fn code(text: impl Into<String>) -> Self {
        Self::styled(text, SpanStyle::Code)
    }

    pub(super) fn error(text: impl Into<String>) -> Self {
        Self::styled(text, SpanStyle::Error)
    }
}

/// A thread or a subthread as agentZ's tools describe it: its title, then its agent, model and
/// how it stands in words, and when it was last active or ended.
#[derive(Debug, PartialEq)]
pub struct ThreadLine {
    pub title: String,
    pub details: Vec<String>,
    /// For the dot before its title; `None` for one at rest or stopped.
    pub status: Option<ThreadStatus>,
    /// An RFC 3339 time.
    pub at: Option<String>,
}

impl ThreadLine {
    /// A thread's summary, or a delegated task's result.
    pub(super) fn of(thread: &Value) -> Option<Self> {
        let title = text_in(thread.get("title"))?;
        let (words, status) = thread_status(thread).unzip();
        let details = [
            text_in(thread.get("agentName")),
            text_in(thread.get("model")),
            words.map(|words| words.to_lowercase()),
            // What isn't a main, active thread says what it is and how it stands.
            text_in(thread.get("kind")).filter(|kind| kind != "thread"),
            text_in(thread.get("state")).filter(|state| state != "active"),
        ]
        .into_iter()
        .flatten()
        .collect();
        Some(Self {
            title,
            details,
            status: status.flatten(),
            at: text_in(thread.get("lastActivityAt")).or_else(|| text_in(thread.get("endedAt"))),
        })
    }
}

/// How a thread or a delegated task stands, as agentZ's tools give it: in the words its card
/// has, and as its card's status, which one at rest or stopped has none of.
pub(super) fn thread_status(thread: &Value) -> Option<(String, Option<ThreadStatus>)> {
    let given = text_in(thread.get("status"))?;
    // A task says only that it waits, and its thread for what.
    let given = match given.as_str() {
        "waiting" => text_in(thread.get("threadStatus")).unwrap_or(given),
        _ => given,
    };
    let status = match given.as_str() {
        "running" | "starting" | "queued" => Some(ThreadStatus::Working),
        "waiting_for_approval" => Some(ThreadStatus::PendingApproval),
        "waiting_for_input" => Some(ThreadStatus::AwaitingInput),
        "needs_login" => Some(ThreadStatus::Failed(TurnFailure::LoginNeeded)),
        "failed" => Some(ThreadStatus::Failed(TurnFailure::Other)),
        "completed" => Some(ThreadStatus::Completed),
        _ => None,
    };
    let words = match (given.as_str(), status) {
        // They say more than the status, or as much.
        ("starting" | "queued" | "failed", _) => capitalize(&given),
        ("cancelled" | "cancel_requested" | "interrupted", _) => "Stopped".to_string(),
        (_, Some(status)) => status.label().to_string(),
        (_, None) => capitalize(&given),
    };
    Some((words, status))
}

/// A workspace's kind, as `agentz_workspace_status` and `agentz_workspace_list` name it.
pub(super) fn workspace_kind(kind: &str) -> String {
    match kind {
        "pasture" => "Pasture".to_string(),
        "worktree" => "Worktree".to_string(),
        "checkout" => "The project's checkout".to_string(),
        kind => capitalize(kind),
    }
}

/// A terminal as `agentz_terminal_list` and `agentz_terminal_start` describe it: what runs in
/// it, or its thread (or the workspace it was in, in a conversation from when there were
/// some), then how it's doing and its folder.
pub(super) fn terminal_line(terminal: &Value) -> Option<OwnPart> {
    let name = match text_in(terminal.get("command")) {
        Some(command) => Span::code(command),
        None => match text_in(terminal.get("threadTitle")) {
            Some(title) => Span::bright(title),
            None => {
                let workspace = text_in(terminal.get("workspace"))?;
                let tab = text_in(terminal.get("tab"));
                Span::bright(match tab {
                    Some(tab) => format!("{workspace}, {tab}"),
                    None => workspace,
                })
            }
        },
    };
    let status = match text_in(terminal.get("status")).as_deref() {
        Some("running") => Some("running".to_string()),
        Some("exited") => exit_words(terminal).map(|words| words.to_lowercase()),
        Some("not_started") => Some("not started".to_string()),
        Some("closed") => Some("closed".to_string()),
        _ => None,
    };
    let mut spans = vec![name];
    spans.extend(status.map(Span::plain));
    spans.extend(text_in(terminal.get("folder")).map(Span::dim));
    Some(OwnPart::Line(spans))
}

/// How a process ended, from its `exitCode` or `signal`: "Exit 0", "SIGKILL".
pub(super) fn exit_words(output: &Value) -> Option<String> {
    match output.get("exitCode").and_then(Value::as_i64) {
        Some(code) => Some(format!("Exit {code}")),
        None => text_in(output.get("signal")),
    }
}

/// A message with code in backticks, as the server writes them, in spans. Its last period
/// goes, as a line's spans are set apart.
pub(super) fn code_spans(message: &str) -> Vec<Span> {
    message
        .trim_end()
        .trim_end_matches('.')
        .split('`')
        .enumerate()
        .filter(|(_, text)| !text.trim().is_empty())
        .map(|(index, text)| {
            if index % 2 == 1 {
                Span::code(text)
            } else {
                Span::plain(text.trim())
            }
        })
        .collect()
}

/// How many lines a terminal's text has, without the empty ones at its end.
pub(super) fn printed_lines(text: &str) -> usize {
    text.trim_end().lines().count()
}

/// What `agentz_terminal_send` typed: its text, then its keys, with Enter as ⏎.
pub(super) fn typed(arguments: &Value) -> Option<String> {
    let key = |name: &str| match name.trim().to_ascii_lowercase().as_str() {
        "enter" | "return" => "⏎".to_string(),
        _ => name.trim().to_string(),
    };
    let mut parts: Vec<String> = text_in(arguments.get("text")).into_iter().collect();
    parts.extend(
        arguments
            .get("keys")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .filter(|name| !name.trim().is_empty())
            .map(key),
    );
    if arguments.get("submit").and_then(Value::as_bool) == Some(true) {
        parts.push("⏎".to_string());
    }
    (!parts.is_empty()).then(|| parts.join(" "))
}

/// "1 thread", "8 threads".
pub(super) fn counted(count: usize, one: &str, many: &str) -> String {
    if count == 1 {
        format!("1 {one}")
    } else {
        format!("{count} {many}")
    }
}

#[derive(Debug, PartialEq)]
pub struct Subject {
    pub text: String,
    pub style: SubjectStyle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SubjectStyle {
    /// A thread's title, brighter than the row.
    Title,
    /// A command or a branch, in the code font.
    Code,
    /// Words that stand in for a name the call didn't give, in the row's own gray.
    Plain,
}

impl Subject {
    pub(super) fn title(text: String) -> Self {
        Self {
            text,
            style: SubjectStyle::Title,
        }
    }

    pub(super) fn code(text: String) -> Self {
        Self {
            text,
            style: SubjectStyle::Code,
        }
    }

    pub(super) fn plain(text: &str) -> Self {
        Self {
            text: text.to_string(),
            style: SubjectStyle::Plain,
        }
    }
}

/// A row's words, in pieces drawn each its own way.
#[derive(Clone, Debug, PartialEq)]
pub struct ActionLabel {
    pub parts: Vec<LabelPart>,
    /// Dim words after them: where it was, or an MCP server's name.
    pub detail: Option<String>,
    /// What came of it, last, after a dot.
    pub outcome: Option<String>,
}

impl ActionLabel {
    /// The line as one run of words, as it reads.
    pub fn plain_text(&self) -> String {
        self.parts
            .iter()
            .map(|part| match part {
                LabelPart::Words(text)
                | LabelPart::Name(text)
                | LabelPart::Code(text)
                | LabelPart::Title(text) => text.as_str(),
            })
            .chain(self.detail.as_deref())
            .chain(self.outcome.iter().flat_map(|outcome| ["·", outcome]))
            .collect::<Vec<_>>()
            .join(" ")
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum LabelPart {
    /// Words in the row's gray, never cut short.
    Words(String),
    /// A name in the row's gray, cut short with "…" when it doesn't fit.
    Name(String),
    /// A path or a pattern, in the code font.
    Code(String),
    /// What it acted on, in the brighter gray.
    Title(String),
}
