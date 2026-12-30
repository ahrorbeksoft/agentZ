//! What came of one of agentZ's tools: the result after its sentence, and what its opened
//! row shows ([`OwnTool::result`], [`OwnTool::view`]).

use serde_json::Value;

use super::row_parts::{
    OwnPart, OwnResult, Span, ThreadLine, code_spans, counted, exit_words, printed_lines,
    terminal_line, thread_status, workspace_kind,
};
use super::setup_words::found;
use super::{OwnTool, text_in};
use crate::project_store::ThreadStatus;

impl OwnTool {
    /// What came of a finished call, after its sentence and dimmer (`design/agentz-tools`,
    /// topic 2): "8 threads", "Completed in 2m 14s", "Exit 0 · 14s", or the lines a thread changed.
    /// Calls that made a thread or a terminal have Open instead, and those that only did
    /// something have nothing to add. `duration` is how long the call took, in words.
    pub fn result(
        self,
        arguments: &Value,
        output: &Value,
        duration: Option<&str>,
    ) -> Option<OwnResult> {
        let words = |text: String| Some(OwnResult::Words(text));
        let count = |key: &str| output.get(key).and_then(Value::as_array).map(Vec::len);
        match self {
            Self::Capabilities => words(counted(count("agents")?, "agent", "agents")),
            Self::ThreadList => {
                let total = output
                    .get("total")
                    .and_then(Value::as_u64)
                    .map(|total| total as usize)
                    .or_else(|| count("threads"))?;
                words(counted(total, "thread", "threads"))
            }
            Self::ThreadRead => {
                let items = count("items")?;
                match text_in(arguments.get("view")).as_deref() {
                    Some("activity") => words(counted(items, "item", "items")),
                    _ => words(counted(items, "message", "messages")),
                }
            }
            Self::CreateThreads => {
                let titles: Vec<String> = output
                    .get("threads")
                    .and_then(Value::as_array)?
                    .iter()
                    .filter_map(|thread| text_in(thread.get("title")))
                    .collect();
                // One thread opens instead.
                if titles.len() < 2 {
                    return None;
                }
                let mut shown = titles[..2].join(", ");
                if titles.len() > 2 {
                    shown.push_str(&format!(", {} more", titles.len() - 2));
                }
                words(shown)
            }
            Self::ThreadWait => {
                if output.get("timedOut").and_then(Value::as_bool) == Some(true) {
                    return words("Still working".to_string());
                }
                if text_in(output.get("turnError")).is_some() {
                    return words("Failed".to_string());
                }
                if text_in(output.get("status")).as_deref() == Some("idle") {
                    let completed = ThreadStatus::Completed.label();
                    return words(match duration {
                        Some(duration) => format!("{completed} in {duration}"),
                        None => completed.to_string(),
                    });
                }
                words(thread_status(output)?.0)
            }
            Self::ThreadDiff => {
                let files = output.get("files").and_then(Value::as_array)?;
                if files.is_empty() {
                    return words("No changes".to_string());
                }
                let lines = |key: &str| {
                    files
                        .iter()
                        .filter_map(|file| file.get(key).and_then(Value::as_u64))
                        .sum()
                };
                Some(OwnResult::Changes {
                    added: lines("additions"),
                    removed: lines("deletions"),
                })
            }
            Self::TaskStatus => {
                let (status_words, status) = thread_status(output)?;
                if status == Some(ThreadStatus::Working)
                    && text_in(output.get("workState")).as_deref() == Some("waiting_for_children")
                {
                    return words("Waiting for its subthreads".to_string());
                }
                words(status_words)
            }
            Self::WorkspaceStatus => {
                let kind = workspace_kind(&text_in(output.get("kind"))?);
                words(match text_in(output.get("branch")) {
                    Some(branch) => format!("{kind} on {branch}"),
                    None => kind,
                })
            }
            Self::WorkspaceList => {
                if output.get("isRepository").and_then(Value::as_bool) == Some(false) {
                    return words("Not a git repository".to_string());
                }
                let more = output.get("hasMoreBranches").and_then(Value::as_bool) == Some(true);
                let branches = count("branches")?;
                let branches = if more {
                    format!("{branches}+ branches")
                } else {
                    counted(branches, "branch", "branches")
                };
                let workspaces = counted(count("workspaces")?, "workspace", "workspaces");
                words(format!("{branches}, {workspaces}"))
            }
            // The server says how it synced: "Rebased the pasture onto …", "Merged …".
            Self::WorkspaceSync => {
                let message = text_in(output.get("message"))?;
                ["Rebased", "Merged"]
                    .into_iter()
                    .find(|word| message.starts_with(word))
                    .and_then(|word| words(word.to_string()))
            }
            Self::TerminalList => words(counted(count("terminals")?, "terminal", "terminals")),
            Self::TerminalRead => {
                // A long read's text comes cut short until its row is opened, so the server
                // counts its lines.
                let lines = match output.get("lines").and_then(Value::as_u64) {
                    Some(lines) => lines as usize,
                    None => printed_lines(output.get("text").and_then(Value::as_str)?),
                };
                words(counted(lines, "line", "lines"))
            }
            Self::TerminalWait => {
                if output.get("matched").and_then(Value::as_bool) == Some(true) {
                    return words("Matched".to_string());
                }
                if output.get("timedOut").and_then(Value::as_bool) == Some(true) {
                    return words("Timed out".to_string());
                }
                exit_words(output).and_then(words)
            }
            Self::CommandRun => {
                let ended = if output.get("timedOut").and_then(Value::as_bool) == Some(true) {
                    "Timed out".to_string()
                } else {
                    exit_words(output)?
                };
                words(match duration {
                    Some(duration) => format!("{ended} · {duration}"),
                    None => ended,
                })
            }
            // What it marked: "npm test".
            Self::BackgroundWait => {
                let matched: Vec<&str> = output
                    .get("matched")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .collect();
                (!matched.is_empty()).then(|| OwnResult::Words(matched.join(", ")))
            }
            Self::ProjectAdd => text_in(output.get("name")).and_then(words),
            Self::ProjectList => words(counted(count("projects")?, "project", "projects")),
            // A publish's card says the version; a list says how many there are.
            Self::DocumentPublish | Self::DesignPublish => None,
            Self::ArtifactList => words(counted(count("artifacts")?, "artifact", "artifacts")),
            Self::ArtifactRead => output
                .get("version")
                .and_then(Value::as_u64)
                .and_then(|version| words(format!("v{version}"))),
            Self::Usage => {
                let accounts = output
                    .get("agents")
                    .and_then(Value::as_array)?
                    .iter()
                    .filter_map(|agent| agent.get("accounts").and_then(Value::as_array))
                    .map(Vec::len)
                    .sum();
                words(counted(accounts, "account", "accounts"))
            }
            Self::ToolSearch => {
                let in_areas = || {
                    let areas = output.get("areas").and_then(Value::as_array)?;
                    let tools = areas
                        .iter()
                        .filter_map(|area| area.get("tools").and_then(Value::as_array));
                    Some(tools.map(Vec::len).sum())
                };
                let tools = count("tools").or_else(in_areas)?;
                words(counted(tools, "tool", "tools"))
            }
            Self::ToolCall => found(output).and_then(words),
            Self::PendingRequest => {
                let asked = count("requests").or_else(|| count("questions"))?;
                words(counted(asked, "question", "questions"))
            }
            Self::ThreadLaunch
            | Self::ThreadSend
            | Self::ThreadInterrupt
            | Self::ThreadUpdate
            | Self::ThreadOrganize
            | Self::DelegateTask
            | Self::DelegateTasks
            | Self::WorkspaceHandoff
            | Self::WorkspaceBringBack
            | Self::TaskCancel
            | Self::TaskSend
            | Self::TerminalStart
            | Self::TerminalSend
            // Its outcome shows under its row, from the request the thread keeps.
            | Self::RequestSecret => None,
        }
    }

    /// What an opened row shows of what came back, in words (`design/agentz-tools`, topic 4):
    /// threads one a line with their agent, model, status and when; what a command or a
    /// terminal printed, as printed; a workspace in a sentence and its folder; each agent with
    /// its models. A tool with no view of its own, or an answer its view doesn't know, reads
    /// as its fields in words (`json_words`), never as JSON. Empty for those that only did
    /// something, and for the publishes and secret requests whose card says it all.
    pub fn view(self, arguments: &Value, output: &Value) -> Vec<OwnPart> {
        let parts = self.own_view(arguments, output);
        if parts.is_empty() && !self.has_nothing_to_show(output) {
            return super::json_words::parts(output);
        }
        parts
    }

    /// Whether an answer its view shows nothing of is one it knows, with nothing in it: a
    /// command that printed nothing, a list of none. Any other is an answer of another shape.
    fn has_nothing_to_show(self, output: &Value) -> bool {
        let key = match self {
            Self::DocumentPublish
            | Self::DesignPublish
            | Self::RequestSecret
            | Self::PendingRequest
            | Self::ThreadUpdate
            | Self::ThreadOrganize
            | Self::TaskCancel
            | Self::TerminalSend => return true,
            // The thread's turn ended without a message.
            Self::ThreadWait => return output.get("status").is_some(),
            Self::Capabilities | Self::Usage => "agents",
            Self::ThreadList | Self::CreateThreads => "threads",
            Self::ThreadRead => "items",
            Self::ThreadDiff => "files",
            Self::DelegateTasks => "tasks",
            Self::WorkspaceList => "workspaces",
            Self::TerminalList => "terminals",
            Self::TerminalRead | Self::TerminalWait | Self::ArtifactRead => "text",
            Self::CommandRun => "output",
            Self::ToolSearch => "tools",
            Self::ArtifactList => "artifacts",
            Self::ProjectList => "projects",
            Self::ThreadLaunch
            | Self::ThreadSend
            | Self::ThreadInterrupt
            | Self::DelegateTask
            | Self::TaskStatus
            | Self::TaskSend
            | Self::WorkspaceStatus
            | Self::WorkspaceHandoff
            | Self::WorkspaceSync
            | Self::WorkspaceBringBack
            | Self::TerminalStart
            | Self::BackgroundWait
            | Self::ToolCall
            | Self::ProjectAdd => return false,
        };
        match output.get(key) {
            Some(Value::String(text)) => text.trim().is_empty(),
            Some(Value::Array(items)) => items.is_empty(),
            _ => false,
        }
    }

    fn own_view(self, arguments: &Value, output: &Value) -> Vec<OwnPart> {
        let threads = |key: &str| -> Vec<OwnPart> {
            output
                .get(key)
                .and_then(Value::as_array)
                .map(|threads| {
                    threads
                        .iter()
                        .filter_map(ThreadLine::of)
                        .map(OwnPart::Thread)
                        .collect()
                })
                .unwrap_or_default()
        };
        let printed = |key: &str| {
            output
                .get(key)
                .and_then(Value::as_str)
                .map(|text| text.trim_end_matches(['\n', ' ']))
                .filter(|text| !text.trim().is_empty())
                .map(|text| OwnPart::Printed(text.to_string()))
        };
        let folder = |key: &str| {
            text_in(output.get(key)).map(|folder| OwnPart::Line(vec![Span::dim(folder)]))
        };
        match self {
            Self::Capabilities => output
                .get("agents")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|agent| {
                    let name = text_in(agent.get("name"))?;
                    let models: Vec<String> = agent
                        .get("models")
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                        .filter_map(|model| {
                            text_in(model.get("name")).or_else(|| text_in(model.get("id")))
                        })
                        .collect();
                    let mut spans = vec![Span::bright(name)];
                    if !models.is_empty() {
                        spans.push(Span::plain(models.join(", ")));
                    }
                    Some(OwnPart::Line(spans))
                })
                .collect(),
            Self::ThreadList | Self::CreateThreads => {
                let threads = threads("threads");
                if threads.is_empty() && self == Self::ThreadList {
                    return vec![OwnPart::Line(vec![Span::plain("No threads")])];
                }
                threads
            }
            Self::ThreadLaunch => ThreadLine::of(output)
                .map(OwnPart::Thread)
                .into_iter()
                .collect(),
            Self::ThreadRead => {
                let mut parts: Vec<OwnPart> = output
                    .get("thread")
                    .and_then(ThreadLine::of)
                    .map(OwnPart::Thread)
                    .into_iter()
                    .collect();
                for item in output
                    .get("items")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                {
                    let kind = text_in(item.get("type"));
                    let (who, text) = match kind.as_deref() {
                        Some("user_message") => ("User", text_in(item.get("text"))),
                        Some("agent_message") => ("Agent", text_in(item.get("text"))),
                        Some("plan") => ("Plan", text_in(item.get("text"))),
                        Some("thought") => ("Thought", text_in(item.get("text"))),
                        Some("compaction") => ("Compaction", text_in(item.get("text"))),
                        _ => ("Tool call", text_in(item.get("title"))),
                    };
                    if let Some(text) = text {
                        parts.push(OwnPart::Line(vec![Span::dim(who), Span::plain(text)]));
                    }
                }
                parts
            }
            Self::ThreadSend => text_in(arguments.get("message"))
                .map(OwnPart::Prose)
                .into_iter()
                .collect(),
            Self::ThreadWait => {
                let mut parts: Vec<OwnPart> = text_in(output.get("lastAgentMessage"))
                    .map(OwnPart::Prose)
                    .into_iter()
                    .collect();
                parts.extend(
                    text_in(output.get("turnError"))
                        .map(|error| OwnPart::Line(vec![Span::error(error)])),
                );
                parts
            }
            Self::ThreadInterrupt => {
                let mut said = match text_in(output.get("status")).as_deref() {
                    Some("interrupt_requested") => "Its turn was stopped".to_string(),
                    Some("no_active_run") => "It wasn't working".to_string(),
                    _ => return Vec::new(),
                };
                match output.get("droppedQueuedMessages").and_then(Value::as_u64) {
                    Some(1) => said.push_str(", and its queued message was dropped"),
                    Some(dropped) if dropped > 1 => {
                        said.push_str(&format!(", and its {dropped} queued messages were dropped"))
                    }
                    _ => {}
                }
                vec![OwnPart::Line(vec![Span::plain(format!("{said}."))])]
            }
            Self::ThreadDiff => output
                .get("files")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|file| {
                    Some(OwnPart::File {
                        path: text_in(file.get("path"))?,
                        added: file.get("additions").and_then(Value::as_u64).unwrap_or(0),
                        removed: file.get("deletions").and_then(Value::as_u64).unwrap_or(0),
                    })
                })
                .collect(),
            Self::DelegateTask | Self::TaskStatus => {
                let mut parts: Vec<OwnPart> = ThreadLine::of(output)
                    .map(OwnPart::Thread)
                    .into_iter()
                    .collect();
                parts.extend(text_in(output.get("summary")).map(OwnPart::Prose));
                parts
            }
            Self::DelegateTasks => output
                .get("tasks")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|task| match text_in(task.pointer("/error/message")) {
                    Some(error) => Some(OwnPart::Line(vec![Span::error(error)])),
                    None => ThreadLine::of(task).map(OwnPart::Thread),
                })
                .collect(),
            Self::TaskSend => text_in(arguments.get("message"))
                .map(OwnPart::Prose)
                .into_iter()
                .collect(),
            Self::PendingRequest => Vec::new(),
            Self::WorkspaceStatus => {
                let Some(kind) = text_in(output.get("kind")) else {
                    return Vec::new();
                };
                let mut spans = vec![Span::plain(workspace_kind(&kind))];
                if let Some(branch) = text_in(output.get("branch")) {
                    spans.push(Span::plain("on"));
                    spans.push(Span::code(branch));
                }
                if let Some(base) = text_in(output.get("baseRef")) {
                    spans.push(Span::plain("from"));
                    spans.push(Span::code(base));
                }
                let mut parts = vec![OwnPart::Line(spans)];
                parts.extend(folder("folder"));
                parts
            }
            Self::WorkspaceList => {
                if output.get("isRepository").and_then(Value::as_bool) == Some(false) {
                    return vec![OwnPart::Line(vec![Span::plain("Not a git repository")])];
                }
                let mut parts: Vec<OwnPart> = output
                    .get("workspaces")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(|workspace| {
                        let mut spans = vec![Span::plain(workspace_kind(&text_in(
                            workspace.get("kind"),
                        )?))];
                        if let Some(branch) = text_in(workspace.get("branch")) {
                            spans.push(Span::plain("on"));
                            spans.push(Span::code(branch));
                        }
                        spans.extend(text_in(workspace.get("path")).map(Span::dim));
                        Some(OwnPart::Line(spans))
                    })
                    .collect();
                let branches: Vec<String> = output
                    .get("branches")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(|branch| text_in(branch.get("name")))
                    .collect();
                if !branches.is_empty() {
                    parts.push(OwnPart::Line(vec![
                        Span::dim("Branches"),
                        Span::code(branches.join(", ")),
                    ]));
                }
                parts
            }
            Self::WorkspaceHandoff => {
                let Some(kind) = text_in(output.get("kind")) else {
                    return Vec::new();
                };
                let mut spans = vec![Span::plain(format!("A new {kind}"))];
                if let Some(branch) = text_in(output.get("branch")) {
                    spans.push(Span::plain("on"));
                    spans.push(Span::code(branch));
                }
                let mut parts = vec![OwnPart::Line(spans)];
                parts.extend(folder("workspacePath"));
                parts
            }
            Self::WorkspaceSync | Self::WorkspaceBringBack => text_in(output.get("message"))
                .map(|message| OwnPart::Line(code_spans(&message)))
                .into_iter()
                .collect(),
            Self::TerminalList => output
                .get("terminals")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(terminal_line)
                .collect(),
            Self::TerminalStart => terminal_line(output).into_iter().collect(),
            Self::TerminalRead | Self::TerminalWait => printed("text").into_iter().collect(),
            Self::CommandRun => printed("output").into_iter().collect(),
            Self::Usage => super::usage_view::parts(output, crate::clock::now()),
            Self::BackgroundWait | Self::RequestSecret => Vec::new(),
            Self::ToolSearch => output
                .get("tools")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|tool| {
                    let mut spans = vec![Span::bright(text_in(tool.get("name"))?)];
                    if let Some(description) = text_in(tool.get("description")) {
                        spans.push(Span::dim(description));
                    }
                    Some(OwnPart::Line(spans))
                })
                .collect(),
            // The wrapped tool's answer is its own shape, read in words.
            Self::ToolCall => Vec::new(),
            // The card carries everything a publish has to show.
            Self::DocumentPublish | Self::DesignPublish => Vec::new(),
            Self::ArtifactList => output
                .get("artifacts")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|artifact| {
                    let title = text_in(artifact.get("title"))?;
                    let mut spans = vec![Span::bright(title)];
                    if let Some(version) = artifact.get("version").and_then(Value::as_u64) {
                        spans.push(Span::dim(format!("v{version}")));
                    }
                    if let Some(place) = text_in(artifact.get("from")) {
                        spans.push(Span::dim(place));
                    }
                    Some(OwnPart::Line(spans))
                })
                .collect(),
            Self::ArtifactRead => text_in(output.get("text"))
                .map(OwnPart::Printed)
                .into_iter()
                .collect(),
            Self::ProjectList => output
                .get("projects")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|project| {
                    let mut spans = vec![Span::bright(text_in(project.get("name"))?)];
                    if let Some(path) = text_in(project.get("path")) {
                        spans.push(Span::dim(path));
                    }
                    Some(OwnPart::Line(spans))
                })
                .collect(),
            Self::ProjectAdd => {
                let Some(name) = text_in(output.get("name")) else {
                    return Vec::new();
                };
                let mut spans = vec![Span::bright(name)];
                if output.get("alreadyAdded").and_then(Value::as_bool) == Some(true) {
                    spans.push(Span::dim("already added"));
                }
                let mut parts = vec![OwnPart::Line(spans)];
                parts.extend(folder("path"));
                parts
            }
            Self::ThreadUpdate | Self::ThreadOrganize | Self::TaskCancel | Self::TerminalSend => {
                Vec::new()
            }
        }
    }
}
