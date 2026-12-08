//! How a tool call's row reads: agentZ's own tools as what they did, an agent's subagents as
//! their cards, and every other tool call by ACP's `title`, `kind`, `content` and `locations`,
//! as Zed shows them, whichever agent called it.

use std::path::{Path, PathBuf};

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::artifacts::ArtifactId;
use agentz_protocol::mcp_servers::{AGENTZ_SERVER_NAME, AGENTZ_TOOLS};
use agentz_protocol::thread::ToolCall;
use gpui::{App, SharedString};
use projects::ThreadId;
use serde_json::Value;
use theme::{GlobalTheme, IconTheme};
use util::paths::PathExt as _;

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
        if let Some(proxied) = ProxiedMcpCall::of(tool_call) {
            return match proxied.own_tool() {
                Some(tool) => Self::Own {
                    tool,
                    arguments: proxied.arguments,
                    output: output(),
                },
                None => Self::Plain,
            };
        }
        let Some(tool) = own_tool_in_title(&tool_call.title) else {
            return Self::Plain;
        };
        Self::Own {
            tool,
            arguments: tool_arguments(raw_input(tool_call)),
            output: output(),
        }
    }

    /// The subthreads a `delegate_task` or `delegate_tasks` call started, in order, once it
    /// has. A task on another machine has a thread here too, which its id is.
    pub fn delegated_subthreads(&self) -> Vec<ThreadId> {
        let started = |output: &Value| {
            thread_id_in(output.get("childThreadId")).or_else(|| thread_id_in(output.get("taskId")))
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
            _ => Vec::new(),
        }
    }
}

/// Whether the call is `delegate_task` or `delegate_tasks`, whose subthreads show in a card
/// apart from the work around it, as a subagent's does.
pub fn is_delegation(tool_call: &ToolCall) -> bool {
    // Told apart by name before the input is parsed, as most calls aren't one.
    let title = tool_call.title.as_str();
    if ![
        "delegate_task",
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

/// Whether the call is one of the agent's own subagents ([`SubagentCall`]).
pub fn is_subagent(tool_call: &ToolCall) -> bool {
    tool_call.subthread.is_some()
}

/// The artifact a finished `agentz_document_publish` or `agentz_design_publish` made and the
/// version it was, from its answer. Its row is the artifact's card, which shows apart from the
/// work around it, as a subagent's does.
pub fn published_artifact(tool_call: &ToolCall) -> Option<(ArtifactId, u32)> {
    // Told apart by name before the answer is parsed, as most calls aren't one.
    let title = tool_call.title.as_str();
    if ![
        "document_publish",
        "design_publish",
        "Publish a document",
        "Publish a design",
    ]
    .iter()
    .any(|name| title.contains(name))
        && !is_mcp_proxy_title(title)
    {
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
    ProjectAdd,
    DocumentPublish,
    DesignPublish,
    ArtifactList,
    ArtifactRead,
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
        Self::ProjectAdd,
        Self::DocumentPublish,
        Self::DesignPublish,
        Self::ArtifactList,
        Self::ArtifactRead,
    ];

    pub fn named(name: &str) -> Option<Self> {
        let position = AGENTZ_TOOLS
            .iter()
            .position(|(tool_name, _)| *tool_name == name)?;
        Some(Self::ALL[position])
    }

    /// What it did, as its row says it: in the past tense once it's done, the present while it
    /// runs, and as an order when it failed.
    pub fn sentence(
        self,
        arguments: &Value,
        output: Option<&Value>,
        state: CallState,
        title_of: &dyn Fn(ThreadId) -> Option<String>,
    ) -> Sentence {
        // Thread ids are per machine, so another machine's aren't looked up here. A task
        // delegated there has a thread here, whose id the call gives.
        let is_remote = !matches!(self, Self::DelegateTask | Self::DelegateTasks)
            && arguments
                .get("machine")
                .is_some_and(|machine| !machine.is_null());
        let title_of = |thread_id: Option<ThreadId>| {
            thread_id
                .filter(|_| !is_remote)
                .and_then(|thread_id| title_of(thread_id))
        };
        let argument = |key: &str| text_in(arguments.get(key));
        let thread = |key: &str, unnamed: &str, own: &str| {
            let thread_id = thread_id_in(arguments.get(key));
            let text = match thread_id {
                Some(_) => title_of(thread_id).ok_or(unnamed),
                None => Err(own),
            };
            Some(match text {
                Ok(title) => Subject::title(title),
                Err(words) => Subject::plain(words),
            })
        };
        // A Workspaces pane, by `paneId`, is no thread's.
        let terminal = || match arguments.get("paneId").filter(|pane| !pane.is_null()) {
            Some(_) => Some(Subject::plain("a terminal")),
            None => thread("threadId", "a terminal", "this thread's terminal"),
        };
        let opened = |key: &str| {
            output
                .and_then(|output| thread_id_in(output.get(key)))
                .filter(|_| !is_remote)
        };
        let made =
            |thread_id: Option<ThreadId>, spec: &Value, output: Option<&Value>, prompt: &str| {
                title_of(thread_id)
                    .or_else(|| text_in(spec.get("title")))
                    .or_else(|| output.and_then(|output| text_in(output.get("title"))))
                    .or_else(|| text_in(spec.get(prompt)))
                    .map(Subject::title)
            };
        let verbs = |base: &str, present: &str, past: &str| Verbs {
            base: base.to_string(),
            present: present.to_string(),
            past: past.to_string(),
        };
        let mut object = None;
        let (verbs, subject, opens) = match self {
            Self::Capabilities => (
                verbs(
                    "List agents and models",
                    "Listing agents and models",
                    "Listed agents and models",
                ),
                None,
                None,
            ),
            Self::ThreadList => (
                verbs("List threads", "Listing threads", "Listed threads"),
                None,
                None,
            ),
            Self::ThreadRead => (
                verbs("Read", "Reading", "Read"),
                thread("threadId", "a thread", "a thread"),
                None,
            ),
            Self::ThreadLaunch => {
                let thread_id = opened("threadId");
                (
                    verbs("Start a thread:", "Starting a thread:", "Started a thread:"),
                    made(thread_id, arguments, output, "prompt"),
                    thread_id,
                )
            }
            Self::CreateThreads => {
                let specs = arguments
                    .get("threads")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                let made_threads = output
                    .and_then(|output| output.get("threads"))
                    .and_then(Value::as_array);
                match specs.as_slice() {
                    [spec] => {
                        let made_thread = made_threads.and_then(|threads| threads.first());
                        let thread_id = made_thread
                            .and_then(|thread| thread_id_in(thread.get("threadId")))
                            .filter(|_| !is_remote);
                        (
                            verbs("Start a thread:", "Starting a thread:", "Started a thread:"),
                            made(thread_id, spec, made_thread, "prompt"),
                            thread_id,
                        )
                    }
                    specs => {
                        let count = specs.len();
                        (
                            verbs(
                                &format!("Start {count} threads"),
                                &format!("Starting {count} threads"),
                                &format!("Started {count} threads"),
                            ),
                            None,
                            None,
                        )
                    }
                }
            }
            Self::ThreadSend => (
                verbs(
                    "Send a message to",
                    "Sending a message to",
                    "Sent a message to",
                ),
                thread("threadId", "a thread", "a thread"),
                None,
            ),
            Self::ThreadWait => (
                verbs("Wait for", "Waiting for", "Waited for"),
                thread("threadId", "a thread", "a thread"),
                None,
            ),
            Self::ThreadInterrupt => (
                verbs("Interrupt", "Interrupting", "Interrupted"),
                thread("threadId", "a thread", "a thread"),
                None,
            ),
            Self::ThreadUpdate => {
                let target = if thread_id_in(arguments.get("threadId")).is_some() {
                    "a thread"
                } else {
                    "this thread"
                };
                (
                    verbs(
                        &format!("Rename {target} to"),
                        &format!("Renaming {target} to"),
                        &format!("Renamed {target} to"),
                    ),
                    argument("title").map(Subject::title),
                    None,
                )
            }
            Self::ThreadOrganize => (
                match argument("action").as_deref() {
                    Some("pin") => verbs("Pin", "Pinning", "Pinned"),
                    Some("unpin") => verbs("Unpin", "Unpinning", "Unpinned"),
                    Some("archive") => verbs("Archive", "Archiving", "Archived"),
                    Some("unarchive") => verbs("Unarchive", "Unarchiving", "Unarchived"),
                    _ => verbs("Organize", "Organizing", "Organized"),
                },
                thread("threadId", "a thread", "this thread"),
                None,
            ),
            Self::ThreadDiff => (
                verbs(
                    "Read the changes in",
                    "Reading the changes in",
                    "Read the changes in",
                ),
                thread("threadId", "a thread", "this thread"),
                None,
            ),
            Self::DelegateTask => {
                let thread_id = opened("childThreadId").or_else(|| opened("taskId"));
                (
                    verbs(
                        "Start a subthread:",
                        "Starting a subthread:",
                        "Started a subthread:",
                    ),
                    made(thread_id, arguments, output, "task"),
                    thread_id,
                )
            }
            Self::DelegateTasks => {
                let specs = arguments
                    .get("tasks")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                match specs.as_slice() {
                    [spec] => {
                        let started = output
                            .and_then(|output| output.get("tasks"))
                            .and_then(Value::as_array)
                            .and_then(|tasks| tasks.first());
                        let thread_id = started
                            .and_then(|task| {
                                thread_id_in(task.get("childThreadId"))
                                    .or_else(|| thread_id_in(task.get("taskId")))
                            })
                            .filter(|_| !is_remote);
                        (
                            verbs(
                                "Start a subthread:",
                                "Starting a subthread:",
                                "Started a subthread:",
                            ),
                            made(thread_id, spec, started, "task"),
                            thread_id,
                        )
                    }
                    specs => {
                        let count = specs.len();
                        (
                            verbs(
                                &format!("Start {count} subthreads"),
                                &format!("Starting {count} subthreads"),
                                &format!("Started {count} subthreads"),
                            ),
                            None,
                            None,
                        )
                    }
                }
            }
            Self::WorkspaceStatus => (
                verbs(
                    "Check this thread's workspace",
                    "Checking this thread's workspace",
                    "Checked this thread's workspace",
                ),
                None,
                None,
            ),
            Self::WorkspaceList => (
                verbs(
                    "List branches and workspaces",
                    "Listing branches and workspaces",
                    "Listed branches and workspaces",
                ),
                None,
                None,
            ),
            Self::WorkspaceHandoff => {
                let kind = match argument("type").as_deref() {
                    Some("pasture") => "pasture",
                    Some("worktree") => "worktree",
                    _ => "workspace",
                };
                (
                    verbs(
                        &format!("Hand off to a new {kind}:"),
                        &format!("Handing off to a new {kind}:"),
                        &format!("Handed off to a new {kind}:"),
                    ),
                    argument("branch").map(Subject::code),
                    None,
                )
            }
            Self::WorkspaceSync => match argument("branch") {
                Some(branch) => (
                    verbs(
                        "Sync this pasture with",
                        "Syncing this pasture with",
                        "Synced this pasture with",
                    ),
                    Some(Subject::code(branch)),
                    None,
                ),
                None => (
                    verbs(
                        "Sync this pasture from the project",
                        "Syncing this pasture from the project",
                        "Synced this pasture from the project",
                    ),
                    None,
                    None,
                ),
            },
            Self::WorkspaceBringBack => (
                verbs(
                    "Bring this pasture's branch to the project",
                    "Bringing this pasture's branch to the project",
                    "Brought this pasture's branch to the project",
                ),
                None,
                None,
            ),
            Self::TaskStatus => (
                verbs("Check on", "Checking on", "Checked on"),
                thread("taskId", "a subthread", "a subthread"),
                None,
            ),
            Self::TaskCancel => (
                verbs("Cancel", "Cancelling", "Cancelled"),
                thread("taskId", "a subthread", "a subthread"),
                None,
            ),
            Self::TaskSend => (
                verbs(
                    "Send more work to",
                    "Sending more work to",
                    "Sent more work to",
                ),
                thread("taskId", "a subthread", "a subthread"),
                None,
            ),
            Self::PendingRequest => (
                verbs("Answer", "Answering", "Answered"),
                thread("threadId", "a question", "a question"),
                None,
            ),
            Self::TerminalList => (
                verbs("List terminals", "Listing terminals", "Listed terminals"),
                None,
                None,
            ),
            Self::TerminalStart => (
                verbs(
                    "Start a terminal:",
                    "Starting a terminal:",
                    "Started a terminal:",
                ),
                argument("command")
                    .or_else(|| argument("folder"))
                    .map(Subject::code),
                opened("threadId"),
            ),
            // What was typed comes first: "Typed `npm test ⏎` into this thread's terminal".
            Self::TerminalSend => match typed(arguments) {
                Some(typed) => {
                    object = terminal().map(|terminal| ("into".to_string(), terminal));
                    (
                        verbs("Type", "Typing", "Typed"),
                        Some(Subject::code(typed)),
                        None,
                    )
                }
                None => (
                    verbs("Type into", "Typing into", "Typed into"),
                    terminal(),
                    None,
                ),
            },
            Self::TerminalRead => (verbs("Read", "Reading", "Read"), terminal(), None),
            Self::TerminalWait => (
                verbs("Wait for", "Waiting for", "Waited for"),
                terminal(),
                None,
            ),
            Self::CommandRun => (
                verbs("Run", "Running", "Ran"),
                argument("command").map(Subject::code),
                None,
            ),
            Self::BackgroundWait => {
                let unmarks = arguments.get("waiting").and_then(Value::as_bool) == Some(false);
                let verbs = if unmarks {
                    verbs(
                        "Stop waiting on background work",
                        "Stopping waiting on background work",
                        "Stopped waiting on background work",
                    )
                } else {
                    verbs(
                        "Wait on background work",
                        "Marking background work to wait on",
                        "Waiting on background work",
                    )
                };
                (verbs, None, None)
            }
            Self::ProjectAdd => (
                verbs("Add a project:", "Adding a project:", "Added a project:"),
                argument("path").map(Subject::code),
                None,
            ),
            // Its row is the artifact's card, so a finished publish has no result words.
            Self::DocumentPublish => (
                verbs(
                    "Publish a document:",
                    "Publishing a document:",
                    "Published a document:",
                ),
                argument("title").map(Subject::title),
                None,
            ),
            Self::DesignPublish => (
                verbs(
                    "Publish a design:",
                    "Publishing a design:",
                    "Published a design:",
                ),
                argument("title").map(Subject::title),
                None,
            ),
            Self::ArtifactList => (
                verbs("List artifacts", "Listing artifacts…", "Listed artifacts"),
                None,
                None,
            ),
            Self::ArtifactRead => (
                verbs(
                    "Read an artifact",
                    "Reading an artifact…",
                    "Read an artifact",
                ),
                None,
                None,
            ),
        };
        let mut verb = match state {
            CallState::Running => verbs.present,
            CallState::Done => verbs.past,
            CallState::Failed => verbs.base,
        };
        if subject.is_none() {
            if verb.ends_with(':') {
                verb.pop();
            }
            if state == CallState::Running {
                verb.push('…');
            }
        }
        Sentence {
            verb,
            subject,
            object,
            opens: opens.filter(|_| state == CallState::Done),
        }
    }

    /// What came of a finished call, after its sentence and dimmer (`design/agentz-tools`,
    /// topic 2): "8 threads", "Done in 2m 14s", "Exit 0 · 14s", or the lines a thread changed.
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
                match text_in(output.get("status")).as_deref() {
                    Some("idle") => words(match duration {
                        Some(duration) => format!("Done in {duration}"),
                        None => "Done".to_string(),
                    }),
                    Some(status) => words(capitalized(thread_status(status).0)),
                    None => None,
                }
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
                let status = text_in(output.get("status"))?;
                if status == "running"
                    && text_in(output.get("workState")).as_deref() == Some("waiting_for_children")
                {
                    return words("Waiting for its subthreads".to_string());
                }
                words(capitalized(thread_status(&status).0))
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
                let text = output.get("text").and_then(Value::as_str)?;
                words(counted(printed_lines(text), "line", "lines"))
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
            // A publish's card says the version; a list says how many there are.
            Self::DocumentPublish | Self::DesignPublish => None,
            Self::ArtifactList => words(counted(count("artifacts")?, "artifact", "artifacts")),
            Self::ArtifactRead => output
                .get("version")
                .and_then(Value::as_u64)
                .and_then(|version| words(format!("v{version}"))),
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
            | Self::PendingRequest
            | Self::TerminalStart
            | Self::TerminalSend => None,
        }
    }

    /// What an opened row shows of what came back, in words (`design/agentz-tools`, topic 4):
    /// threads one a line with their agent, model, status and when; what a command or a
    /// terminal printed, as printed; a workspace in a sentence and its folder; each agent with
    /// its models. Empty when there's nothing to say beyond the input.
    pub fn view(self, arguments: &Value, output: &Value) -> Vec<OwnPart> {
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
            Self::BackgroundWait => Vec::new(),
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
                .map(|text| OwnPart::Printed(text.chars().take(2000).collect::<String>()))
                .into_iter()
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

    /// The tool whose count a folded run of work gives for this one: a thread made by
    /// `create_threads` counts with those `agentz_thread_launch` made.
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
            Self::TaskCancel => counted("Cancelled a subthread", "Cancelled {} subthreads"),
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
            Self::DocumentPublish => counted("Published a document", "Published {} documents"),
            Self::DesignPublish => counted("Published a design", "Published {} designs"),
            Self::ArtifactList => "Listed artifacts".to_string(),
            Self::ArtifactRead => counted("Read an artifact", "Read {} artifacts"),
        }
    }

    /// How many things a call counts for in a folded run: `create_threads` makes several.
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

/// An MCP call Antigravity made through `call_mcp_tool`, the proxy `agy acp` reaches the MCP
/// tools its context budget left out with: the server and tool its input names, and what it
/// passed them (t3code's `extractMcpToolCallIdentity`).
struct ProxiedMcpCall {
    server: String,
    tool: String,
    arguments: Value,
}

impl ProxiedMcpCall {
    fn of(tool_call: &ToolCall) -> Option<Self> {
        // Told apart by title before the input is parsed, as most calls aren't one.
        if !is_mcp_proxy_title(&tool_call.title) {
            return None;
        }
        let Value::Object(mut input) = raw_input(tool_call)? else {
            return None;
        };
        Some(Self {
            server: text_in(input.get("ServerName"))?,
            tool: text_in(input.get("ToolName"))?,
            arguments: arguments_in(input.remove("Arguments")),
        })
    }

    /// agentZ's tool it called, when it called the `agentz` server.
    fn own_tool(&self) -> Option<OwnTool> {
        if !self.server.eq_ignore_ascii_case(AGENTZ_SERVER_NAME) {
            return None;
        }
        own_tool_in(&self.tool)
    }
}

/// Whether the title is one Antigravity gives a `call_mcp_tool` call: the proxy's name, as
/// "Running call_mcp_tool" or bare, or "MCP Tool <tool>".
fn is_mcp_proxy_title(title: &str) -> bool {
    let title = title.trim();
    title.contains("call_mcp_tool") || title.starts_with("MCP Tool ")
}

/// The tool an Antigravity title names: agy titles a call "Running <tool>", or "Run <tool>"
/// ("Run <tool>?" while it asks for permission), and a proxied MCP call "MCP Tool <tool>".
/// Only one word counts, so "Run tests" names no tool any agent wrote out.
fn antigravity_tool_name(title: &str) -> Option<&str> {
    let title = title.trim();
    let name = ["Running ", "Run ", "MCP Tool "]
        .iter()
        .find_map(|prefix| title.strip_prefix(prefix))?;
    let name = name.strip_suffix('?').unwrap_or(name).trim();
    (!name.is_empty() && !name.contains(char::is_whitespace)).then_some(name)
}

/// agentZ's tool a call's title names: its bare name, or a title that names the `agentz` server
/// with one of agentZ's tools, however the agent joins them ("mcp__agentz__delegate_task",
/// "agentz/delegate_task", "delegate_task (agentz MCP Server)", Antigravity's "Run
/// mcp_agentz_delegate_task?"). ACP gives no tool name, and only agentZ's own tool names count,
/// so the match can be loose.
fn own_tool_in_title(title: &str) -> Option<OwnTool> {
    let title = title.trim();
    let title = antigravity_tool_name(title).unwrap_or(title);
    if let Some(tool) = OwnTool::named(title) {
        return Some(tool);
    }
    if !title.to_ascii_lowercase().contains(AGENTZ_SERVER_NAME) {
        return None;
    }
    title
        .split(|character: char| {
            !(character.is_ascii_alphanumeric() || matches!(character, '_' | '-' | '.'))
        })
        .find_map(own_tool_in)
}

/// agentZ's tool in one word of a title: bare, or after the server's name and a separator
/// (`agentz_<tool>`, `mcp__agentz__<tool>`).
fn own_tool_in(word: &str) -> Option<OwnTool> {
    if let Some(tool) = OwnTool::named(word) {
        return Some(tool);
    }
    let lowered = word.to_ascii_lowercase();
    let rest = ["mcp__", "mcp_", "mcp-"]
        .iter()
        .find_map(|prefix| lowered.strip_prefix(prefix))
        .unwrap_or(&lowered);
    let rest = rest.strip_prefix(AGENTZ_SERVER_NAME)?;
    let tool = rest.trim_start_matches(['_', '-', '.']);
    let separators = rest.len() - tool.len();
    if !(1..=3).contains(&separators) {
        return None;
    }
    OwnTool::named(tool)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CallState {
    Running,
    Done,
    Failed,
}

impl CallState {
    pub fn of(status: &acp::ToolCallStatus) -> Self {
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

struct Verbs {
    base: String,
    present: String,
    past: String,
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

    fn bright(text: impl Into<String>) -> Self {
        Self::styled(text, SpanStyle::Bright)
    }

    fn plain(text: impl Into<String>) -> Self {
        Self::styled(text, SpanStyle::Plain)
    }

    fn dim(text: impl Into<String>) -> Self {
        Self::styled(text, SpanStyle::Dim)
    }

    fn code(text: impl Into<String>) -> Self {
        Self::styled(text, SpanStyle::Code)
    }

    fn error(text: impl Into<String>) -> Self {
        Self::styled(text, SpanStyle::Error)
    }
}

/// A thread or a subthread as agentZ's tools describe it: its title, then its agent, model and
/// status in words, and when it was last active or ended.
#[derive(Debug, PartialEq)]
pub struct ThreadLine {
    pub title: String,
    pub details: Vec<String>,
    pub state: ThreadState,
    /// An RFC 3339 time.
    pub at: Option<String>,
}

/// How a thread is doing, for the dot before its title.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThreadState {
    Working,
    Waiting,
    Failed,
    Idle,
}

impl ThreadLine {
    /// A thread's summary, or a delegated task's result.
    fn of(thread: &Value) -> Option<Self> {
        let title = text_in(thread.get("title"))?;
        let (status, state) = match text_in(thread.get("status")) {
            Some(status) => {
                let (words, state) = thread_status(&status);
                (Some(words.to_string()), state)
            }
            None => (None, ThreadState::Idle),
        };
        let details = [
            text_in(thread.get("agentName")),
            text_in(thread.get("model")),
            status,
        ]
        .into_iter()
        .flatten()
        .collect();
        Some(Self {
            title,
            details,
            state,
            at: text_in(thread.get("lastActivityAt")).or_else(|| text_in(thread.get("endedAt"))),
        })
    }
}

/// A thread's or a delegated task's status, as agentZ's tools give it, in words.
fn thread_status(status: &str) -> (&str, ThreadState) {
    match status {
        "running" => ("working", ThreadState::Working),
        "starting" => ("starting", ThreadState::Working),
        "queued" => ("queued", ThreadState::Working),
        "waiting" => ("waiting", ThreadState::Waiting),
        "waiting_for_approval" => ("waiting for approval", ThreadState::Waiting),
        "waiting_for_input" => ("waiting for input", ThreadState::Waiting),
        "needs_login" => ("needs a login", ThreadState::Failed),
        "failed" => ("failed", ThreadState::Failed),
        "completed" => ("done", ThreadState::Idle),
        "cancelled" | "cancel_requested" => ("cancelled", ThreadState::Idle),
        "interrupted" => ("interrupted", ThreadState::Idle),
        "idle" => ("idle", ThreadState::Idle),
        status => (status, ThreadState::Idle),
    }
}

/// A workspace's kind, as `agentz_workspace_status` and `agentz_workspace_list` name it.
fn workspace_kind(kind: &str) -> String {
    match kind {
        "pasture" => "Pasture".to_string(),
        "worktree" => "Worktree".to_string(),
        "checkout" => "The project's checkout".to_string(),
        kind => capitalized(kind),
    }
}

/// A terminal as `agentz_terminal_list` and `agentz_terminal_start` describe it: what runs in
/// it, or its thread or pane, then how it's doing and its folder.
fn terminal_line(terminal: &Value) -> Option<OwnPart> {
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
fn exit_words(output: &Value) -> Option<String> {
    match output.get("exitCode").and_then(Value::as_i64) {
        Some(code) => Some(format!("Exit {code}")),
        None => text_in(output.get("signal")),
    }
}

/// A message with code in backticks, as the server writes them, in spans. Its last period
/// goes, as a line's spans are set apart.
fn code_spans(message: &str) -> Vec<Span> {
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
fn printed_lines(text: &str) -> usize {
    text.trim_end().lines().count()
}

/// What `agentz_terminal_send` typed: its text, then its keys, with Enter as ⏎.
fn typed(arguments: &Value) -> Option<String> {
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
fn counted(count: usize, one: &str, many: &str) -> String {
    if count == 1 {
        format!("1 {one}")
    } else {
        format!("{count} {many}")
    }
}

fn capitalized(text: &str) -> String {
    let mut characters = text.chars();
    match characters.next() {
        Some(first) => first.to_uppercase().chain(characters).collect(),
        None => String::new(),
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
    fn title(text: String) -> Self {
        Self {
            text,
            style: SubjectStyle::Title,
        }
    }

    fn code(text: String) -> Self {
        Self {
            text,
            style: SubjectStyle::Code,
        }
    }

    fn plain(text: &str) -> Self {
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
    /// Dim words after them.
    pub detail: Option<String>,
}

impl ActionLabel {
    /// The line as one run of words, for a line drawn in one style (the running turn's live
    /// line, which shimmers).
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

/// A path as the row shows it: inside the thread's folder, from there.
pub fn display_path(path: &str, folder: Option<&Path>) -> String {
    let Some(folder) = folder else {
        return path.to_string();
    };
    match Path::new(path).strip_prefix(folder) {
        Ok(relative) if !relative.as_os_str().is_empty() => relative.to_string_lossy().into_owned(),
        _ => path.to_string(),
    }
}

/// A plain call's line when its title is only its tool's name, as Antigravity titles its own
/// tools ("Running view_file", "Run run_command?") and the MCP tools it reaches through
/// `call_mcp_tool`: what it did, from its input, as other agents' titles say it ("Read
/// sidebar.rs", "Ran cargo test"). `None` for any other call, whose title already says it.
pub fn plain_label(tool_call: &ToolCall, folder: Option<&Path>) -> Option<ActionLabel> {
    if let Some(proxied) = ProxiedMcpCall::of(tool_call) {
        // agentZ's own tools are rows of their own ([`ToolCallKind::Own`]).
        if proxied.own_tool().is_some() {
            return None;
        }
        return Some(ActionLabel {
            parts: vec![LabelPart::Name(proxied.tool)],
            detail: Some(proxied.server),
        });
    }
    let name = antigravity_tool_name(&tool_call.title)?;
    let input = raw_input(tool_call).unwrap_or(Value::Null);
    let field = |keys: &[&str]| keys.iter().find_map(|key| text_in(input.get(*key)));
    // A path the call's locations or diff give, when its input hasn't come yet.
    let path = |keys: &[&str]| {
        field(keys)
            .or_else(|| {
                tool_call
                    .locations
                    .first()
                    .or_else(|| tool_call.diffs.first().map(|diff| &diff.path))
                    .map(|path| path.to_string_lossy().into_owned())
            })
            .map(|path| LabelPart::Code(display_path(&path, folder)))
    };
    // Searching the thread's whole folder is searching, so only another folder is named.
    let place = |keys: &[&str]| {
        field(keys)
            .filter(|path| folder.is_none_or(|folder| Path::new(path) != folder))
            .map(|path| LabelPart::Code(display_path(&path, folder)))
    };
    const PATH: [&str; 6] = [
        "AbsolutePath",
        "absolute_path",
        "TargetFile",
        "File",
        "path",
        "file_path",
    ];
    const SEARCH_PATH: [&str; 4] = ["SearchPath", "SearchDirectory", "DirectoryPath", "path"];
    let phrase = match name {
        "view_file" | "view_file_outline" | "view_code_item" | "client_view_file" => Phrase {
            verbs: ["Read", "Reading", "Read"],
            joint: None,
            subject: path(&PATH),
            stand_in: Some("a file"),
            place: None,
        },
        "replace_file_content" | "multi_replace_file_content" => Phrase {
            verbs: ["Edit", "Editing", "Edited"],
            joint: None,
            subject: path(&PATH),
            stand_in: Some("a file"),
            place: None,
        },
        "write_to_file" => Phrase {
            verbs: ["Write", "Writing", "Wrote"],
            joint: None,
            subject: path(&PATH),
            stand_in: Some("a file"),
            place: None,
        },
        "run_command" => Phrase {
            verbs: ["Run", "Running", "Ran"],
            joint: None,
            subject: field(&["CommandLine", "command_line", "commandLine", "command"])
                .map(LabelPart::Code),
            stand_in: Some("a command"),
            place: None,
        },
        "grep_search" => Phrase {
            verbs: ["Search", "Searching", "Searched"],
            joint: Some("for"),
            subject: field(&["Query", "query", "Pattern", "pattern"]).map(LabelPart::Code),
            stand_in: Some("the code"),
            place: place(&SEARCH_PATH),
        },
        "find_by_name" => Phrase {
            verbs: ["Search", "Searching", "Searched"],
            joint: Some("for"),
            subject: field(&["Pattern", "pattern", "Query", "query"]).map(LabelPart::Code),
            stand_in: Some("for files"),
            place: place(&SEARCH_PATH),
        },
        "list_dir" => Phrase {
            verbs: ["List", "Listing", "Listed"],
            joint: None,
            subject: path(&["DirectoryPath", "SearchPath", "path"]),
            stand_in: Some("a folder"),
            place: None,
        },
        "search_web" => Phrase {
            verbs: ["Search the web", "Searching the web", "Searched the web"],
            joint: Some("for"),
            subject: field(&["Query", "query"]).map(LabelPart::Title),
            stand_in: None,
            place: None,
        },
        "read_url_content" => Phrase {
            verbs: ["Read", "Reading", "Read"],
            joint: None,
            subject: field(&["Url", "url", "URL"]).map(LabelPart::Code),
            stand_in: Some("a page"),
            place: None,
        },
        _ => return None,
    };
    Some(phrase.label(CallState::of_call(tool_call)))
}

/// What one of Antigravity's own tools did, for [`plain_label`].
struct Phrase {
    /// Its verb as an order, while it runs, and once it's done, as [`OwnTool::sentence`]'s.
    verbs: [&'static str; 3],
    /// Words between the verb and what it acted on ("for").
    joint: Option<&'static str>,
    subject: Option<LabelPart>,
    /// Words in place of the subject (and its joint) when the input doesn't name it.
    stand_in: Option<&'static str>,
    /// The folder it searched in.
    place: Option<LabelPart>,
}

impl Phrase {
    fn label(self, state: CallState) -> ActionLabel {
        let [base, present, past] = self.verbs;
        let verb = match state {
            CallState::Running => present,
            CallState::Done => past,
            CallState::Failed => base,
        };
        let mut parts = vec![LabelPart::Words(verb.to_string())];
        match self.subject {
            Some(subject) => {
                parts.extend(self.joint.map(|joint| LabelPart::Words(joint.to_string())));
                parts.push(subject);
            }
            None => parts.extend(
                self.stand_in
                    .map(|stand_in| LabelPart::Name(stand_in.to_string())),
            ),
        }
        if let Some(place) = self.place {
            parts.push(LabelPart::Words("in".to_string()));
            parts.push(place);
        }
        ActionLabel {
            parts,
            detail: None,
        }
    }
}

/// How a command ended, when its output says: Claude Agent's "Exit code 1", or "Process exited
/// with code 1" as agentZ's commands print it.
pub fn exit_code(tool_call: &ToolCall) -> Option<i32> {
    tool_call.text.iter().rev().find_map(|text| {
        text.lines().rev().find_map(|line| {
            let line = line.trim().trim_start_matches('[').trim_end_matches(']');
            let lowered = line.to_ascii_lowercase();
            let rest = lowered
                .strip_prefix("exit code")
                .or_else(|| lowered.strip_prefix("process exited with code"))?;
            rest.trim_start_matches([':', ' ']).trim().parse().ok()
        })
    })
}

/// Where a command ran, when its input says.
pub fn command_folder(tool_call: &ToolCall) -> Option<String> {
    let input = raw_input(tool_call)?;
    ["cwd", "workdir", "working_directory", "dir"]
        .iter()
        .find_map(|key| text_in(input.get(*key)))
}

/// A size on disk as people read it: "212 KB", "1.4 MB".
pub fn format_bytes(bytes: u64) -> String {
    const KB: u64 = 1024;
    const MB: u64 = 1024 * 1024;
    if bytes < KB {
        format!("{bytes} B")
    } else if bytes < MB {
        format!("{} KB", (bytes + KB / 2) / KB)
    } else {
        format!("{:.1} MB", bytes as f64 / MB as f64)
    }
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
    ["file_path", "path", "filePath", "absolute_path"]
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
mod tests {
    use serde_json::json;

    use super::*;

    fn tool_call(title: &str, raw_input: Option<Value>, output: Option<&str>) -> ToolCall {
        ToolCall {
            text: output.into_iter().map(str::to_string).collect(),
            raw_input: raw_input.map(|input| {
                format!(
                    "```json\n{}\n```",
                    serde_json::to_string_pretty(&input).unwrap_or_default()
                )
            }),
            ..ToolCall::new(
                acp::ToolCallId::new("call"),
                title.to_string(),
                acp::ToolKind::Other,
                acp::ToolCallStatus::Completed,
            )
        }
    }

    #[test]
    fn the_tools_are_the_protocols_in_order() {
        for (position, tool) in OwnTool::ALL.iter().enumerate() {
            assert_eq!(*tool as usize, position);
            assert_eq!(OwnTool::named(AGENTZ_TOOLS[position].0), Some(*tool));
        }
    }

    #[test]
    fn agentzs_tools_are_known_in_every_spelling() {
        for title in [
            "agentz___delegate_task",
            "mcp__agentz__delegate_task",
            "delegate_task (agentz MCP Server)",
            "agentz_delegate_task",
            "agentz-delegate_task",
            "delegate_task",
        ] {
            assert!(
                matches!(
                    ToolCallKind::of(&tool_call(title, None, None)),
                    ToolCallKind::Own {
                        tool: OwnTool::DelegateTask,
                        ..
                    }
                ),
                "{title}"
            );
        }
        // OpenCode joins the server and a tool named agentz_… with one more underscore.
        assert!(matches!(
            ToolCallKind::of(&tool_call("agentz_agentz_thread_list", None, None)),
            ToolCallKind::Own {
                tool: OwnTool::ThreadList,
                ..
            }
        ));
        // Codex passes the arguments inside its input.
        let codex = tool_call(
            "Tool: agentz/agentz_terminal_start",
            Some(json!({"server": "agentz", "tool": "agentz_terminal_start",
                        "arguments": {"command": "npm run dev"}})),
            None,
        );
        match ToolCallKind::of(&codex) {
            ToolCallKind::Own {
                tool, arguments, ..
            } => {
                assert_eq!(tool, OwnTool::TerminalStart);
                assert_eq!(arguments, json!({"command": "npm run dev"}));
            }
            _ => panic!("Codex's call to agentZ's tool"),
        }
        // Other MCP tools are shown by their title, as any tool call is.
        assert!(matches!(
            ToolCallKind::of(&tool_call("mcp__github__create_issue", None, None)),
            ToolCallKind::Plain
        ));
        assert!(matches!(
            ToolCallKind::of(&tool_call("Read README.md", None, None)),
            ToolCallKind::Plain
        ));
    }

    fn own_tool_of(tool_call: &ToolCall) -> Option<(OwnTool, Value)> {
        match ToolCallKind::of(tool_call) {
            ToolCallKind::Own {
                tool, arguments, ..
            } => Some((tool, arguments)),
            _ => None,
        }
    }

    #[test]
    fn antigravitys_titles_name_agentzs_tools() {
        for title in [
            "Run mcp_agentz_delegate_task",
            "Running mcp_agentz_delegate_task",
            "Run mcp_agentz_delegate_task?",
            "Running delegate_task",
            "MCP Tool delegate_task",
            "MCP Tool agentz_delegate_task",
        ] {
            assert_eq!(
                own_tool_of(&tool_call(title, None, None)).map(|(tool, _)| tool),
                Some(OwnTool::DelegateTask),
                "{title}"
            );
        }
        assert_eq!(
            own_tool_of(&tool_call(
                "Run mcp_agentz_agentz_document_publish?",
                None,
                None
            ))
            .map(|(tool, _)| tool),
            Some(OwnTool::DocumentPublish)
        );
        // Words that only start like agy's titles name no tool.
        for title in [
            "Run tests",
            "Running cargo test",
            "Run mcp_github_create_issue",
        ] {
            assert!(
                own_tool_of(&tool_call(title, None, None)).is_none(),
                "{title}"
            );
        }
    }

    #[test]
    fn antigravitys_proxied_calls_to_agentzs_tools_are_unwrapped() {
        for title in [
            "call_mcp_tool",
            "Running call_mcp_tool",
            "Run call_mcp_tool",
            "Run call_mcp_tool?",
            "MCP Tool delegate_tasks",
        ] {
            let call = tool_call(
                title,
                Some(json!({"ServerName": "agentz", "ToolName": "delegate_tasks",
                            "Arguments": {"tasks": [{"task": "hello"}, {"task": "slow"}]}})),
                Some(r#"{"tasks": [{"taskId": 7}, {"taskId": 8}]}"#),
            );
            let Some((tool, arguments)) = own_tool_of(&call) else {
                panic!("{title}");
            };
            assert_eq!(tool, OwnTool::DelegateTasks, "{title}");
            assert_eq!(
                arguments,
                json!({"tasks": [{"task": "hello"}, {"task": "slow"}]}),
                "{title}"
            );
            assert!(is_delegation(&call), "{title}");
            assert_eq!(
                ToolCallKind::of(&call).delegated_subthreads(),
                vec![ThreadId(7), ThreadId(8)]
            );
            assert_eq!(plain_label(&call, None), None, "{title}");
        }
        // Arguments in a string, and the tool by its prefixed name.
        let single = tool_call(
            "Running call_mcp_tool",
            Some(
                json!({"ServerName": "agentz", "ToolName": "mcp_agentz_delegate_task",
                        "Arguments": "{\"task\": \"hello\"}"}),
            ),
            None,
        );
        assert_eq!(
            own_tool_of(&single),
            Some((OwnTool::DelegateTask, json!({"task": "hello"})))
        );
        assert!(is_delegation(&single));
        for (tool, own) in [
            ("agentz_document_publish", OwnTool::DocumentPublish),
            ("agentz_design_publish", OwnTool::DesignPublish),
        ] {
            let call = tool_call(
                "Running call_mcp_tool",
                Some(json!({"ServerName": "agentz", "ToolName": tool,
                            "Arguments": {"title": "Plan"}})),
                Some(r#"{"artifactId": "a1", "version": 2}"#),
            );
            assert_eq!(own_tool_of(&call).map(|(tool, _)| tool), Some(own));
            assert_eq!(
                published_artifact(&call),
                Some((ArtifactId("a1".to_string()), 2)),
                "{tool}"
            );
            assert!(!is_delegation(&call));
        }
    }

    #[test]
    fn antigravitys_proxied_calls_to_other_servers_are_named_by_their_tool() {
        let call = tool_call(
            "Running call_mcp_tool",
            Some(json!({"ServerName": "github", "ToolName": "create_issue",
                        "Arguments": {"title": "Bug"}})),
            None,
        );
        assert!(matches!(ToolCallKind::of(&call), ToolCallKind::Plain));
        assert!(!is_delegation(&call));
        assert_eq!(
            plain_label(&call, None),
            Some(ActionLabel {
                parts: vec![LabelPart::Name("create_issue".to_string())],
                detail: Some("github".to_string()),
            })
        );
        // Another server's tool of the same name as agentZ's isn't agentZ's.
        let lookalike = tool_call(
            "MCP Tool delegate_task",
            Some(json!({"ServerName": "other", "ToolName": "delegate_task",
                        "Arguments": {"task": "hello"}})),
            Some(r#"{"taskId": 7}"#),
        );
        assert!(matches!(ToolCallKind::of(&lookalike), ToolCallKind::Plain));
        assert!(!is_delegation(&lookalike));
        // Without the proxy's input, the title says nothing more.
        assert_eq!(
            plain_label(&tool_call("call_mcp_tool", None, None), None),
            None
        );
    }

    #[test]
    fn antigravitys_own_tools_say_what_they_did() {
        let folder = Path::new("/project");
        let say = |title: &str, input: Value, status: acp::ToolCallStatus| {
            let call = ToolCall {
                status,
                ..tool_call(title, Some(input), None)
            };
            plain_label(&call, Some(folder)).map(|label| label.plain_text())
        };
        let done = acp::ToolCallStatus::Completed;
        assert_eq!(
            say(
                "Running view_file",
                json!({"AbsolutePath": "/project/crates/app/src/sidebar.rs", "StartLine": 1}),
                done
            )
            .as_deref(),
            Some("Read crates/app/src/sidebar.rs")
        );
        assert_eq!(
            say(
                "Running view_file",
                json!({"AbsolutePath": "/project/sidebar.rs"}),
                acp::ToolCallStatus::InProgress
            )
            .as_deref(),
            Some("Reading sidebar.rs")
        );
        assert_eq!(
            say(
                "Running replace_file_content",
                json!({"TargetFile": "/project/agent_view.rs"}),
                done
            )
            .as_deref(),
            Some("Edited agent_view.rs")
        );
        assert_eq!(
            say(
                "Run multi_replace_file_content?",
                json!({"TargetFile": "/project/agent_view.rs"}),
                acp::ToolCallStatus::Pending
            )
            .as_deref(),
            Some("Editing agent_view.rs")
        );
        assert_eq!(
            say(
                "Running write_to_file",
                json!({"TargetFile": "/elsewhere/notes.md"}),
                done
            )
            .as_deref(),
            Some("Wrote /elsewhere/notes.md")
        );
        assert_eq!(
            say(
                "Run run_command",
                json!({"CommandLine": "cargo test", "Cwd": "/project"}),
                done
            )
            .as_deref(),
            Some("Ran cargo test")
        );
        assert_eq!(
            say(
                "Running run_command",
                json!({"CommandLine": "cargo test"}),
                acp::ToolCallStatus::Failed
            )
            .as_deref(),
            Some("Run cargo test")
        );
        assert_eq!(
            say(
                "Running grep_search",
                json!({"Query": "fn plain_label", "SearchPath": "/project/crates"}),
                done
            )
            .as_deref(),
            Some("Searched for fn plain_label in crates")
        );
        // The thread's own folder goes without saying.
        assert_eq!(
            say(
                "Running grep_search",
                json!({"Query": "TODO", "SearchPath": "/project"}),
                done
            )
            .as_deref(),
            Some("Searched for TODO")
        );
        assert_eq!(
            say(
                "Running find_by_name",
                json!({"Pattern": "*.rs", "SearchDirectory": "/project/src"}),
                done
            )
            .as_deref(),
            Some("Searched for *.rs in src")
        );
        assert_eq!(
            say(
                "Running list_dir",
                json!({"DirectoryPath": "/project/crates"}),
                done
            )
            .as_deref(),
            Some("Listed crates")
        );
        assert_eq!(
            say(
                "Running search_web",
                json!({"query": "GPUI list remeasure"}),
                done
            )
            .as_deref(),
            Some("Searched the web for GPUI list remeasure")
        );
        assert_eq!(
            say("Running search_web", json!({}), done).as_deref(),
            Some("Searched the web")
        );
        assert_eq!(
            say(
                "Running read_url_content",
                json!({"Url": "https://agentclientprotocol.com"}),
                done
            )
            .as_deref(),
            Some("Read https://agentclientprotocol.com")
        );
        // Before its input comes, what it acts on stands in.
        assert_eq!(
            say(
                "Running run_command",
                json!({}),
                acp::ToolCallStatus::Pending
            )
            .as_deref(),
            Some("Running a command")
        );
        // Tools it doesn't know, and other agents' titles, are left as they are.
        assert_eq!(say("Running some_tool", json!({}), done), None);
        assert_eq!(say("Read README.md", json!({}), done), None);
        assert_eq!(say("Run tests", json!({}), done), None);
    }

    #[test]
    fn antigravitys_reads_take_their_path_from_locations_until_the_input_comes() {
        let call = ToolCall {
            locations: vec![PathBuf::from("/project/README.md")],
            ..tool_call("Running view_file", None, None)
        };
        let label = plain_label(&call, Some(Path::new("/project")));
        assert_eq!(
            label,
            Some(ActionLabel {
                parts: vec![
                    LabelPart::Words("Read".to_string()),
                    LabelPart::Code("README.md".to_string()),
                ],
                detail: None,
            })
        );
    }

    fn sentence_text(sentence: &Sentence) -> String {
        let mut text = match &sentence.subject {
            Some(subject) => format!("{} {}", sentence.verb, subject.text),
            None => sentence.verb.clone(),
        };
        if let Some((joint, object)) = &sentence.object {
            text.push_str(&format!(" {joint} {}", object.text));
        }
        text
    }

    #[test]
    fn agentzs_tools_say_what_they_did() {
        let titles = |thread_id: ThreadId| match thread_id.0 {
            12 => Some("Research: UI for child tasks".to_string()),
            20 => Some("npm run dev".to_string()),
            _ => None,
        };
        let say = |tool: OwnTool, arguments: Value, output: Option<Value>, state| {
            tool.sentence(&arguments, output.as_ref(), state, &titles)
        };
        let started = say(
            OwnTool::DelegateTask,
            json!({"task": "Find how child tasks should look", "title": "Research"}),
            Some(json!({"taskId": 12, "childThreadId": 12, "title": "Research"})),
            CallState::Done,
        );
        assert_eq!(
            sentence_text(&started),
            "Started a subthread: Research: UI for child tasks"
        );
        assert_eq!(started.opens, Some(ThreadId(12)));
        // While it runs, there's nothing to open yet.
        let starting = say(
            OwnTool::DelegateTask,
            json!({"task": "Find how child tasks should look"}),
            None,
            CallState::Running,
        );
        assert_eq!(
            sentence_text(&starting),
            "Starting a subthread: Find how child tasks should look"
        );
        assert_eq!(starting.opens, None);
        assert_eq!(
            sentence_text(&say(
                OwnTool::DelegateTask,
                json!({}),
                None,
                CallState::Running
            )),
            "Starting a subthread…"
        );
        assert_eq!(
            sentence_text(&say(
                OwnTool::DelegateTask,
                json!({"task": "x", "title": "Research"}),
                None,
                CallState::Failed
            )),
            "Start a subthread: Research"
        );

        let terminal = say(
            OwnTool::TerminalStart,
            json!({"command": "npm run dev"}),
            Some(json!({"threadId": 20, "kind": "terminal_thread"})),
            CallState::Done,
        );
        assert_eq!(sentence_text(&terminal), "Started a terminal: npm run dev");
        assert_eq!(
            terminal.subject.map(|subject| subject.style),
            Some(SubjectStyle::Code)
        );
        assert_eq!(terminal.opens, Some(ThreadId(20)));
        assert_eq!(
            sentence_text(&say(
                OwnTool::TerminalStart,
                json!({}),
                None,
                CallState::Done
            )),
            "Started a terminal"
        );

        let cases = [
            (OwnTool::Capabilities, json!({}), "Listed agents and models"),
            (
                OwnTool::ThreadWait,
                json!({"threadId": "12"}),
                "Waited for Research: UI for child tasks",
            ),
            (
                OwnTool::ThreadWait,
                json!({"threadId": 99}),
                "Waited for a thread",
            ),
            (
                OwnTool::ThreadUpdate,
                json!({"title": "Checkout"}),
                "Renamed this thread to Checkout",
            ),
            (
                OwnTool::ThreadOrganize,
                json!({"action": "archive"}),
                "Archived this thread",
            ),
            (
                OwnTool::TaskStatus,
                json!({"taskId": 12}),
                "Checked on Research: UI for child tasks",
            ),
            (
                OwnTool::TerminalSend,
                json!({"text": "npm test", "submit": true}),
                "Typed npm test ⏎ into this thread's terminal",
            ),
            (
                OwnTool::TerminalSend,
                json!({"keys": ["ctrl-c"], "threadId": 20}),
                "Typed ctrl-c into npm run dev",
            ),
            (
                OwnTool::TerminalSend,
                json!({}),
                "Typed into this thread's terminal",
            ),
            (
                OwnTool::TerminalRead,
                json!({"paneId": 3, "machine": "devbox"}),
                "Read a terminal",
            ),
            (
                OwnTool::TerminalStart,
                json!({"folder": "~/src", "machine": "devbox"}),
                "Started a terminal: ~/src",
            ),
            (
                OwnTool::ProjectAdd,
                json!({"path": "~/src/agentZ", "machine": "devbox"}),
                "Added a project: ~/src/agentZ",
            ),
            (
                OwnTool::CommandRun,
                json!({"command": "cargo test", "machine": "devbox"}),
                "Ran cargo test",
            ),
            (
                OwnTool::WorkspaceHandoff,
                json!({"type": "pasture", "branch": "agentz/fix"}),
                "Handed off to a new pasture: agentz/fix",
            ),
            (
                OwnTool::CreateThreads,
                json!({"threads": [{"prompt": "a"}, {"prompt": "b"}, {"prompt": "c"}]}),
                "Started 3 threads",
            ),
            // Another machine's thread ids aren't this one's.
            (
                OwnTool::ThreadRead,
                json!({"threadId": 12, "machine": "devbox"}),
                "Read a thread",
            ),
        ];
        for (tool, arguments, expected) in cases {
            assert_eq!(
                sentence_text(&say(tool, arguments, None, CallState::Done)),
                expected
            );
        }

        assert_eq!(OwnTool::DelegateTask.fold_label(3), "Started 3 subthreads");
        assert_eq!(OwnTool::TerminalStart.fold_label(1), "Started a terminal");
        assert_eq!(OwnTool::CreateThreads.fold_group(), OwnTool::ThreadLaunch);
    }

    #[test]
    fn agentzs_tools_say_what_came_of_them() {
        let words = |text: &str| Some(OwnResult::Words(text.to_string()));
        let result = |tool: OwnTool, arguments: Value, output: Value| {
            tool.result(&arguments, &output, Some("2m 14s"))
        };
        let cases = [
            (
                OwnTool::ThreadList,
                json!({}),
                json!({"threads": [{"threadId": 1}], "total": 8}),
                words("8 threads"),
            ),
            (
                OwnTool::Capabilities,
                json!({}),
                json!({"agents": [{"name": "Claude Agent"}]}),
                words("1 agent"),
            ),
            (
                OwnTool::ThreadRead,
                json!({"threadId": 4}),
                json!({"thread": {}, "items": [{}, {}, {}]}),
                words("3 messages"),
            ),
            (
                OwnTool::CreateThreads,
                json!({}),
                json!({"threads": [{"title": "Fix flaky login test"},
                                   {"title": "Checkout flow review"}, {"title": "Docs"}]}),
                words("Fix flaky login test, Checkout flow review, 1 more"),
            ),
            (
                OwnTool::ThreadWait,
                json!({}),
                json!({"status": "idle", "timedOut": false}),
                words("Done in 2m 14s"),
            ),
            (
                OwnTool::ThreadWait,
                json!({}),
                json!({"status": "running", "timedOut": true}),
                words("Still working"),
            ),
            (
                OwnTool::ThreadWait,
                json!({}),
                json!({"status": "waiting_for_approval", "timedOut": false}),
                words("Waiting for approval"),
            ),
            (
                OwnTool::ThreadDiff,
                json!({}),
                json!({"files": [{"additions": 10, "deletions": 1},
                                 {"additions": 2, "deletions": 2}]}),
                Some(OwnResult::Changes {
                    added: 12,
                    removed: 3,
                }),
            ),
            (
                OwnTool::TaskStatus,
                json!({}),
                json!({"status": "running", "workState": "working"}),
                words("Working"),
            ),
            (
                OwnTool::TaskStatus,
                json!({}),
                json!({"status": "completed", "workState": "result_available"}),
                words("Done"),
            ),
            (
                OwnTool::WorkspaceStatus,
                json!({}),
                json!({"kind": "pasture", "branch": "agentz/brave-otter"}),
                words("Pasture on agentz/brave-otter"),
            ),
            (
                OwnTool::WorkspaceList,
                json!({}),
                json!({"isRepository": true, "branches": [{}, {}, {}, {}, {}, {}],
                       "workspaces": [{}, {}]}),
                words("6 branches, 2 workspaces"),
            ),
            (
                OwnTool::WorkspaceSync,
                json!({}),
                json!({"message": "Rebased the pasture onto the project's `main`."}),
                words("Rebased"),
            ),
            (
                OwnTool::TerminalList,
                json!({}),
                json!({"terminals": [{}, {}, {}]}),
                words("3 terminals"),
            ),
            (
                OwnTool::TerminalRead,
                json!({}),
                json!({"text": "one\ntwo\n\n"}),
                words("2 lines"),
            ),
            (
                OwnTool::TerminalWait,
                json!({}),
                json!({"status": "exited", "exitCode": 0, "matched": false, "timedOut": false}),
                words("Exit 0"),
            ),
            (
                OwnTool::CommandRun,
                json!({}),
                json!({"exitCode": 0, "timedOut": false, "output": ""}),
                words("Exit 0 · 2m 14s"),
            ),
            (
                OwnTool::ProjectAdd,
                json!({}),
                json!({"name": "storefront", "path": "/src/storefront"}),
                words("storefront"),
            ),
            (
                OwnTool::ArtifactList,
                json!({}),
                json!({"artifacts": [{}, {}]}),
                words("2 artifacts"),
            ),
            (
                OwnTool::ArtifactRead,
                json!({"artifactId": "a1"}),
                json!({"artifactId": "a1", "version": 3, "text": "# Plan"}),
                words("v3"),
            ),
            // A publish shows as the artifact's card.
            (
                OwnTool::DocumentPublish,
                json!({}),
                json!({"artifactId": "a1", "version": 2}),
                None,
            ),
            (
                OwnTool::DesignPublish,
                json!({}),
                json!({"artifactId": "a2", "version": 1}),
                None,
            ),
            // Tools that made something open it instead, and others only did something.
            (
                OwnTool::ThreadLaunch,
                json!({}),
                json!({"threadId": 4, "title": "Fix"}),
                None,
            ),
            (
                OwnTool::ThreadSend,
                json!({}),
                json!({"delivery": "queued"}),
                None,
            ),
        ];
        for (tool, arguments, output, expected) in cases {
            assert_eq!(result(tool, arguments, output), expected, "{tool:?}");
        }
    }

    #[test]
    fn a_finished_publish_names_its_artifact_and_version() {
        let published = tool_call(
            "mcp__agentz__agentz_design_publish",
            Some(json!({"title": "Checkout redesign"})),
            Some(r#"{"artifactId": "k3x9", "version": 2}"#),
        );
        assert_eq!(
            published_artifact(&published),
            Some((ArtifactId("k3x9".to_string()), 2))
        );
        let document = tool_call(
            "mcp__agentz__agentz_document_publish",
            Some(json!({"title": "Plan"})),
            Some(r#"{"artifactId": "p1", "version": 1}"#),
        );
        assert_eq!(
            published_artifact(&document),
            Some((ArtifactId("p1".to_string()), 1))
        );
        let failed = tool_call(
            "mcp__agentz__agentz_design_publish",
            Some(json!({"title": "Checkout redesign"})),
            Some("A design needs at least one topic."),
        );
        assert_eq!(published_artifact(&failed), None);
        let listed = tool_call(
            "mcp__agentz__agentz_artifact_list",
            None,
            Some(r#"{"artifactId": "k3x9", "version": 2}"#),
        );
        assert_eq!(published_artifact(&listed), None);
    }

    #[test]
    fn agentzs_tools_open_to_what_came_back_in_words() {
        let listed = OwnTool::ThreadList.view(
            &json!({}),
            &json!({"threads": [
                {"threadId": 412, "title": "Fix flaky login test", "status": "running",
                 "agentName": "Claude Agent", "model": "Opus 4.1",
                 "lastActivityAt": "2025-10-09T18:02:11Z"},
                {"threadId": 398, "title": "Checkout flow review", "status": "idle",
                 "agentName": "Codex", "model": null},
            ]}),
        );
        assert_eq!(
            listed,
            vec![
                OwnPart::Thread(ThreadLine {
                    title: "Fix flaky login test".into(),
                    details: vec!["Claude Agent".into(), "Opus 4.1".into(), "working".into()],
                    state: ThreadState::Working,
                    at: Some("2025-10-09T18:02:11Z".into()),
                }),
                OwnPart::Thread(ThreadLine {
                    title: "Checkout flow review".into(),
                    details: vec!["Codex".into(), "idle".into()],
                    state: ThreadState::Idle,
                    at: None,
                }),
            ]
        );
        assert_eq!(
            OwnTool::CommandRun.view(
                &json!({"command": "cargo test"}),
                &json!({"exitCode": 0, "output": "running 2 tests\ntest result: ok\n"}),
            ),
            vec![OwnPart::Printed("running 2 tests\ntest result: ok".into())]
        );
        assert_eq!(
            OwnTool::WorkspaceStatus.view(
                &json!({}),
                &json!({"kind": "pasture", "branch": "agentz/brave-otter", "baseRef": "main",
                        "folder": "/data/pastures/storefront/brave-otter"}),
            ),
            vec![
                OwnPart::Line(vec![
                    Span::plain("Pasture"),
                    Span::plain("on"),
                    Span::code("agentz/brave-otter"),
                    Span::plain("from"),
                    Span::code("main"),
                ]),
                OwnPart::Line(vec![Span::dim("/data/pastures/storefront/brave-otter")]),
            ]
        );
        assert_eq!(
            OwnTool::Capabilities.view(
                &json!({}),
                &json!({"agents": [{"name": "Claude Agent", "models": [
                    {"id": "opus", "name": "Opus 4.1"}, {"id": "sonnet", "name": "Sonnet 4.5"}]}]}),
            ),
            vec![OwnPart::Line(vec![
                Span::bright("Claude Agent"),
                Span::plain("Opus 4.1, Sonnet 4.5"),
            ])]
        );
        assert_eq!(
            OwnTool::WorkspaceSync.view(
                &json!({}),
                &json!({"message": "Rebased the pasture onto the project's `main`."}),
            ),
            vec![OwnPart::Line(vec![
                Span::plain("Rebased the pasture onto the project's"),
                Span::code("main"),
            ])]
        );
        // Renaming says it all in its row: only its input is left.
        assert!(
            OwnTool::ThreadUpdate
                .view(
                    &json!({"title": "x"}),
                    &json!({"threadId": 1, "title": "x"})
                )
                .is_empty()
        );
    }

    #[test]
    fn reads_and_edits_name_their_file() {
        let mut read = tool_call(
            "Read /tmp/az-linux-rel.png",
            Some(json!({"file_path": "/tmp/az-linux-rel.png"})),
            None,
        );
        read.kind = acp::ToolKind::Read;
        assert_eq!(
            file_path(&read),
            Some(PathBuf::from("/tmp/az-linux-rel.png"))
        );
        read.locations = vec![PathBuf::from("/tmp/other.rs")];
        assert_eq!(file_path(&read), Some(PathBuf::from("/tmp/other.rs")));
        let search = tool_call("Search", Some(json!({"path": "src"})), None);
        assert_eq!(file_path(&search), None);
    }

    #[test]
    fn subagents_read_as_what_they_do() {
        let mut card = tool_call("Find where the login view is drawn", None, None);
        card.subthread = Some(ThreadId(7));
        let ToolCallKind::Subagent(subagent) = ToolCallKind::of(&card) else {
            panic!("a subagent");
        };
        assert_eq!(
            subagent,
            SubagentCall {
                description: "Find where the login view is drawn".into(),
                subthread: ThreadId(7),
            }
        );

        // Only ACP's subagent sessions make one: a call's input doesn't.
        let mut task = tool_call(
            "Task",
            Some(json!({"subagent_type": "worker", "description": "Build"})),
            None,
        );
        task.kind = acp::ToolKind::Think;
        assert!(matches!(ToolCallKind::of(&task), ToolCallKind::Plain));
    }

    #[test]
    fn commands_say_how_they_ended() {
        let mut claude = tool_call("npm test", None, Some("FAIL src/cart\nExit code 1"));
        claude.kind = acp::ToolKind::Execute;
        assert_eq!(exit_code(&claude), Some(1));
        let mut agentz = tool_call("npm test", None, Some("ok\n[Process exited with code 0]"));
        agentz.kind = acp::ToolKind::Execute;
        assert_eq!(exit_code(&agentz), Some(0));
        let mut cwd = tool_call("ls", Some(json!({"command": "ls", "cwd": "/work"})), None);
        cwd.kind = acp::ToolKind::Execute;
        assert_eq!(command_folder(&cwd).as_deref(), Some("/work"));

        assert_eq!(format_bytes(212 * 1024), "212 KB");
        assert_eq!(format_bytes(1_468_006), "1.4 MB");
        assert_eq!(format_bytes(900), "900 B");
    }
}
