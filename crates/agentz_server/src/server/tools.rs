//! The agent-control tools, after t3code's orchestrator MCP server: agents list, read, start,
//! message, wait for, interrupt, rename and archive the threads of their own project and, by
//! thread id or with `project`, of the machine's other projects, read their changes, and
//! delegate tasks to subthreads. The MCP bridge and the CLI both call them with
//! [`Request::CallTool`](agentz_protocol::Request).
//!
//! A delegated task runs in a subthread that gets only the task as its prompt. It ends once
//! its agent is idle, waits on no background work it goes on with, and its own tasks have
//! ended and been announced to it (`tools/task_holds.rs`); the result is the
//! agent's last message, or the error. The parent hears of the end in a message sent to it once
//! it's idle, with the results, or through `agentz_subthread_status`; it never waits in a tool call, so it
//! ends its turn instead. Both the outcome and whether the parent has it are saved, so a
//! restart loses neither. A thread runs at most [`Server::subthread_limit`] tasks at once; one
//! more isn't started, and its error says what runs.
//!
//! The policy is t3code's, but for reaching the machine's other projects
//! (`tools/project_tools.rs`): a caller can't message, wait for or interrupt itself, and can't
//! delete threads or answer permission requests, which stay with the user. Mutations take an optional `clientRequestId`, so a retry returns the
//! first answer instead of doing the work again.

mod activity;
mod app_calls;
mod artifact_tools;
mod background_wait;
mod catalog;
mod commands;
mod connected_apps;
mod definitions;
mod delegation;
mod follow_ups;
mod fusion;
mod launch;
mod pages;
mod pending_requests;
mod project_tools;
mod relay;
mod repeated_calls;
mod secret_requests;
mod setup;
mod task_holds;
mod tasks;
mod terminals;
mod thread_kinds;
mod threads;
mod usage;
mod workspaces;

pub(super) use activity::{Activities, Change};
pub(super) use app_calls::AppCalls;
pub(super) use catalog::CALL_TOOL;
use connected_apps::AppCaller;
pub(crate) use connected_apps::AppLevel;
pub(super) use connected_apps::{REQUEST_ID, cap_wait, level_needed, requires_request_id};
use definitions::definitions;
use delegation::{Delegated, Delegation};
pub(super) use fusion::fusion_sidekick_pick;
use launch::LaunchSpec;
use relay::RemoteDelegation;
pub(super) use relay::{REMOTE_TASK_POLL_INTERVAL, Relays};
use repeated_calls::KeyedCall;
pub(super) use setup::SetupState;
pub(super) use setup::interactive::MCP_SIGN_IN_TOOL;
pub(super) use tasks::interrupt_unfinished_tasks;

use std::collections::VecDeque;
use std::time::{Duration, Instant, SystemTime};

use agent_client_protocol::v1::schema as acp;
pub(super) use agentz_protocol::agents::select_choices;
use agentz_protocol::agents::{AgentId, AgentSettings};
use agentz_protocol::models::{ModelGrammar, ModelPreferences};
use agentz_protocol::thread::{ConnectionStatus, Entry};
use agentz_protocol::{ConnectionId, ServerMessage, ToolCaller, ToolResult};
use collections::HashMap;
use futures::channel::oneshot;
use futures::future::BoxFuture;
use projects::{AccountId, ProjectId, Thread, ThreadCreator, ThreadId};
use serde_json::{Map, Value, json};

use super::{ClientId, FollowUp, Input, Server};
use workspaces::{AskedWorkspace, Folder, Placement, asked_workspace, workspace_strategy};

const MAX_BATCH_THREADS: usize = 20;
/// Tasks `agentz_subthread_start_many` takes: with no subthread limit, a project done in one go can start
/// this many.
const MAX_BATCH_TASKS: usize = 100;
const MAX_PROMPT_CHARS: usize = 120_000;
const MAX_TITLE_CHARS: usize = 512;
const DEFAULT_WAIT: Duration = Duration::from_secs(10 * 60);
const MAX_WAIT: Duration = Duration::from_secs(60 * 60);
/// How long reading a thread whose agent wasn't running waits for its history to load.
const LOAD_WAIT: Duration = Duration::from_secs(30);
const DEFAULT_LIST_LIMIT: u64 = 50;
const DEFAULT_READ_LIMIT: u64 = 50;
const DEFAULT_CHARS_PER_ITEM: u64 = 4_000;
const MAX_CHARS_PER_ITEM: u64 = 50_000;
pub(super) const MAX_LAST_MESSAGE_CHARS: usize = 8_000;
/// How much of the ended tasks' results a parent's notice carries, as in t3code; the rest are
/// left to `agentz_subthread_status`.
const MAX_NOTICE_RESULT_BYTES: usize = 16_000;
/// Said with every delegation, as t3code's tools say it: the parent hears of each end.
const END_TURN_NOTE: &str = "This thread is sent a message with each task's result once it \
     ends, sent into this turn if this agent takes messages mid-turn and otherwise queued until \
     it ends, so end the turn instead of polling, waiting or spawning watchers. Use agentz_subthread_status \
     only when the result is needed mid-turn.";
/// The longest `agentz_subthread_start` waits for its task in wait mode, as t3code's: a timeout ends the
/// wait, not the task.
const MAX_TASK_WAIT: Duration = Duration::from_millis(45_000);
/// What a `agentz_subthread_start` in wait mode goes on as once its task has started: a wait for that
/// task ([`Server::wait_for_task`]). Not a tool agents are offered.
const TASK_WAIT: &str = "agentz_subthread_start (wait)";
/// How long a call that only waits goes on once a message comes into its turn: the message
/// first has to reach the agent, or it'd be taken in only after the next step (t3code's
/// `SECRET_REQUEST_STEER_DELIVERY_WAIT_MS`).
const MESSAGE_DELIVERY: Duration = Duration::from_millis(500);
/// Said with a task's result while it still runs, when it was waited for.
const STILL_RUNNING_NOTE: &str = "The task is still running. Its end wakes this thread with a \
     message, so don't wait on it or poll it: go on with other work, and end the turn when none \
     is left.";
const MAX_TOOL_RESULTS_KEPT: usize = 1_000;
const DEFAULT_PATCH_CHARS: u64 = 50_000;
const MAX_PATCH_CHARS: u64 = 1_000_000;

/// A call waiting for a thread, retried after every change until it's done or its time is up.
pub(super) struct PendingToolCall {
    client: ClientId,
    id: u64,
    caller: Caller,
    name: String,
    arguments: Value,
    deadline: Instant,
}

/// The answers to mutations by `clientRequestId`, oldest dropped first.
#[derive(Default)]
pub(super) struct ToolResults {
    results: HashMap<String, KeptResult>,
    order: VecDeque<String>,
    /// The calls whose work goes on in the background, which a retry waits for.
    under_way: HashMap<String, repeated_calls::UnderWay>,
}

struct KeptResult {
    /// The message it sent, and to which thread, for a call that sends one ([`sent_message`]).
    sent: Option<(Value, Value)>,
    value: Value,
}

/// The thread or task a call sends a message to, and the message.
fn sent_message(name: &str, arguments: &Arguments) -> Option<(Value, Value)> {
    let target = match name {
        "agentz_thread_send" => "threadId",
        "agentz_subthread_send" => "threadId",
        _ => return None,
    };
    let argument = |name: &str| arguments.0.get(name).cloned().unwrap_or_default();
    Some((argument(target), argument("message")))
}

impl ToolResults {
    fn get(&self, key: &str) -> Option<&KeptResult> {
        self.results.get(key)
    }

    fn insert(&mut self, key: String, result: KeptResult) {
        if self.results.insert(key.clone(), result).is_none() {
            self.order.push_back(key);
            if self.order.len() > MAX_TOOL_RESULTS_KEPT
                && let Some(oldest) = self.order.pop_front()
            {
                self.results.remove(&oldest);
            }
        }
    }
}

/// The project a call may manage, and the thread making it unless it came from the CLI run
/// outside a thread, from another machine or from a connected app.
#[derive(Clone, Copy, Debug)]
struct Caller {
    /// `None` for a call relayed from another machine whose project isn't here, which reaches
    /// only what needs no project: terminals at the machine's folders, and adding a project.
    project_id: Option<ProjectId>,
    thread_id: Option<ThreadId>,
    /// Relayed from another machine ([`ToolCaller::Relayed`]), so it isn't relayed again.
    relayed: bool,
    /// The call named `project_id` with `project`, so a thread id must be in that project.
    named_project: bool,
    /// A thread's call through the CLI (`AGENTZ_THREAD_ID`), not its agent's MCP server: a
    /// script's, which agentZ may not see as a tool call of a turn.
    from_cli: bool,
    /// A connected app's call, which has no thread, reaches every project here and never
    /// another machine: it counts as `relayed` too.
    app: Option<AppCaller>,
}

impl Caller {
    fn project(self) -> Result<ProjectId, Failure> {
        self.project_id.ok_or_else(|| {
            if self.app.is_some() {
                return invalid(
                    "project is required: an id, name or path from agentz_project_list.",
                );
            }
            failure(
                "capability_denied",
                "The calling thread's project isn't on this machine. Add its repository here as \
                 a project in agentZ first.",
            )
        })
    }

    fn creator(self) -> ThreadCreator {
        match (self.thread_id, self.app) {
            (Some(thread_id), _) => ThreadCreator::Thread(thread_id),
            (None, Some(app)) => ThreadCreator::App(app.id),
            (None, None) => ThreadCreator::Command,
        }
    }

    /// An app that may only read, which isn't given what tool calls printed.
    fn only_reads(self) -> bool {
        self.app.is_some_and(|app| app.level < AppLevel::Full)
    }

    /// A chat, or a chat's call relayed from another machine ([`ToolCaller::RelayedChat`]).
    fn is_chat(self) -> bool {
        self.project_id == Some(ProjectId::CHATS)
    }
}

/// What a chat, its tasks and its subchats may call: reading every project's threads, diffs and
/// workspaces, and delegated tasks, terminals and commands in its own folder.
const CHAT_TOOLS: [&str; 24] = [
    "agentz_agent_capabilities",
    "agentz_usage_limits",
    "agentz_thread_list",
    "agentz_thread_read",
    "agentz_thread_diff",
    "agentz_workspace_list",
    "agentz_subthread_start",
    "agentz_subthread_start_many",
    "agentz_subthread_status",
    "agentz_subthread_cancel",
    "agentz_subthread_send",
    "agentz_terminal_list",
    "agentz_terminal_start",
    "agentz_terminal_send",
    "agentz_terminal_read",
    "agentz_terminal_wait",
    "agentz_command_run",
    "agentz_background_wait",
    "agentz_secret_request",
    "agentz_document_publish",
    "agentz_design_publish",
    "agentz_artifact_list",
    "agentz_artifact_read",
    "agentz_project_list",
];

/// What only the chat itself may call besides [`CHAT_TOOLS`], as only top-level threads and
/// chats change agentZ (`design/agent-control-everything`, topic 12): starting threads in the
/// project it names, and changing any project's threads, or its own title and place.
const CHAT_THREAD_TOOLS: [&str; 5] = [
    "agentz_thread_launch",
    "agentz_thread_launch_many",
    "agentz_thread_send",
    "agentz_thread_update",
    "agentz_thread_organize",
];

/// What a chat may call on other machines, which have no folder of its own. Only what reads:
/// a change to another machine takes the user's yes (the same topic), and these tools have no
/// card to ask with.
pub(super) const CHAT_RELAYED_TOOLS: [&str; 8] = [
    "agentz_agent_capabilities",
    "agentz_usage_limits",
    "agentz_thread_list",
    "agentz_thread_read",
    "agentz_thread_diff",
    "agentz_workspace_list",
    "agentz_artifact_list",
    "agentz_artifact_read",
];

/// A typed failure, with t3code's `OrchestratorMcpFailure` codes.
#[derive(Debug)]
pub(in crate::server) struct Failure {
    code: &'static str,
    message: String,
    /// The tool's input schema, with invalid-argument failures so the call can be fixed.
    schema: Option<Value>,
}

pub(super) fn failure(code: &'static str, message: impl Into<String>) -> Failure {
    Failure {
        code,
        message: message.into(),
        schema: None,
    }
}

pub(super) fn invalid(message: impl Into<String>) -> Failure {
    failure("invalid_request", message)
}

fn invalid_with_schema(message: impl Into<String>, schema: Value) -> Failure {
    Failure {
        code: "invalid_request",
        message: message.into(),
        schema: Some(schema),
    }
}

enum Step {
    Done(Value),
    /// Try again once something changes, for at most this long.
    Wait(Duration),
    /// Like [`Step::Wait`], trying this call in its place: a delegation in wait mode waits for
    /// the task it started, rather than starting another.
    WaitAs {
        timeout: Duration,
        name: &'static str,
        arguments: Value,
    },
    /// Answer with this work's result, done off the server's task.
    Background(BoxFuture<'static, Result<Value, Failure>>),
    /// Like [`Step::Background`], for work that ends with the call: `running` is dropped once
    /// the caller is gone, which `work` listens for.
    EndsWithCall {
        running: oneshot::Sender<()>,
        work: BoxFuture<'static, Result<Value, Failure>>,
    },
    /// Do this work off the server's task, then go on with its result on the server, as when
    /// a launched thread's worktree has to be made first.
    Then(BoxFuture<'static, Continuation>),
}

type Outcome = Result<Step, Failure>;
type Continuation = Box<dyn FnOnce(&mut Server) -> Outcome + Send>;

/// Who started a thread or sent a message, as tools' answers name them.
fn created_by(creator: Option<ThreadCreator>) -> &'static str {
    match creator {
        None => "user",
        Some(ThreadCreator::App(_)) => "app",
        Some(ThreadCreator::Thread(_) | ThreadCreator::Command | ThreadCreator::Server) => "agent",
    }
}

impl Server {
    /// The connected app that started a thread or sent a message, by name.
    fn creating_app(&self, creator: Option<ThreadCreator>) -> Option<&str> {
        match creator {
            Some(ThreadCreator::App(app)) => self.projects.connected_app(app),
            _ => None,
        }
    }

    /// Runs a tool and answers, now or once the thread it waits for is ready.
    pub(super) fn call_tool(
        &mut self,
        client: ClientId,
        id: u64,
        caller: ToolCaller,
        name: String,
        arguments: Value,
    ) {
        // Whether the caller holds the session's credential, before it resolves to its thread.
        let authenticated = matches!(&caller, ToolCaller::Session(_));
        let caller = match self.resolve_caller(&caller) {
            Ok(caller) => caller,
            Err(failure) => {
                self.send_changes();
                return self.send_tool_result(client, id, tool_result(Err(failure)));
            }
        };
        self.call_tool_as(client, id, caller, authenticated, name, arguments);
    }

    fn call_tool_as(
        &mut self,
        client: ClientId,
        id: u64,
        caller: Caller,
        authenticated: bool,
        name: String,
        arguments: Value,
    ) {
        if catalog::is_catalog_tool(&name) {
            return self.call_catalog(client, id, caller, authenticated, &name, &arguments);
        }
        let outcome = self.run_tool(caller, &name, &arguments, false);
        self.settle_tool_call(client, id, caller, name, arguments, outcome);
    }

    /// Answers a call with its outcome, or has it wait, retry or go on in the background.
    fn settle_tool_call(
        &mut self,
        client: ClientId,
        id: u64,
        caller: Caller,
        name: String,
        arguments: Value,
        outcome: Outcome,
    ) {
        let result = match outcome {
            Ok(Step::Wait(timeout)) => {
                self.wait_to_retry(client, id, caller, name, arguments, timeout);
                None
            }
            Ok(Step::WaitAs {
                timeout,
                name,
                arguments,
            }) => {
                self.wait_to_retry(client, id, caller, name.to_string(), arguments, timeout);
                None
            }
            Ok(Step::Done(value)) => Some(tool_result(Ok(value))),
            Ok(Step::Background(work)) => {
                self.answer_in_background(client, id, work);
                None
            }
            Ok(Step::EndsWithCall { running, work }) => {
                self.answer_while_called(client, id, running, work);
                None
            }
            Ok(Step::Then(work)) => {
                self.continue_in_background(client, id, caller, name, arguments, work);
                None
            }
            Err(failure) => Some(tool_result(Err(failure))),
        };
        self.send_changes();
        if let Some(result) = result {
            self.send_tool_result(client, id, result);
        }
    }

    fn wait_to_retry(
        &mut self,
        client: ClientId,
        id: u64,
        caller: Caller,
        name: String,
        arguments: Value,
        timeout: Duration,
    ) {
        let deadline = Instant::now() + timeout;
        self.pending_tool_calls.push(PendingToolCall {
            client,
            id,
            caller,
            name,
            arguments,
            deadline,
        });
        self.wake_at(deadline);
    }

    fn send_tool_result(&self, client: ClientId, id: u64, result: ToolResult) {
        self.send(
            client,
            ServerMessage::Response {
                id,
                result: Ok(agentz_protocol::Response::ToolResult(result)),
            },
        );
    }

    fn continue_in_background(
        &self,
        client: ClientId,
        id: u64,
        caller: Caller,
        name: String,
        arguments: Value,
        work: BoxFuture<'static, Continuation>,
    ) {
        self.spawn_then(work, move |server, then| {
            let outcome = then(server);
            server.settle_tool_call(client, id, caller, name, arguments, outcome);
        });
    }

    /// Retries the waiting calls, and returns the answers of those that are done.
    pub(super) fn answer_waiting_tool_calls(&mut self) -> Vec<(ClientId, u64, ToolResult)> {
        let now = Instant::now();
        let mut answers = Vec::new();
        for mut call in std::mem::take(&mut self.pending_tool_calls) {
            if !self.clients.contains_key(&call.client) {
                self.drop_waiting_call(&call);
                continue;
            }
            if call.deadline > now + MESSAGE_DELIVERY && self.gives_way_to_a_message(&call) {
                call.deadline = now + MESSAGE_DELIVERY;
                self.wake_at(call.deadline);
            }
            let timed_out = now >= call.deadline;
            let outcome = self.run_tool(call.caller, &call.name, &call.arguments, timed_out);
            match outcome {
                Ok(Step::Wait(_)) if !timed_out => self.pending_tool_calls.push(call),
                Ok(Step::WaitAs {
                    name, arguments, ..
                }) if !timed_out => self.pending_tool_calls.push(PendingToolCall {
                    name: name.to_string(),
                    arguments,
                    ..call
                }),
                Ok(Step::Wait(_) | Step::WaitAs { .. }) => answers.push((
                    call.client,
                    call.id,
                    tool_result(Err(failure("orchestration_error", "timed out"))),
                )),
                Ok(Step::Done(value)) => {
                    answers.push((call.client, call.id, tool_result(Ok(value))))
                }
                Ok(Step::Background(work)) => self.answer_in_background(call.client, call.id, work),
                Ok(Step::EndsWithCall { running, work }) => {
                    self.answer_while_called(call.client, call.id, running, work)
                }
                Ok(Step::Then(work)) => self.continue_in_background(
                    call.client,
                    call.id,
                    call.caller,
                    call.name,
                    call.arguments,
                    work,
                ),
                Err(failure) => answers.push((call.client, call.id, tool_result(Err(failure)))),
            }
        }
        answers
    }

    /// Whether a waiting call ends for a message sent into its turn, which the agent takes in
    /// only once the call returns: up to an hour later for one that waits for a thread or a
    /// terminal. Such a wait then ends as at its time limit, and the agent, having read the
    /// message, can wait again. A message ends only so many waits
    /// ([`agent_thread::AgentThread::message_ends_wait`]), so this is asked once for a call. A
    /// script's call isn't the turn's, a card the user has to answer stays for them, and a
    /// relayed call's turn is another machine's to know.
    fn gives_way_to_a_message(&mut self, call: &PendingToolCall) -> bool {
        matches!(
            call.name.as_str(),
            "agentz_thread_wait" | "agentz_terminal_wait" | TASK_WAIT
        ) && !call.caller.from_cli
            && call.caller.thread_id.is_some_and(|thread_id| {
                self.queues.is_steering(thread_id)
                    || self
                        .threads
                        .get_mut(&thread_id)
                        .is_some_and(|thread| thread.message_ends_wait())
            })
    }

    pub(super) fn wake_at(&self, deadline: Instant) {
        let inputs = self.inputs.clone();
        self.runtime.spawn(async move {
            tokio::time::sleep_until(tokio::time::Instant::from_std(deadline)).await;
            inputs.unbounded_send(Input::ToolDeadline).ok();
        });
    }

    fn resolve_caller(&self, caller: &ToolCaller) -> Result<Caller, Failure> {
        let thread_id = match caller {
            ToolCaller::Session(token) => *self.tool_sessions.get(token).ok_or_else(|| {
                failure(
                    "capability_denied",
                    "This agent's agentZ credential is no longer valid.",
                )
            })?,
            ToolCaller::Thread(thread_id) => *thread_id,
            ToolCaller::RelayedChat => {
                return Ok(Caller {
                    project_id: Some(ProjectId::CHATS),
                    thread_id: None,
                    relayed: true,
                    named_project: false,
                    from_cli: false,
                    app: None,
                });
            }
            ToolCaller::Relayed(None) => {
                return Ok(Caller {
                    project_id: None,
                    thread_id: None,
                    relayed: true,
                    named_project: false,
                    from_cli: false,
                    app: None,
                });
            }
            ToolCaller::Directory(path) | ToolCaller::Relayed(Some(path)) => {
                let path = dunce::canonicalize(path).unwrap_or_else(|_| path.clone());
                // A project's worktrees and pastures count as part of it.
                let (project_id, _) = self
                    .projects
                    .projects()
                    .iter()
                    .flat_map(|project| {
                        std::iter::once(&project.path)
                            .chain(project.workspaces.iter().map(|workspace| &workspace.path))
                            .map(move |folder| (project.id, folder))
                    })
                    .filter(|(_, folder)| {
                        path.starts_with(folder)
                            || dunce::canonicalize(folder)
                                .is_ok_and(|folder| path.starts_with(folder))
                    })
                    .max_by_key(|(_, folder)| folder.components().count())
                    .ok_or_else(|| {
                        failure(
                            "capability_denied",
                            format!("{} isn't inside an agentZ project.", path.display()),
                        )
                    })?;
                return Ok(Caller {
                    project_id: Some(project_id),
                    thread_id: None,
                    relayed: matches!(caller, ToolCaller::Relayed(_)),
                    named_project: false,
                    from_cli: false,
                    app: None,
                });
            }
        };
        let thread = self.projects.thread(thread_id).ok_or_else(|| {
            failure(
                "thread_not_found",
                format!("Thread {} doesn't exist.", thread_id.0),
            )
        })?;
        Ok(Caller {
            project_id: Some(thread.project_id),
            thread_id: Some(thread_id),
            relayed: false,
            named_project: false,
            from_cli: matches!(caller, ToolCaller::Thread(_)),
            app: None,
        })
    }

    fn run_tool(
        &mut self,
        caller: Caller,
        name: &str,
        arguments: &Value,
        timed_out: bool,
    ) -> Outcome {
        let empty = Map::new();
        let arguments = Arguments(match arguments {
            Value::Object(arguments) => arguments,
            Value::Null => &empty,
            _ => return Err(invalid("The arguments must be an object.")),
        });
        if caller.is_chat()
            && !self.chat_may_call(caller, name)
            && name != TASK_WAIT
            && name != secret_requests::SECRET_WAIT
        {
            let refusal = if CHAT_THREAD_TOOLS.contains(&name) && !caller.relayed {
                format!(
                    "Only the chat itself starts or changes threads, not its tasks or subchats; \
                     tell the parent chat what's needed. {name} isn't open to this thread."
                )
            } else {
                format!(
                    "A chat reads the threads, diffs and workspaces of every project, starts, \
                     messages, renames and organizes projects' threads on its own machine, and \
                     runs delegated tasks, terminals and commands in its own folder; {name} \
                     isn't open to it."
                )
            };
            return Err(failure("capability_denied", refusal));
        }
        let caller = self.scoped_to_project(caller, name, &arguments)?;
        if !caller.relayed
            && let Some(outcome) = self.relay_if_elsewhere(caller, name, &arguments)
        {
            return outcome;
        }
        let keyed = KeyedCall::new(caller, name, &arguments)?;
        if let Some(call) = &keyed
            && let Some(answer) = self.earlier_answer(call, timed_out)
        {
            return answer;
        }
        let step = match name {
            "agentz_agent_capabilities" => self.capabilities(caller).map(|step| match step {
                Step::Done(mut capabilities) => {
                    self.add_machines(caller, &mut capabilities);
                    Step::Done(capabilities)
                }
                step => step,
            }),
            "agentz_usage_limits" => self.usage(&arguments),
            "agentz_thread_list" => match self.thread_list(caller, &arguments)? {
                Step::Done(local) => Ok(self.list_everywhere(caller, &arguments, local)),
                step => Ok(step),
            },
            "agentz_thread_read" => self.thread_read(caller, &arguments, timed_out),
            "agentz_thread_launch" => {
                let mut spec = self.launch_spec(caller, &arguments, "prompt")?;
                let placement = std::mem::take(&mut spec.placement);
                let asked = asked_workspace(&arguments);
                self.with_folders(caller, vec![placement], move |server, folders| {
                    let folder = folders.into_iter().next().unwrap_or(Folder::Default);
                    Ok(Step::Done(server.launch_noting_workspace(
                        caller,
                        spec,
                        folder,
                        asked.as_ref(),
                    )))
                })
            }
            "agentz_thread_launch_many" => self.create_threads(caller, &arguments),
            "agentz_thread_send" => self.thread_send(caller, &arguments),
            "agentz_thread_wait" => self.thread_wait(caller, &arguments, timed_out),
            "agentz_thread_interrupt" => self.thread_interrupt(caller, &arguments),
            "agentz_thread_update" => self.thread_update(caller, &arguments),
            "agentz_thread_organize" => self.thread_organize(caller, &arguments),
            "agentz_subthread_start" => self.delegate_task(caller, &arguments),
            "agentz_subthread_start_many" => self.delegate_tasks(caller, &arguments),
            "agentz_subthread_send" => self.task_send(caller, &arguments),
            "agentz_subthread_status" => {
                let task = self.task(caller, arguments.thread_id("threadId")?)?;
                Ok(Step::Done(self.task_result(task, true)))
            }
            "agentz_subthread_cancel" => self.task_cancel(caller, &arguments),
            "agentz_thread_questions" => self.pending_request(caller, &arguments),
            TASK_WAIT => {
                let task = self.task(caller, arguments.thread_id("threadId")?)?;
                self.wait_for_task(task, timed_out)
            }
            "agentz_thread_diff" => self.thread_diff_tool(caller, &arguments),
            "agentz_workspace_status" => self.workspace_status(caller),
            "agentz_workspace_list" => self.workspace_list(caller, &arguments),
            "agentz_workspace_handoff" => self.workspace_handoff(caller, &arguments),
            "agentz_workspace_sync" => self.workspace_sync(caller, &arguments),
            "agentz_workspace_bring_back" => self.workspace_bring_back(caller, &arguments),
            "agentz_terminal_list" => self.terminal_list(caller),
            "agentz_terminal_start" => self.terminal_start(caller, &arguments),
            "agentz_terminal_send" => self.terminal_send(caller, &arguments),
            "agentz_terminal_read" => self.terminal_read(caller, &arguments),
            "agentz_terminal_wait" => self.terminal_wait(caller, &arguments, timed_out),
            "agentz_command_run" => self.command_run(caller, &arguments),
            "agentz_background_wait" => self.background_wait(caller, &arguments),
            "agentz_secret_request" => self.request_secret(caller, &arguments),
            secret_requests::SECRET_WAIT => self.wait_for_secret(&arguments, timed_out),
            "agentz_project_add" => self.project_add(&arguments),
            "agentz_project_list" => self.project_list(caller),
            "agentz_document_publish" => self.document_publish(caller, &arguments),
            "agentz_design_publish" => self.design_publish(caller, &arguments),
            "agentz_artifact_list" => self.artifact_list(caller, &arguments),
            "agentz_artifact_read" => self.artifact_read(caller, &arguments),
            _ => Err(invalid(format!("There is no tool named {name}."))),
        }?;
        Ok(match keyed {
            Some(call) => self.keep_answer(call, step),
            None => step,
        })
    }

    /// Whether a chat's call may use the tool. Its tool list has only these
    /// ([`Self::tool_definitions`]).
    fn chat_may_call(&self, caller: Caller, name: &str) -> bool {
        if caller.relayed {
            return CHAT_RELAYED_TOOLS.contains(&name);
        }
        CHAT_TOOLS.contains(&name)
            || (CHAT_THREAD_TOOLS.contains(&name)
                && caller
                    .thread_id
                    .and_then(|thread_id| self.projects.thread(thread_id))
                    .is_some_and(|chat| chat.task.is_none() && !chat.is_subchat()))
    }

    /// The project a chat's call names with `project`, which `required` calls must.
    fn chat_project(
        &self,
        arguments: &Arguments,
        required: bool,
    ) -> Result<Option<ProjectId>, Failure> {
        match self.project_argument(arguments)? {
            None if required => Err(invalid(
                "project is required in a chat, which belongs to no project.",
            )),
            project_id => Ok(project_id),
        }
    }

    /// Whether the thread is the chat's that makes the call: itself, its tasks, and the
    /// terminals it opened. The threads it launched are their projects', drawers included.
    fn chat_owns(&self, caller: Caller, thread: &Thread) -> bool {
        let Some(chat) = caller.thread_id else {
            return false;
        };
        thread.id == chat
            || thread.parent() == Some(chat)
            || (thread.terminal.is_some() && thread.created_by == Some(ThreadCreator::Thread(chat)))
    }

    /// A thread the caller may manage: a thread id alone reaches its thread in any project,
    /// unless the call named the project or came from another machine for one. A chat reaches
    /// any project's, itself and its own tasks.
    /// The copy left of one that moved to another machine is answered with where it goes on.
    fn target(&self, caller: Caller, thread_id: Option<ThreadId>) -> Result<ThreadId, Failure> {
        let any_project = !caller.named_project && (!caller.relayed || caller.app.is_some());
        let thread_id = self.thread_in_reach(caller, thread_id, any_project)?;
        if let Some((machine, there)) = self
            .projects
            .thread(thread_id)
            .and_then(|thread| thread.moved_to())
        {
            return Err(failure(
                "thread_moved",
                format!(
                    "This thread goes on on {} as thread {}; name that machine.",
                    machine.label, there.0
                ),
            ));
        }
        Ok(thread_id)
    }

    /// [`Self::target`], for a call that changes the thread: not while it's on its way to
    /// another machine.
    fn target_to_change(
        &self,
        caller: Caller,
        thread_id: Option<ThreadId>,
    ) -> Result<ThreadId, Failure> {
        let thread_id = self.target(caller, thread_id)?;
        match self.shut_by_move(thread_id) {
            Some(reason) => Err(failure(
                "thread_moving",
                format!("{reason} Try again in a minute."),
            )),
            None => Ok(thread_id),
        }
    }

    /// A thread of the caller's own project, for the tools that reach no further: a thread's
    /// terminals. An app has no project, and reaches those of every one.
    fn project_target(
        &self,
        caller: Caller,
        thread_id: Option<ThreadId>,
    ) -> Result<ThreadId, Failure> {
        self.thread_in_reach(caller, thread_id, caller.app.is_some())
    }

    fn thread_in_reach(
        &self,
        caller: Caller,
        thread_id: Option<ThreadId>,
        any_project: bool,
    ) -> Result<ThreadId, Failure> {
        if caller.is_chat() {
            let thread_id = thread_id.ok_or_else(|| invalid("threadId is required."))?;
            return match self.projects.thread(thread_id) {
                Some(thread)
                    if self.projects.project(thread.project_id).is_some()
                        || self.chat_owns(caller, thread) =>
                {
                    Ok(thread_id)
                }
                _ => Err(failure(
                    "thread_not_found",
                    format!("There is no thread {} in any project.", thread_id.0),
                )),
            };
        }
        let project_id = match caller.app {
            Some(_) => caller.project_id,
            None => Some(caller.project()?),
        };
        let thread_id = thread_id.ok_or_else(|| invalid("threadId is required."))?;
        // Threads out of reach are reported as missing, so they can't be probed for. Chats and
        // threads in no project stay out of reach, but for the terminals (`tools/terminals.rs`).
        match self.projects.thread(thread_id) {
            Some(thread) if Some(thread.project_id) == project_id => Ok(thread_id),
            Some(thread) if any_project && self.projects.project(thread.project_id).is_some() => {
                Ok(thread_id)
            }
            _ if any_project => Err(failure(
                "thread_not_found",
                format!("There is no thread {} in any project.", thread_id.0),
            )),
            _ => Err(failure(
                "thread_not_found",
                format!("There is no thread {} in this project.", thread_id.0),
            )),
        }
    }

    /// Starts the thread's agent if it isn't running.
    fn start(&mut self, thread_id: ThreadId) -> Result<(), Failure> {
        if self.threads.contains_key(&thread_id) {
            return Ok(());
        }
        self.update_thread(ConnectionId::Thread(thread_id), |_| {})
            .map_err(|error| failure("orchestration_error", format!("{error:#}")))
    }

    pub(super) fn thread_status(&self, thread_id: ThreadId) -> &'static str {
        let Some(thread) = self.threads.get(&thread_id) else {
            return "idle";
        };
        let has_follow_ups =
            self.follow_ups.contains_key(&thread_id) || self.has_queued_messages(thread_id);
        match thread.status() {
            ConnectionStatus::Failed(_) => "failed",
            ConnectionStatus::AuthRequired => "needs_login",
            _ if thread.is_pending_approval() => "waiting_for_approval",
            _ if thread.is_awaiting_input() => "waiting_for_input",
            // Waiting on background work it goes on with (v2) is part of the work.
            _ if thread.is_working() || thread.is_waiting() => "running",
            _ if has_follow_ups => "queued",
            ConnectionStatus::Connecting => "starting",
            _ => "idle",
        }
    }

    /// Whether the thread has a turn running or background work its agent waits on, or
    /// messages from agents waiting to start one.
    pub(super) fn is_busy(&self, thread_id: ThreadId) -> bool {
        matches!(
            self.thread_status(thread_id),
            "running" | "waiting_for_approval" | "waiting_for_input" | "queued"
        )
    }

    /// Whether the thread is busy with more than a card for the user, which stays open past its
    /// turn (a secret's, a setup's).
    pub(super) fn has_work(&self, thread_id: ThreadId) -> bool {
        self.is_busy(thread_id)
            && self.threads.get(&thread_id).is_none_or(|thread| {
                thread.is_working()
                    || thread.is_waiting()
                    || !(thread.is_awaiting_input() || thread.has_open_approval_card())
            })
    }

    fn thread_summary(&self, caller: Caller, thread: &projects::Thread) -> Value {
        let mut summary = self.project_thread_summary(caller, thread);
        // Named when it isn't the caller's: a chat's list spans projects, and a thread id
        // reaches any project's thread.
        if caller.project_id != Some(thread.project_id)
            && let Some(project) = self.projects.project(thread.project_id)
        {
            summary["projectId"] = json!(project.id.0);
            summary["projectName"] = json!(project.name().to_string());
        }
        summary
    }

    fn project_thread_summary(&self, caller: Caller, thread: &projects::Thread) -> Value {
        let mut summary = json!({
            "threadId": thread.id.0,
            "title": thread.title,
            "status": self.thread_status(thread.id),
            "agentId": thread.agent_id,
            "agentName": thread
                .agent_id
                .as_ref()
                .map(|id| self.agent_name(&AgentId::new(id.clone())).to_string()),
            "model": thread.model,
            "pinned": thread.is_pinned(),
            "createdBy": created_by(thread.created_by),
            "createdByApp": self.creating_app(thread.created_by),
            "createdByThreadId": match thread.created_by {
                Some(ThreadCreator::Thread(thread_id)) => Some(thread_id.0),
                _ => None,
            },
            "parentThreadId": thread.parent().map(|parent| parent.0),
            "isCaller": caller.thread_id == Some(thread.id),
            "lastActivityAt": thread.last_activity_at.map(timestamp),
            "completedAt": thread.completed_at.map(timestamp),
        });
        self.describe_kind(thread, &mut summary);
        summary
    }
}

struct Arguments<'a>(&'a Map<String, Value>);

impl Arguments<'_> {
    /// A trimmed, non-empty string of at most `max_chars`.
    fn string(&self, key: &str, max_chars: usize) -> Result<Option<&str>, Failure> {
        match self.0.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(text)) => {
                let text = text.trim();
                if text.is_empty() {
                    return Err(invalid(format!("{key} can't be empty.")));
                }
                if text.chars().count() > max_chars {
                    return Err(invalid(format!(
                        "{key} is over {max_chars} characters long."
                    )));
                }
                Ok(Some(text))
            }
            Some(_) => Err(invalid(format!("{key} must be a string."))),
        }
    }

    fn bool(&self, key: &str) -> Result<Option<bool>, Failure> {
        match self.0.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::Bool(value)) => Ok(Some(*value)),
            Some(_) => Err(invalid(format!("{key} must be true or false."))),
        }
    }

    fn number(&self, key: &str) -> Result<Option<u64>, Failure> {
        match self.0.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(value) => value
                .as_u64()
                .or_else(|| value.as_f64().filter(|n| *n >= 0.0).map(|n| n as u64))
                .map(Some)
                .ok_or_else(|| invalid(format!("{key} must be a non-negative number."))),
        }
    }

    /// Thread ids are numbers, but agents often quote them.
    fn thread_id(&self, key: &str) -> Result<Option<ThreadId>, Failure> {
        match self.0.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::Number(number)) => number
                .as_u64()
                .map(|id| Some(ThreadId(id)))
                .ok_or_else(|| invalid(format!("{key} must be a thread id."))),
            Some(Value::String(text)) => text
                .trim()
                .parse()
                .map(|id| Some(ThreadId(id)))
                .map_err(|_| invalid(format!("{key} must be a thread id."))),
            Some(_) => Err(invalid(format!("{key} must be a thread id."))),
        }
    }

    fn array(&self, key: &str) -> Result<Option<&Vec<Value>>, Failure> {
        match self.0.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::Array(values)) => Ok(Some(values)),
            Some(_) => Err(invalid(format!("{key} must be an array."))),
        }
    }
}

pub(super) fn tool_result(result: Result<Value, Failure>) -> ToolResult {
    match result {
        Ok(value) => ToolResult {
            value,
            is_error: false,
        },
        Err(failure) => {
            let mut value = json!({"code": failure.code, "message": failure.message});
            if let Some(schema) = failure.schema {
                value["inputSchema"] = schema;
            }
            ToolResult {
                value,
                is_error: true,
            }
        }
    }
}

/// How agent control names an account: its id.
fn account_key(account: Option<AccountId>) -> String {
    account.map(|id| id.to_string()).unwrap_or_default()
}

/// The models a thread with these settings can pick, as `agentz_agent_capabilities` lists them:
/// those the user shows in the pickers. Devin's `fusion-` pairings are folded into
/// `fusion.leads`/`sidekicks` instead, and every name loses its effort words.
fn advertised_models(
    settings: &AgentSettings,
    preferences: &ModelPreferences,
    grammar: ModelGrammar,
) -> Vec<Value> {
    model_choices(&settings.known_config_options)
        .map(|(_, choices, _)| {
            choices
                .into_iter()
                .filter(|(id, _)| preferences.is_shown(id))
                .filter(|(id, _)| {
                    grammar != ModelGrammar::Devin
                        || !matches!(
                            agentz_protocol::models::devin::parse(id),
                            agentz_protocol::models::devin::DevinModel::Fusion { .. }
                        )
                })
                .map(|(id, name)| {
                    let name = match grammar {
                        ModelGrammar::Devin => agentz_protocol::models::devin::display_name(&name),
                        ModelGrammar::Plain => name,
                    };
                    json!({"id": id, "name": name})
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The reasoning efforts a thread with these settings can pick: its thought-level choices.
fn advertised_efforts(settings: &AgentSettings) -> Vec<Value> {
    select_choices(
        &settings.known_config_options,
        acp::SessionConfigOptionCategory::ThoughtLevel,
    )
    .map(|(_, choices, _)| {
        choices
            .into_iter()
            .map(|(id, name)| json!({"id": id, "name": name}))
            .collect()
    })
    .unwrap_or_default()
}

fn advertised_modes(settings: &AgentSettings) -> Vec<Value> {
    settings
        .known_modes
        .as_ref()
        .map(|modes| {
            modes
                .available_modes
                .iter()
                .map(|mode| json!({"id": mode.id.0.as_ref(), "name": mode.name}))
                .collect()
        })
        .unwrap_or_default()
}

/// The model selector among the options: its id, its choices (value id and name), and the
/// current value.
pub(super) fn model_choices(
    options: &[acp::SessionConfigOption],
) -> Option<(acp::SessionConfigId, Vec<(String, String)>, String)> {
    select_choices(options, acp::SessionConfigOptionCategory::Model)
}

fn text_item(position: usize, kind: &str, text: &str, max_chars: usize) -> Value {
    let (text, truncated) = truncate(text, max_chars);
    json!({
        "position": position,
        "type": kind,
        "text": text,
        "textTruncated": truncated,
    })
}

pub(super) fn truncate(text: &str, max_chars: usize) -> (String, bool) {
    match text.char_indices().nth(max_chars) {
        Some((end, _)) => (text[..end].to_string(), true),
        None => (text.to_string(), false),
    }
}

/// The agent's answer to the last user message.
pub(super) fn last_agent_message(entries: &[Entry]) -> Option<&str> {
    entries
        .iter()
        .rev()
        .take_while(|entry| !matches!(entry, Entry::UserMessage(_)))
        .find_map(|entry| match entry {
            Entry::AgentMessage(text) => Some(text.as_str()),
            _ => None,
        })
}

fn plan_status(status: &acp::PlanEntryStatus) -> &'static str {
    match status {
        acp::PlanEntryStatus::Completed => "x",
        acp::PlanEntryStatus::InProgress => "~",
        _ => " ",
    }
}

fn timestamp(time: SystemTime) -> String {
    chrono::DateTime::<chrono::Utc>::from(time).to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

impl Server {
    /// The tools for `tools/list`, the design tool's description ending with the caller's
    /// project's design defaults. A Claude caller is given the catalog's actions as ordinary
    /// tools too; every other agent finds them through `agentz_tool_search`. Tools the caller
    /// would always be refused ([`Self::run_tool`], [`Self::delegating_parent`],
    /// [`Self::catalog_caller`], a chat's [`Self::chat_may_call`]) are left out: most agents
    /// carry the definitions in every request.
    pub(super) fn tool_definitions(&self, caller: Option<ToolCaller>) -> Value {
        let caller = caller.and_then(|caller| self.resolve_caller(&caller).ok());
        let project_id = caller.and_then(|caller| caller.project_id);
        let mut tools = definitions(
            &self.artifacts.design_defaults(project_id),
            self.native_subagents,
        );
        let Some(list) = tools.as_array_mut() else {
            return tools;
        };
        let thread = caller
            .and_then(|caller| caller.thread_id)
            .and_then(|thread_id| self.projects.thread(thread_id));
        let task = thread.and_then(|thread| thread.task.as_ref());
        let delegates = task.is_none_or(delegation::may_delegate);
        list.retain(|tool| {
            let name = tool["name"].as_str().unwrap_or_default();
            delegates
                || !matches!(
                    name,
                    "agentz_subthread_start" | "agentz_subthread_start_many"
                )
        });
        if thread.is_some_and(|thread| thread.agent_id.as_deref() == Some("claude-acp")) {
            let changes_agentz =
                thread.is_some_and(|thread| thread.task.is_none() && !thread.is_subchat());
            list.extend(catalog::catalog_definitions(changes_agentz));
        }
        if let Some(chat) = caller.filter(|caller| caller.is_chat())
            && let Some(list) = tools.as_array_mut()
        {
            list.retain_mut(|tool| {
                let Some(name) = tool["name"].as_str().map(String::from) else {
                    return false;
                };
                if CHAT_THREAD_TOOLS.contains(&name.as_str()) {
                    project_tools::declare_for_chat(&name, &mut tool["inputSchema"]);
                }
                catalog::is_catalog_tool(&name) || self.chat_may_call(chat, &name)
            });
        }
        tools
    }
}
