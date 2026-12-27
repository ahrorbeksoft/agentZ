//! The caller's delegated tasks once started: more work for one (`task_send`), cancelling it
//! (`task_cancel`), and its status and result (`task_status`).

use std::time::SystemTime;

use agentz_protocol::ConnectionId;
use agentz_protocol::accounts::AccountChoice;
use agentz_protocol::agents::AgentId;
use projects::{ProjectStore, Task, TaskEnd, TaskOutcome, ThreadCreator, ThreadId};
use serde_json::{Value, json};
use util::ResultExt as _;

use super::{
    Arguments, Caller, END_TURN_NOTE, Failure, FollowUp, MAX_PROMPT_CHARS, Outcome, Server, Step,
    failure, invalid, timestamp,
};

/// `task_send`'s arguments that switch the task's agent, account or model first.
const SWITCH_KEYS: [&str; 4] = ["agentId", "account", "model", "effort"];

impl Server {
    /// More work for a task the caller delegated, as a message from it: queued behind a
    /// running turn, or starting one. An ended task runs again, and its parent is told again
    /// once it ends.
    pub(super) fn task_send(&mut self, caller: Caller, arguments: &Arguments) -> Outcome {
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
        // Only the parent reaches its tasks here.
        if delegated.is_agents_own() {
            return Err(read_only_subagent(task, delegated.parent, true));
        }
        let switch = SWITCH_KEYS.iter().any(|key| arguments.0.contains_key(*key));
        if delegated.runs_on.is_some() {
            if switch {
                return Err(failure(
                    "thread_not_sendable",
                    "The task runs on another machine; it can't switch agents from here.",
                ));
            }
            return self.task_send_elsewhere(task, arguments);
        }
        if switch {
            if delegated.is_queued() {
                return Err(failure(
                    "thread_not_sendable",
                    "The task hasn't started yet; switch it once it has.",
                ));
            }
            self.switch_task(caller, task, arguments)?;
        }
        let from = caller.creator();
        let follow_up = FollowUp {
            text: message,
            from,
            task: None,
            question: None,
            mcp_notice: false,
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
        if self.can_steer_thread(task) {
            self.refuse_steering_into_question(task)?;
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

    /// Switches a task to the agent, account, model or effort `task_send` names, as the
    /// user's model picker does ([`Server::switch_agent`]): it goes on in the same thread and
    /// folder, a running turn first ending on the agent it started on. Unnamed, the agent is
    /// the task's own.
    fn switch_task(
        &mut self,
        caller: Caller,
        task: ThreadId,
        arguments: &Arguments,
    ) -> Result<(), Failure> {
        let mut named = arguments.0.clone();
        named.remove("message");
        if !named.contains_key("agentId") {
            let agent_id = self
                .projects
                .thread(task)
                .and_then(|thread| thread.agent_id.clone())
                .ok_or_else(|| failure("thread_not_sendable", "The task has no agent."))?;
            named.insert("agentId".to_string(), Value::String(agent_id));
        }
        let spec = self.launch_spec(caller, &Arguments(&named), "message")?;
        // The model before the effort and the caller's mode, since an agent's choices can
        // change with it.
        let config_options = spec
            .model
            .iter()
            .chain(&spec.effort)
            .chain(&spec.mode_option)
            .map(|(config_id, value)| (config_id.0.to_string(), value.clone()))
            .collect();
        self.switch_agent(
            task,
            spec.agent_id,
            AccountChoice::of(spec.account),
            config_options,
        )
        .map_err(|error| failure("thread_not_sendable", format!("{error:#}")))
    }

    /// A message steered into a turn that waits on a question never reaches the question
    /// (t3code's #52085), so it isn't sent: the caller reads and answers the question, or asks
    /// the user. Queued, a message goes once the question is answered.
    pub(super) fn refuse_steering_into_question(&self, thread_id: ThreadId) -> Result<(), Failure> {
        let questions = self.pending_questions(thread_id);
        if questions.is_empty() {
            return Ok(());
        }
        let request_ids: Vec<String> = questions.iter().map(u64::to_string).collect();
        Err(failure(
            "thread_not_sendable",
            format!(
                "Nothing was sent: thread {0} is waiting on a question, and a message cannot \
                 reach it. Read the question with agentz_pending_request action read, threadId \
                 {0}, and requestId {1}. Answer it with action respond only when the answer \
                 follows from the user's instructions; otherwise ask the user. Never guess an \
                 answer.",
                thread_id.0,
                request_ids.join(" or "),
            ),
        ))
    }

    /// Whether a message from another agent can steer `thread_id`'s running turn directly,
    /// without cutting in front of already queued follow-ups or a user prompt being read.
    pub(super) fn can_steer_thread(&self, thread_id: ThreadId) -> bool {
        !self.follow_ups.contains_key(&thread_id)
            && self.takes_steering_without_a_waiting_prompt(thread_id)
    }

    /// Whether a task's result can steer `thread_id`'s running turn. Results may pass the
    /// agents' messages already queued behind the turn, which still wait for it, but not a
    /// question: a message steered into a turn waiting on one never reaches it.
    pub(super) fn can_steer_task_notice(&self, thread_id: ThreadId) -> bool {
        self.pending_questions(thread_id).is_empty()
            && self.takes_steering_without_a_waiting_prompt(thread_id)
    }

    /// Whether messages can steer `thread_id`'s running turn directly, without cutting in
    /// front of a user prompt being read, or keeping the turn going past a queued message
    /// that has waited too long for it to end (`Queues::waited_too_long`).
    fn takes_steering_without_a_waiting_prompt(&self, thread_id: ThreadId) -> bool {
        !self.has_waiting_prompt(thread_id)
            && !self.queues.waited_too_long(thread_id, SystemTime::now())
            && self.takes_steering(thread_id)
    }

    /// Sends an agent's message into a running turn, keeping its creator attribution. It isn't
    /// the user's, so it doesn't show in the thread's queue: it shows in the thread once the
    /// agent takes it in.
    pub(super) fn steer_from_agent(
        &mut self,
        thread_id: ThreadId,
        text: String,
        from: ThreadCreator,
    ) -> Result<(), Failure> {
        self.update_thread(ConnectionId::Thread(thread_id), |thread| {
            thread.steer_from(text, from);
        })
        .map_err(|error| failure("orchestration_error", format!("{error:#}")))?;
        Ok(())
    }

    /// Makes an ended task running again, as more work was sent to it: its parent waits for it
    /// and is told of its new end.
    pub(in crate::server) fn reopen_task(&mut self, task: ThreadId) {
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

    pub(super) fn task_cancel(&mut self, caller: Caller, arguments: &Arguments) -> Outcome {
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

    /// Ends the task as cancelled, stops its agent's turn, or the background work it waits for
    /// once that has ended, and cancels its own tasks.
    pub(super) fn cancel_task(&mut self, task: ThreadId, reason: Option<String>) {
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
                    summary_cut: false,
                    end: TaskEnd::Cancelled,
                    summary: Some(summary),
                    ended_at: SystemTime::now(),
                });
                // The parent asked, so it isn't told again.
                task.delivered = true;
                task.queued = None;
            });
            self.stop_requested(thread_id);
            self.follow_ups.remove(&thread_id);
            if self
                .threads
                .get(&thread_id)
                .is_some_and(|thread| thread.is_working() || thread.is_waiting())
            {
                self.update_thread(ConnectionId::Thread(thread_id), |thread| {
                    if thread.is_working() {
                        thread.cancel()
                    } else {
                        thread.stop_awaited_background()
                    }
                })
                .log_err();
            }
        }
    }

    /// Stops every task the thread delegated that hasn't ended, as t3code's Stop on a parent
    /// stops its subagents (`cascadeTerminalizeRunOwnedSubagents`). The user stopped them, so
    /// the parent isn't told.
    pub(in crate::server) fn cancel_subthreads(&mut self, parent: ThreadId) {
        let tasks: Vec<ThreadId> = self
            .projects
            .subthreads(parent)
            .iter()
            .map(|thread| thread.id)
            .collect();
        for task in tasks {
            self.cancel_task(
                task,
                Some("Stopped with the thread that delegated it.".to_string()),
            );
        }
    }

    /// A task the caller delegated.
    pub(super) fn task(&self, caller: Caller, task: Option<ThreadId>) -> Result<ThreadId, Failure> {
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
    pub(super) fn task_result(&mut self, task: ThreadId, acknowledge: bool) -> Value {
        let (status, work_state) = self.task_status(task);
        let thread_status = self.task_thread_status(task);
        let Some(thread) = self.projects.thread(task) else {
            return json!({"taskId": task.0, "status": "cancelled"});
        };
        let Some(delegated) = thread.task.as_ref() else {
            return json!({"taskId": task.0});
        };
        // Only a running task's question: an ended task's thread may ask in a later turn.
        let pending_questions = if delegated.outcome.is_none() {
            self.task_questions(task)
        } else {
            Vec::new()
        };
        let has_pending_question = delegated.outcome.is_none()
            && (!pending_questions.is_empty() || thread_status == "waiting_for_input");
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
            "pendingRequestIds": pending_questions,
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
    pub(super) fn task_thread_status(&self, task: ThreadId) -> &'static str {
        match self.relays.remote_task(task) {
            Some(remote) => remote.thread_status,
            None => self.thread_status(task),
        }
    }

    /// The thread has delegated tasks that are running, or have ended without it hearing.
    pub(in crate::server) fn has_unannounced_tasks(&self, thread_id: ThreadId) -> bool {
        self.projects.subthreads(thread_id).iter().any(|thread| {
            thread
                .task
                .as_ref()
                .is_some_and(|task| task.outcome.is_none() || !task.delivered)
        })
    }
}

/// Ends the tasks that were running when the server last stopped, but those that `go_on` (their
/// agents handed over, or continued after the restart). Their parents are told once it's
/// running again. The agent's own subagents go on if their agent was handed over, and end
/// with it otherwise; tasks on other machines went on there.
pub(in crate::server) fn interrupt_unfinished_tasks(
    projects: &mut ProjectStore,
    go_on: impl Fn(ThreadId) -> bool,
) {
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
            }) && !go_on(thread.id)
        })
        .map(|thread| thread.id)
        .collect();
    for task in unfinished {
        projects.update_task(task, |task| {
            task.outcome = Some(TaskOutcome {
                summary_cut: false,
                end: TaskEnd::Interrupted,
                summary: Some("agentZ's server stopped while the task was running.".to_string()),
                ended_at: SystemTime::now(),
            });
        });
    }
}

/// Why a message to a subagent an agent runs itself wasn't sent, as t3code words it (#52350):
/// it takes no messages, and its work changes through its parent.
pub(super) fn read_only_subagent(
    thread_id: ThreadId,
    parent: ThreadId,
    caller_is_parent: bool,
) -> Failure {
    let next = if caller_is_parent {
        " It is your own subagent: use your agent's own subagent tool if it can still reach it."
            .to_string()
    } else {
        format!(
            " To change its work, message its parent thread {}.",
            parent.0
        )
    };
    failure(
        "thread_not_sendable",
        format!(
            "Nothing was sent: thread {} is a subagent its agent runs, so it is read-only. Do \
             not send to it again. agentz_thread_read shows its work.{next}",
            thread_id.0
        ),
    )
}
