//! What a thread hears of its tasks: the messages queued for it, the results of tasks that
//! ended, and the questions they wait on. Results go into a running turn their agent takes
//! messages into; the rest wait for the turn to end. A task waiting its turn starts here once
//! its parent has room for it.

use std::time::{Duration, SystemTime};

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::ConnectionId;
use agentz_protocol::agents::AgentId;
use agentz_protocol::diff::{DiffScope, DiffStatus};
use agentz_protocol::thread::ConnectionStatus;
use futures::future::BoxFuture;
use projects::{Task, TaskChanges, TaskEnd, TaskOutcome, ThreadCreator, ThreadId};
use serde_json::Value;

use super::{
    ClientId, Failure, FollowUp, Input, LaunchSpec, MAX_LAST_MESSAGE_CHARS,
    MAX_NOTICE_RESULT_BYTES, Placement, Server, last_agent_message, tool_result, truncate,
};

impl Server {
    /// Sends agents' queued messages to threads whose turn has ended, and task results into
    /// running turns their agents take messages into.
    pub(in crate::server) fn send_follow_ups(&mut self) {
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
                let record = self.projects.thread(thread_id);
                let queued = record
                    .and_then(|thread| thread.task.as_ref())
                    .is_some_and(Task::is_queued);
                if record.is_none_or(|thread| thread.archived_at.is_some()) {
                    self.follow_ups.remove(&thread_id);
                } else if !queued {
                    self.keep_only_notices(thread_id);
                }
                continue;
            };
            // Handed to the next server with the thread.
            if thread.is_paused() {
                continue;
            }
            // Tasks' results go into a running turn when the agent takes messages into it, so
            // it goes on with them; other messages, and results to any other agent, wait for
            // the turn to end.
            let steers = self.can_steer_task_notice(thread_id);
            match thread.status() {
                ConnectionStatus::Failed(_) => {
                    self.keep_only_notices(thread_id);
                    continue;
                }
                ConnectionStatus::Ready if !thread.is_working() && !thread.waits_for_resend() => {}
                ConnectionStatus::Ready if steers => {}
                _ => continue,
            }
            let Some(queue) = self.follow_ups.get_mut(&thread_id) else {
                continue;
            };
            // A turn that takes steering takes a task's notice — and a sign-in's,
            // which goes the same way though it announces no task.
            let follow_up = if steers {
                if !queue
                    .iter()
                    .any(|follow_up| follow_up.task.is_some() || follow_up.mcp_notice)
                {
                    continue;
                }
                queue
                    .iter()
                    .position(|follow_up| follow_up.task.is_some() || follow_up.mcp_notice)
                    .and_then(|position| queue.remove(position))
            } else {
                queue.pop_front()
            };
            let Some(follow_up) = follow_up else {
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
            // A continuation a restart cut short before the agent answered goes again, shown
            // once.
            let again = from == ThreadCreator::Server && self.take_shown_continuation(thread_id);
            let Some(thread) = self.threads.get_mut(&thread_id) else {
                continue;
            };
            // The tasks count as told once the agent has the notice
            // (`AgentThreadEvent::TaskNoticeSent`), not while it waits in the thread or in
            // the turn: a restart then would lose it.
            if again {
                thread.send_again_from(text, from);
            } else if follow_up.mcp_notice {
                if steers {
                    thread.steer_task_notice(text, from, Vec::new());
                } else {
                    thread.send_task_notice(text, from, Vec::new());
                }
            } else if ended_tasks.is_empty() {
                thread.send_from(text, from);
            } else if steers {
                // Not the user's message, so not in their queue: it shows in the thread once
                // the agent takes it in.
                thread.steer_task_notice(text, from, ended_tasks);
            } else {
                thread.send_task_notice(text, from, ended_tasks);
            }
            self.thread_changed(ConnectionId::Thread(thread_id));
        }
        self.follow_ups.retain(|_, queue| !queue.is_empty());
    }

    /// Drops the messages queued for a thread whose agent stopped, but for what the user did
    /// about a call of its, which nothing else tells it: that waits for the agent to be started
    /// again. Returns how many were dropped.
    pub(super) fn keep_only_notices(&mut self, thread_id: ThreadId) -> usize {
        let Some(queue) = self.follow_ups.get_mut(&thread_id) else {
            return 0;
        };
        let queued = queue.len();
        queue.retain(|follow_up| follow_up.mcp_notice);
        let kept = queue.len();
        if kept == 0 {
            self.follow_ups.remove(&thread_id);
        }
        queued - kept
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
                let mut label = projects::notice_label(task);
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

    /// Ends the tasks whose subthread is done, as its state shows: idle, waiting on nothing
    /// it goes on with, with its own tasks ended and announced to it.
    pub(in crate::server) fn finish_tasks(&mut self) {
        self.reopen_tasks_at_work();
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
                // Its agent starts once this server has taken over from the one before.
                && !self.restarts.will_continue(thread.id)
            })
            .map(|thread| thread.id)
            .collect();
        for task in unfinished {
            let goes_on = self.task_goes_on(task);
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
                            && !goes_on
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
                self.left_running_since.remove(&task);
                self.projects.update_task(task, |task| {
                    task.outcome = Some(TaskOutcome {
                        summary_cut: false,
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
    pub(in crate::server) fn start_queued_tasks(&mut self) {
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
            if self.at_subthread_limit(parent) {
                continue;
            }
            self.start_queued(task);
        }
    }

    /// The parent's tasks that count toward the limit: those agentZ started, here or on
    /// another machine, that haven't ended.
    pub(in crate::server) fn running_tasks(&self, parent: ThreadId) -> usize {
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
        self.projects.update_task(task, |task| {
            task.queued = None;
            task.started_at = Some(std::time::SystemTime::now());
        });
        self.start_launched(task, ThreadCreator::Thread(parent), spec);
    }

    /// Queues word of each ended task the parent doesn't have yet, starting the parent's agent
    /// if needed.
    pub(in crate::server) fn announce_finished_tasks(&mut self) {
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
                    mcp_notice: false,
                });
        }
    }

    /// Wakes the parent of each task whose agent asked a question it waits on, as t3code's
    /// `DelegatedTaskQuestionReactor` does: a message, once the parent's turn has ended, that
    /// says how to read and answer it (`agentz_pending_request`), unless the question was
    /// answered or dismissed by then. Each question is told once; a `delegate_task` waiting
    /// for its task tells it itself.
    pub(in crate::server) fn tell_parents_of_questions(&mut self) {
        let asking: Vec<(ThreadId, ThreadId, Vec<u64>)> = self
            .projects
            .threads()
            .iter()
            .filter_map(|thread| {
                let task = thread.task.as_ref()?;
                // A task here for another machine's thread is that machine's to tell of.
                if task.outcome.is_some() || task.is_agents_own() || task.parent_machine.is_some() {
                    return None;
                }
                let questions = self.task_questions(thread.id);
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
                        mcp_notice: false,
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
    pub(super) fn pending_questions(&self, thread_id: ThreadId) -> Vec<u64> {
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

    /// The questions a task's agent waits on: there, for a task on another machine.
    pub(super) fn task_questions(&self, task: ThreadId) -> Vec<u64> {
        let runs_elsewhere = self
            .projects
            .thread(task)
            .is_some_and(|thread| thread.runs_on().is_some());
        if runs_elsewhere {
            self.relays.remote_questions(task)
        } else {
            self.pending_questions(task)
        }
    }

    fn question_pending(&self, thread_id: ThreadId, question: u64) -> bool {
        let ended = self
            .projects
            .thread(thread_id)
            .and_then(|thread| thread.task.as_ref())
            .is_some_and(|task| task.outcome.is_some());
        !ended && self.task_questions(thread_id).contains(&question)
    }

    pub(super) fn answer_in_background(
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
