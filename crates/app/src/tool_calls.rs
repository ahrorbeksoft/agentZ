//! How a tool call's row reads: agentZ's own tools as what they did, an agent's subagents as
//! their cards, and every other tool call by ACP's `title`, `kind`, `content` and `locations`,
//! as Zed shows them, whichever agent called it.

use std::path::{Path, PathBuf};

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::artifacts::ArtifactId;
use agentz_protocol::mcp_servers::AGENTZ_TOOLS;
use agentz_protocol::thread::ToolCall;
use gpui::{App, SharedString};
use projects::ThreadId;
use serde_json::Value;
use theme::{GlobalTheme, IconTheme};
use util::paths::PathExt as _;

mod answer;
pub mod commands;
mod described;
mod json_words;
mod known_tools;
mod mcp;
mod own_results;
pub mod reads;
mod row_parts;
mod sentence;
mod setup_words;
mod small_calls;
pub mod terminal_text;
mod titles;
mod tool_words;
mod usage_view;
mod web;
mod workflow;

pub use answer::{Block, Fact, FactValue, Item, Page, without_scheme};
pub use described::{Described, describe, described_label, markdown_source, reference};
pub use mcp::RequestLine;
pub use row_parts::{
    ActionLabel, CallState, LabelPart, OwnPart, OwnResult, Sentence, Span, SpanStyle, Subject,
    SubjectStyle, ThreadLine,
};
pub use small_calls::{Reference, Referred};
pub use titles::plain_label;
use titles::{ProxiedMcpCall, catalog_tool_in_title, is_mcp_proxy_title, own_tool_in_title};
pub use workflow::{Workflow, WorkflowAgent, WorkflowPhase, is_workflow};

/// What a tool call is, for its row.
pub enum ToolCallKind {
    /// One of agentZ's own tools, with what the agent passed it and what it gave back.
    Own {
        tool: OwnTool,
        arguments: Value,
        output: Option<Value>,
    },
    /// One of the agent's own subagents.
    Subagent(SubagentCall),
    /// Anything else, shown by its kind and the agent's title.
    Plain,
}

impl ToolCallKind {
    pub fn of(tool_call: &ToolCall) -> Self {
        if let Some(subagent) = SubagentCall::of(tool_call) {
            return Self::Subagent(subagent);
        }
        let output = || tool_call.text.iter().find_map(|text| json_in(text));
        // A proxied call's title names the proxy, so its input alone says which tool it is.
        // A catalog tool called by its own name reads as `agentz_tool_call` naming it.
        let catalog_call = |name: String, arguments: Value| Self::Own {
            tool: OwnTool::ToolCall,
            arguments: serde_json::json!({"name": name, "arguments": arguments}),
            output: output(),
        };
        if is_command_or_file(tool_call) {
            return Self::Plain;
        }
        if let Some(proxied) = ProxiedMcpCall::of(tool_call) {
            if let Some(tool) = proxied.own_tool() {
                return Self::Own {
                    tool,
                    arguments: proxied.arguments,
                    output: output(),
                };
            }
            return match proxied.catalog_tool() {
                Some(name) => catalog_call(name, proxied.arguments),
                None => Self::Plain,
            };
        }
        if let Some(tool) = own_tool_in_title(&tool_call.title) {
            return Self::Own {
                tool,
                arguments: tool_arguments(raw_input(tool_call)),
                output: output(),
            };
        }
        match catalog_tool_in_title(&tool_call.title) {
            Some(name) => catalog_call(name, tool_arguments(raw_input(tool_call))),
            None => Self::Plain,
        }
    }

    /// The subthreads a `agentz_subthread_start` or `agentz_subthread_start_many` call started, in order, once it
    /// has, or the one its agent's own subagent works in. A task on another machine has a
    /// thread here too, which its id is.
    pub fn delegated_subthreads(&self) -> Vec<ThreadId> {
        let started = |output: &Value| {
            ["childThreadId", "threadId"]
                .iter()
                .find_map(|key| thread_id_in(output.get(key)))
        };
        match self {
            Self::Own {
                tool: OwnTool::DelegateTask,
                output: Some(output),
                ..
            } => started(output).into_iter().collect(),
            Self::Own {
                tool: OwnTool::DelegateTasks,
                output: Some(output),
                ..
            } => output
                .get("tasks")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(started)
                .collect(),
            Self::Subagent(subagent) => vec![subagent.subthread],
            _ => Vec::new(),
        }
    }
}

/// A command or a change to a file, never one of agentZ's tools: its title is the command
/// or the path, which may name a tool without being one (a commit message that mentions
/// `agentz_secret_request`). Codex and Antigravity report an MCP server's tool as a command too, but
/// its input names it.
fn is_command_or_file(tool_call: &ToolCall) -> bool {
    if is_mcp_command(tool_call) {
        return false;
    }
    matches!(
        tool_call.kind,
        acp::ToolKind::Execute
            | acp::ToolKind::Read
            | acp::ToolKind::Edit
            | acp::ToolKind::Delete
            | acp::ToolKind::Move
    )
}

/// Whether the call is an MCP server's tool that its agent reports as a command, as Codex and
/// Antigravity do.
pub fn is_mcp_command(tool_call: &ToolCall) -> bool {
    matches!(tool_call.kind, acp::ToolKind::Execute) && mcp::is_proxied(tool_call)
}

/// The one of agentZ's own tools the call is, by its title, or by its input when its title
/// names a proxy, without reading what it gave back.
pub fn own_tool_named_in(tool_call: &ToolCall) -> Option<OwnTool> {
    if is_command_or_file(tool_call) {
        return None;
    }
    match ProxiedMcpCall::of(tool_call) {
        Some(proxied) => proxied
            .own_tool()
            .or_else(|| proxied.catalog_tool().map(|_| OwnTool::ToolCall)),
        None => own_tool_in_title(&tool_call.title)
            .or_else(|| catalog_tool_in_title(&tool_call.title).map(|_| OwnTool::ToolCall)),
    }
}

/// Whether the call is `agentz_subthread_start` or `agentz_subthread_start_many`, whose subthreads show in a card
/// apart from the work around it, as a subagent's does.
pub fn is_delegation(tool_call: &ToolCall) -> bool {
    // Told apart by name before the input is parsed, as most calls aren't one.
    let title = tool_call.title.as_str();
    if ![
        "agentz_subthread_start",
        "Delegate a child task",
        "Delegate child tasks",
    ]
    .iter()
    .any(|name| title.contains(name))
        && !is_mcp_proxy_title(title)
    {
        return false;
    }
    matches!(
        ToolCallKind::of(tool_call),
        ToolCallKind::Own {
            tool: OwnTool::DelegateTask | OwnTool::DelegateTasks,
            ..
        }
    )
}

/// One of the agent's own subagents, which works in a subthread of its own (ACP's subagent
/// sessions) and shows as the card the server adds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubagentCall {
    /// What it's doing: the card's title.
    pub description: String,
    /// The subthread it works in.
    pub subthread: ThreadId,
}

impl SubagentCall {
    pub fn of(tool_call: &ToolCall) -> Option<Self> {
        Some(Self {
            description: tool_call.title.trim().to_string(),
            subthread: tool_call.subthread?,
        })
    }
}

/// Whether the call controlled the computer.
pub fn uses_computer(tool_call: &ToolCall) -> bool {
    let named = |name: &str| {
        let (server, tool) = name.strip_prefix("mcp__")?.split_once("__")?;
        Some(known_tools::is_computer(server) || tool == "computer")
    };
    tool_call.tool_name.as_deref().and_then(named) == Some(true)
}

/// What a finished call did, in its row's words, without what came of it. The user's names for
/// threads and agents aren't looked up.
pub fn done_words(tool_call: &ToolCall) -> Option<String> {
    let parts: Vec<String> = match ToolCallKind::of(tool_call) {
        ToolCallKind::Own {
            tool,
            arguments,
            output,
        } => {
            // An agent's id is its name and "-acp".
            let agent_name = |id: &agentz_protocol::agents::AgentId| {
                let id = id.0.trim_end_matches("-acp").replace('-', " ");
                Some(ui::utils::capitalize(&id))
            };
            let sentence = tool.sentence(
                &arguments,
                output.as_ref(),
                CallState::of_call(tool_call),
                &|_| None,
                &agent_name,
            );
            let mut parts = vec![sentence.verb];
            parts.extend(sentence.subject.map(|subject| subject.text));
            if let Some((joint, object)) = sentence.object {
                parts.extend([joint, object.text]);
            }
            parts
        }
        ToolCallKind::Subagent(_) => return None,
        ToolCallKind::Plain => described_label(tool_call)?
            .parts
            .into_iter()
            .map(|part| match part {
                LabelPart::Words(text)
                | LabelPart::Name(text)
                | LabelPart::Code(text)
                | LabelPart::Title(text) => text,
            })
            .collect(),
    };
    let words: Vec<&str> = parts
        .iter()
        .flat_map(|part| part.split_whitespace())
        .collect();
    Some(answer::cut(&words.join(" "), 60)).filter(|words| !words.is_empty())
}

/// Whether the call is one of the agent's own subagents ([`SubagentCall`]).
pub fn is_subagent(tool_call: &ToolCall) -> bool {
    tool_call.subthread.is_some()
}

/// Whether the call's title may be of a publish: asked before its answer is searched or parsed,
/// as most calls aren't one.
pub fn may_publish(tool_call: &ToolCall) -> bool {
    let title = tool_call.title.as_str();
    [
        "document_publish",
        "design_publish",
        "Publish a document",
        "Publish a design",
    ]
    .iter()
    .any(|name| title.contains(name))
        || is_mcp_proxy_title(title)
}

/// The artifact a finished `agentz_document_publish` or `agentz_design_publish` made and the
/// version it was, from its answer. Its row is the artifact's card, which shows apart from the
/// work around it, as a subagent's does.
pub fn published_artifact(tool_call: &ToolCall) -> Option<(ArtifactId, u32)> {
    if !may_publish(tool_call) {
        return None;
    }
    let ToolCallKind::Own {
        tool: OwnTool::DocumentPublish | OwnTool::DesignPublish,
        output: Some(output),
        ..
    } = ToolCallKind::of(tool_call)
    else {
        return None;
    };
    let id = output.get("artifactId")?.as_str()?;
    let version = u32::try_from(output.get("version")?.as_u64()?).ok()?;
    Some((ArtifactId(id.to_string()), version))
}

/// One of agentZ's own tools: the `agentz` server's, in [`AGENTZ_TOOLS`]'s order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OwnTool {
    Capabilities,
    ThreadList,
    ThreadRead,
    ThreadLaunch,
    CreateThreads,
    ThreadSend,
    ThreadWait,
    ThreadInterrupt,
    ThreadUpdate,
    ThreadOrganize,
    ThreadDiff,
    DelegateTask,
    DelegateTasks,
    WorkspaceStatus,
    WorkspaceList,
    WorkspaceHandoff,
    WorkspaceSync,
    WorkspaceBringBack,
    TaskStatus,
    TaskCancel,
    TaskSend,
    PendingRequest,
    TerminalList,
    TerminalStart,
    TerminalSend,
    TerminalRead,
    TerminalWait,
    CommandRun,
    BackgroundWait,
    RequestSecret,
    ProjectAdd,
    ProjectList,
    DocumentPublish,
    DesignPublish,
    ArtifactList,
    ArtifactRead,
    Usage,
    ToolSearch,
    ToolCall,
}

impl OwnTool {
    const ALL: [Self; AGENTZ_TOOLS.len()] = [
        Self::Capabilities,
        Self::ThreadList,
        Self::ThreadRead,
        Self::ThreadLaunch,
        Self::CreateThreads,
        Self::ThreadSend,
        Self::ThreadWait,
        Self::ThreadInterrupt,
        Self::ThreadUpdate,
        Self::ThreadOrganize,
        Self::ThreadDiff,
        Self::DelegateTask,
        Self::DelegateTasks,
        Self::WorkspaceStatus,
        Self::WorkspaceList,
        Self::WorkspaceHandoff,
        Self::WorkspaceSync,
        Self::WorkspaceBringBack,
        Self::TaskStatus,
        Self::TaskCancel,
        Self::TaskSend,
        Self::PendingRequest,
        Self::TerminalList,
        Self::TerminalStart,
        Self::TerminalSend,
        Self::TerminalRead,
        Self::TerminalWait,
        Self::CommandRun,
        Self::BackgroundWait,
        Self::RequestSecret,
        Self::ProjectAdd,
        Self::ProjectList,
        Self::DocumentPublish,
        Self::DesignPublish,
        Self::ArtifactList,
        Self::ArtifactRead,
        Self::Usage,
        Self::ToolSearch,
        Self::ToolCall,
    ];

    pub fn named(name: &str) -> Option<Self> {
        let position = AGENTZ_TOOLS
            .iter()
            .position(|(tool_name, _)| *tool_name == name)?;
        Some(Self::ALL[position])
    }

    /// Its name in the `agentz` server.
    pub fn name(self) -> &'static str {
        let position = Self::ALL
            .iter()
            .position(|tool| *tool == self)
            .unwrap_or_default();
        AGENTZ_TOOLS[position].0
    }

    /// The tool whose count a folded run of work gives for this one: a thread made by
    /// `agentz_thread_launch_many` counts with those `agentz_thread_launch` made.
    pub fn fold_group(self) -> Self {
        match self {
            Self::CreateThreads => Self::ThreadLaunch,
            Self::DelegateTasks => Self::DelegateTask,
            tool => tool,
        }
    }

    /// Making a subthread, a thread or a terminal, and running a command, lead a folded run's
    /// summary, as commands and edits do.
    pub fn leads_summary(self) -> bool {
        matches!(
            self,
            Self::DelegateTask
                | Self::DelegateTasks
                | Self::ThreadLaunch
                | Self::TerminalStart
                | Self::CommandRun
        )
    }

    /// What `count` calls of a [`Self::fold_group`] did, in a folded run's summary ("Started 3
    /// subthreads").
    pub fn fold_label(self, count: usize) -> String {
        let counted = |one: &str, many: &str| {
            if count == 1 {
                one.to_string()
            } else {
                many.replace("{}", &count.to_string())
            }
        };
        match self {
            Self::Capabilities => "Listed agents and models".to_string(),
            Self::ThreadList => "Listed threads".to_string(),
            Self::ThreadRead => counted("Read a thread", "Read {} threads"),
            Self::ThreadLaunch | Self::CreateThreads => {
                counted("Started a thread", "Started {} threads")
            }
            Self::ThreadSend => counted("Sent a message", "Sent {} messages"),
            Self::ThreadWait => counted("Waited for a thread", "Waited for {} threads"),
            Self::ThreadInterrupt => counted("Interrupted a thread", "Interrupted {} threads"),
            Self::ThreadUpdate => counted("Renamed a thread", "Renamed {} threads"),
            Self::ThreadOrganize => counted("Organized a thread", "Organized {} threads"),
            Self::ThreadDiff => counted("Read a thread's changes", "Read {} threads' changes"),
            Self::DelegateTask | Self::DelegateTasks => {
                counted("Started a subthread", "Started {} subthreads")
            }
            Self::WorkspaceStatus => "Checked this thread's workspace".to_string(),
            Self::WorkspaceList => "Listed branches and workspaces".to_string(),
            Self::WorkspaceHandoff => "Handed off to a new workspace".to_string(),
            Self::WorkspaceSync => "Synced this pasture".to_string(),
            Self::WorkspaceBringBack => "Brought this pasture's branch to the project".to_string(),
            Self::TaskStatus => counted("Checked on a subthread", "Checked on {} subthreads"),
            Self::TaskCancel => counted("Stopped a subthread", "Stopped {} subthreads"),
            Self::TaskSend => counted(
                "Sent more work to a subthread",
                "Sent more work to {} subthreads",
            ),
            Self::PendingRequest => counted("Answered a question", "Answered {} questions"),
            Self::TerminalList => "Listed terminals".to_string(),
            Self::TerminalStart => counted("Started a terminal", "Started {} terminals"),
            Self::TerminalSend => counted("Typed into a terminal", "Typed into {} terminals"),
            Self::TerminalRead => counted("Read a terminal", "Read {} terminals"),
            Self::TerminalWait => counted("Waited for a terminal", "Waited for {} terminals"),
            Self::CommandRun => counted("Ran a command", "Ran {} commands"),
            Self::BackgroundWait => "Waited on background work".to_string(),
            Self::ProjectAdd => counted("Added a project", "Added {} projects"),
            Self::ProjectList => "Listed projects".to_string(),
            Self::DocumentPublish => counted("Published a document", "Published {} documents"),
            Self::DesignPublish => counted("Published a design", "Published {} designs"),
            Self::ArtifactList => "Listed artifacts".to_string(),
            Self::ArtifactRead => counted("Read an artifact", "Read {} artifacts"),
            Self::Usage => "Read agents' usage".to_string(),
            Self::ToolSearch => counted(
                "Searched agentZ's tools",
                "Searched agentZ's tools {} times",
            ),
            Self::ToolCall => counted("Changed something in agentZ", "Did {} things in agentZ"),
            Self::RequestSecret => counted("Asked for a secret", "Asked for {} secrets"),
        }
    }

    /// How many things a call counts for in a folded run: `agentz_thread_launch_many` makes several.
    pub fn fold_count(self, arguments: &Value) -> usize {
        match self {
            Self::CreateThreads => arguments
                .get("threads")
                .and_then(Value::as_array)
                .map_or(1, |threads| threads.len().max(1)),
            Self::DelegateTasks => arguments
                .get("tasks")
                .and_then(Value::as_array)
                .map_or(1, |tasks| tasks.len().max(1)),
            _ => 1,
        }
    }
}

/// A path as the row shows it: inside the thread's folder, from there, without a leading `./`.
pub fn display_path(path: &str, folder: Option<&Path>) -> String {
    let relative = folder
        .and_then(|folder| Path::new(path).strip_prefix(folder).ok())
        .filter(|relative| !relative.as_os_str().is_empty())
        .map(|relative| relative.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string());
    relative
        .strip_prefix("./")
        .filter(|rest| !rest.is_empty())
        .unwrap_or(&relative)
        .to_string()
}

/// Where a command ran, when its input says.
pub fn command_folder(tool_call: &ToolCall) -> Option<String> {
    let input = raw_input(tool_call)?;
    ["cwd", "Cwd", "workdir", "working_directory", "dir"]
        .iter()
        .find_map(|key| text_in(input.get(*key)))
}

/// The shell command in a tool call's input, when the agent only titled the call by its
/// binary name (Devin's "Ran git", "Ran python3") or a generic label.
pub fn command_from_input(tool_call: &ToolCall) -> Option<String> {
    let input = raw_input(tool_call)?;
    [
        "command",
        "cmd",
        "commandLine",
        "CommandLine",
        "command_line",
    ]
    .iter()
    .find_map(|key| text_in(input.get(*key)))
}

/// The file a read or an edit is of, for its icon: the one place it names, or the one file it
/// changed, or for a read, the path in its input.
pub fn file_path(tool_call: &ToolCall) -> Option<PathBuf> {
    let is_read = matches!(tool_call.kind, acp::ToolKind::Read);
    let is_edit = matches!(tool_call.kind, acp::ToolKind::Edit) || !tool_call.diffs.is_empty();
    if !is_read && !is_edit {
        return None;
    }
    if let [location] = tool_call.locations.as_slice() {
        return Some(location.clone());
    }
    if let [diff] = tool_call.diffs.as_slice() {
        return Some(diff.path.clone());
    }
    if !is_read || tool_call.diffs.len() > 1 || tool_call.locations.len() > 1 {
        return None;
    }
    let input = raw_input(tool_call)?;
    [
        "file_path",
        "path",
        "filePath",
        "absolute_path",
        "Path",
        "AbsolutePath",
        "TargetFile",
        "File",
    ]
    .iter()
    .find_map(|key| text_in(input.get(*key)))
    .map(PathBuf::from)
}

/// The icon Zed's file icons give the file's type (`file_icons::FileIcons::get_icon`): by its
/// whole name, then each suffix after a dot, then its extensions, then its extension or hidden
/// name, else the default file's.
pub fn file_icon(path: &Path, cx: &App) -> Option<SharedString> {
    let icon_theme = GlobalTheme::icon_theme(cx);
    let default_theme = theme::default_icon_theme();
    let icon_for_suffix = |suffix: &str| -> Option<SharedString> {
        let kind = icon_theme
            .file_stems
            .get(suffix)
            .or_else(|| icon_theme.file_suffixes.get(suffix))?;
        icon_for_kind(kind, icon_theme, &default_theme)
    };
    if let Some(mut name) = path.file_name().and_then(|name| name.to_str()) {
        if let Some(icon) = icon_for_suffix(name) {
            return Some(icon);
        }
        while let Some((_, suffix)) = name.split_once('.') {
            if let Some(icon) = icon_for_suffix(suffix) {
                return Some(icon);
            }
            name = suffix;
        }
    }
    if let Some(icon) = path
        .multiple_extensions()
        .and_then(|extensions| icon_for_suffix(&extensions))
    {
        return Some(icon);
    }
    if let Some(icon) = path
        .extension_or_hidden_file_name()
        .and_then(icon_for_suffix)
    {
        return Some(icon);
    }
    if let Some(icon) = path
        .extension()
        .and_then(|extension| extension.to_str())
        .and_then(icon_for_suffix)
    {
        return Some(icon);
    }
    icon_for_kind("default", icon_theme, &default_theme)
}

fn icon_for_kind(kind: &str, icon_theme: &IconTheme, default: &IconTheme) -> Option<SharedString> {
    icon_theme
        .file_icons
        .get(kind)
        .or_else(|| default.file_icons.get(kind))
        .map(|icon| icon.path.clone())
}

/// The tool call's input as JSON: agent_thread keeps it as markdown, a fenced JSON block.
fn raw_input(tool_call: &ToolCall) -> Option<Value> {
    tool_call.raw_input.as_deref().and_then(json_in)
}

/// The JSON in a tool's input or output text, which agents may fence as code.
fn json_in(text: &str) -> Option<Value> {
    let text = text.trim();
    let text = match text.strip_prefix("```") {
        Some(fenced) => {
            let (_, body) = fenced.split_once('\n')?;
            body.trim_end().trim_end_matches('`')
        }
        None => text,
    };
    serde_json::from_str::<Value>(text)
        .ok()
        .filter(|value| value.is_object() || value.is_array())
}

/// What the agent passed the tool: Codex's input holds it under `arguments`, beside the server
/// and tool.
fn tool_arguments(input: Option<Value>) -> Value {
    match input {
        Some(Value::Object(mut input))
            if input.contains_key("server") && input.contains_key("tool") =>
        {
            arguments_in(input.remove("arguments"))
        }
        Some(input) => input,
        None => Value::Null,
    }
}

/// A proxied call's arguments, which some agents pass as JSON in a string.
fn arguments_in(arguments: Option<Value>) -> Value {
    match arguments {
        Some(Value::String(text)) => json_in(&text).unwrap_or(Value::Null),
        Some(arguments) => arguments,
        None => Value::Null,
    }
}

fn text_in(value: Option<&Value>) -> Option<String> {
    value
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_string)
}

/// Thread ids are numbers, but agents often quote them.
fn thread_id_in(value: Option<&Value>) -> Option<ThreadId> {
    match value? {
        Value::Number(number) => number.as_u64().map(ThreadId),
        Value::String(text) => text.trim().parse().ok().map(ThreadId),
        _ => None,
    }
}

#[cfg(test)]
mod tests;
