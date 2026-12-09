//! A task's agent that goes on past its turn by itself, where ACP v1 doesn't say so (v2's
//! waiting is [`AgentThread::is_waiting`], which [`Server::is_busy`] counts): its task isn't
//! ended while what the agent sends with no prompt, or a tool call its turn left running,
//! shows it still works, and one that ended is opened again once its agent goes on, so its
//! parent hears the result it goes on to.

use std::time::{Duration, Instant, SystemTime};

use agent_thread::AgentThread;
use projects::{TaskEnd, ThreadId};

use super::Server;

/// How long a tool call a task's turn left running holds its end. An agent may leave one
/// running for good, which would hold its parent forever.
const LEFT_RUNNING_LIMIT: Duration = Duration::from_secs(10 * 60);

impl Server {
    /// Whether the task's agent may still go on by itself, past its turn: it sent work with
    /// no prompt it hasn't ended, or its turn left a tool call running. Looks again when that
    /// runs out.
    pub(super) fn task_goes_on(&mut self, task: ThreadId) -> bool {
        let Some(thread) = self.threads.get(&task) else {
            self.left_running_since.remove(&task);
            return false;
        };
        let now = Instant::now();
        let mut look_again: Option<Instant> = None;
        if let Some(until) = thread.unprompted_work_due_until() {
            let left = until.duration_since(SystemTime::now()).unwrap_or_default();
            look_again = Some(now + left);
        }
        if thread.left_tool_calls_running() {
            let until = *self.left_running_since.entry(task).or_insert(now) + LEFT_RUNNING_LIMIT;
            if until > now {
                look_again = Some(look_again.map_or(until, |at| at.min(until)));
            }
        } else {
            self.left_running_since.remove(&task);
        }
        let Some(at) = look_again else {
            return false;
        };
        self.look_at_tasks_at(at);
        true
    }

    fn look_at_tasks_at(&mut self, at: Instant) {
        if self
            .tasks_looked_at
            .is_some_and(|scheduled| scheduled <= at)
        {
            return;
        }
        self.tasks_looked_at = Some(at);
        // Every batch ends with `finish_tasks`.
        self.spawn_then(
            tokio::time::sleep_until(tokio::time::Instant::from_std(at)),
            move |server, ()| {
                if server.tasks_looked_at == Some(at) {
                    server.tasks_looked_at = None;
                }
            },
        );
    }

    /// Opens again the completed tasks whose agent went on by itself since: on v1 Claude
    /// Agent ends its turn while a background command runs and starts another once it ends.
    /// Their parent is told again once they end, with what the agent went on to; word of the
    /// earlier end it hasn't had is dropped.
    pub(super) fn reopen_tasks_at_work(&mut self) {
        let at_work: Vec<ThreadId> = self
            .projects
            .threads()
            .iter()
            .filter_map(|thread| {
                let task = thread.task.as_ref()?;
                let outcome = task.outcome.as_ref()?;
                // One stopped or failed has no result to go on with.
                let reopens = outcome.end == TaskEnd::Completed
                    && !task.is_agents_own()
                    && task.runs_on.is_none()
                    && self
                        .threads
                        .get(&thread.id)
                        .and_then(AgentThread::unprompted_work_at)
                        .is_some_and(|at| at > outcome.ended_at);
                reopens.then_some(thread.id)
            })
            .collect();
        for task in at_work {
            log::info!("task {}'s agent went on by itself after it ended", task.0);
            self.reopen_task(task);
        }
    }
}
