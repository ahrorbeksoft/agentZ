//! Delegating tasks (`agentz_subthread_start`, `agentz_subthread_start_many`): each runs in a subthread of the
//! caller's thread, on this machine or another. One over the limit (`subthread_limit.rs`)
//! isn't started: its error names the limit and what runs.

use std::time::Duration;

use agent_client_protocol::v1::schema as acp;
use futures::FutureExt as _;
use projects::{RemoteThread, Task, ThreadCreator, ThreadId};
use serde_json::{Value, json};

use super::{
    Arguments, AskedWorkspace, Caller, Continuation, END_TURN_NOTE, Failure, Folder, LaunchSpec,
    MAX_BATCH_TASKS, MAX_PROMPT_CHARS, MAX_TASK_WAIT, Outcome, RemoteDelegation,
    STILL_RUNNING_NOTE, Server, Step, TASK_WAIT, asked_workspace, failure, invalid,
};
use crate::server::subthread_limit::StartingTask;

/// The code of the error a delegation over the subthread limit gets.
const SUBTHREAD_LIMIT_CODE: &str = "subthread_limit_reached";

/// Whether a task's thread may delegate tasks of its own: its parent let it (`canDelegate`),
/// or it's one of its agent's own subagents.
pub(super) fn may_delegate(task: &projects::Task) -> bool {
    task.can_delegate || task.is_agents_own()
}

impl Server {
    pub(super) fn delegate_task(&mut self, caller: Caller, arguments: &Arguments) -> Outcome {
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
        let asked = asked_workspace(arguments);
        let task = self.prepare_delegation(caller, parent, arguments, delegation, None)?;
        self.delegate(caller, parent, vec![task], move |server, mut tasks| {
            let task = tasks.pop().ok_or_else(|| invalid("task is required."))??;
            if let Some(timeout) = wait {
                return Ok(match server.wait_for_task(task, false)? {
                    Step::Wait(_) => Step::WaitAs {
                        timeout,
                        name: TASK_WAIT,
                        arguments: json!({"threadId": task.0}),
                    },
                    step => step,
                });
            }
            let mut result = server.task_result(task, false);
            server.note_made_workspace(&mut result, Some(task), asked.as_ref());
            result["note"] = json!(END_TURN_NOTE);
            Ok(Step::Done(result))
        })
    }

    /// A `agentz_subthread_start` in wait mode, after t3code's: done once the task has ended (its
    /// result then counts as delivered, so the parent isn't sent it again), or its agent asks
    /// a question or for an approval, which it can't go on without; or once the time is up
    /// (`waitTimedOut`), which leaves the task running.
    pub(super) fn wait_for_task(&mut self, task: ThreadId, timed_out: bool) -> Outcome {
        let ended = self
            .projects
            .thread(task)
            .and_then(|thread| thread.task.as_ref())
            .is_some_and(|task| task.outcome.is_some())
            && !self.reading_task_changes.contains(&task);
        let questions = self.pending_questions(task);
        // Not one of agentZ's own cards, which its agent goes on beside.
        let asks_approval = match self.relays.remote_task(task) {
            Some(remote) => remote.asks_approval,
            None => self
                .threads
                .get(&task)
                .is_some_and(|thread| !thread.state.permission_requests.is_empty()),
        };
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

    /// Several tasks started together, each with the shared `instructions` after its own
    /// task, as many as the limit has room for. The result lists them in order; one that
    /// wasn't started, over the limit or by another machine, has its error in its place.
    pub(super) fn delegate_tasks(&mut self, caller: Caller, arguments: &Arguments) -> Outcome {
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
        let asked: Vec<Option<AskedWorkspace>> = requests
            .iter()
            .map(|request| match request {
                Value::Object(request) => asked_workspace(&Arguments(request)),
                _ => None,
            })
            .collect();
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
        self.delegate(caller, parent, tasks, move |server, tasks| {
            let tasks: Vec<Value> = tasks
                .into_iter()
                .zip(asked)
                .map(|(task, asked)| match task {
                    Ok(task) => {
                        let mut result = server.task_result(task, false);
                        server.note_made_workspace(&mut result, Some(task), asked.as_ref());
                        result
                    }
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
        let mut spec = self.launch_spec(caller, arguments, "task")?;
        spec.prompt = Some(prompt.clone());
        Ok(Delegated::Here {
            spec,
            delegation,
            prompt,
        })
    }

    /// Starts the tasks together, the first of them that the limit has room for: those for
    /// other machines first, as their servers answer, then those here once their new
    /// workspaces are made. `answer` gets each one's thread, in order.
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
                } => match self.place_under_limit(parent) {
                    Ok(place) => Slot::Here {
                        place,
                        spec,
                        delegation,
                        prompt,
                    },
                    Err(limit) => Slot::OverLimit(limit),
                },
                Delegated::Elsewhere(remote) => match self.place_under_limit(parent) {
                    Ok(place) => {
                        elsewhere.push((index, place, self.start_elsewhere(remote)));
                        // Until its answer takes this place.
                        Slot::Started(Err(failure(
                            "orchestration_error",
                            "The other machine didn't answer.",
                        )))
                    }
                    Err(limit) => Slot::OverLimit(limit),
                },
            });
        }
        if elsewhere.is_empty() {
            return self.delegate_here(caller, parent, slots, answer);
        }
        Ok(Step::Then(
            async move {
                let started =
                    futures::future::join_all(elsewhere.into_iter().map(
                        |(index, place, started)| async move { (index, place, started.await) },
                    ))
                    .await;
                Box::new(move |server: &mut Server| {
                    for (index, place, started) in started {
                        if let Some(slot) = slots.get_mut(index) {
                            *slot = Slot::Started(started(server, parent));
                        }
                        // From here its subthread counts.
                        drop(place);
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
                Slot::Started(_) | Slot::OverLimit(_) => None,
            })
            .collect();
        self.with_folders(caller, placements, move |server, folders| {
            let mut folders = folders.into_iter();
            let mut told_what_runs = false;
            let tasks = slots
                .into_iter()
                .map(|slot| match slot {
                    Slot::Started(started) => started,
                    // The first says what runs, those that just started too, for all of them.
                    Slot::OverLimit(limit) => {
                        let refused = if told_what_runs {
                            failure(
                                SUBTHREAD_LIMIT_CODE,
                                format!("Not started either: over the same limit ({limit})."),
                            )
                        } else {
                            server.over_subthread_limit(parent, limit)
                        };
                        told_what_runs = true;
                        Err(refused)
                    }
                    Slot::Here {
                        place,
                        spec,
                        delegation,
                        prompt,
                    } => {
                        let started = server.start_task_here(
                            parent,
                            spec,
                            delegation,
                            prompt,
                            folders.next(),
                        );
                        // From here its subthread counts.
                        drop(place);
                        started
                    }
                })
                .collect();
            answer(server, tasks)
        })
    }

    /// Why a task over the limit wasn't started, and what the thread runs, so its agent can
    /// wait for one of those to end, stop one, or go on without the task.
    fn over_subthread_limit(&self, parent: ThreadId, limit: u32) -> Failure {
        let mut running: Vec<String> = self
            .running_tasks(parent)
            .iter()
            // The oldest first.
            .rev()
            .map(|task| format!("task {} ({})", task.id.0, task.title))
            .collect();
        let starting = self.starting_tasks(parent);
        if starting > 0 {
            running.push(format!("{starting} still starting"));
        }
        // Another machine may have failed to start the one that took the last place.
        if running.is_empty() {
            running.push("none any more".to_string());
        }
        failure(
            SUBTHREAD_LIMIT_CODE,
            format!(
                "Not started: this thread already runs as many subthreads at once as the user \
                 allows ({limit}). Running: {}. Wait for one to end (end the turn; its end wakes \
                 this thread) or stop one with agentz_subthread_cancel, then delegate this again, or go on \
                 without it.",
                running.join(", "),
            ),
        )
    }

    /// Adds the task's subthread, and starts it.
    fn start_task_here(
        &mut self,
        parent: ThreadId,
        spec: LaunchSpec,
        delegation: Delegation,
        prompt: String,
        folder: Option<Folder>,
    ) -> Result<ThreadId, Failure> {
        let agent_id = spec.agent_id.0.to_string();
        let task = self
            .projects
            .add_subthread(delegation.task(parent, prompt), Some(agent_id))
            .ok_or_else(|| failure("thread_not_found", "This thread was deleted."))?;
        // Otherwise the task works where its parent does.
        if let Some(Folder::Chosen(folder)) = folder {
            self.projects.set_thread_workspace(task, folder);
        }
        self.start_launched(task, ThreadCreator::Thread(parent), spec);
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
        // Something its agent left running can still call.
        if let Some(reason) = self.shut_by_move(parent) {
            return Err(failure("thread_moving", reason));
        }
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
        if !task.is_none_or(may_delegate) {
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
    /// parent's server follows it with `agentz_subthread_status`, so nobody here is told of its end.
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
        let mut spec = self.launch_spec(caller, arguments, "task")?;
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
}

/// What a delegation asks besides the task's thread: whether it may delegate in turn, and its
/// idempotency key.
pub(super) struct Delegation {
    can_delegate: bool,
    pub(super) client_request_id: Option<String>,
}

/// One task of a delegation, checked and ready to start.
pub(super) enum Delegated {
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
    /// Not started: the thread runs as many as this limit allows.
    OverLimit(u32),
    Here {
        place: StartingTask,
        spec: LaunchSpec,
        delegation: Delegation,
        prompt: String,
    },
}

impl Delegation {
    fn new(arguments: &Arguments) -> Result<Self, Failure> {
        Ok(Self {
            can_delegate: arguments.bool("canDelegate")?.unwrap_or(false),
            client_request_id: arguments.string("clientRequestId", 256)?.map(String::from),
        })
    }

    pub(super) fn task(&self, parent: ThreadId, prompt: String) -> Task {
        Task {
            parent,
            prompt,
            client_request_id: self.client_request_id.clone(),
            outcome: None,
            delivered: false,
            agent_session: None,
            runs_on: None,
            workflow: None,
            parent_machine: None,
            stoppable: false,
            can_delegate: self.can_delegate,
            changes: None,
        }
    }
}
