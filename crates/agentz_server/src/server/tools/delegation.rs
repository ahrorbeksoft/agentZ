//! Delegating tasks (`delegate_task`, `delegate_tasks`): each runs in a subthread of the
//! caller's thread, on this machine or another, and waits its turn when the parent already
//! runs as many as it may.

use std::time::Duration;

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::subthread_roles::TaskRole;
use futures::FutureExt as _;
use projects::{QueuedStart, RemoteThread, Task, ThreadCreator, ThreadId};
use serde_json::{Value, json};

use super::{
    Arguments, Caller, Continuation, END_TURN_NOTE, Failure, Folder, LaunchSpec, MAX_BATCH_TASKS,
    MAX_PROMPT_CHARS, MAX_TASK_WAIT, Outcome, RemoteDelegation, STILL_RUNNING_NOTE, Server, Step,
    TASK_WAIT, failure, invalid,
};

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
    pub(super) fn wait_for_task(&mut self, task: ThreadId, timed_out: bool) -> Outcome {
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

    /// Several tasks started together, each with the shared `instructions` after its own
    /// task. The result lists them in order; one that couldn't start on another machine has
    /// its error in its place.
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
                .rename_thread(task, crate::server::thread_title_from_prompt(&prompt)),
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
}

/// What a delegation asks besides the task's thread: the task's role, whether it may
/// delegate in turn, and its idempotency key.
pub(super) struct Delegation {
    /// `None` when the parent gave none, which is [`TaskRole::General`].
    pub(super) role: Option<TaskRole>,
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

    pub(super) fn task(&self, parent: ThreadId, prompt: String) -> Task {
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
