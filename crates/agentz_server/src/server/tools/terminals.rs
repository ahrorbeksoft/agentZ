//! The terminal tools, after herdr's `pane` and `agent` commands: an agent starts terminal
//! threads, types text and keys into them and into agent threads' terminal drawers, reads
//! their screens, and waits for output, as a user at the terminal would.
//!
//! A terminal opened at a folder of the machine belongs to no project, so it's reached on any
//! machine, the project there or not: that's how an agent clones a repository on another
//! machine before adding it as a project with `agentz_project_add`.

use std::path::{Path, PathBuf};
use std::time::Duration;

use agentz_protocol::terminal::{TerminalCommand, TerminalInput, TerminalKey};
use agentz_protocol::terminal_keys::{Keystroke, key_bytes};
use projects::{ProjectId, Thread, ThreadId};
use serde_json::{Value, json};

use super::workspaces::{Folder, Placement, workspace_strategy};
use super::{Arguments, Caller, Failure, MAX_WAIT, Outcome, Server, Step, failure, invalid};
use crate::detect::AgentState;
use crate::server::workspace_requests::NewThread;

const MAX_COMMAND_CHARS: usize = 8_000;
const MAX_FOLDER_CHARS: usize = 4_096;
const MAX_TEXT_CHARS: usize = 100_000;
const MAX_KEYS: usize = 100;
const MAX_MATCH_CHARS: usize = 1_000;
const DEFAULT_LINES: u64 = 100;
const MAX_LINES: u64 = 5_000;
const DEFAULT_TERMINAL_WAIT: Duration = Duration::from_secs(60);

/// What the read and wait tools return.
enum Source {
    /// The screen as it's shown.
    Visible,
    /// The last lines of the output, scrollback included.
    Recent(usize),
}

impl Server {
    pub(super) fn terminal_list(&self, caller: Caller) -> Outcome {
        let terminals: Vec<Value> = self
            .projects
            .threads()
            .iter()
            // A chat's are those it opened, and its own drawer.
            .filter(|thread| match caller.is_chat() {
                true => self.chat_owns(caller, thread),
                // An app's are every project's.
                false => {
                    is_machine_terminal(thread)
                        || match caller.app {
                            Some(_) => self.projects.project(thread.project_id).is_some(),
                            None => caller.project_id == Some(thread.project_id),
                        }
                }
            })
            .filter_map(|thread| {
                let key = if thread.terminal.is_some() {
                    TerminalKey::Thread(thread.id)
                } else {
                    // Agent threads' drawers count once something runs in them.
                    let key = TerminalKey::Drawer(thread.id);
                    self.terminals.running.contains_key(&key).then_some(key)?
                };
                Some(self.terminal_summary(&key))
            })
            .collect();
        Ok(Step::Done(json!({ "terminals": terminals })))
    }

    pub(super) fn terminal_start(&mut self, caller: Caller, arguments: &Arguments) -> Outcome {
        let command = arguments
            .string("command", MAX_COMMAND_CHARS)?
            .map(String::from);
        let placement = workspace_strategy(arguments)?;
        if let Some(folder) = arguments.string("folder", MAX_FOLDER_CHARS)? {
            if !matches!(placement, Placement::Default) {
                return Err(invalid("Pass folder or workspaceStrategy, not both."));
            }
            return self.start_machine_terminal(caller, folder, command);
        }
        if caller.app.is_some() {
            let (folder, project_id) = self.app_folder(caller, arguments)?;
            let is_root = self
                .projects
                .project(project_id)
                .is_some_and(|project| project.path == folder);
            let folder = (!is_root).then_some(folder);
            return self.start_terminal_thread(caller, project_id, folder, command);
        }
        // A chat's terminal is a shell in its folder: chats are only conversations.
        let project_id = match caller.project()? {
            ProjectId::CHATS => ProjectId::WORKSPACES,
            project_id => project_id,
        };
        self.with_folders(caller, vec![placement], move |server, folders| {
            let folder = match folders.into_iter().next() {
                Some(Folder::Chosen(folder)) => folder,
                Some(Folder::Default) | None if caller.is_chat() => caller
                    .thread_id
                    .and_then(|thread_id| server.projects.thread_folder(thread_id)),
                // Where the caller works, so what it runs sees its changes.
                Some(Folder::Default) | None => caller
                    .thread_id
                    .and_then(|thread_id| server.projects.thread(thread_id))
                    .and_then(|thread| thread.workspace.clone()),
            };
            server.start_terminal_thread(caller, project_id, folder, command)
        })
    }

    /// A terminal at any folder of the machine, in no project. It shows in the app under the
    /// project its shell is in, if any, as every terminal does.
    fn start_machine_terminal(
        &mut self,
        caller: Caller,
        folder: &str,
        command: Option<String>,
    ) -> Outcome {
        let folder = crate::directories::expand_home(Path::new(folder));
        if !folder.is_dir() {
            return Err(invalid(format!("{} isn't a folder here", folder.display())));
        }
        let folder = dunce::canonicalize(&folder).unwrap_or(folder);
        self.start_terminal_thread(caller, ProjectId::WORKSPACES, Some(folder), command)
    }

    fn start_terminal_thread(
        &mut self,
        caller: Caller,
        project_id: ProjectId,
        folder: Option<PathBuf>,
        command: Option<String>,
    ) -> Outcome {
        let new = NewThread::Terminal(TerminalCommand { command });
        let thread_id = self
            .create_thread_in(project_id, new, folder)
            .map_err(|error| failure("orchestration_error", format!("{error:#}")))?;
        self.projects
            .set_thread_creator(thread_id, caller.creator());
        Ok(Step::Done(
            self.terminal_summary(&TerminalKey::Thread(thread_id)),
        ))
    }

    pub(super) fn terminal_send(&mut self, caller: Caller, arguments: &Arguments) -> Outcome {
        let key = self.terminal_target(caller, arguments)?;
        let text = arguments
            .0
            .get("text")
            .map(|text| match text {
                Value::String(text) if text.chars().count() <= MAX_TEXT_CHARS => Ok(text.clone()),
                Value::String(_) => Err(invalid(format!(
                    "text is over {MAX_TEXT_CHARS} characters long."
                ))),
                _ => Err(invalid("text must be a string.")),
            })
            .transpose()?
            .filter(|text| !text.is_empty());
        let keys = match arguments.array("keys")? {
            Some(keys) if keys.len() > MAX_KEYS => {
                return Err(invalid(format!("keys has over {MAX_KEYS} entries.")));
            }
            Some(keys) => keys
                .iter()
                .map(|key| key.as_str().ok_or_else(|| invalid("keys must be strings.")))
                .collect::<Result<Vec<_>, _>>()?,
            None => Vec::new(),
        };
        let submit = arguments.bool("submit")?.unwrap_or(false);
        if text.is_none() && keys.is_empty() && !submit {
            return Err(invalid("Send text, keys or submit."));
        }

        let running = self
            .terminals
            .running
            .get_mut(&key)
            .ok_or_else(|| failure("orchestration_error", "The terminal isn't running."))?;
        if let Some(exit) = running.terminal.exit() {
            return Err(failure(
                "terminal_exited",
                format!(
                    "The terminal's process has exited{}, so it can't take input.",
                    exit.code
                        .map(|code| format!(" with code {code}"))
                        .unwrap_or_default()
                ),
            ));
        }
        // All keys are checked before anything is typed.
        let modes = running.terminal.modes();
        let mut key_input = Vec::new();
        for name in keys.iter().copied().chain(submit.then_some("enter")) {
            let bytes = Keystroke::parse(name)
                .and_then(|keystroke| key_bytes(&keystroke, modes, true))
                .ok_or_else(|| {
                    invalid(format!(
                        "Unknown key {name}. Keys look like enter, tab, escape, backspace, up, ctrl-c, alt-b, shift-tab, f5 or a single character."
                    ))
                })?;
            key_input.extend(bytes);
        }
        if let Some(text) = text {
            running.terminal.input(TerminalInput::Paste(text));
        }
        if !key_input.is_empty() {
            running.terminal.input(TerminalInput::Bytes(key_input));
        }
        self.terminal_changed(key.clone());
        Ok(Step::Done(self.terminal_summary(&key)))
    }

    pub(super) fn terminal_read(&mut self, caller: Caller, arguments: &Arguments) -> Outcome {
        let key = self.terminal_target(caller, arguments)?;
        let source = source(arguments)?;
        let text = self.terminal_text(&key, &source);
        let mut result = self.terminal_summary(&key);
        // For the call's row, which is given the text cut short.
        result["lines"] = json!(text.trim_end().lines().count());
        result["text"] = json!(text);
        Ok(Step::Done(result))
    }

    /// herdr's `wait_for_output`: until the text shows up, the process exits, or time is up.
    pub(super) fn terminal_wait(
        &mut self,
        caller: Caller,
        arguments: &Arguments,
        timed_out: bool,
    ) -> Outcome {
        let key = self.named_terminal(caller, arguments)?;
        // A drawer's terminal closes as its shell ends, and waiting doesn't start another.
        if key.drawer_terminal().is_some() && !self.terminals.running.contains_key(&key) {
            let mut result = self.terminal_summary(&key);
            result["status"] = json!("exited");
            result["text"] = json!("");
            result["matched"] = json!(false);
            result["timedOut"] = json!(false);
            return Ok(Step::Done(result));
        }
        self.ensure_target(&key)?;
        let source = source(arguments)?;
        let pattern = arguments.string("match", MAX_MATCH_CHARS)?;
        let timeout = arguments
            .number("timeoutMs")?
            .map_or(DEFAULT_TERMINAL_WAIT, Duration::from_millis)
            .min(MAX_WAIT);
        let exited = self
            .terminals
            .running
            .get(&key)
            .is_none_or(|running| running.terminal.exit().is_some());
        // Tried again after everything the server takes in, from any thread, so the text is
        // read only for something.
        if pattern.is_none() && !exited && !timed_out {
            return Ok(Step::Wait(timeout));
        }
        let text = self.terminal_text(&key, &source);
        let matched = pattern.is_some_and(|pattern| text.contains(pattern));
        if !matched && !exited && !timed_out {
            return Ok(Step::Wait(timeout));
        }
        let mut result = self.terminal_summary(&key);
        result["text"] = json!(text);
        result["matched"] = json!(matched);
        result["timedOut"] = json!(!matched && !exited);
        Ok(Step::Done(result))
    }

    /// The terminal the call names ([`Self::named_terminal`]), started if it isn't running.
    fn terminal_target(
        &mut self,
        caller: Caller,
        arguments: &Arguments,
    ) -> Result<TerminalKey, Failure> {
        let key = self.named_terminal(caller, arguments)?;
        self.ensure_target(&key)?;
        Ok(key)
    }

    /// Starts a thread's terminal or drawer if it isn't running.
    fn ensure_target(&mut self, key: &TerminalKey) -> Result<(), Failure> {
        self.ensure_terminal(key)
            .map_err(|error| failure("orchestration_error", format!("{error:#}")))
    }

    /// The terminal the call names: a terminal thread's own, or an agent thread's drawer.
    /// Without `threadId`, the caller's.
    fn named_terminal(
        &self,
        caller: Caller,
        arguments: &Arguments,
    ) -> Result<TerminalKey, Failure> {
        let thread_id = arguments
            .thread_id("threadId")?
            .or(caller.thread_id)
            .ok_or_else(|| invalid("threadId is required outside a thread."))?;
        // Any thread reaches those in no project, as any may open one at a folder.
        let is_machine_terminal = !caller.is_chat()
            && self
                .projects
                .thread(thread_id)
                .is_some_and(is_machine_terminal);
        if !is_machine_terminal {
            self.project_target(caller, Some(thread_id))?;
        }
        if caller.is_chat()
            && !self
                .projects
                .thread(thread_id)
                .is_some_and(|thread| self.chat_owns(caller, thread))
        {
            return Err(failure(
                "capability_denied",
                "A chat reaches only the terminals it opened.",
            ));
        }
        Ok(terminal_key(
            thread_id,
            self.projects
                .thread(thread_id)
                .is_some_and(|thread| thread.terminal.is_some()),
        ))
    }

    fn terminal_text(&self, key: &TerminalKey, source: &Source) -> String {
        let Some(running) = self.terminals.running.get(key) else {
            return String::new();
        };
        match source {
            Source::Visible => running.terminal.screen_text(),
            Source::Recent(lines) => running.terminal.recent_text(*lines),
        }
    }

    fn terminal_summary(&self, key: &TerminalKey) -> Value {
        let thread_id = key.thread_id();
        let thread = thread_id.and_then(|thread_id| self.projects.thread(thread_id));
        let running = self.terminals.running.get(key);
        let exit = running.and_then(|running| running.terminal.exit());
        let status = match (running, exit) {
            (None, _) => "not_started",
            (Some(_), None) => "running",
            (Some(_), Some(_)) => "exited",
        };
        json!({
            "threadId": thread_id.map(|thread_id| thread_id.0),
            "kind": match key {
                TerminalKey::Thread(_) => "terminal_thread",
                TerminalKey::Drawer(_) | TerminalKey::DrawerTerminal { .. } => "drawer",
                TerminalKey::Agent { .. } => "agent_command",
                TerminalKey::Login(_) | TerminalKey::LongLivedLogin { .. } => "login",
            },
            "threadTitle": thread.map(|thread| thread.title.clone()),
            "command": thread
                .and_then(|thread| thread.terminal.as_ref())
                .and_then(|terminal| terminal.command.clone()),
            "folder": thread_id.and_then(|thread_id| self.projects.thread_folder(thread_id)),
            "program": thread_id.and_then(|thread_id| self.projects.terminal_command(thread_id)),
            "agent": thread_id
                .and_then(|thread_id| self.projects.terminal_agent(thread_id))
                .map(|agent| json!({
                    "name": agent,
                    "state": match thread_id.and_then(|id| self.terminal_agent_state(id)) {
                        Some(AgentState::Idle) => "idle",
                        Some(AgentState::Working) => "working",
                        Some(AgentState::Blocked) => "blocked",
                        Some(AgentState::Unknown) | None => "unknown",
                    },
                })),
            "status": status,
            "exitCode": exit.and_then(|exit| exit.code),
            "signal": exit.and_then(|exit| exit.signal.clone()),
            "windowTitle": running.and_then(|running| running.terminal.title()),
        })
    }
}

/// A terminal in no project, opened at a folder of the machine.
fn is_machine_terminal(thread: &Thread) -> bool {
    thread.in_workspaces() && thread.terminal.is_some()
}

fn terminal_key(thread_id: ThreadId, is_terminal_thread: bool) -> TerminalKey {
    if is_terminal_thread {
        TerminalKey::Thread(thread_id)
    } else {
        TerminalKey::Drawer(thread_id)
    }
}

fn source(arguments: &Arguments) -> Result<Source, Failure> {
    let lines = arguments
        .number("lines")?
        .unwrap_or(DEFAULT_LINES)
        .clamp(1, MAX_LINES) as usize;
    match arguments.string("source", 16)? {
        None | Some("recent") => Ok(Source::Recent(lines)),
        Some("visible") => Ok(Source::Visible),
        Some(source) => Err(invalid(format!(
            "Unknown source {source}. Sources: visible, recent."
        ))),
    }
}

pub(super) fn definitions() -> Vec<Value> {
    let thread_id = json!({
        "type": "integer",
        "description": "A terminal thread from agentz_terminal_list or agentz_terminal_start, or an agent thread, whose terminal drawer is used. Defaults to this thread: a terminal thread's own terminal, or an agent thread's drawer.",
    });
    let source = json!({
        "type": "string",
        "enum": ["recent", "visible"],
        "description": "recent (the default) is the last lines of output, scrollback included; visible is the screen as the user sees it.",
    });
    let lines = json!({"type": "integer", "minimum": 1, "maximum": MAX_LINES, "description": "How many lines recent returns. Defaults to 100."});
    vec![
        json!({
            "name": "agentz_terminal_list",
            "title": "List agentZ terminals",
            "description": "List the user's terminals in the calling thread's project, the ones in agentZ's window that they see and type into, not a shell of yours: terminal threads, which run a shell or a command such as an agent CLI (agent is the one detected), and the terminal drawers of agent threads that have one running. Terminals in no project are listed too, on a machine without this project as well. status is not_started, running or exited, with the exit code or signal once exited.",
            "inputSchema": {"type": "object", "properties": {}, "additionalProperties": false},
            "annotations": {"readOnlyHint": true, "destructiveHint": false, "idempotentHint": true},
        }),
        json!({
            "name": "agentz_terminal_start",
            "title": "Start an agentZ terminal",
            "description": "Open a terminal in agentZ's window for the user, who sees it and types into it: only when they ask for one, or for something they want to watch, such as a dev server or another agent's CLI. Never for your own commands: run those in your own shell, or with agentz_command_run on another machine. It's a terminal thread in this project. command runs in the user's login shell and the terminal ends with it; without it the terminal runs an interactive shell. It works in this thread's folder unless workspaceStrategy says otherwise. With folder it opens there instead, in no project. Use that for work outside this project, such as cloning a repository on another machine before adding it with agentz_project_add. Use agentz_terminal_send to type into it and agentz_terminal_read or agentz_terminal_wait to see its output.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "command": {"type": "string", "maxLength": MAX_COMMAND_CHARS},
                    "workspaceStrategy": {
                        "type": "object",
                        "description": "Where the terminal works: type=root for the project's checkout, existing with a path from agentz_workspace_list, or worktree or pasture for a new one.",
                        "properties": {
                            "type": {"type": "string", "enum": ["root", "worktree", "pasture", "existing"]},
                            "baseRef": {"type": "string", "maxLength": 256},
                            "branch": {"type": "string", "maxLength": 256},
                            "path": {"type": "string", "maxLength": 4096},
                        },
                        "required": ["type"],
                        "additionalProperties": false,
                    },
                    "folder": {"type": "string", "maxLength": MAX_FOLDER_CHARS, "description": "Open at this folder, an absolute path or one starting with ~ on the machine, in place of workspaceStrategy."},
                    "clientRequestId": {"type": "string", "maxLength": 256, "description": "Stable idempotency key to reuse when retrying this mutation."},
                },
                "additionalProperties": false,
            },
            "annotations": {"readOnlyHint": false, "destructiveHint": false, "openWorldHint": true},
        }),
        json!({
            "name": "agentz_terminal_send",
            "title": "Type into an agentZ terminal",
            "description": "Type into one of the user's terminals, in front of them: only one they asked you to use, or that you opened for them. Text goes first, pasted as a terminal paste (bracketed when the program asks for it), then keys in order, then enter when submit is true. Keys are names such as enter, tab, escape, backspace, up, down, pageup, ctrl-c, ctrl-d, alt-b, shift-tab, f5 or a single character. To run a shell command, send it as text with submit=true. A terminal whose process has exited takes no input. Returns the terminal's status; read it afterwards for the output.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "threadId": thread_id,
                    "text": {"type": "string", "maxLength": MAX_TEXT_CHARS},
                    "keys": {"type": "array", "items": {"type": "string"}, "maxItems": MAX_KEYS},
                    "submit": {"type": "boolean", "description": "Press enter after the text and keys."},
                },
                "additionalProperties": false,
            },
            "annotations": {"readOnlyHint": false, "destructiveHint": true, "openWorldHint": true},
        }),
        json!({
            "name": "agentz_terminal_read",
            "title": "Read an agentZ terminal",
            "description": "Read what one of the user's terminals shows and how many lines it has, with its status, command and folder. Starts a drawer or terminal thread that isn't running yet.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "threadId": thread_id,
                    "source": source,
                    "lines": lines,
                },
                "additionalProperties": false,
            },
            "annotations": {"readOnlyHint": true, "destructiveHint": false, "idempotentHint": true},
        }),
        json!({
            "name": "agentz_terminal_wait",
            "title": "Wait for an agentZ terminal",
            "description": "Wait until one of the user's terminals shows match, or its process exits, then return the text as agentz_terminal_read does, with matched. Without match it waits for the process to exit. Text already there counts, including a command line you typed, so match on output the command line doesn't contain. timeoutMs defaults to 60 seconds; a timeout, or a message sent into this turn, returns timedOut=true and leaves the terminal running.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "threadId": thread_id,
                    "match": {"type": "string", "maxLength": MAX_MATCH_CHARS, "description": "Text to wait for, matched exactly."},
                    "source": source,
                    "lines": lines,
                    "timeoutMs": {"type": "integer", "minimum": 0, "maximum": MAX_WAIT.as_millis() as u64},
                },
                "additionalProperties": false,
            },
            "annotations": {"readOnlyHint": true, "destructiveHint": false, "idempotentHint": true},
        }),
    ]
}
