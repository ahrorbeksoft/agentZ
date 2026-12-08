//! The agent-control tools, after t3code's orchestrator MCP server: agents list, read, start,
//! message, wait for, interrupt, rename and archive the threads of their own project, read
//! their changes, and delegate tasks to subthreads. The MCP bridge and the CLI both call them with
//! [`Request::CallTool`](agentz_protocol::Request).
//!
//! A delegated task runs in a subthread that gets only the task as its prompt. It ends once
//! its agent is idle and its own tasks have ended and been announced to it; the result is the
//! agent's last message, or the error. The parent hears of the end in a message sent to it once
//! it's idle, with the results, or through `task_status`; it never waits in a tool call, so it
//! ends its turn instead. Both the outcome and whether the parent has it are saved, so a
//! restart loses neither. A thread runs at most [`Server::subthread_limit`] tasks at once; the
//! rest wait their turn ([`Task::queued`]).
//!
//! The policy is t3code's: a caller only reaches threads in its own project, can't message,
//! wait for or interrupt itself, and can't delete threads or answer permission requests, which
//! stay with the user. Mutations take an optional `clientRequestId`, so a retry returns the
//! first answer instead of doing the work again.

mod artifact_tools;
mod background_wait;
mod commands;
mod project_tools;
mod relay;
mod terminals;
mod workspaces;

use relay::RemoteDelegation;
pub(super) use relay::{REMOTE_TASK_POLL_INTERVAL, Relays};

use std::collections::VecDeque;
use std::time::{Duration, Instant, SystemTime};

use agent_client_protocol::v1::schema as acp;
use agent_thread::QueuedMessage;
use agentz_protocol::agents::{AgentId, AgentSettings, InstallState};
use agentz_protocol::artifacts::DesignDefaults;
use agentz_protocol::diff::{DiffScope, DiffStatus, FileChange};
use agentz_protocol::models::ModelPreferences;
use agentz_protocol::subthread_roles::TaskRole;
use agentz_protocol::thread::{ConnectionStatus, Entry};
use agentz_protocol::{ConnectionId, PromptPart, ServerMessage, ToolCaller, ToolResult};
use collections::HashMap;
use futures::FutureExt as _;
use futures::future::BoxFuture;
use projects::{
    AccountId, ProjectId, ProjectStore, QueuedStart, RemoteThread, Task, TaskChanges, TaskEnd,
    TaskOutcome, Thread, ThreadCreator, ThreadId,
};
use serde_json::{Map, Value, json};
use util::ResultExt as _;

use super::subthread_roles::RoleUnavailable;
use super::{ClientId, FollowUp, Input, Server};
use workspaces::{Folder, Placement, workspace_strategy};

const MAX_BATCH_THREADS: usize = 20;
/// Tasks `delegate_tasks` starts at once: a project done in one go takes hundreds, which a
/// thread runs a few at a time.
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
/// left to `task_status`.
const MAX_NOTICE_RESULT_BYTES: usize = 16_000;
/// Said with every delegation, as t3code's tools say it: the parent hears of each end.
const END_TURN_NOTE: &str = "This thread is sent a message with each task's result once it \
     ends, sent into this turn if this agent takes messages mid-turn and otherwise queued until \
     it ends, so end the turn instead of polling, waiting or spawning watchers. Use task_status \
     only when the result is needed mid-turn.";
/// The longest `delegate_task` waits for its task in wait mode, as t3code's: a timeout ends the
/// wait, not the task.
const MAX_TASK_WAIT: Duration = Duration::from_millis(45_000);
/// What a `delegate_task` in wait mode goes on as once its task has started: a wait for that
/// task ([`Server::wait_for_task`]). Not a tool agents are offered.
const TASK_WAIT: &str = "delegate_task (wait)";
/// Said with a task's result while it still runs, when it was waited for.
const STILL_RUNNING_NOTE: &str = "The task is still running. Its end wakes this thread with a      message, so don't wait on it or poll it: go on with other work, and end the turn when none      is left.";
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
    results: HashMap<String, Value>,
    order: VecDeque<String>,
}

impl ToolResults {
    fn get(&self, key: &str) -> Option<&Value> {
        self.results.get(key)
    }

    fn insert(&mut self, key: String, value: Value) {
        if self.results.insert(key.clone(), value).is_none() {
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
/// outside a thread or from another machine.
#[derive(Clone, Copy, Debug)]
struct Caller {
    /// `None` for a call relayed from another machine whose project isn't here, which reaches
    /// only what needs no project: the Workspaces view's terminals, and adding a project.
    project_id: Option<ProjectId>,
    thread_id: Option<ThreadId>,
    /// Relayed from another machine ([`ToolCaller::Relayed`]), so it isn't relayed again.
    relayed: bool,
}

impl Caller {
    fn project(self) -> Result<ProjectId, Failure> {
        self.project_id.ok_or_else(|| {
            failure(
                "capability_denied",
                "The calling thread's project isn't on this machine. Add its repository here as \
                 a project in agentZ first.",
            )
        })
    }

    fn creator(self) -> ThreadCreator {
        match self.thread_id {
            Some(thread_id) => ThreadCreator::Thread(thread_id),
            None => ThreadCreator::Command,
        }
    }

    /// A chat, or a chat's call relayed from another machine ([`ToolCaller::RelayedChat`]).
    fn is_chat(self) -> bool {
        self.project_id == Some(ProjectId::CHATS)
    }
}

/// What a chat may call: reading every project's threads, diffs and workspaces, and delegated
/// tasks, terminals and commands in its own folder. Nothing that starts or changes a thread.
const CHAT_TOOLS: [&str; 21] = [
    "orchestrator_capabilities",
    "agentz_thread_list",
    "agentz_thread_read",
    "agentz_thread_diff",
    "agentz_workspace_list",
    "delegate_task",
    "delegate_tasks",
    "task_status",
    "task_cancel",
    "task_send",
    "agentz_terminal_list",
    "agentz_terminal_start",
    "agentz_terminal_send",
    "agentz_terminal_read",
    "agentz_terminal_wait",
    "agentz_command_run",
    "agentz_background_wait",
    "agentz_document_publish",
    "agentz_design_publish",
    "agentz_artifact_list",
    "agentz_artifact_read",
];

/// What a chat may call on other machines, which have no folder of its own.
pub(super) const CHAT_RELAYED_TOOLS: [&str; 7] = [
    "orchestrator_capabilities",
    "agentz_thread_list",
    "agentz_thread_read",
    "agentz_thread_diff",
    "agentz_workspace_list",
    "agentz_artifact_list",
    "agentz_artifact_read",
];

/// A typed failure, with t3code's `OrchestratorMcpFailure` codes.
#[derive(Debug)]
struct Failure {
    code: &'static str,
    message: String,
}

fn failure(code: &'static str, message: impl Into<String>) -> Failure {
    Failure {
        code,
        message: message.into(),
    }
}

fn invalid(message: impl Into<String>) -> Failure {
    failure("invalid_request", message)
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
    /// Do this work off the server's task, then go on with its result on the server, as when
    /// a launched thread's worktree has to be made first.
    Then(BoxFuture<'static, Continuation>),
}

type Outcome = Result<Step, Failure>;
type Continuation = Box<dyn FnOnce(&mut Server) -> Outcome + Send>;

impl Server {
    /// Runs a tool and answers, now or once the thread it waits for is ready.
    pub(super) fn call_tool(
        &mut self,
        client: ClientId,
        id: u64,
        caller: ToolCaller,
        name: String,
        arguments: Value,
    ) {
        let caller = match self.resolve_caller(&caller) {
            Ok(caller) => caller,
            Err(failure) => {
                self.send_changes();
                return self.send_tool_result(client, id, tool_result(Err(failure)));
            }
        };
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
        for call in std::mem::take(&mut self.pending_tool_calls) {
            if !self.clients.contains_key(&call.client) {
                continue;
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

    /// Sends agents' queued messages to threads whose turn has ended.
    pub(super) fn send_follow_ups(&mut self) {
        // A question answered, dismissed or ended with its task since needs no word.
        let stale: Vec<(ThreadId, u64)> = self
            .follow_ups
            .values()
            .flatten()
            .filter_map(|follow_up| follow_up.question)
            .filter(|(task, question)| !self.question_pending(*task, *question))
            .collect();
        if !stale.is_empty() {
            for queue in self.follow_ups.values_mut() {
                queue.retain(|follow_up| {
                    follow_up
                        .question
                        .is_none_or(|question| !stale.contains(&question))
                });
            }
            self.follow_ups.retain(|_, queue| !queue.is_empty());
        }
        let waiting: Vec<ThreadId> = self.follow_ups.keys().copied().collect();
        for thread_id in waiting {
            // The user's message, still being read, goes first.
            if self.has_waiting_prompt(thread_id) && self.threads.contains_key(&thread_id) {
                continue;
            }
            let Some(thread) = self.threads.get(&thread_id) else {
                // A queued task's messages wait for it to start.
                let queued = self
                    .projects
                    .thread(thread_id)
                    .and_then(|thread| thread.task.as_ref())
                    .is_some_and(Task::is_queued);
                if !queued {
                    self.follow_ups.remove(&thread_id);
                }
                continue;
            };
            // Handed to the next server with the thread.
            if thread.is_paused() {
                continue;
            }
            // Messages and tasks' results wait for the turn to end.
            match thread.status() {
                ConnectionStatus::Failed(_) => {
                    self.follow_ups.remove(&thread_id);
                    continue;
                }
                ConnectionStatus::Ready if !thread.is_working() && !thread.waits_for_resend() => {}
                _ => continue,
            }
            let Some(queue) = self.follow_ups.get_mut(&thread_id) else {
                continue;
            };
            let Some(follow_up) = queue.pop_front() else {
                continue;
            };
            let (text, from, ended_tasks) = match follow_up.task {
                None => (follow_up.text, follow_up.from, Vec::new()),
                // Every task that has ended goes in one message, as in t3code.
                Some(task) => {
                    let mut tasks = vec![task];
                    queue.retain(|other| match other.task {
                        Some(task) => {
                            tasks.push(task);
                            false
                        }
                        None => true,
                    });
                    let from = match tasks.as_slice() {
                        [task] => ThreadCreator::Thread(*task),
                        _ => follow_up.from,
                    };
                    (self.task_notice(&tasks), from, tasks)
                }
            };
            let Some(thread) = self.threads.get_mut(&thread_id) else {
                continue;
            };
            // The tasks count as told once the agent has the notice
            // (`AgentThreadEvent::TaskNoticeSent`), not while it waits in the thread: a restart
            // then would lose it.
            if ended_tasks.is_empty() {
                thread.send_from(text, from);
            } else {
                thread.send_task_notice(text, from, ended_tasks);
            }
            self.thread_changed(ConnectionId::Thread(thread_id));
        }
        self.follow_ups.retain(|_, queue| !queue.is_empty());
    }

    /// The message that tells a parent its tasks ended, after t3code's: each task's status,
    /// with how long it took and what it changed, and its result while they fit in
    /// [`MAX_NOTICE_RESULT_BYTES`]; the rest are left to `task_status`.
    fn task_notice(&self, tasks: &[ThreadId]) -> String {
        let mut remaining = MAX_NOTICE_RESULT_BYTES;
        let notices: Vec<String> = tasks
            .iter()
            .map(|&task| {
                let thread = self.projects.thread(task);
                let outcome = thread
                    .and_then(|thread| thread.task.as_ref())
                    .and_then(|task| task.outcome.as_ref());
                let mut label = format!("Delegated task {}", task.0);
                if let Some(thread) = thread {
                    label.push_str(&format!(" ({})", thread.title));
                }
                let Some(outcome) = outcome else {
                    return format!(
                        "{label} reached a terminal state. Use task_status with taskId {} to read \
                         the result.",
                        task.0
                    );
                };
                let mut facts = vec![outcome.end.as_str().to_string()];
                facts.extend(self.task_facts(task));
                let label = format!("{label} [{}]", facts.join(", "));
                if let Some(result) = &outcome.summary {
                    let detail = format!("{label}:\n{result}");
                    if detail.len() <= remaining {
                        remaining -= detail.len();
                        return detail;
                    }
                }
                format!(
                    "{label}. Use task_status with taskId {} to read the result.",
                    task.0
                )
            })
            .collect();
        notices.join("\n\n")
    }

    /// How long an ended task took, the files it changed, and the branch of its own worktree
    /// or pasture, as far as they're known.
    fn task_facts(&self, task: ThreadId) -> Vec<String> {
        let Some(thread) = self.projects.thread(task) else {
            return Vec::new();
        };
        let Some(delegated) = thread.task.as_ref() else {
            return Vec::new();
        };
        let mut facts = Vec::new();
        if let (Some(created_at), Some(outcome)) = (thread.created_at, &delegated.outcome)
            && let Ok(took) = outcome.ended_at.duration_since(created_at)
        {
            facts.push(format_duration(took));
        }
        if let Some(changes) = delegated.changes {
            facts.push(match changes.files {
                0 => "no files changed".to_string(),
                1 => format!(
                    "1 file changed +{} -{}",
                    changes.additions, changes.deletions
                ),
                files => format!(
                    "{files} files changed +{} -{}",
                    changes.additions, changes.deletions
                ),
            });
        }
        let parent_workspace = self.projects.thread_workspace(delegated.parent);
        if let Some(workspace) = self.projects.thread_workspace(task)
            && parent_workspace.is_none_or(|parent| parent.path != workspace.path)
            && let Some(branch) = &workspace.branch
        {
            facts.push(format!("branch {branch}"));
        }
        facts
    }

    /// Ends the tasks whose subthread is done, as its state shows: idle, with its own tasks
    /// ended and announced to it.
    pub(super) fn finish_tasks(&mut self) {
        let unfinished: Vec<ThreadId> = self
            .projects
            .threads()
            .iter()
            // The agent's own end with its word of them, those on other machines as they end
            // there, and queued ones haven't started.
            .filter(|thread| {
                thread.task.as_ref().is_some_and(|task| {
                    task.outcome.is_none()
                        && task.queued.is_none()
                        && !task.is_agents_own()
                        && task.runs_on.is_none()
                })
            })
            .map(|thread| thread.id)
            .collect();
        for task in unfinished {
            let outcome = match self.threads.get(&task) {
                None => Some((
                    TaskEnd::Interrupted,
                    Some("The task's agent stopped.".to_string()),
                )),
                Some(thread) => match thread.status() {
                    ConnectionStatus::Failed(error) => {
                        Some((TaskEnd::Failed, Some(error.to_string())))
                    }
                    // More work sent with task_send is still to go.
                    ConnectionStatus::Ready
                        if !self.is_busy(task)
                            && !self.has_unannounced_tasks(task)
                            && self
                                .follow_ups
                                .get(&task)
                                .is_none_or(|queue| queue.is_empty()) =>
                    {
                        Some(if let Some(error) = thread.turn_error() {
                            (TaskEnd::Failed, Some(error.to_string()))
                        } else if thread.last_stop_reason() == Some(&acp::StopReason::Cancelled) {
                            (
                                TaskEnd::Interrupted,
                                Some("The task's turn was stopped.".to_string()),
                            )
                        } else {
                            (
                                TaskEnd::Completed,
                                last_agent_message(thread.entries())
                                    .map(|message| truncate(message, MAX_LAST_MESSAGE_CHARS).0),
                            )
                        })
                    }
                    _ => None,
                },
            };
            if let Some((end, summary)) = outcome {
                self.projects.update_task(task, |task| {
                    task.outcome = Some(TaskOutcome {
                        end,
                        summary,
                        ended_at: SystemTime::now(),
                    });
                });
                self.read_task_changes(task);
            }
        }
    }

    /// Counts the files an ended task's thread changed, from its checkpoints, before its
    /// parent is told of its end. The turn's last checkpoint is taken before the turn ends.
    fn read_task_changes(&mut self, task: ThreadId) {
        let Some(checkpoints) = self.checkpoints(task) else {
            return;
        };
        self.reading_task_changes.insert(task);
        self.spawn_then(
            async move { checkpoints.diff(DiffScope::All).await },
            move |server, diff| {
                server.reading_task_changes.remove(&task);
                let changes = match diff {
                    Ok(diff) => match diff.status {
                        DiffStatus::Ready => {
                            let files = agentz_protocol::diff::parse_patch(&diff.patch);
                            Some(TaskChanges {
                                files: files.len() as u32,
                                additions: files.iter().map(|file| file.additions).sum(),
                                deletions: files.iter().map(|file| file.deletions).sum(),
                            })
                        }
                        DiffStatus::NoTurns => Some(TaskChanges::default()),
                        DiffStatus::NotRepository | DiffStatus::Unknown(_) => None,
                    },
                    Err(error) => {
                        log::warn!("couldn't read task {}'s changes: {error:#}", task.0);
                        None
                    }
                };
                server
                    .projects
                    .update_task(task, |task| task.changes = changes);
            },
        );
    }

    /// Starts queued tasks, oldest first, while their parent runs fewer than the limit. Those
    /// whose parent has ended are cancelled with it.
    pub(super) fn start_queued_tasks(&mut self) {
        let mut queued: Vec<(ThreadId, ThreadId)> = self
            .projects
            .threads()
            .iter()
            .filter_map(|thread| {
                let task = thread.task.as_ref()?;
                task.is_queued().then_some((thread.id, task.parent))
            })
            .collect();
        queued.sort();
        for (task, parent) in queued {
            let parent_ended = self.projects.thread(parent).is_none_or(|thread| {
                thread
                    .task
                    .as_ref()
                    .is_some_and(|task| task.outcome.is_some())
            });
            if parent_ended {
                self.cancel_task(
                    task,
                    Some("Cancelled with the task that delegated it.".to_string()),
                );
                continue;
            }
            if self.running_tasks(parent) >= self.subthread_limit as usize {
                continue;
            }
            self.start_queued(task);
        }
    }

    /// The parent's tasks that count toward the limit: those agentZ started, here or on
    /// another machine, that haven't ended.
    fn running_tasks(&self, parent: ThreadId) -> usize {
        self.projects
            .subthreads(parent)
            .iter()
            .filter(|thread| {
                thread.task.as_ref().is_some_and(|task| {
                    task.outcome.is_none() && task.queued.is_none() && !task.is_agents_own()
                })
            })
            .count()
    }

    fn start_queued(&mut self, task: ThreadId) {
        let Some(thread) = self.projects.thread(task) else {
            return;
        };
        let (Some(delegated), Some(agent_id)) = (thread.task.as_ref(), thread.agent_id.clone())
        else {
            return;
        };
        let Some(queued) = delegated.queued.clone() else {
            return;
        };
        let spec = LaunchSpec {
            prompt: Some(delegated.prompt.clone()),
            title: None,
            agent_id: AgentId::new(agent_id),
            account: thread.account,
            model: queued
                .model
                .map(|(config_id, value)| (acp::SessionConfigId::new(config_id), value)),
            effort: queued
                .effort
                .map(|(config_id, value)| (acp::SessionConfigId::new(config_id), value)),
            mode: queued.mode.map(acp::SessionModeId::new),
            mode_option: queued
                .mode_option
                .map(|(config_id, value)| (acp::SessionConfigId::new(config_id), value)),
            placement: Placement::default(),
        };
        let parent = delegated.parent;
        self.projects.update_task(task, |task| task.queued = None);
        self.start_launched(task, ThreadCreator::Thread(parent), spec);
    }

    /// Queues word of each ended task the parent doesn't have yet, starting the parent's agent
    /// if needed.
    pub(super) fn announce_finished_tasks(&mut self) {
        let ended: Vec<(ThreadId, ThreadId)> = self
            .projects
            .threads()
            .iter()
            // A parent on another machine hears from its own server, which asks this one.
            .filter_map(|thread| {
                let task = thread.task.as_ref()?;
                (task.outcome.is_some() && !task.delivered && task.parent_machine.is_none())
                    .then_some((thread.id, task.parent))
            })
            .collect();
        for (task, parent) in ended {
            // Its parent is told what it changed, once that's read.
            if self.reading_task_changes.contains(&task) {
                continue;
            }
            // Queued here, or in its parent's thread until the agent takes it in.
            let queued =
                self.follow_ups.get(&parent).is_some_and(|queue| {
                    queue.iter().any(|follow_up| follow_up.task == Some(task))
                }) || self
                    .threads
                    .get(&parent)
                    .is_some_and(|thread| thread.holds_task_notice(task));
            if queued {
                continue;
            }
            // A parent that has itself ended, or is gone, has nobody left to tell.
            let parent_ended = self.projects.thread(parent).is_none_or(|thread| {
                thread
                    .task
                    .as_ref()
                    .is_some_and(|task| task.outcome.is_some())
            });
            if parent_ended || self.start(parent).is_err() {
                self.projects
                    .update_task(task, |task| task.delivered = true);
                continue;
            }
            self.follow_ups
                .entry(parent)
                .or_default()
                .push_back(FollowUp {
                    text: String::new(),
                    from: ThreadCreator::Thread(task),
                    task: Some(task),
                    question: None,
                });
        }
    }

    /// Wakes the parent of each task whose agent asked a question it waits on, as t3code's
    /// `DelegatedTaskQuestionReactor` does: a message, once the parent's turn has ended, that
    /// says how to read and answer it (`agentz_pending_request`), unless the question was
    /// answered or dismissed by then. Each question is told once; a `delegate_task` waiting
    /// for its task tells it itself.
    pub(super) fn tell_parents_of_questions(&mut self) {
        let asking: Vec<(ThreadId, ThreadId, Vec<u64>)> = self
            .projects
            .threads()
            .iter()
            .filter_map(|thread| {
                let task = thread.task.as_ref()?;
                if task.outcome.is_some()
                    || task.is_agents_own()
                    || task.parent_machine.is_some()
                    || task.runs_on.is_some()
                {
                    return None;
                }
                let questions = self.pending_questions(thread.id);
                (!questions.is_empty()).then_some((thread.id, task.parent, questions))
            })
            .collect();
        let asking_tasks: Vec<ThreadId> = asking.iter().map(|(task, ..)| *task).collect();
        self.told_questions
            .retain(|task, _| asking_tasks.contains(task));
        for (task, parent, questions) in asking {
            for question in questions {
                if !self
                    .told_questions
                    .entry(task)
                    .or_default()
                    .insert(question)
                {
                    continue;
                }
                if self.start(parent).is_err() {
                    continue;
                }
                let text = self.question_notice(task, question);
                self.follow_ups
                    .entry(parent)
                    .or_default()
                    .push_back(FollowUp {
                        text,
                        from: ThreadCreator::Thread(task),
                        task: None,
                        question: Some((task, question)),
                    });
            }
        }
    }

    /// What wakes a parent to its task's question, in t3code's words, which a task's end
    /// notice ("Delegated task 4 (title) [completed…") doesn't begin with.
    fn question_notice(&self, task: ThreadId, question: u64) -> String {
        format!(
            "Delegated task {id} is blocked on a question and can't go on until it's answered. \
             Read it with agentz_pending_request action read, threadId {id} and requestId \
             {question}. Answer it with action respond when the answer follows from the task or \
             the user's instructions; otherwise ask the user, then answer it. If it's no longer \
             pending, it was answered or dismissed.",
            id = task.0,
        )
    }

    /// The questions the thread's agent waits on the user to answer, oldest first: its forms
    /// (ACP's form elicitations). A page to open isn't one an agent can answer.
    fn pending_questions(&self, thread_id: ThreadId) -> Vec<u64> {
        self.threads
            .get(&thread_id)
            .map(|thread| {
                thread
                    .elicitations()
                    .iter()
                    .filter(|elicitation| {
                        !elicitation.opened
                            && matches!(elicitation.request.mode, acp::ElicitationMode::Form(_))
                    })
                    .map(|elicitation| elicitation.id)
                    .collect()
            })
            .unwrap_or_default()
    }

    fn question_pending(&self, thread_id: ThreadId, question: u64) -> bool {
        let ended = self
            .projects
            .thread(thread_id)
            .and_then(|thread| thread.task.as_ref())
            .is_some_and(|task| task.outcome.is_some());
        !ended && self.pending_questions(thread_id).contains(&question)
    }

    fn answer_in_background(
        &self,
        client: ClientId,
        id: u64,
        work: BoxFuture<'static, Result<Value, Failure>>,
    ) {
        let inputs = self.inputs.clone();
        self.runtime.spawn(async move {
            let result = tool_result(work.await);
            inputs
                .unbounded_send(Input::Respond {
                    client,
                    id,
                    result: Ok(agentz_protocol::Response::ToolResult(result)),
                })
                .ok();
        });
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
                });
            }
            ToolCaller::Relayed(None) => {
                return Ok(Caller {
                    project_id: None,
                    thread_id: None,
                    relayed: true,
                });
            }
            ToolCaller::Directory(path) | ToolCaller::Relayed(Some(path)) => {
                let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.clone());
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
                            || std::fs::canonicalize(folder)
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
        let allowed = if caller.relayed {
            CHAT_RELAYED_TOOLS.as_slice()
        } else {
            CHAT_TOOLS.as_slice()
        };
        if caller.is_chat() && !allowed.contains(&name) && name != TASK_WAIT {
            return Err(failure(
                "capability_denied",
                format!(
                    "A chat reads the threads, diffs and workspaces of every project, and runs \
                     delegated tasks, terminals and commands in its own folder; {name} isn't \
                     open to it."
                ),
            ));
        }
        if !caller.relayed
            && let Some(outcome) = self.relay_if_elsewhere(caller, name, &arguments)
        {
            return outcome;
        }
        let request_key = arguments.string("clientRequestId", 256)?.map(|request_id| {
            format!(
                "{:?}:{:?}:{name}:{request_id}",
                caller.project_id.map(|project_id| project_id.0),
                caller.thread_id.map(|thread_id| thread_id.0)
            )
        });
        // A delegation finds its own earlier tasks, whose status may have changed since.
        let request_key =
            request_key.filter(|_| !matches!(name, "delegate_task" | "delegate_tasks"));
        if let Some(key) = &request_key
            && let Some(value) = self.tool_results.get(key)
        {
            return Ok(Step::Done(value.clone()));
        }
        let step = match name {
            "orchestrator_capabilities" => self.capabilities(caller).map(|step| match step {
                Step::Done(mut capabilities) => {
                    self.add_machines(caller, &mut capabilities);
                    Step::Done(capabilities)
                }
                step => step,
            }),
            "agentz_thread_list" => match self.thread_list(caller, &arguments)? {
                Step::Done(local) => Ok(self.list_everywhere(caller, &arguments, local)),
                step => Ok(step),
            },
            "agentz_thread_read" => self.thread_read(caller, &arguments, timed_out),
            "agentz_thread_launch" => {
                let mut spec = self.launch_spec(caller, &arguments, "prompt", None)?;
                let placement = std::mem::take(&mut spec.placement);
                self.with_folders(caller, vec![placement], move |server, folders| {
                    let folder = folders.into_iter().next().unwrap_or(Folder::Default);
                    Ok(Step::Done(server.launch(caller, spec, folder)))
                })
            }
            "create_threads" => self.create_threads(caller, &arguments),
            "agentz_thread_send" => self.thread_send(caller, &arguments),
            "agentz_thread_wait" => self.thread_wait(caller, &arguments, timed_out),
            "agentz_thread_interrupt" => self.thread_interrupt(caller, &arguments),
            "agentz_thread_update" => self.thread_update(caller, &arguments),
            "agentz_thread_organize" => self.thread_organize(caller, &arguments),
            "delegate_task" => self.delegate_task(caller, &arguments),
            "delegate_tasks" => self.delegate_tasks(caller, &arguments),
            "task_send" => self.task_send(caller, &arguments),
            "task_status" => {
                let task = self.task(caller, arguments.thread_id("taskId")?)?;
                Ok(Step::Done(self.task_result(task, true)))
            }
            "task_cancel" => self.task_cancel(caller, &arguments),
            "agentz_pending_request" => self.pending_request(caller, &arguments),
            TASK_WAIT => {
                let task = self.task(caller, arguments.thread_id("taskId")?)?;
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
            "agentz_project_add" => self.project_add(&arguments),
            "agentz_document_publish" => self.document_publish(caller, &arguments),
            "agentz_design_publish" => self.design_publish(caller, &arguments),
            "agentz_artifact_list" => self.artifact_list(caller, &arguments),
            "agentz_artifact_read" => self.artifact_read(caller, &arguments),
            _ => Err(invalid(format!("There is no tool named {name}."))),
        }?;
        Ok(match (request_key, step) {
            (Some(key), Step::Done(value)) => {
                self.tool_results.insert(key, value.clone());
                Step::Done(value)
            }
            // Remembered once the work is done.
            (Some(key), Step::Then(work)) => Step::Then(
                async move {
                    let then = work.await;
                    Box::new(move |server: &mut Server| {
                        let outcome = then(server);
                        if let Ok(Step::Done(value)) = &outcome {
                            server.tool_results.insert(key, value.clone());
                        }
                        outcome
                    }) as Continuation
                }
                .boxed(),
            ),
            (_, step) => step,
        })
    }

    fn capabilities(&mut self, caller: Caller) -> Outcome {
        let caller_project = caller.project()?;
        // A thread started in a workspace pane belongs to no project, and works in its folder.
        let (project_id, project_name, project_path) = match self.projects.project(caller_project) {
            Some(project) => (
                Some(project.id.0),
                Some(project.name().to_string()),
                project.path.clone(),
            ),
            None if caller_project == ProjectId::WORKSPACES => {
                let folder = caller
                    .thread_id
                    .and_then(|thread_id| self.projects.thread_folder(thread_id))
                    .ok_or_else(|| failure("thread_not_found", "This thread was deleted."))?;
                (None, None, folder)
            }
            // A chat's own folder, or where chats' folders are for one on another machine.
            None if caller.is_chat() => {
                let folder = match caller.thread_id {
                    Some(thread_id) => self.projects.thread_folder(thread_id),
                    None => self
                        .projects
                        .chats_folder()
                        .map(std::path::Path::to_path_buf),
                }
                .ok_or_else(|| failure("thread_not_found", "This thread was deleted."))?;
                (None, None, folder)
            }
            None => return Err(failure("orchestration_error", "The project was removed.")),
        };
        let caller_thread = caller
            .thread_id
            .and_then(|thread_id| self.projects.thread(thread_id));
        let caller_agent = caller_thread.and_then(|thread| thread.agent_id.clone());
        let caller_agent_name = caller_agent
            .as_ref()
            .map(|id| self.agent_name(&AgentId::new(id.clone())).to_string());
        let agents: Vec<Value> = self
            .registry_snapshot()
            .agents
            .iter()
            .filter(|agent| matches!(agent.install_state, InstallState::Installed { .. }))
            // Only those agentZ runs: on an account it keeps.
            .filter_map(|agent| {
                let default_account = self.accounts.get(agent.id()).new_thread_account();
                self.runs_on(agent.id(), default_account).ok()?;
                Some(agent)
            })
            .map(|agent| {
                let accounts = self.accounts.get(agent.id());
                let default_account = accounts.new_thread_account();
                let settings = self.account_settings(agent.id(), default_account);
                let preferences = self.followed_model_preferences(agent.id(), default_account);
                let mut entry = json!({
                    "agentId": agent.id().0.as_ref(),
                    "name": agent.name().as_ref(),
                    "models": advertised_models(&settings, &preferences),
                    "modes": advertised_modes(&settings),
                    "canRunChildTask": true,
                });
                // With one account there's nothing to choose, so it's listed as before.
                let listed = accounts.listed();
                if listed.len() > 1 {
                    entry["accounts"] = listed
                        .into_iter()
                        .map(|account| {
                            let settings = self.account_settings(agent.id(), account);
                            let preferences = self.followed_model_preferences(agent.id(), account);
                            json!({
                                "account": account_key(account),
                                "name": accounts.name(account),
                                "isDefault": account == default_account,
                                "models": advertised_models(&settings, &preferences),
                                "modes": advertised_modes(&settings),
                            })
                        })
                        .collect();
                }
                entry
            })
            .collect();
        let chat = caller.is_chat().then(|| {
            let projects: Vec<Value> = self
                .projects
                .projects()
                .iter()
                .map(|project| {
                    json!({
                        "projectId": project.id.0,
                        "name": project.name().to_string(),
                        "path": project.path,
                    })
                })
                .collect();
            json!({
                "note": "This thread is a chat, outside every project, working in a folder of \
                         its own. It can list and read the threads, diffs and workspaces of \
                         every project (pass projectId to agentz_thread_list and \
                         agentz_workspace_list; pass machine for another machine's), delegate \
                         tasks, and run terminals and commands in its folder. It can't start, \
                         message or change other threads.",
                "projects": projects,
            })
        });
        Ok(Step::Done(json!({
            "currentThreadId": caller.thread_id.map(|thread_id| thread_id.0),
            "projectId": project_id,
            "projectName": project_name,
            "projectPath": project_path,
            "chat": chat,
            "agentId": caller_agent,
            "agentName": caller_agent_name,
            "model": caller_thread.and_then(|thread| thread.model.clone()),
            "machine": {
                "id": self.machine.id,
                "hostname": self.machine.hostname,
                "os": self.machine.os,
                "arch": self.machine.arch,
                "status": "connected",
            },
            "agents": agents,
            "roles": self.role_picks(),
            "features": {
                "threadManagement": true,
                "batchThreadCreation": true,
                "maxBatchThreads": MAX_BATCH_THREADS,
                "maxBatchTasks": MAX_BATCH_TASKS,
                "incrementalThreadRead": true,
                "appOwnedSubagents": true,
                "diffs": true,
                "workspaces": true,
                "terminals": true,
            },
        })))
    }

    /// The roles tasks are delegated by, each with the user's picks in the order they're
    /// tried, as `orchestrator_capabilities` lists them.
    fn role_picks(&self) -> Value {
        let roles: Map<String, Value> = TaskRole::ALL
            .into_iter()
            .map(|role| {
                let picks: Vec<Value> = self
                    .subthread_roles
                    .picks(role)
                    .iter()
                    .map(|pick| {
                        json!({
                            "agentId": pick.agent.0.as_ref(),
                            "agentName": self.agent_name(&pick.agent).to_string(),
                            "model": pick.model,
                            "effort": pick.effort,
                        })
                    })
                    .collect();
                (role.id().to_string(), Value::Array(picks))
            })
            .collect();
        json!({
            "note": "Delegate by role. A role with picks runs its tasks on one of them, with an \
                     account that has usage left, chosen for the user, so leave agentId, \
                     account and model out for it unless the user asked for other agents. A \
                     role with no picks is left to you.",
            "picks": roles,
        })
    }

    fn thread_list(&self, caller: Caller, arguments: &Arguments) -> Outcome {
        // A chat lists every project's threads, or one project's.
        let project_id = if caller.is_chat() {
            self.chat_project(arguments, false)?
        } else {
            Some(caller.project()?)
        };
        let statuses = match arguments.array("statuses")? {
            Some(statuses) => Some(
                statuses
                    .iter()
                    .map(|status| {
                        status
                            .as_str()
                            .ok_or_else(|| invalid("statuses must be strings."))
                    })
                    .collect::<Result<Vec<_>, _>>()?,
            ),
            None => None,
        };
        let title_contains = arguments
            .string("titleContains", 256)?
            .map(|title| title.to_lowercase());
        let archived = arguments.bool("archived")?.unwrap_or(false);
        let cursor = arguments.number("cursor")?.unwrap_or(0) as usize;
        let limit = arguments
            .number("limit")?
            .unwrap_or(DEFAULT_LIST_LIMIT)
            .clamp(1, 100) as usize;

        let mut threads: Vec<&projects::Thread> = self
            .projects
            .threads()
            .iter()
            .filter(|thread| match project_id {
                Some(project_id) => thread.project_id == project_id,
                None => self.projects.project(thread.project_id).is_some(),
            })
            .filter(|thread| thread.task.is_none())
            .filter(|thread| thread.archived_at.is_some() == archived)
            .filter(|thread| {
                title_contains
                    .as_ref()
                    .is_none_or(|text| thread.title.to_lowercase().contains(text))
            })
            .filter(|thread| {
                statuses
                    .as_ref()
                    .is_none_or(|statuses| statuses.contains(&self.thread_status(thread.id)))
            })
            .collect();
        threads.sort_by_key(|thread| std::cmp::Reverse(thread.id));
        let total = threads.len();
        let page: Vec<Value> = threads
            .iter()
            .skip(cursor)
            .take(limit)
            .map(|thread| self.thread_summary(caller, thread))
            .collect();
        let next_cursor = (cursor + page.len() < total).then_some(cursor + page.len());
        Ok(Step::Done(json!({
            "projectId": project_id.map(|project_id| project_id.0),
            "currentThreadId": caller.thread_id.map(|thread_id| thread_id.0),
            "threads": page,
            "nextCursor": next_cursor,
            "total": total,
        })))
    }

    fn thread_read(&mut self, caller: Caller, arguments: &Arguments, timed_out: bool) -> Outcome {
        let thread_id = self.target(caller, arguments.thread_id("threadId")?)?;
        let activity = match arguments.string("view", 16)? {
            None | Some("messages") => false,
            Some("activity") => true,
            Some(view) => return Err(invalid(format!("Unknown view {view}."))),
        };
        let after = arguments.number("afterPosition")?;
        // One item by its position, as a handoff names what it left out: whatever its kind.
        let position = arguments
            .number("position")?
            .map(|position| position as usize);
        let activity = activity || position.is_some();
        let limit = arguments
            .number("limit")?
            .unwrap_or(DEFAULT_READ_LIMIT)
            .clamp(1, 100) as usize;
        let max_chars = arguments
            .number("maxCharsPerItem")?
            .unwrap_or(DEFAULT_CHARS_PER_ITEM)
            .clamp(1, MAX_CHARS_PER_ITEM) as usize;

        // The conversation lives with the agent, so a thread that isn't running is started
        // and read once its session has loaded, as opening it in the app would.
        if !timed_out {
            if !self.threads.contains_key(&thread_id) {
                self.start(thread_id)?;
                return Ok(Step::Wait(LOAD_WAIT));
            }
            if self.threads.get(&thread_id).is_some_and(|thread| {
                *thread.status() == ConnectionStatus::Connecting
                    && thread.session_restore().is_none()
            }) {
                return Ok(Step::Wait(LOAD_WAIT));
            }
        }

        let thread = self
            .projects
            .thread(thread_id)
            .ok_or_else(|| failure("thread_not_found", "The thread was deleted."))?;
        let mut detail = self.thread_summary(caller, thread);
        let Some(agent_thread) = self.threads.get(&thread_id) else {
            return Err(failure(
                "orchestration_error",
                "The thread's agent stopped.",
            ));
        };
        let start = match position {
            Some(position) => {
                if position >= agent_thread.entries().len() {
                    return Err(invalid(format!(
                        "Thread {} has no item at position {position}: it has {}.",
                        thread_id.0,
                        agent_thread.entries().len()
                    )));
                }
                position
            }
            None => after.map_or(0, |after| after as usize + 1),
        };
        let limit = if position.is_some() { 1 } else { limit };
        let mut items = Vec::new();
        let mut has_more = false;
        for (position, entry) in agent_thread.entries().iter().enumerate().skip(start) {
            let item = match entry {
                Entry::UserMessage(text) => {
                    let from = agent_thread.prompt_sender(position);
                    let mut item = text_item(position, "user_message", text, max_chars);
                    item["createdBy"] = json!(if from.is_some() { "agent" } else { "user" });
                    if let Some(ThreadCreator::Thread(thread_id)) = from {
                        item["createdByThreadId"] = json!(thread_id.0);
                    }
                    item
                }
                Entry::AgentMessage(text) => text_item(position, "agent_message", text, max_chars),
                Entry::Plan => {
                    let plan: Vec<String> = agent_thread
                        .plan()
                        .iter()
                        .map(|item| format!("- [{}] {}", plan_status(&item.status), item.content))
                        .collect();
                    text_item(position, "plan", &plan.join("\n"), max_chars)
                }
                Entry::AgentThought(text) if activity => {
                    text_item(position, "thought", text, max_chars)
                }
                Entry::ToolCall(tool_call) if activity => {
                    let mut item =
                        text_item(position, "tool_call", &tool_call.text.join("\n"), max_chars);
                    item["title"] = json!(tool_call.title);
                    item["status"] = serde_json::to_value(&tool_call.status).unwrap_or_default();
                    item["kind"] = serde_json::to_value(&tool_call.kind).unwrap_or_default();
                    item
                }
                Entry::Compaction(compaction) if activity => {
                    let mut item =
                        text_item(position, "compaction", &compaction.summary, max_chars);
                    item["status"] = serde_json::to_value(&compaction.status).unwrap_or_default();
                    item
                }
                Entry::AgentThought(_) | Entry::ToolCall(_) | Entry::Compaction(_) => continue,
            };
            if items.len() == limit {
                has_more = true;
                break;
            }
            items.push(item);
        }
        let next_position = items.last().and_then(|item| item["position"].as_u64());
        detail["itemCount"] = json!(agent_thread.entries().len());
        detail["pendingApprovalCount"] = json!(agent_thread.state.permission_requests.len());
        detail["turnError"] = json!(agent_thread.turn_error().map(|error| error.to_string()));
        if let ConnectionStatus::Failed(error) = agent_thread.status() {
            detail["error"] = json!(error.to_string());
        }
        Ok(Step::Done(json!({
            "thread": detail,
            "items": items,
            "nextPosition": next_position,
            "hasMore": has_more,
        })))
    }

    fn create_threads(&mut self, caller: Caller, arguments: &Arguments) -> Outcome {
        let requests = arguments
            .array("threads")?
            .ok_or_else(|| invalid("threads is required."))?;
        if requests.is_empty() || requests.len() > MAX_BATCH_THREADS {
            return Err(invalid(format!(
                "threads must have 1 to {MAX_BATCH_THREADS} entries."
            )));
        }
        // All are checked before any is created.
        let mut specs = requests
            .iter()
            .map(|request| match request {
                Value::Object(request) => {
                    self.launch_spec(caller, &Arguments(request), "prompt", None)
                }
                _ => Err(invalid("Each thread must be an object.")),
            })
            .collect::<Result<Vec<_>, _>>()?;
        let placements = specs
            .iter_mut()
            .map(|spec| std::mem::take(&mut spec.placement))
            .collect();
        self.with_folders(caller, placements, move |server, folders| {
            let threads: Vec<Value> = specs
                .into_iter()
                .zip(folders)
                .map(|(spec, folder)| server.launch(caller, spec, folder))
                .collect();
            Ok(Step::Done(json!({ "threads": threads })))
        })
    }

    /// What a launched thread or delegated task starts with. A task (`role` given) that names
    /// no agent, account or model runs on the user's picks for its role, when it has any.
    fn launch_spec(
        &self,
        caller: Caller,
        arguments: &Arguments,
        prompt_key: &str,
        role: Option<Option<TaskRole>>,
    ) -> Result<LaunchSpec, Failure> {
        caller.project()?;
        let prompt = arguments
            .string(prompt_key, MAX_PROMPT_CHARS)?
            .map(String::from);
        let title = arguments
            .string("title", MAX_TITLE_CHARS)?
            .map(String::from);
        let caller_thread = caller
            .thread_id
            .and_then(|thread_id| self.projects.thread(thread_id));
        let names_its_own = arguments.string("agentId", 256)?.is_some()
            || arguments.string("model", 256)?.is_some()
            || arguments.0.contains_key("account");
        let role_choice = match role {
            Some(role) if !names_its_own => {
                let role = role.unwrap_or_default();
                match self.choose_for_role(role) {
                    None => None,
                    Some(Ok(choice)) => Some(choice),
                    Some(Err(RoleUnavailable(reasons))) => {
                        return Err(failure(
                            "role_unavailable",
                            format!(
                                "None of the user's picks for the {} role can run a task now. \
                                 {} Wait for a limit to reset, or, if the user asked for \
                                 another agent, name it with agentId.",
                                role.id(),
                                reasons.join(" ")
                            ),
                        ));
                    }
                }
            }
            _ => None,
        };
        let agent_id = match (&role_choice, arguments.string("agentId", 256)?) {
            (Some(choice), _) => choice.pick.agent.clone(),
            (None, Some(agent_id)) => AgentId::new(agent_id.to_string()),
            (None, None) => caller_thread
                .and_then(|thread| thread.agent_id.clone())
                .map(AgentId::new)
                .ok_or_else(|| invalid("agentId is required outside a thread."))?,
        };
        let registry = self.registry_snapshot();
        if !matches!(
            registry.install_state(&agent_id),
            InstallState::Installed { .. }
        ) {
            let installed: Vec<String> = registry
                .agents
                .iter()
                .filter(|agent| matches!(agent.install_state, InstallState::Installed { .. }))
                .map(|agent| agent.id().0.to_string())
                .collect();
            return Err(failure(
                "provider_unavailable",
                format!(
                    "{} isn't installed. Installed agents: {}.",
                    agent_id.0,
                    installed.join(", ")
                ),
            ));
        }

        let account = match &role_choice {
            Some(choice) => choice.account,
            None => self.launch_account(&agent_id, arguments)?,
        };
        if let Err(error) = self.runs_on(&agent_id, account) {
            return Err(failure("account_unavailable", format!("{error:#}")));
        }
        // Named in errors only when the agent has accounts to tell apart.
        let offered_by = match self.accounts.get(&agent_id).listed().len() {
            0 | 1 => agent_id.0.to_string(),
            _ => format!("{}'s account {}", agent_id.0, account_key(account)),
        };

        let same_agent_as_caller = caller_thread
            .is_some_and(|thread| thread.agent_id.as_deref() == Some(agent_id.0.as_ref()));
        let caller_options = caller
            .thread_id
            .and_then(|thread_id| self.threads.get(&thread_id))
            .filter(|_| same_agent_as_caller)
            .map(|thread| thread.config_options().to_vec())
            .unwrap_or_default();
        let (mode, mode_option) = self.caller_mode(caller, &agent_id);
        // Another account may offer other models (its plan's), so the caller's are its own.
        let same_account_as_caller = caller_thread.is_some_and(|thread| thread.account == account);
        let known_options = if caller_options.is_empty() || !same_account_as_caller {
            self.account_settings(&agent_id, account)
                .known_config_options
        } else {
            caller_options.clone()
        };
        let requested_model = match &role_choice {
            Some(choice) => choice.pick.model.as_deref(),
            None => arguments.string("model", 256)?,
        };
        let model = match requested_model {
            // An account that hasn't said which models it offers starts a role's task with
            // its default.
            Some(_) if role_choice.is_some() && model_choices(&known_options).is_none() => None,
            Some(requested) => {
                let Some((config_id, choices, _)) = model_choices(&known_options) else {
                    return Err(failure(
                        "model_unavailable",
                        format!(
                            "{offered_by} hasn't reported its models yet. Leave model out to use \
                             its default."
                        ),
                    ));
                };
                let Some((value, _)) = choices.iter().find(|(id, name)| {
                    id.eq_ignore_ascii_case(requested) || name.eq_ignore_ascii_case(requested)
                }) else {
                    let names: Vec<&str> = choices.iter().map(|(id, _)| id.as_str()).collect();
                    return Err(failure(
                        "model_unavailable",
                        format!(
                            "{offered_by} has no model {requested}. Its models: {}.",
                            names.join(", ")
                        ),
                    ));
                };
                Some((config_id, value.clone()))
            }
            // t3code's rule: the caller's model carries over to a thread of the same agent, when
            // its account offers it.
            None if same_agent_as_caller => {
                let caller_model = model_choices(&caller_options).map(|(_, _, current)| current);
                model_choices(&known_options).and_then(|(config_id, choices, current)| {
                    let model = caller_model.unwrap_or(current);
                    choices
                        .iter()
                        .any(|(id, _)| *id == model)
                        .then_some((config_id, model))
                })
            }
            None => None,
        };
        // The pick's effort, where the account offers it; else the model's own.
        let effort = role_choice
            .as_ref()
            .and_then(|choice| choice.pick.effort.as_deref())
            .and_then(|requested| {
                let (config_id, choices, _) = select_choices(
                    &known_options,
                    acp::SessionConfigOptionCategory::ThoughtLevel,
                )?;
                let (value, _) = choices.iter().find(|(id, name)| {
                    id.eq_ignore_ascii_case(requested) || name.eq_ignore_ascii_case(requested)
                })?;
                Some((config_id, value.clone()))
            });
        Ok(LaunchSpec {
            prompt,
            title,
            agent_id,
            account,
            model,
            effort,
            mode,
            mode_option,
            placement: workspace_strategy(arguments)?,
        })
    }

    /// The calling thread's mode, for a thread of the same agent: a delegated task never gets
    /// more room than its parent. Some agents put their permission mode in a setting rather
    /// than an ACP mode.
    fn caller_mode(
        &self,
        caller: Caller,
        agent_id: &AgentId,
    ) -> (
        Option<acp::SessionModeId>,
        Option<(acp::SessionConfigId, String)>,
    ) {
        let Some(thread) = caller.thread_id.and_then(|thread_id| {
            let stored = self.projects.thread(thread_id)?;
            (stored.agent_id.as_deref() == Some(agent_id.0.as_ref()))
                .then(|| self.threads.get(&thread_id))
                .flatten()
        }) else {
            return (None, None);
        };
        let mode = thread.modes().map(|modes| modes.current_mode_id.clone());
        let mode_option = select_choices(
            thread.config_options(),
            acp::SessionConfigOptionCategory::Mode,
        )
        .map(|(config_id, _, current)| (config_id, current));
        (mode, mode_option)
    }

    /// The account a launched thread runs on: the `account` argument (a listed account's id
    /// or name), else the agent's account for new threads.
    fn launch_account(
        &self,
        agent_id: &AgentId,
        arguments: &Arguments,
    ) -> Result<Option<AccountId>, Failure> {
        let accounts = self.accounts.get(agent_id);
        let requested = match arguments.0.get("account") {
            // Ids are numbers, though they're listed as strings.
            Some(Value::Number(number)) => number.to_string(),
            _ => match arguments.string("account", 256)? {
                Some(requested) => requested.to_string(),
                None => return Ok(accounts.new_thread_account()),
            },
        };
        let listed = accounts.listed();
        listed
            .iter()
            .copied()
            .find(|account| {
                account_key(*account).eq_ignore_ascii_case(&requested)
                    || accounts
                        .name(*account)
                        .is_some_and(|name| name.eq_ignore_ascii_case(&requested))
            })
            .ok_or_else(|| {
                let keys: Vec<String> = listed.iter().copied().map(account_key).collect();
                failure(
                    "account_unavailable",
                    format!(
                        "{} has no account {requested}. Its accounts: {}.",
                        agent_id.0,
                        keys.join(", ")
                    ),
                )
            })
    }

    fn launch(&mut self, caller: Caller, spec: LaunchSpec, folder: Folder) -> Value {
        let Some(thread_id) = caller.project_id.and_then(|project_id| {
            self.projects.add_thread(
                project_id,
                projects::NEW_THREAD_TITLE,
                Some(spec.agent_id.0.to_string()),
            )
        }) else {
            return json!({"error": "The project was removed."});
        };
        // A launched thread doesn't inherit the caller's workspace, as in t3code. Outside every
        // project there's no checkout to start in, so it works where the caller does.
        let folder = match folder {
            Folder::Chosen(folder) => Some(folder),
            Folder::Default if caller.project_id == Some(ProjectId::WORKSPACES) => Some(
                caller
                    .thread_id
                    .and_then(|thread_id| self.projects.thread_folder(thread_id)),
            ),
            Folder::Default => None,
        };
        if let Some(folder) = folder {
            self.projects.set_thread_workspace(thread_id, folder);
        }
        self.projects
            .set_thread_creator(thread_id, caller.creator());
        let model = spec.model.as_ref().map(|(_, value)| value.clone());
        self.start_launched(thread_id, caller.creator(), spec);
        let mut summary = self
            .projects
            .thread(thread_id)
            .map(|thread| self.thread_summary(caller, thread))
            .unwrap_or_default();
        if let Some(model) = model {
            summary["model"] = json!(model);
        }
        summary
    }

    /// Starts a new thread's agent with the spec's title, settings and prompt.
    fn start_launched(&mut self, thread_id: ThreadId, creator: ThreadCreator, spec: LaunchSpec) {
        if let Some(title) = spec.title {
            self.projects.set_custom_title(thread_id, title);
        }
        self.projects.set_thread_account(thread_id, spec.account);
        let mut defaults = self
            .account_settings(&spec.agent_id, spec.account)
            .session_defaults();
        for (config_id, value) in spec
            .model
            .iter()
            .chain(&spec.effort)
            .chain(&spec.mode_option)
        {
            defaults.config_options.retain(|(id, _)| id != config_id);
            defaults.config_options.push((
                config_id.clone(),
                acp::SessionConfigOptionValue::value_id(value.clone()),
            ));
        }
        if spec.mode.is_some() {
            defaults.mode = spec.mode;
        }
        if let Err(error) = self.update_thread(ConnectionId::Thread(thread_id), |thread| {
            thread.set_defaults(defaults);
            if let Some(prompt) = spec.prompt {
                thread.send_from(prompt, creator);
            }
        }) {
            log::error!("failed to start a launched thread: {error:#}");
        }
    }

    fn delegate_task(&mut self, caller: Caller, arguments: &Arguments) -> Outcome {
        if caller.relayed {
            return self.delegate_from_elsewhere(caller, arguments);
        }
        let parent = self.delegating_parent(caller)?;
        // t3code's modes: async returns at once, and wait until the task ends, asks something
        // or the time is up, which leaves it running.
        let wait = match arguments.string("mode", 16)? {
            None | Some("async") => None,
            Some("wait") => Some(
                arguments
                    .number("timeoutMs")?
                    .map_or(MAX_TASK_WAIT, Duration::from_millis)
                    .clamp(Duration::from_millis(1), MAX_TASK_WAIT),
            ),
            Some(mode) => {
                return Err(invalid(format!("Unknown mode {mode}. Modes: async, wait.")));
            }
        };
        let delegation = Delegation::new(arguments)?;
        let task = self.prepare_delegation(caller, parent, arguments, delegation, None)?;
        self.delegate(caller, parent, vec![task], move |server, mut tasks| {
            let task = tasks.pop().ok_or_else(|| invalid("task is required."))??;
            if let Some(timeout) = wait {
                return Ok(match server.wait_for_task(task, false)? {
                    Step::Wait(_) => Step::WaitAs {
                        timeout,
                        name: TASK_WAIT,
                        arguments: json!({"taskId": task.0}),
                    },
                    step => step,
                });
            }
            let mut result = server.task_result(task, false);
            result["note"] = json!(END_TURN_NOTE);
            Ok(Step::Done(result))
        })
    }

    /// A `delegate_task` in wait mode, after t3code's: done once the task has ended (its
    /// result then counts as delivered, so the parent isn't sent it again), or its agent asks
    /// a question or for an approval, which it can't go on without; or once the time is up
    /// (`waitTimedOut`), which leaves the task running.
    fn wait_for_task(&mut self, task: ThreadId, timed_out: bool) -> Outcome {
        let ended = self
            .projects
            .thread(task)
            .and_then(|thread| thread.task.as_ref())
            .is_some_and(|task| task.outcome.is_some())
            && !self.reading_task_changes.contains(&task);
        let questions = self.pending_questions(task);
        let asks_approval = self
            .threads
            .get(&task)
            .is_some_and(|thread| !thread.state.permission_requests.is_empty())
            || self.task_thread_status(task) == "waiting_for_approval";
        let blocked = !ended && (!questions.is_empty() || asks_approval);
        if !ended && !blocked && !timed_out {
            return Ok(Step::Wait(MAX_TASK_WAIT));
        }
        // The wait tells its questions itself.
        self.told_questions
            .entry(task)
            .or_default()
            .extend(questions);
        let mut result = self.task_result(task, ended);
        result["waitTimedOut"] = json!(!ended && !blocked);
        if !ended {
            result["note"] = json!(STILL_RUNNING_NOTE);
        }
        Ok(Step::Done(result))
    }

    /// `agentz_pending_request`, t3code's `t3_pending_request`: the questions a thread's agent
    /// waits on the user to answer (its forms), listed, read and answered. A permission request
    /// is the user's to answer, and isn't listed.
    fn pending_request(&mut self, caller: Caller, arguments: &Arguments) -> Outcome {
        let thread_id = match arguments.thread_id("threadId")? {
            Some(thread_id) => self.target(caller, Some(thread_id))?,
            None => caller
                .thread_id
                .ok_or_else(|| invalid("threadId is required."))?,
        };
        let action = arguments
            .string("action", 16)?
            .ok_or_else(|| invalid("action is required."))?;
        let questions = self.pending_questions(thread_id);
        if action == "list" {
            return Ok(Step::Done(json!({
                "threadId": thread_id.0,
                "requestIds": questions,
            })));
        }
        let request_id = arguments
            .number("requestId")?
            .ok_or_else(|| invalid("requestId is required."))?;
        let not_pending = || {
            failure(
                "request_not_found",
                format!(
                    "Thread {} has no pending question {request_id}: it was answered or \
                     dismissed.",
                    thread_id.0
                ),
            )
        };
        if !questions.contains(&request_id) {
            return Err(not_pending());
        }
        let elicitation = self
            .threads
            .get(&thread_id)
            .and_then(|thread| {
                thread
                    .elicitations()
                    .iter()
                    .find(|elicitation| elicitation.id == request_id)
            })
            .cloned()
            .ok_or_else(not_pending)?;
        let acp::ElicitationMode::Form(form) = &elicitation.request.mode else {
            return Err(not_pending());
        };
        match action {
            "read" => {
                let schema = &form.requested_schema;
                let questions: Vec<Value> = agentz_protocol::thread::form_questions(schema)
                    .unwrap_or_default()
                    .into_iter()
                    .map(|question| {
                        json!({
                            "field": question.field,
                            "title": agentz_protocol::thread::property_title(schema, question.field),
                            "otherField": question.other,
                        })
                    })
                    .collect();
                Ok(Step::Done(json!({
                    "threadId": thread_id.0,
                    "requestId": request_id,
                    "message": elicitation.request.message,
                    "questions": questions,
                    "schema": schema,
                    "note": "Answer with action respond and answers: an object of the schema's \
                         fields, each a string (a choice's value), a list of them for a field \
                         that takes several, a number or a boolean. A question's otherField \
                         takes an answer of your own.",
                })))
            }
            "respond" => {
                let answers = arguments
                    .0
                    .get("answers")
                    .cloned()
                    .ok_or_else(|| invalid("answers is required."))?;
                let content: std::collections::BTreeMap<String, acp::ElicitationContentValue> =
                    serde_json::from_value(answers).map_err(|error| {
                        invalid(format!(
                            "answers must be an object of strings, lists of strings, numbers \
                             and booleans: {error}"
                        ))
                    })?;
                if let Some(field) = content
                    .keys()
                    .find(|field| !form.requested_schema.properties.contains_key(*field))
                {
                    return Err(invalid(format!("The question has no field {field}.")));
                }
                let action = acp::ElicitationAction::Accept(
                    acp::ElicitationAcceptAction::new().content(content),
                );
                self.update_thread(ConnectionId::Thread(thread_id), |thread| {
                    thread.respond_to_elicitation(request_id, action)
                })
                .map_err(|error| failure("orchestration_error", format!("{error:#}")))?;
                Ok(Step::Done(json!({
                    "threadId": thread_id.0,
                    "requestId": request_id,
                    "answered": true,
                })))
            }
            action => Err(invalid(format!(
                "Unknown action {action}. Actions: list, read, respond."
            ))),
        }
    }

    /// Several tasks started together, each with the shared `instructions` after its own
    /// task. The result lists them in order; one that couldn't start on another machine has
    /// its error in its place.
    fn delegate_tasks(&mut self, caller: Caller, arguments: &Arguments) -> Outcome {
        let parent = self.delegating_parent(caller)?;
        let requests = arguments
            .array("tasks")?
            .ok_or_else(|| invalid("tasks is required."))?;
        if requests.is_empty() || requests.len() > MAX_BATCH_TASKS {
            return Err(invalid(format!(
                "tasks must have 1 to {MAX_BATCH_TASKS} entries."
            )));
        }
        let instructions = arguments.string("instructions", MAX_PROMPT_CHARS)?;
        let client_request_id = arguments.string("clientRequestId", 256)?;
        // All are checked before any starts.
        let tasks = requests
            .iter()
            .enumerate()
            .map(|(index, request)| {
                let Value::Object(request) = request else {
                    return Err(invalid("Each task must be an object."));
                };
                let request = Arguments(request);
                let mut delegation = Delegation::new(&request)?;
                // Each task's own key, so a retry finds the ones that started.
                delegation.client_request_id =
                    client_request_id.map(|request_id| format!("{request_id}#{}", index + 1));
                self.prepare_delegation(caller, parent, &request, delegation, instructions)
            })
            .collect::<Result<Vec<_>, _>>()?;
        self.delegate(caller, parent, tasks, |server, tasks| {
            let tasks: Vec<Value> = tasks
                .into_iter()
                .map(|task| match task {
                    Ok(task) => server.task_result(task, false),
                    Err(failure) => json!({
                        "error": {"code": failure.code, "message": failure.message},
                    }),
                })
                .collect();
            Ok(Step::Done(json!({"tasks": tasks, "note": END_TURN_NOTE})))
        })
    }

    /// Checks one task of a delegation, before anything starts: the parent's earlier task with
    /// its `clientRequestId`, or what it takes to start it here or on another machine.
    fn prepare_delegation(
        &self,
        caller: Caller,
        parent: ThreadId,
        arguments: &Arguments,
        delegation: Delegation,
        instructions: Option<&str>,
    ) -> Result<Delegated, Failure> {
        if let Some(task) = self.delegated_task(parent, delegation.client_request_id.as_deref()) {
            return Ok(Delegated::Existing(task));
        }
        let task = arguments
            .string("task", MAX_PROMPT_CHARS)?
            .ok_or_else(|| invalid("task is required."))?;
        let prompt = match instructions {
            Some(instructions) => format!("{task}\n\n{instructions}"),
            None => task.to_string(),
        };
        if prompt.chars().count() > MAX_PROMPT_CHARS {
            return Err(invalid(format!(
                "A task with the instructions is over {MAX_PROMPT_CHARS} characters long."
            )));
        }
        if let Some(machine) = arguments.string("machine", 256)?
            && self.is_other_machine(machine)
        {
            if caller.is_chat() {
                return Err(invalid("A chat delegates tasks only on this machine."));
            }
            return self.prepare_elsewhere(caller, parent, machine, arguments, prompt, delegation);
        }
        let mut spec = self.launch_spec(caller, arguments, "task", Some(delegation.role))?;
        spec.prompt = Some(prompt.clone());
        Ok(Delegated::Here {
            spec,
            delegation,
            prompt,
        })
    }

    /// Starts the tasks together: those for other machines first, as their servers answer,
    /// then those here once their new workspaces are made. `answer` gets each one's thread,
    /// in order.
    fn delegate(
        &mut self,
        caller: Caller,
        parent: ThreadId,
        tasks: Vec<Delegated>,
        answer: impl FnOnce(&mut Server, Vec<Result<ThreadId, Failure>>) -> Outcome + Send + 'static,
    ) -> Outcome {
        let mut slots = Vec::new();
        let mut elsewhere = Vec::new();
        for (index, task) in tasks.into_iter().enumerate() {
            slots.push(match task {
                Delegated::Existing(task) => Slot::Started(Ok(task)),
                Delegated::Here {
                    spec,
                    delegation,
                    prompt,
                } => Slot::Here {
                    spec,
                    delegation,
                    prompt,
                },
                Delegated::Elsewhere(remote) => {
                    elsewhere.push((index, self.start_elsewhere(remote)));
                    Slot::Elsewhere
                }
            });
        }
        if elsewhere.is_empty() {
            return self.delegate_here(caller, parent, slots, answer);
        }
        Ok(Step::Then(
            async move {
                let started = futures::future::join_all(
                    elsewhere
                        .into_iter()
                        .map(|(index, started)| async move { (index, started.await) }),
                )
                .await;
                Box::new(move |server: &mut Server| {
                    for (index, started) in started {
                        if let Some(slot) = slots.get_mut(index) {
                            *slot = Slot::Started(started(server, parent));
                        }
                    }
                    server.delegate_here(caller, parent, slots, answer)
                }) as Continuation
            }
            .boxed(),
        ))
    }

    fn delegate_here(
        &mut self,
        caller: Caller,
        parent: ThreadId,
        mut slots: Vec<Slot>,
        answer: impl FnOnce(&mut Server, Vec<Result<ThreadId, Failure>>) -> Outcome + Send + 'static,
    ) -> Outcome {
        let placements = slots
            .iter_mut()
            .filter_map(|slot| match slot {
                Slot::Here { spec, .. } => Some(std::mem::take(&mut spec.placement)),
                Slot::Started(_) | Slot::Elsewhere => None,
            })
            .collect();
        self.with_folders(caller, placements, move |server, folders| {
            let mut folders = folders.into_iter();
            let tasks = slots
                .into_iter()
                .map(|slot| match slot {
                    Slot::Started(started) => started,
                    Slot::Elsewhere => Err(failure(
                        "orchestration_error",
                        "The other machine didn't answer.",
                    )),
                    Slot::Here {
                        spec,
                        delegation,
                        prompt,
                    } => server.start_task_here(parent, spec, delegation, prompt, folders.next()),
                })
                .collect();
            answer(server, tasks)
        })
    }

    /// Adds the task's subthread, and starts it, or queues it while its parent runs as many
    /// tasks as the limit allows.
    fn start_task_here(
        &mut self,
        parent: ThreadId,
        spec: LaunchSpec,
        delegation: Delegation,
        prompt: String,
        folder: Option<Folder>,
    ) -> Result<ThreadId, Failure> {
        let queue = self.running_tasks(parent) >= self.subthread_limit as usize;
        let agent_id = spec.agent_id.0.to_string();
        let task = self
            .projects
            .add_subthread(delegation.task(parent, prompt.clone()), Some(agent_id))
            .ok_or_else(|| failure("thread_not_found", "This thread was deleted."))?;
        // Otherwise the task works where its parent does.
        if let Some(Folder::Chosen(folder)) = folder {
            self.projects.set_thread_workspace(task, folder);
        }
        if !queue {
            self.start_launched(task, ThreadCreator::Thread(parent), spec);
            return Ok(task);
        }
        match spec.title {
            Some(title) => self.projects.set_custom_title(task, title),
            None => self
                .projects
                .rename_thread(task, super::thread_title_from_prompt(&prompt)),
        }
        self.projects.set_thread_account(task, spec.account);
        let queued = QueuedStart {
            model: spec
                .model
                .map(|(config_id, value)| (config_id.0.to_string(), value)),
            effort: spec
                .effort
                .map(|(config_id, value)| (config_id.0.to_string(), value)),
            mode: spec.mode.map(|mode| mode.0.to_string()),
            mode_option: spec
                .mode_option
                .map(|(config_id, value)| (config_id.0.to_string(), value)),
        };
        self.projects
            .update_task(task, |task| task.queued = Some(queued));
        Ok(task)
    }

    /// The calling thread, which may delegate unless it's a task that has ended, or one its
    /// parent didn't let delegate (`canDelegate`).
    fn delegating_parent(&self, caller: Caller) -> Result<ThreadId, Failure> {
        let Some(parent) = caller.thread_id else {
            return Err(failure(
                "capability_denied",
                "Only a thread's agent can delegate tasks. From a shell, pass --thread.",
            ));
        };
        let task = self
            .projects
            .thread(parent)
            .and_then(|thread| thread.task.as_ref());
        if task.is_some_and(|task| task.outcome.is_some()) {
            return Err(failure(
                "parent_not_active",
                "This task has ended, so it can't delegate more.",
            ));
        }
        if task.is_some_and(|task| !task.can_delegate && !task.is_agents_own()) {
            return Err(failure(
                "capability_denied",
                "This subthread wasn't allowed to delegate tasks of its own (canDelegate), so do \
                 the work here.",
            ));
        }
        Ok(parent)
    }

    /// The parent's earlier task with this `clientRequestId`.
    fn delegated_task(
        &self,
        parent: ThreadId,
        client_request_id: Option<&str>,
    ) -> Option<ThreadId> {
        let client_request_id = client_request_id?;
        self.projects
            .subthreads(parent)
            .into_iter()
            .find(|thread| {
                thread
                    .task
                    .as_ref()
                    .and_then(|task| task.client_request_id.as_deref())
                    == Some(client_request_id)
            })
            .map(|thread| thread.id)
    }

    /// A task a thread on another machine delegated, relayed by the app: a thread of this
    /// project whose parent is there ([`Task::parent_machine`]), with the parent's mode. The
    /// parent's server follows it with `task_status`, so nobody here is told of its end.
    fn delegate_from_elsewhere(&mut self, caller: Caller, arguments: &Arguments) -> Outcome {
        let project_id = caller.project()?;
        let parent = arguments
            .thread_id("parentThreadId")?
            .ok_or_else(|| invalid("parentThreadId is required."))?;
        let parent_machine = arguments
            .string("parentMachine", 256)?
            .ok_or_else(|| invalid("parentMachine is required."))?
            .to_string();
        let delegation = Delegation::new(arguments)?;
        let remote_parent = RemoteThread {
            machine: parent_machine.clone(),
            thread: parent,
        };
        let existing = delegation
            .client_request_id
            .as_deref()
            .and_then(|request_id| {
                self.projects.threads().iter().find(|thread| {
                    thread.remote_parent().as_ref() == Some(&remote_parent)
                        && thread
                            .task
                            .as_ref()
                            .and_then(|task| task.client_request_id.as_deref())
                            == Some(request_id)
                })
            })
            .map(|thread| thread.id);
        if let Some(task) = existing {
            return Ok(Step::Done(self.task_result(task, false)));
        }
        let mut spec = self.launch_spec(caller, arguments, "task", Some(delegation.role))?;
        let Some(prompt) = spec.prompt.clone() else {
            return Err(invalid("task is required."));
        };
        if let Some(mode) = arguments.string("parentMode", 256)? {
            spec.mode = Some(acp::SessionModeId::new(mode.to_string()));
        }
        if let Some(option) = arguments.0.get("parentModeOption")
            && let (Some(config_id), Some(value)) =
                (option["configId"].as_str(), option["value"].as_str())
        {
            spec.mode_option = Some((
                acp::SessionConfigId::new(config_id.to_string()),
                value.to_string(),
            ));
        }
        let placement = std::mem::take(&mut spec.placement);
        self.with_folders(caller, vec![placement], move |server, folders| {
            let mut task = delegation.task(parent, prompt);
            task.parent_machine = Some(parent_machine);
            let task = server
                .projects
                .add_task_from_elsewhere(project_id, task, Some(spec.agent_id.0.to_string()))
                .ok_or_else(|| failure("project_not_found", "The project was removed."))?;
            if let Some(Folder::Chosen(folder)) = folders.into_iter().next() {
                server.projects.set_thread_workspace(task, folder);
            }
            server
                .projects
                .set_thread_creator(task, ThreadCreator::Command);
            server.start_launched(task, ThreadCreator::Command, spec);
            Ok(Step::Done(server.task_result(task, false)))
        })
    }

    /// More work for a task the caller delegated, as a message from it: queued behind a
    /// running turn, or starting one. An ended task runs again, and its parent is told again
    /// once it ends.
    fn task_send(&mut self, caller: Caller, arguments: &Arguments) -> Outcome {
        let task = self.task(caller, arguments.thread_id("taskId")?)?;
        let message = arguments
            .string("message", MAX_PROMPT_CHARS)?
            .ok_or_else(|| invalid("message is required."))?
            .to_string();
        let Some(delegated) = self
            .projects
            .thread(task)
            .and_then(|thread| thread.task.clone())
        else {
            return Err(failure(
                "task_not_found",
                format!("This thread has no task {}.", task.0),
            ));
        };
        if delegated.is_agents_own() {
            return Err(failure(
                "thread_not_sendable",
                "The task is the agent's own subagent, which only its agent runs.",
            ));
        }
        if delegated.runs_on.is_some() {
            return self.task_send_elsewhere(task, arguments);
        }
        let from = caller.creator();
        let follow_up = FollowUp {
            text: message,
            from,
            task: None,
            question: None,
        };
        // It goes after the task's own prompt, once the task starts.
        if delegated.is_queued() {
            self.follow_ups
                .entry(task)
                .or_default()
                .push_back(follow_up);
            return Ok(Step::Done(json!({
                "taskId": task.0,
                "delivery": "queued",
                "status": "queued",
                "note": END_TURN_NOTE,
            })));
        }
        self.start(task)?;
        match self.thread_status(task) {
            "failed" => {
                return Err(failure(
                    "thread_not_sendable",
                    "The task's agent failed to start.",
                ));
            }
            "needs_login" => {
                return Err(failure(
                    "thread_not_sendable",
                    "The task's agent needs the user to log in.",
                ));
            }
            _ => {}
        }
        if self
            .threads
            .get(&task)
            .is_some_and(|thread| thread.lost_history().is_some())
        {
            return Err(failure(
                "thread_not_sendable",
                "The task's agent couldn't load its conversation, and the user decides how it \
                 goes on.",
            ));
        }
        self.reopen_task(task);
        let delivery = if self.can_steer_thread(task) {
            self.steer_from_agent(task, follow_up.text, follow_up.from)?;
            "steered"
        } else if self.is_busy(task) {
            self.follow_ups
                .entry(task)
                .or_default()
                .push_back(follow_up);
            "queued"
        } else {
            self.update_thread(ConnectionId::Thread(task), |thread| {
                thread.send_from(follow_up.text, follow_up.from)
            })
            .map_err(|error| failure("orchestration_error", format!("{error:#}")))?;
            "started"
        };
        Ok(Step::Done(json!({
            "taskId": task.0,
            "delivery": delivery,
            "status": self.task_status(task).0,
            "note": END_TURN_NOTE,
        })))
    }

    /// Whether a message from another agent can steer `thread_id`'s running turn directly,
    /// without cutting in front of already queued follow-ups or a user prompt being read.
    fn can_steer_thread(&self, thread_id: ThreadId) -> bool {
        !self.has_waiting_prompt(thread_id)
            && !self.follow_ups.contains_key(&thread_id)
            && self.threads.get(&thread_id).is_some_and(|thread| {
                thread.state.supports_steering
                    && thread.is_working()
                    && *thread.status() == ConnectionStatus::Ready
            })
    }

    /// Sends an agent's message into a running turn as steering, keeping its creator attribution.
    fn steer_from_agent(
        &mut self,
        thread_id: ThreadId,
        text: String,
        from: ThreadCreator,
    ) -> Result<(), Failure> {
        let id = self.queues.alloc_id();
        let shown = QueuedMessage {
            id,
            prompt: PromptPart::text(text.clone()),
        };
        self.update_thread(ConnectionId::Thread(thread_id), |thread| {
            thread.show_steering(shown);
            thread.steer_from(id, text, from);
        })
        .map_err(|error| failure("orchestration_error", format!("{error:#}")))?;
        Ok(())
    }

    /// Makes an ended task running again, as more work was sent to it: its parent waits for it
    /// and is told of its new end.
    pub(super) fn reopen_task(&mut self, task: ThreadId) {
        let Some(parent) = self
            .projects
            .thread(task)
            .and_then(|thread| thread.task.as_ref())
            .filter(|task| task.outcome.is_some())
            .map(|task| task.parent)
        else {
            return;
        };
        self.projects.update_task(task, |task| {
            task.outcome = None;
            task.delivered = false;
            task.changes = None;
        });
        self.forget_task_notice(parent, task);
    }

    /// Drops word of the task's end that hasn't reached its parent's agent, queued here or in
    /// the parent's thread: the parent read it already, or it's out of date.
    fn forget_task_notice(&mut self, parent: ThreadId, task: ThreadId) {
        if let Some(queue) = self.follow_ups.get_mut(&parent) {
            queue.retain(|follow_up| follow_up.task != Some(task));
        }
        if let Some(thread) = self.threads.get_mut(&parent) {
            thread.forget_task_notice(task);
        }
    }

    fn task_cancel(&mut self, caller: Caller, arguments: &Arguments) -> Outcome {
        let task = self.task(caller, arguments.thread_id("taskId")?)?;
        let reason = arguments.string("reason", 2_000)?.map(String::from);
        if let Some(outcome) = self
            .projects
            .thread(task)
            .and_then(|thread| thread.task.as_ref())
            .and_then(|task| task.outcome.as_ref())
        {
            return Ok(Step::Done(json!({
                "taskId": task.0,
                "status": outcome.end.as_str(),
            })));
        }
        // One on a machine out of reach would go on there.
        self.reach_remote_task(task)?;
        self.cancel_task(task, reason);
        Ok(Step::Done(json!({
            "taskId": task.0,
            "status": "cancel_requested",
        })))
    }

    /// Ends the task as cancelled, stops its agent's turn, and cancels its own tasks.
    fn cancel_task(&mut self, task: ThreadId, reason: Option<String>) {
        for thread_id in self.projects.thread_and_subthreads(task) {
            // The agent's own end as its agent stops them, or with its turn.
            let ended = self
                .projects
                .thread(thread_id)
                .and_then(|thread| thread.task.as_ref())
                .is_none_or(|task| task.outcome.is_some() || task.is_agents_own());
            if ended {
                continue;
            }
            let summary = match (&reason, thread_id == task) {
                (Some(reason), true) => reason.clone(),
                (None, true) => "Cancelled by the parent.".to_string(),
                (_, false) => "Cancelled with the task that delegated it.".to_string(),
            };
            self.cancel_elsewhere(thread_id, &summary);
            self.projects.update_task(thread_id, |task| {
                task.outcome = Some(TaskOutcome {
                    end: TaskEnd::Cancelled,
                    summary: Some(summary),
                    ended_at: SystemTime::now(),
                });
                // The parent asked, so it isn't told again.
                task.delivered = true;
                task.queued = None;
            });
            self.follow_ups.remove(&thread_id);
            if self
                .threads
                .get(&thread_id)
                .is_some_and(|thread| thread.is_working())
            {
                self.update_thread(ConnectionId::Thread(thread_id), |thread| thread.cancel())
                    .log_err();
            }
        }
    }

    /// A task the caller delegated.
    fn task(&self, caller: Caller, task: Option<ThreadId>) -> Result<ThreadId, Failure> {
        let task = task.ok_or_else(|| invalid("taskId is required."))?;
        let thread = self.projects.thread(task);
        match thread.and_then(|thread| thread.task.as_ref()) {
            Some(delegated)
                if delegated.parent_machine.is_none()
                    && caller.thread_id == Some(delegated.parent) =>
            {
                Ok(task)
            }
            // The parent's server follows it, relayed by the app.
            Some(delegated)
                if delegated.parent_machine.is_some()
                    && caller.relayed
                    && thread.map(|thread| thread.project_id) == caller.project_id =>
            {
                Ok(task)
            }
            _ => Err(failure(
                "task_not_found",
                format!("This thread has no task {}.", task.0),
            )),
        }
    }

    /// The task as `delegate_task` and `task_status` describe it. With `acknowledge`, an
    /// ended task's result counts as delivered to the parent.
    fn task_result(&mut self, task: ThreadId, acknowledge: bool) -> Value {
        let (status, work_state) = self.task_status(task);
        let thread_status = self.task_thread_status(task);
        let Some(thread) = self.projects.thread(task) else {
            return json!({"taskId": task.0, "status": "cancelled"});
        };
        let Some(delegated) = thread.task.as_ref() else {
            return json!({"taskId": task.0});
        };
        // Only a running task's question: an ended task's thread may ask in a later turn.
        let has_pending_question = delegated.outcome.is_none()
            && (!self.pending_questions(task).is_empty() || thread_status == "waiting_for_input");
        let running = self.threads.get(&task);
        // The oldest, as t3code reports it. It grants no approval rights.
        let pending_approval = running
            .and_then(|thread| thread.state.permission_requests.first())
            .filter(|_| delegated.outcome.is_none())
            .map(|request| {
                json!({
                    "requestId": request.tool_call_id,
                    "kind": "permission",
                    "title": request.title,
                })
            });
        // What the agent last answered with, which may not be the model asked for.
        let executed_model = running.and_then(|thread| {
            thread
                .state
                .finished_turns
                .iter()
                .rev()
                .find_map(|turn| turn.model.clone())
        });
        let has_pending_tasks = self.projects.subthreads(task).iter().any(|thread| {
            thread
                .task
                .as_ref()
                .is_some_and(|task| task.outcome.is_none())
        });
        let result = json!({
            "taskId": task.0,
            "childThreadId": task.0,
            "title": thread.title,
            "role": delegated.role,
            "status": status,
            "workState": work_state,
            "threadStatus": thread_status,
            "runsOn": delegated.runs_on.as_ref().map(|runs_on| json!({
                "machine": runs_on.machine,
                "threadId": runs_on.thread.0,
            })),
            "hasPendingChildTasks": has_pending_tasks,
            "agentId": thread.agent_id,
            "agentName": thread
                .agent_id
                .as_ref()
                .map(|id| self.agent_name(&AgentId::new(id.clone())).to_string()),
            "model": thread.model,
            "summary": delegated.outcome.as_ref().and_then(|outcome| outcome.summary.clone()),
            "endedAt": delegated.outcome.as_ref().map(|outcome| timestamp(outcome.ended_at)),
            "executedModel": executed_model,
            "hasPendingQuestion": has_pending_question,
            "pendingApproval": pending_approval,
            "waitTimedOut": false,
            "canDelegate": delegated.can_delegate,
            "changes": delegated.changes.map(|changes| json!({
                "files": changes.files,
                "additions": changes.additions,
                "deletions": changes.deletions,
            })),
        });
        let parent = delegated.parent;
        if acknowledge && delegated.outcome.is_some() && !delegated.delivered {
            self.projects
                .update_task(task, |task| task.delivered = true);
            // So reading it doesn't cost the parent a turn to be told again.
            self.forget_task_notice(parent, task);
        }
        result
    }

    /// t3code's delegated task status and work state.
    fn task_status(&self, task: ThreadId) -> (&'static str, &'static str) {
        if let Some(outcome) = self
            .projects
            .thread(task)
            .and_then(|thread| thread.task.as_ref())
            .and_then(|task| task.outcome.as_ref())
        {
            return (outcome.end.as_str(), "result_available");
        }
        if self
            .projects
            .thread(task)
            .and_then(|thread| thread.task.as_ref())
            .is_some_and(Task::is_queued)
        {
            return ("queued", "waiting_to_start");
        }
        let status = match self.task_thread_status(task) {
            "starting" => "queued",
            "waiting_for_approval" | "waiting_for_input" | "needs_login" => "waiting",
            _ => "running",
        };
        let work_state = if let Some(remote) = self.relays.remote_task(task) {
            remote.work_state
        } else if !self.is_busy(task) && self.has_unannounced_tasks(task) {
            "waiting_for_children"
        } else {
            "working"
        };
        (status, work_state)
    }

    /// The status of the task's thread, as [`Self::thread_status`] has it, there for a task on
    /// another machine.
    fn task_thread_status(&self, task: ThreadId) -> &'static str {
        match self.relays.remote_task(task) {
            Some(remote) => remote.thread_status,
            None => self.thread_status(task),
        }
    }

    /// The thread has delegated tasks that are running, or have ended without it hearing.
    pub(super) fn has_unannounced_tasks(&self, thread_id: ThreadId) -> bool {
        self.projects.subthreads(thread_id).iter().any(|thread| {
            thread
                .task
                .as_ref()
                .is_some_and(|task| task.outcome.is_none() || !task.delivered)
        })
    }

    fn thread_send(&mut self, caller: Caller, arguments: &Arguments) -> Outcome {
        let thread_id = self.target(caller, arguments.thread_id("threadId")?)?;
        let message = arguments
            .string("message", MAX_PROMPT_CHARS)?
            .ok_or_else(|| invalid("message is required."))?
            .to_string();
        enum SendMode {
            Auto,
            Queue,
            Restart,
        }
        let mode = match arguments.string("mode", 16)? {
            None | Some("auto") => SendMode::Auto,
            Some("queue") => SendMode::Queue,
            Some("restart") => SendMode::Restart,
            Some(mode) => return Err(invalid(format!("Unknown mode {mode}."))),
        };
        if caller.thread_id == Some(thread_id) {
            return Err(failure(
                "thread_not_sendable",
                "A thread can't send messages to itself.",
            ));
        }
        if self
            .projects
            .thread(thread_id)
            .is_some_and(|thread| thread.task.is_some())
        {
            return Err(failure(
                "thread_not_sendable",
                "The thread is a delegated task. Use task_send, task_status or task_cancel.",
            ));
        }
        self.start(thread_id)?;
        match self.thread_status(thread_id) {
            "failed" => {
                return Err(failure(
                    "thread_not_sendable",
                    "The thread's agent failed to start.",
                ));
            }
            "needs_login" => {
                return Err(failure(
                    "thread_not_sendable",
                    "The thread's agent needs the user to log in.",
                ));
            }
            _ => {}
        }
        if self
            .threads
            .get(&thread_id)
            .is_some_and(|thread| thread.lost_history().is_some())
        {
            return Err(failure(
                "thread_not_sendable",
                "The thread's agent couldn't load its conversation, and the user decides how it \
                 goes on.",
            ));
        }
        let from = caller.creator();
        let delivery = if !self.is_busy(thread_id) {
            self.update_thread(ConnectionId::Thread(thread_id), |thread| {
                thread.send_from(message, from)
            })
            .map_err(|error| failure("orchestration_error", format!("{error:#}")))?;
            "started"
        } else {
            match mode {
                SendMode::Restart => {
                    // A restart cancels the turn and sends the message once it has stopped
                    // (t3code's interrupt-and-restart).
                    self.follow_ups
                        .entry(thread_id)
                        .or_default()
                        .push_front(FollowUp {
                            text: message,
                            from,
                            task: None,
                            question: None,
                        });
                    self.update_thread(ConnectionId::Thread(thread_id), |thread| thread.cancel())
                        .map_err(|error| failure("orchestration_error", format!("{error:#}")))?;
                    "restarted"
                }
                SendMode::Auto if self.can_steer_thread(thread_id) => {
                    self.steer_from_agent(thread_id, message, from)?;
                    "steered"
                }
                SendMode::Auto | SendMode::Queue => {
                    self.follow_ups
                        .entry(thread_id)
                        .or_default()
                        .push_back(FollowUp {
                            text: message,
                            from,
                            task: None,
                            question: None,
                        });
                    "queued"
                }
            }
        };
        Ok(Step::Done(json!({
            "threadId": thread_id.0,
            "delivery": delivery,
            "status": self.thread_status(thread_id),
        })))
    }

    fn thread_wait(&mut self, caller: Caller, arguments: &Arguments, timed_out: bool) -> Outcome {
        let thread_id = self.target(caller, arguments.thread_id("threadId")?)?;
        if caller.thread_id == Some(thread_id) {
            return Err(invalid("A thread can't wait for itself."));
        }
        // Its end is announced to the caller, which ends its turn rather than waiting.
        if let Some(delegated) = self
            .projects
            .thread(thread_id)
            .and_then(|thread| thread.task.as_ref())
            && caller.thread_id == Some(delegated.parent)
            && !delegated.is_agents_own()
        {
            let mut result = self.task_result(thread_id, false);
            result["note"] = json!(END_TURN_NOTE);
            return Ok(Step::Done(result));
        }
        let timeout = arguments
            .number("timeoutMs")?
            .map_or(DEFAULT_WAIT, Duration::from_millis)
            .min(MAX_WAIT);
        let busy = self.is_busy(thread_id);
        if busy && !timed_out {
            return Ok(Step::Wait(timeout));
        }
        let (last_message, truncated) = self
            .threads
            .get(&thread_id)
            .and_then(|thread| last_agent_message(thread.entries()))
            .map(|message| truncate(message, MAX_LAST_MESSAGE_CHARS))
            .map_or((None, false), |(message, truncated)| {
                (Some(message), truncated)
            });
        Ok(Step::Done(json!({
            "threadId": thread_id.0,
            "status": self.thread_status(thread_id),
            "timedOut": busy,
            "lastAgentMessage": last_message,
            "lastAgentMessageTruncated": truncated,
            "turnError": self
                .threads
                .get(&thread_id)
                .and_then(|thread| thread.turn_error())
                .map(|error| error.to_string()),
        })))
    }

    fn thread_interrupt(&mut self, caller: Caller, arguments: &Arguments) -> Outcome {
        let thread_id = self.target(caller, arguments.thread_id("threadId")?)?;
        if caller.thread_id == Some(thread_id) {
            return Err(failure(
                "thread_not_interruptible",
                "A thread can't interrupt itself.",
            ));
        }
        let dropped = self
            .follow_ups
            .remove(&thread_id)
            .map_or(0, |queue| queue.len());
        let working = self
            .threads
            .get(&thread_id)
            .is_some_and(|thread| thread.is_working());
        if working {
            self.update_thread(ConnectionId::Thread(thread_id), |thread| thread.cancel())
                .map_err(|error| failure("orchestration_error", format!("{error:#}")))?;
        }
        Ok(Step::Done(json!({
            "threadId": thread_id.0,
            "status": if working { "interrupt_requested" } else { "no_active_run" },
            "droppedQueuedMessages": dropped,
        })))
    }

    fn thread_update(&mut self, caller: Caller, arguments: &Arguments) -> Outcome {
        let thread_id = match arguments.thread_id("threadId")? {
            Some(thread_id) => self.target(caller, Some(thread_id))?,
            None => self.target(caller, caller.thread_id)?,
        };
        match arguments.string("action", 32)? {
            None | Some("rename") => {}
            Some(action) => return Err(invalid(format!("Unknown action {action}."))),
        }
        let title = arguments
            .string("title", MAX_TITLE_CHARS)?
            .ok_or_else(|| invalid("title is required to rename."))?
            .to_string();
        self.projects.set_custom_title(thread_id, title.clone());
        Ok(Step::Done(json!({
            "threadId": thread_id.0,
            "title": title,
        })))
    }

    fn thread_organize(&mut self, caller: Caller, arguments: &Arguments) -> Outcome {
        let thread_id = match arguments.thread_id("threadId")? {
            Some(thread_id) => self.target(caller, Some(thread_id))?,
            None => self.target(caller, caller.thread_id)?,
        };
        match arguments.string("action", 32)? {
            Some("pin") => self
                .projects
                .pin_thread(thread_id, None)
                .map_err(|error| invalid(error.to_string()))?,
            Some("unpin") => self.projects.unpin_thread(thread_id),
            Some("archive") => {
                self.projects.archive_thread(thread_id);
                self.thread_archived();
            }
            Some("unarchive") => self.projects.unarchive_thread(thread_id),
            Some(action) => return Err(invalid(format!("Unknown action {action}."))),
            None => {
                return Err(invalid(
                    "action is required: pin, unpin, archive or unarchive.",
                ));
            }
        }
        let thread = self.projects.thread(thread_id);
        Ok(Step::Done(json!({
            "threadId": thread_id.0,
            "pinned": thread.is_some_and(Thread::is_pinned),
            "archived": thread.is_some_and(|thread| thread.archived_at.is_some()),
        })))
    }

    fn thread_diff_tool(&mut self, caller: Caller, arguments: &Arguments) -> Outcome {
        let thread_id = self.target(
            caller,
            arguments.thread_id("threadId")?.or(caller.thread_id),
        )?;
        let scope = match arguments.string("scope", 16)? {
            None | Some("all") => DiffScope::All,
            Some("latest_turn") => DiffScope::LatestTurn,
            Some(scope) => return Err(invalid(format!("Unknown scope {scope}."))),
        };
        let include_patch = match arguments.string("format", 16)? {
            None | Some("patch") => true,
            Some("files") => false,
            Some(format) => return Err(invalid(format!("Unknown format {format}."))),
        };
        let max_chars = arguments
            .number("maxChars")?
            .unwrap_or(DEFAULT_PATCH_CHARS)
            .clamp(1, MAX_PATCH_CHARS) as usize;
        let checkpoints = self
            .checkpoints(thread_id)
            .ok_or_else(|| failure("thread_not_found", "The thread was deleted."))?;
        Ok(Step::Background(
            async move {
                let diff = checkpoints
                    .diff(scope)
                    .await
                    .map_err(|error| failure("orchestration_error", format!("{error:#}")))?;
                let files: Vec<Value> = agentz_protocol::diff::parse_patch(&diff.patch)
                    .into_iter()
                    .map(|file| {
                        json!({
                            "path": file.path,
                            "oldPath": file.old_path,
                            "change": match file.change {
                                FileChange::Added => "added",
                                FileChange::Deleted => "deleted",
                                FileChange::Modified => "modified",
                                FileChange::Renamed => "renamed",
                            },
                            "binary": file.binary,
                            "additions": file.additions,
                            "deletions": file.deletions,
                        })
                    })
                    .collect();
                let status = match diff.status {
                    DiffStatus::Ready => "ready",
                    DiffStatus::NotRepository => "not_repository",
                    DiffStatus::NoTurns | DiffStatus::Unknown(_) => "no_turns",
                };
                let mut result = json!({
                    "threadId": thread_id.0,
                    "status": status,
                    "scope": match scope {
                        DiffScope::LatestTurn => "latest_turn",
                        DiffScope::All
                        | DiffScope::Turn(_)
                        | DiffScope::WorkingTree
                        | DiffScope::Branch
                        | DiffScope::AgainstBase => "all",
                    },
                    "turns": diff.turns,
                    "files": files,
                    "truncated": diff.truncated,
                });
                if include_patch {
                    let (patch, cut) = truncate(&diff.patch, max_chars);
                    result["patch"] = json!(patch);
                    result["truncated"] = json!(diff.truncated || cut);
                }
                Ok(result)
            }
            .boxed(),
        ))
    }

    /// The project a chat's call names with `projectId`, which `required` calls must.
    fn chat_project(
        &self,
        arguments: &Arguments,
        required: bool,
    ) -> Result<Option<ProjectId>, Failure> {
        match arguments.number("projectId")? {
            Some(id) => {
                let project = self.projects.project(ProjectId(id)).ok_or_else(|| {
                    failure(
                        "project_not_found",
                        format!("There is no project {id} on this machine."),
                    )
                })?;
                Ok(Some(project.id))
            }
            None if required => Err(invalid(
                "projectId is required in a chat, which belongs to no project.",
            )),
            None => Ok(None),
        }
    }

    /// Whether the chat making the call started the thread: itself, its tasks, and the
    /// terminals it opened.
    fn chat_owns(&self, caller: Caller, thread: &Thread) -> bool {
        let Some(chat) = caller.thread_id else {
            return false;
        };
        thread.id == chat
            || thread.parent() == Some(chat)
            || thread.created_by == Some(ThreadCreator::Thread(chat))
    }

    /// A thread the caller may manage: one in its project. A chat reads any project's, and
    /// manages its own tasks.
    fn target(&self, caller: Caller, thread_id: Option<ThreadId>) -> Result<ThreadId, Failure> {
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
        let project_id = caller.project()?;
        let thread_id = thread_id.ok_or_else(|| invalid("threadId is required."))?;
        // Threads of other projects are reported as missing, so they can't be probed for.
        match self.projects.thread(thread_id) {
            Some(thread) if thread.project_id == project_id => Ok(thread_id),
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

    fn thread_status(&self, thread_id: ThreadId) -> &'static str {
        let Some(thread) = self.threads.get(&thread_id) else {
            return "idle";
        };
        let has_follow_ups =
            self.follow_ups.contains_key(&thread_id) || self.has_queued_messages(thread_id);
        match thread.status() {
            ConnectionStatus::Failed(_) => "failed",
            ConnectionStatus::AuthRequired => "needs_login",
            _ if !thread.state.permission_requests.is_empty() => "waiting_for_approval",
            _ if thread.is_awaiting_input() => "waiting_for_input",
            _ if thread.is_working() => "running",
            _ if has_follow_ups => "queued",
            ConnectionStatus::Connecting => "starting",
            _ => "idle",
        }
    }

    /// Whether the thread has a turn running, or messages from agents waiting to start one.
    pub(super) fn is_busy(&self, thread_id: ThreadId) -> bool {
        matches!(
            self.thread_status(thread_id),
            "running" | "waiting_for_approval" | "waiting_for_input" | "queued"
        )
    }

    fn thread_summary(&self, caller: Caller, thread: &projects::Thread) -> Value {
        let mut summary = self.project_thread_summary(caller, thread);
        // A chat's list spans projects.
        if caller.is_chat()
            && let Some(project) = self.projects.project(thread.project_id)
        {
            summary["projectId"] = json!(project.id.0);
            summary["projectName"] = json!(project.name().to_string());
        }
        summary
    }

    fn project_thread_summary(&self, caller: Caller, thread: &projects::Thread) -> Value {
        json!({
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
            "archived": thread.archived_at.is_some(),
            "createdBy": if thread.created_by.is_some() { "agent" } else { "user" },
            "createdByThreadId": match thread.created_by {
                Some(ThreadCreator::Thread(thread_id)) => Some(thread_id.0),
                _ => None,
            },
            "parentThreadId": thread.parent().map(|parent| parent.0),
            "isCaller": caller.thread_id == Some(thread.id),
            "lastActivityAt": thread.last_activity_at.map(timestamp),
            "completedAt": thread.completed_at.map(timestamp),
        })
    }
}

struct LaunchSpec {
    prompt: Option<String>,
    title: Option<String>,
    agent_id: AgentId,
    account: Option<AccountId>,
    model: Option<(acp::SessionConfigId, String)>,
    /// The effort a role's pick runs with: the setting and value.
    effort: Option<(acp::SessionConfigId, String)>,
    /// The caller's mode, for a thread of the same agent: a delegated task never gets more
    /// room than its parent.
    mode: Option<acp::SessionModeId>,
    mode_option: Option<(acp::SessionConfigId, String)>,
    placement: Placement,
}

/// What a delegation asks besides the task's thread: the task's role, whether it may
/// delegate in turn, and its idempotency key.
struct Delegation {
    /// `None` when the parent gave none, which is [`TaskRole::General`].
    role: Option<TaskRole>,
    can_delegate: bool,
    client_request_id: Option<String>,
}

/// One task of a delegation, checked and ready to start.
enum Delegated {
    /// Started by an earlier call with the same `clientRequestId`.
    Existing(ThreadId),
    Here {
        spec: LaunchSpec,
        delegation: Delegation,
        prompt: String,
    },
    Elsewhere(RemoteDelegation),
}

/// A task of a delegation as it starts.
enum Slot {
    Started(Result<ThreadId, Failure>),
    /// Being started on another machine.
    Elsewhere,
    Here {
        spec: LaunchSpec,
        delegation: Delegation,
        prompt: String,
    },
}

impl Delegation {
    fn new(arguments: &Arguments) -> Result<Self, Failure> {
        let role = match arguments.string("role", 32)? {
            Some(role) => Some(TaskRole::from_id(role).ok_or_else(|| {
                let roles: Vec<&str> = TaskRole::ALL.iter().map(|role| role.id()).collect();
                invalid(format!("Unknown role {role}. Roles: {}.", roles.join(", ")))
            })?),
            None => None,
        };
        Ok(Self {
            role,
            can_delegate: arguments.bool("canDelegate")?.unwrap_or(false),
            client_request_id: arguments.string("clientRequestId", 256)?.map(String::from),
        })
    }

    fn task(&self, parent: ThreadId, prompt: String) -> Task {
        Task {
            parent,
            prompt,
            role: self.role.map(|role| role.id().to_string()),
            client_request_id: self.client_request_id.clone(),
            outcome: None,
            delivered: false,
            agent_session: None,
            runs_on: None,
            parent_machine: None,
            stoppable: false,
            queued: None,
            can_delegate: self.can_delegate,
            changes: None,
        }
    }
}

/// Ends the tasks that were running when the server last stopped. Their parents are told once
/// it's running again. The agent's own subagents go on if their agent was handed over, and end
/// with it otherwise; tasks on other machines went on there.
pub(super) fn interrupt_unfinished_tasks(projects: &mut ProjectStore) {
    let unfinished: Vec<ThreadId> = projects
        .threads()
        .iter()
        // Queued ones never started, so they start once there's room.
        .filter(|thread| {
            thread.task.as_ref().is_some_and(|task| {
                task.outcome.is_none()
                    && task.queued.is_none()
                    && !task.is_agents_own()
                    && task.runs_on.is_none()
            })
        })
        .map(|thread| thread.id)
        .collect();
    for task in unfinished {
        projects.update_task(task, |task| {
            task.outcome = Some(TaskOutcome {
                end: TaskEnd::Interrupted,
                summary: Some("agentZ's server stopped while the task was running.".to_string()),
                ended_at: SystemTime::now(),
            });
        });
    }
}

/// "3m 12s", for how long a task took.
fn format_duration(duration: Duration) -> String {
    let seconds = duration.as_secs();
    match seconds {
        0..60 => format!("{seconds}s"),
        60..3600 => format!("{}m {}s", seconds / 60, seconds % 60),
        _ => format!("{}h {}m", seconds / 3600, seconds % 3600 / 60),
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

fn tool_result(result: Result<Value, Failure>) -> ToolResult {
    match result {
        Ok(value) => ToolResult {
            value,
            is_error: false,
        },
        Err(failure) => ToolResult {
            value: json!({"code": failure.code, "message": failure.message}),
            is_error: true,
        },
    }
}

/// How agent control names an account: its id.
fn account_key(account: Option<AccountId>) -> String {
    account.map(|id| id.to_string()).unwrap_or_default()
}

/// The models a thread with these settings can pick, as `orchestrator_capabilities` lists them:
/// those the user shows in the pickers.
fn advertised_models(settings: &AgentSettings, preferences: &ModelPreferences) -> Vec<Value> {
    model_choices(&settings.known_config_options)
        .map(|(_, choices, _)| {
            choices
                .into_iter()
                .filter(|(id, _)| preferences.is_shown(id))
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

/// The first selector of the category among the options, as for [`model_choices`].
fn select_choices(
    options: &[acp::SessionConfigOption],
    category: acp::SessionConfigOptionCategory,
) -> Option<(acp::SessionConfigId, Vec<(String, String)>, String)> {
    options.iter().find_map(|option| {
        if option.category.as_ref() != Some(&category) {
            return None;
        }
        let acp::SessionConfigKind::Select(select) = &option.kind else {
            return None;
        };
        let choices: Vec<(String, String)> = match &select.options {
            acp::SessionConfigSelectOptions::Ungrouped(choices) => choices
                .iter()
                .map(|choice| (choice.value.0.to_string(), choice.name.clone()))
                .collect(),
            acp::SessionConfigSelectOptions::Grouped(groups) => groups
                .iter()
                .flat_map(|group| &group.options)
                .map(|choice| (choice.value.0.to_string(), choice.name.clone()))
                .collect(),
            _ => Vec::new(),
        };
        Some((
            option.id.clone(),
            choices,
            select.current_value.0.to_string(),
        ))
    })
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
    /// project's design defaults.
    pub(super) fn tool_definitions(&self, caller: Option<ToolCaller>) -> Value {
        let project_id = caller
            .and_then(|caller| self.resolve_caller(&caller).ok())
            .and_then(|caller| caller.project_id);
        definitions(&self.artifacts.design_defaults(project_id))
    }
}

/// The tools as MCP tool definitions, for `tools/list`. Names, descriptions and behavior follow
/// t3code's orchestrator tools, with `agentz_` for `t3_`.
pub(super) fn definitions(design_defaults: &DesignDefaults) -> Value {
    let thread_id =
        json!({"type": "integer", "description": "A thread id from agentz_thread_list."});
    let client_request_id = json!({
        "type": "string",
        "maxLength": 256,
        "description": "Stable idempotency key to reuse when retrying this mutation.",
    });
    let workspace_strategy = |default: &str| {
        json!({
            "type": "object",
            "description": format!("Where the thread works. {default} type=worktree or pasture makes a new one on a new branch (branch, default agentz/<short id>) from baseRef (default: the checkout's current branch); a pasture is a copy-on-write clone of the whole project folder, so dependencies, .env and caches come along. type=existing reuses one of the project's worktrees or pastures by path, from agentz_workspace_list. type=root is the project's own checkout."),
            "properties": {
                "type": {"type": "string", "enum": ["root", "worktree", "pasture", "existing"]},
                "baseRef": {"type": "string", "maxLength": 256},
                "branch": {"type": "string", "maxLength": 256},
                "path": {"type": "string", "maxLength": 4096},
            },
            "required": ["type"],
            "additionalProperties": false,
        })
    };
    let account = json!({"type": "string", "maxLength": 256, "description": "For an agent with several accounts in orchestrator_capabilities: one of them, by its account key or name. Each account has its own models. Defaults to the agent's default account."});
    let launch = json!({
        "type": "object",
        "properties": {
            "prompt": {"type": "string", "maxLength": MAX_PROMPT_CHARS, "description": "The first message, a complete task for the new thread's agent. Without it the thread starts idle."},
            "title": {"type": "string", "maxLength": MAX_TITLE_CHARS, "description": "Optional concise title. Without it, the prompt names the thread."},
            "agentId": {"type": "string", "description": "An installed agent from orchestrator_capabilities. Defaults to this thread's agent."},
            "account": account,
            "model": {"type": "string", "description": "A model id or name the agent (or the chosen account) advertises in orchestrator_capabilities. Defaults to this thread's model for the same agent, or the agent's default."},
            "workspaceStrategy": workspace_strategy("Defaults to the project's own checkout, whatever this thread's workspace."),
        },
        "additionalProperties": false,
    });
    // One delegated task's settings; `delegate_tasks` takes its idempotency key once for all.
    let delegated_task_properties = |with_request_id: bool| {
        let mut properties = json!({
            "task": {"type": "string", "maxLength": MAX_PROMPT_CHARS, "description": "A self-contained task for one delegated child agent."},
            "title": {"type": "string", "maxLength": MAX_TITLE_CHARS},
            "role": {"type": "string", "enum": ["implementation", "research", "review", "design", "test", "general"], "description": "The kind of work: implementation (builds or changes it), research (finds things out), review (checks work), design (plans or designs it), test (tests it), or general. Defaults to general. A role the user picked agents for (roles in orchestrator_capabilities) runs on those picks, with an account chosen for the user; leave agentId, account and model out then, unless the user asked for another agent."},
            "agentId": {"type": "string", "description": "An installed agent from orchestrator_capabilities. Defaults to the user's picks for the role, else this thread's agent."},
            "account": account,
            "model": {"type": "string", "description": "A model id or name the agent (or the chosen account) advertises. Defaults to the user's picks for the role, else this thread's model for the same agent, or the agent's default."},
            "canDelegate": {"type": "boolean", "description": "Let the child delegate tasks of its own. Defaults to false."},
            "workspaceStrategy": workspace_strategy("Defaults to this thread's own folder, so parallel tasks that edit files should each get a worktree or pasture."),
        });
        if with_request_id {
            properties["clientRequestId"] = client_request_id.clone();
        } else {
            properties["machine"] = json!({
                "type": "string",
                "maxLength": 256,
                "description": "Another machine with this project, by its name in orchestrator_capabilities' otherMachines, to run this task there. Omit for this machine.",
            });
        }
        properties
    };
    let mut delegate_task_properties = delegated_task_properties(true);
    delegate_task_properties["mode"] = json!({"type": "string", "enum": ["async", "wait"], "description": "async (the default) returns at once. wait only if this turn needs the result: it returns once the task ends, asks a question or an approval, or timeoutMs is up."});
    delegate_task_properties["timeoutMs"] = json!({"type": "integer", "minimum": 1, "maximum": MAX_TASK_WAIT.as_millis() as u64, "description": "Mode wait only. At most 45000 (the default). A timeout doesn't cancel the task."});
    let mut launch_with_request_id = launch.clone();
    launch_with_request_id["properties"]["clientRequestId"] = client_request_id.clone();
    let mut tools = json!([
        {
            "name": "orchestrator_capabilities",
            "title": "Get orchestration capabilities",
            "description": "List the agents installed on this machine with the models and modes each advertises (and, for an agent with several accounts, each account's), this thread's agent and model, the machine, and the agentZ thread-management features available to this thread.",
            "inputSchema": {"type": "object", "properties": {}, "additionalProperties": false},
            "annotations": {"readOnlyHint": true, "destructiveHint": false, "idempotentHint": true},
        },
        {
            "name": "agentz_thread_list",
            "title": "List agentZ threads",
            "description": "List agentZ threads in the calling thread's project, newest first. Filter by status (idle, starting, running, waiting_for_approval, waiting_for_input, queued, needs_login, failed), title, or archived state, and paginate with the returned cursor. Threads from other projects are never exposed.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "statuses": {"type": "array", "items": {"type": "string", "enum": ["idle", "starting", "running", "waiting_for_approval", "waiting_for_input", "queued", "needs_login", "failed"]}, "maxItems": 10},
                    "titleContains": {"type": "string", "maxLength": 256},
                    "archived": {"type": "boolean", "description": "true lists only archived threads; the default lists only active ones."},
                    "cursor": {"type": "integer", "minimum": 0},
                    "limit": {"type": "integer", "minimum": 1, "maximum": 100},
                },
                "additionalProperties": false,
            },
            "annotations": {"readOnlyHint": true, "destructiveHint": false, "idempotentHint": true},
        },
        {
            "name": "agentz_thread_read",
            "title": "Read an agentZ thread",
            "description": "Read a thread's state and a paginated timeline, from a thread in the calling project. The default messages view returns user messages, agent messages and plans; activity also returns thoughts and summarized tool calls. Continue with afterPosition=nextPosition while hasMore is true. position reads the one item there, whatever its kind, as a context handoff names the items it left out. Long item text is cut at maxCharsPerItem and marked textTruncated.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "threadId": thread_id,
                    "view": {"type": "string", "enum": ["messages", "activity"]},
                    "afterPosition": {"type": "integer", "minimum": 0, "description": "Return items after this position."},
                    "position": {"type": "integer", "minimum": 0, "description": "Return only the item at this position."},
                    "limit": {"type": "integer", "minimum": 1, "maximum": 100},
                    "maxCharsPerItem": {"type": "integer", "minimum": 1, "maximum": MAX_CHARS_PER_ITEM},
                },
                "required": ["threadId"],
                "additionalProperties": false,
            },
            "annotations": {"readOnlyHint": true, "destructiveHint": false, "idempotentHint": true},
        },
        {
            "name": "agentz_thread_launch",
            "title": "Launch an agentZ thread",
            "description": "Create one ORDINARY TOP-LEVEL agentZ thread in this project, optionally with a first prompt, agent and model. Use it only when the user asks for a separate or new thread or conversation. The new thread is marked as created by this thread's agent. Use agentz_thread_wait or agentz_thread_read to follow its work.",
            "inputSchema": launch_with_request_id,
            "annotations": {"readOnlyHint": false, "destructiveHint": true, "openWorldHint": true},
        },
        {
            "name": "create_threads",
            "title": "Create agentZ threads",
            "description": "Create one or more ORDINARY TOP-LEVEL agentZ threads in this project, sharing this checkout. This is not delegation. Prefer agentz_thread_launch for a single thread. Both require the user to request separate, new or top-level threads or conversations. Each entry may choose its agent and model; omitted settings inherit.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "threads": {"type": "array", "items": launch, "minItems": 1, "maxItems": MAX_BATCH_THREADS},
                    "clientRequestId": client_request_id,
                },
                "required": ["threads"],
                "additionalProperties": false,
            },
            "annotations": {"readOnlyHint": false, "destructiveHint": true, "openWorldHint": true},
        },
        {
            "name": "agentz_thread_send",
            "title": "Send to an agentZ thread",
            "description": "Send a message to another agentZ thread in the calling project. mode='auto' (the default) starts an idle thread's turn, steers a running thread directly if its agent takes messages mid-turn (delivery='steered'), or queues behind the running turn; queue always waits for the current turn; restart interrupts the running turn and sends the message once it has stopped. The message is marked as sent by this thread's agent. clientRequestId makes retries idempotent.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "threadId": thread_id,
                    "message": {"type": "string", "maxLength": MAX_PROMPT_CHARS},
                    "mode": {"type": "string", "enum": ["auto", "queue", "restart"]},
                    "clientRequestId": client_request_id,
                },
                "required": ["threadId", "message"],
                "additionalProperties": false,
            },
            "annotations": {"readOnlyHint": false, "destructiveHint": true, "openWorldHint": true},
        },
        {
            "name": "agentz_thread_wait",
            "title": "Wait for an agentZ thread",
            "description": "Wait until another thread in the calling project finishes its current turn and the messages queued for it, then return its status and last agent message. An idle thread returns immediately. timeoutMs defaults to 10 minutes; a timeout returns timedOut=true and doesn't interrupt the work, so call again or read the thread later. A task this thread delegated returns its task_status at once: its end is announced to this thread, so end the turn instead of waiting.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "threadId": thread_id,
                    "timeoutMs": {"type": "integer", "minimum": 0, "maximum": MAX_WAIT.as_millis() as u64},
                },
                "required": ["threadId"],
                "additionalProperties": false,
            },
            "annotations": {"readOnlyHint": true, "destructiveHint": false, "idempotentHint": true},
        },
        {
            "name": "agentz_thread_interrupt",
            "title": "Interrupt an agentZ thread",
            "description": "Stop the running turn of another thread in the calling project, and drop the messages agents queued for it. A thread without a running turn returns no_active_run. clientRequestId makes retries idempotent.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "threadId": thread_id,
                    "reason": {"type": "string", "maxLength": 2000},
                    "clientRequestId": client_request_id,
                },
                "required": ["threadId"],
                "additionalProperties": false,
            },
            "annotations": {"readOnlyHint": false, "destructiveHint": true},
        },
        {
            "name": "agentz_thread_update",
            "title": "Rename an agentZ thread",
            "description": "Rename a thread in the calling project with action='rename' and title. Omit threadId to rename this thread. The new title replaces automatic titles, as a rename by the user does.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "threadId": thread_id,
                    "action": {"type": "string", "enum": ["rename"]},
                    "title": {"type": "string", "maxLength": MAX_TITLE_CHARS},
                    "clientRequestId": client_request_id,
                },
                "required": ["title"],
                "additionalProperties": false,
            },
            "annotations": {"readOnlyHint": false, "destructiveHint": true, "idempotentHint": true},
        },
        {
            "name": "agentz_thread_organize",
            "title": "Organize an agentZ thread",
            "description": "Pin, unpin, archive or unarchive a thread in the calling project. Omit threadId for this thread. Pinned threads list first in the sidebar; pinning an archived thread brings it back. Archiving doesn't stop a turn in progress; archived threads move to Thread History, unpinned. Deleting threads is left to the user.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "threadId": thread_id,
                    "action": {"type": "string", "enum": ["pin", "unpin", "archive", "unarchive"]},
                    "clientRequestId": client_request_id,
                },
                "required": ["action"],
                "additionalProperties": false,
            },
            "annotations": {"readOnlyHint": false, "destructiveHint": false, "idempotentHint": true},
        },
        {
            "name": "agentz_thread_diff",
            "title": "Read an agentZ thread's changes",
            "description": "Read the file changes a thread in the calling project made, from the git checkpoints agentZ takes before its first turn and after each turn. Omit threadId for this thread. scope='all' (the default) covers every finished turn; latest_turn only the last one. Changes are those of the thread's folder, so they include edits by anyone else working there at the same time. A turn still running isn't included yet. format='files' returns only the changed files with line counts; the default patch also returns the unified diff, cut at maxChars. status is not_repository outside git and no_turns before a turn has finished.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "threadId": thread_id,
                    "scope": {"type": "string", "enum": ["all", "latest_turn"]},
                    "format": {"type": "string", "enum": ["patch", "files"]},
                    "maxChars": {"type": "integer", "minimum": 1, "maximum": MAX_PATCH_CHARS},
                },
                "additionalProperties": false,
            },
            "annotations": {"readOnlyHint": true, "destructiveHint": false, "idempotentHint": true},
        },
        {
            "name": "delegate_task",
            "title": "Delegate a child task",
            "description": "Delegate one task to an agentZ-owned child agent (a subagent) of THIS thread, which runs it with only the supplied task prompt, without the parent's conversation. Give each task its role (implementation, research, review, design, test or general): the user picks the agents and models each role runs on (roles in orchestrator_capabilities), and a role with picks runs on them, so name an agent or model only for a role without picks, or when the user asked for other agents. Prefer your own native subagent tools for same-agent work when they support the chosen model; use this for other agents or models, or for explicitly agentZ-owned child tasks. For several tasks at once, use delegate_tasks. Without picks for its role, the agent and model inherit from this thread unless given, and the child keeps this thread's mode. The child is not an ordinary top-level thread: it shows under this thread. A thread runs a few tasks at once (the user's setting); more are queued (status queued) and start in order as others end. By default (mode async) it returns at once: when the task ends, this thread is sent a message with its result, sent into this turn if this agent takes messages mid-turn and otherwise queued until it ends, so end the turn instead of polling or waiting; use task_status only when the result is needed mid-turn. mode wait is only for when this turn needs the result: it returns once the task ends, asks a question (hasPendingQuestion; read and answer it with agentz_pending_request on childThreadId, or the user does) or asks for an approval (pendingApproval, which only the user gives), or after timeoutMs (at most 45000) with waitTimedOut, which leaves the task running. A question also wakes this thread with a message once its turn ends. A child can't delegate tasks of its own unless canDelegate is true. With machine, the child runs on that machine and still shows under this thread; its taskId is this machine's, so call task_status, task_send and task_cancel without machine. Keep the taskId for task_status, task_send and task_cancel.",
            "inputSchema": {
                "type": "object",
                "properties": delegate_task_properties,
                "required": ["task"],
                "additionalProperties": false,
            },
            "annotations": {"readOnlyHint": false, "destructiveHint": true, "openWorldHint": true},
        },
        {
            "name": "delegate_tasks",
            "title": "Delegate child tasks",
            "description": "Delegate several tasks at once, each to its own agentZ-owned child agent of THIS thread, as delegate_task does for one. Each task gets only its own task prompt, followed by the shared instructions when given (context or rules every child needs). Each entry may choose its title, role, agent, account, model, workspace and machine; parallel tasks that edit files should each get a worktree or pasture. They start together, up to the number of tasks a thread runs at once (the user's setting); the rest are queued and start in order as others end. The result lists every task in order with its taskId. When they end, this thread is sent one message with their results, sent into this turn if this agent takes messages mid-turn and otherwise queued until it ends, so end the turn instead of polling or waiting. clientRequestId makes retries idempotent.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "tasks": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": delegated_task_properties(false),
                            "required": ["task"],
                            "additionalProperties": false,
                        },
                        "minItems": 1,
                        "maxItems": MAX_BATCH_TASKS,
                    },
                    "instructions": {"type": "string", "maxLength": MAX_PROMPT_CHARS, "description": "Shared instructions added after every task's own prompt."},
                    "clientRequestId": client_request_id,
                },
                "required": ["tasks"],
                "additionalProperties": false,
            },
            "annotations": {"readOnlyHint": false, "destructiveHint": true, "openWorldHint": true},
        },
        {
            "name": "agentz_workspace_status",
            "title": "Get this thread's workspace",
            "description": "Report where this thread works: kind (checkout, worktree or pasture), whether it's attached to a worktree or pasture, its folder and branch, the branch it started from, and the project's own checkout. Call this before agentz_workspace_handoff to see whether a handoff is possible.",
            "inputSchema": {"type": "object", "properties": {}, "additionalProperties": false},
            "annotations": {"readOnlyHint": true, "destructiveHint": false, "idempotentHint": true},
        },
        {
            "name": "agentz_workspace_list",
            "title": "List branches and workspaces",
            "description": "List the project repository's local branches, most recently committed first, with the checkouts each is checked out in, and the project's worktrees and pastures with the threads working in each. pastures tells whether new pastures are copy_on_write, a full_copy (slow and as big as the project) or unsupported here.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": {"type": "string", "maxLength": 256, "description": "Only branches whose name contains this."},
                    "limit": {"type": "integer", "minimum": 1, "maximum": 1000},
                },
                "additionalProperties": false,
            },
            "annotations": {"readOnlyHint": true, "destructiveHint": false, "idempotentHint": true},
        },
        {
            "name": "agentz_workspace_handoff",
            "title": "Hand off this thread to a new workspace",
            "description": "Move this thread into a new git worktree or pasture on a new branch (branch, default agentz/<short id>) from baseRef (default: the checkout's current branch). A worktree has only tracked files; a pasture is a copy-on-write clone of the whole project folder, with dependencies, .env and caches. To launch a separate agent in a new or existing workspace, use agentz_thread_launch or delegate_task with workspaceStrategy instead. The agent restarts in the new folder once this turn ends, with the conversation kept when the agent can load sessions, so call this as the last action of the turn. To keep working, pass continuationPrompt with the remaining work: it starts the next turn there. Uncommitted changes in the checkout don't come along to a worktree. Fails if this thread already works in a worktree or pasture.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "type": {"type": "string", "enum": ["worktree", "pasture"]},
                    "branch": {"type": "string", "maxLength": 256},
                    "baseRef": {"type": "string", "maxLength": 256},
                    "continuationPrompt": {"type": "string", "maxLength": MAX_PROMPT_CHARS},
                    "clientRequestId": client_request_id,
                },
                "required": ["type"],
                "additionalProperties": false,
            },
            "annotations": {"readOnlyHint": false, "destructiveHint": true, "idempotentHint": false, "openWorldHint": true},
        },
        {
            "name": "agentz_workspace_sync",
            "title": "Sync this pasture from the project",
            "description": "For a thread in a pasture: fetch a branch from the project's checkout (default: the branch the pasture started from) and rebase the pasture's branch onto it, or merge with strategy=merge. Commit first: uncommitted changes to tracked files stop it. On conflicts the rebase or merge is undone and the conflicting files are named. Worktrees share the project's branches, so they don't need this.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "branch": {"type": "string", "maxLength": 256},
                    "strategy": {"type": "string", "enum": ["rebase", "merge"]},
                },
                "additionalProperties": false,
            },
            "annotations": {"readOnlyHint": false, "destructiveHint": true},
        },
        {
            "name": "agentz_workspace_bring_back",
            "title": "Bring this pasture's branch to the project",
            "description": "For a thread in a pasture: create a branch in the project's checkout (default: the pasture's branch) at the pasture's HEAD, or fast-forward it there, ready to review and push from there. Only committed work comes along. A branch the checkout has checked out can't be updated; sync first if the branch has moved on.",
            "inputSchema": {
                "type": "object",
                "properties": {"branch": {"type": "string", "maxLength": 256}},
                "additionalProperties": false,
            },
            "annotations": {"readOnlyHint": false, "destructiveHint": true},
        },
        {
            "name": "task_status",
            "title": "Get delegated task status",
            "description": "Read a task this thread delegated. status is queued, running, waiting (for the user's approval, input or login), completed, failed, cancelled or interrupted. workState tells working, waiting_to_start (queued until this thread runs fewer tasks), waiting_for_children (its turn ended but its own tasks are still running) and result_available apart. summary is the task's result once it has ended: the child's last message, or the error; changes counts the files its thread changed. hasPendingQuestion says its agent waits on an answer (agentz_pending_request reads and answers it, on childThreadId), and pendingApproval names the oldest approval it waits on, which only the user gives. executedModel is the model its agent last answered with, which can differ from model. Reading an ended task's result means this thread isn't sent a message about it.",
            "inputSchema": {
                "type": "object",
                "properties": {"taskId": {"type": "integer", "description": "The taskId from delegate_task."}},
                "required": ["taskId"],
                "additionalProperties": false,
            },
            "annotations": {"readOnlyHint": false, "destructiveHint": false, "idempotentHint": true},
        },
        {
            "name": "task_cancel",
            "title": "Cancel delegated task",
            "description": "Stop a task this thread delegated, and the tasks it delegated in turn; a queued task is cancelled without starting. This thread isn't sent a message about it. An ended task's result stays available.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "taskId": {"type": "integer"},
                    "reason": {"type": "string", "maxLength": 2000},
                    "clientRequestId": client_request_id,
                },
                "required": ["taskId"],
                "additionalProperties": false,
            },
            "annotations": {"readOnlyHint": false, "destructiveHint": true},
        },
        {
            "name": "task_send",
            "title": "Send to a delegated task",
            "description": "Send more work to a task this thread delegated, as a message from this thread. A running task gets it into its current turn if its agent takes messages mid-turn (delivery='steered'), and otherwise once its current turn ends (delivery='queued'); a queued task gets it after its own prompt. An ended task runs again with it, and this thread is sent a message with its new result once it ends, so end the turn instead of waiting. clientRequestId makes retries idempotent.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "taskId": {"type": "integer", "description": "The taskId from delegate_task or delegate_tasks."},
                    "message": {"type": "string", "maxLength": MAX_PROMPT_CHARS},
                    "clientRequestId": client_request_id,
                },
                "required": ["taskId", "message"],
                "additionalProperties": false,
            },
            "annotations": {"readOnlyHint": false, "destructiveHint": true, "openWorldHint": true},
        },
        {
            "name": "agentz_pending_request",
            "title": "Answer a pending question",
            "description": "The questions a thread's agent waits on the user to answer, such as a delegated task's: list gives their requestIds, read one by requestId with its message, questions and schema, and respond answers it with answers. Omit threadId for this thread. Answer a task's question when the answer follows from the task or the user's instructions; otherwise ask the user first. Permission requests aren't listed: only the user answers them.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "action": {"type": "string", "enum": ["list", "read", "respond"]},
                    "threadId": thread_id,
                    "requestId": {"type": "integer", "minimum": 0},
                    "answers": {"type": "object", "description": "With respond: the schema's fields, each a string (a choice's value), a list of them, a number or a boolean.", "additionalProperties": true},
                },
                "required": ["action"],
                "additionalProperties": false,
            },
            "annotations": {"readOnlyHint": false, "destructiveHint": true, "openWorldHint": true},
        },
    ]);
    if let Value::Array(tools) = &mut tools {
        tools.extend(terminals::definitions());
        tools.extend(commands::definitions());
        tools.extend(background_wait::definitions());
        tools.extend(project_tools::definitions());
        tools.extend(artifact_tools::definitions(design_defaults));
        let machine = json!({
            "type": "string",
            "maxLength": 256,
            "description": "Another machine with this project, by its name in orchestrator_capabilities' otherMachines. Thread ids are per machine, so pass it again for that machine's threads. Omit for this machine.",
        });
        let any_machine = json!({
            "type": "string",
            "maxLength": 256,
            "description": "Another machine, by its name in orchestrator_capabilities' otherMachines, with this project or not. Thread, pane and workspace ids are per machine, so pass it again for that machine's. Omit for this machine.",
        });
        for tool in tools {
            let name = tool["name"].as_str().unwrap_or_default().to_string();
            if !relay::RELAYED_TOOLS.contains(&name.as_str()) {
                continue;
            }
            if let Some(properties) = tool["inputSchema"]["properties"].as_object_mut() {
                // Its own description, which names where the machine comes from.
                if properties.contains_key("machine") {
                    continue;
                }
                let machine = if relay::MACHINE_TOOLS.contains(&name.as_str()) {
                    &any_machine
                } else {
                    &machine
                };
                properties.insert("machine".into(), machine.clone());
            }
        }
    }
    tools
}

#[cfg(test)]
mod tests {
    use agentz_protocol::mcp_servers::AGENTZ_TOOLS;

    /// Clients name the tools from the protocol's list, so it must be the server's.
    #[test]
    fn the_protocol_lists_every_tool_with_its_title() {
        let definitions = super::definitions(&Default::default());
        let defined: Vec<(&str, &str)> = definitions
            .as_array()
            .into_iter()
            .flatten()
            .map(|tool| {
                (
                    tool["name"].as_str().unwrap_or_default(),
                    tool["title"].as_str().unwrap_or_default(),
                )
            })
            .collect();
        assert_eq!(defined, AGENTZ_TOOLS.to_vec());
    }
}
