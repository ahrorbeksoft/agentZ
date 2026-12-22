//! A task delegated to a subthread, and how it ended.

use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use crate::ThreadId;

/// A task delegated to a subthread, and its result once it ends.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Task {
    pub parent: ThreadId,
    /// What the task's agent was asked to do, its only prompt from the parent.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub prompt: String,
    /// The parent's idempotency key, so a retried delegation finds this task.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_request_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome: Option<TaskOutcome>,
    /// The parent has the outcome: it waited for it, read it, cancelled the task, or its agent
    /// took word that it ended.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub delivered: bool,
    /// Set on the agent's own subagent, by its session under the parent's (Claude Agent's
    /// subagent sessions): the parent's agent runs it and hears its end itself, so it has no
    /// agent of its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_session: Option<String>,
    /// Set on a task delegated to another machine: its thread works there, and this one, which
    /// has no agent of its own, stands for it under the parent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runs_on: Option<RemoteThread>,
    /// Set on a task delegated from another machine, by the name the app gives that machine:
    /// `parent` is a thread there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_machine: Option<String>,
    /// Set on the agent's own subagent that its agent lets agentZ stop (ACP's subagent
    /// `cancel` capability).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub stoppable: bool,
    /// Set while the task waits for its turn: its parent already runs as many subthreads as
    /// the server's limit allows. It starts, in order, as others end.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub queued: Option<QueuedStart>,
    /// The parent let it delegate tasks of its own (`canDelegate`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub can_delegate: bool,
    /// What its thread changed, from its checkpoints, as of its end. `None` while it runs,
    /// and when it couldn't be read: outside git, or before this was kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changes: Option<TaskChanges>,
    /// When it started after waiting its turn ([`Task::queued`]). One that never waited
    /// started as it was delegated, its thread's `created_at`.
    #[serde(
        default,
        with = "crate::millis::option",
        skip_serializing_if = "Option::is_none"
    )]
    pub started_at: Option<SystemTime>,
}

/// How a queued task starts once its turn comes: the settings it was delegated with, which
/// its agent only takes as it starts.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueuedStart {
    /// The model's setting and value.
    #[serde(default)]
    pub model: Option<(String, String)>,
    /// The effort's setting and value.
    #[serde(default)]
    pub effort: Option<(String, String)>,
    /// The parent's mode, which it may not go beyond.
    #[serde(default)]
    pub mode: Option<String>,
    /// The parent's mode, for agents that keep it in a setting: the setting and value.
    #[serde(default)]
    pub mode_option: Option<(String, String)>,
}

/// The files a task's thread changed over its turns, as its changes panel counts them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskChanges {
    pub files: u32,
    pub additions: u32,
    pub deletions: u32,
}

/// A thread on another machine, by the name the app gives that machine.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteThread {
    pub machine: String,
    pub thread: ThreadId,
}

impl Task {
    /// One of the parent's agent's own subagents ([`Task::agent_session`]).
    pub fn is_agents_own(&self) -> bool {
        self.agent_session.is_some()
    }

    /// Counted with the parent's subthreads in the sidebar: the agent's own only while they run.
    pub fn is_listed(&self) -> bool {
        !self.is_agents_own() || self.outcome.is_none()
    }

    /// Whether it runs and can be stopped: the agent's own subagent only when its agent lets
    /// agentZ stop it.
    pub fn can_stop(&self) -> bool {
        self.outcome.is_none() && (!self.is_agents_own() || self.stoppable)
    }

    /// When it started working: after its wait, or as it was delegated (`delegated_at`, its
    /// thread's `created_at`).
    pub fn started_at(&self, delegated_at: Option<SystemTime>) -> Option<SystemTime> {
        self.started_at.or(delegated_at)
    }

    /// Waiting for its turn to start ([`Task::queued`]).
    pub fn is_queued(&self) -> bool {
        self.outcome.is_none() && self.queued.is_some()
    }

    /// Makes it the task clients get with the projects: without its prompt, which its thread
    /// shows as its first message, and with only the first line of its result, for the rows
    /// that show that. Each thread's task went whole with every snapshot: most of a long-used
    /// machine's projects, megabytes. Clients ask for a result whole where they show it.
    pub fn make_lean(&mut self) {
        self.prompt = String::new();
        let Some(outcome) = &mut self.outcome else {
            return;
        };
        let Some(summary) = &mut outcome.summary else {
            return;
        };
        let start = summary.len() - summary.trim_start().len();
        let line_end = summary[start..]
            .find('\n')
            .map_or(summary.len(), |end| start + end);
        let mut end = line_end.min(start + SUMMARY_PREVIEW_LIMIT);
        while !summary.is_char_boundary(end) {
            end -= 1;
        }
        if end < summary.len() {
            *summary = summary[start..end].to_string();
            outcome.summary_cut = true;
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TaskOutcome {
    pub end: TaskEnd,
    /// The task's result: the agent's last message, or the error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    #[serde(with = "crate::millis")]
    pub ended_at: SystemTime,
    /// `summary` is only its first line, as clients get it with the projects
    /// ([`Task::make_lean`]). Never set in the store.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub summary_cut: bool,
}

/// The most of a task's summary clients get with the projects, in bytes.
const SUMMARY_PREVIEW_LIMIT: usize = 240;

/// How a delegated task ended, with t3code's terminal task statuses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskEnd {
    Completed,
    Failed,
    /// Stopped by the parent.
    Cancelled,
    /// Stopped some other way: by the user, or because the server stopped.
    Interrupted,
}

impl TaskEnd {
    pub fn as_str(self) -> &'static str {
        match self {
            TaskEnd::Completed => "completed",
            TaskEnd::Failed => "failed",
            TaskEnd::Cancelled => "cancelled",
            TaskEnd::Interrupted => "interrupted",
        }
    }

    /// The end [`Self::as_str`] names.
    pub fn parse(status: &str) -> Option<Self> {
        [
            TaskEnd::Completed,
            TaskEnd::Failed,
            TaskEnd::Cancelled,
            TaskEnd::Interrupted,
        ]
        .into_iter()
        .find(|end| end.as_str() == status)
    }
}

/// How a task's name starts the notice that tells its parent it ended, before its title and
/// the facts of its end: "Delegated task 4 (Fix the tests) [failed, 3m 12s, …]".
pub fn notice_label(task: ThreadId) -> String {
    format!("Delegated task {}", task.0)
}

/// How the notice that told a parent its tasks ended (`notice`, the message it got) says
/// `task` ended then: the first of the facts after its name. The task may have been sent more
/// work since, and run again or ended otherwise. `None` when the notice doesn't say.
pub fn announced_end(notice: &str, task: ThreadId) -> Option<TaskEnd> {
    let label = notice_label(task);
    let line = notice.lines().find(|line| {
        line.strip_prefix(&label)
            .is_some_and(|rest| rest.starts_with([' ', '.', ':']))
    })?;
    // The facts come last on the line; a title may have brackets of its own.
    line.rmatch_indices(" [").find_map(|(at, _)| {
        let facts = &line[at + 2..];
        TaskEnd::parse(facts.split([',', ']']).next()?)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clients_get_a_task_without_its_prompt_and_with_its_results_first_line() {
        let mut task: Task = serde_json::from_value(serde_json::json!({
            "parent": 1,
            "prompt": "Fix the tests",
            "outcome": {"end": "completed", "summary": "\n\n**Done.** All green.\n\nDetails…",
                        "ended_at": 1_765_000_000_123_u64},
        }))
        .expect("a task");
        let whole = task.clone();
        task.make_lean();
        assert_eq!(task.prompt, "");
        let outcome = task.outcome.as_ref().expect("an outcome");
        assert_eq!(outcome.summary.as_deref(), Some("**Done.** All green."));
        assert!(outcome.summary_cut);
        assert_eq!(
            outcome.ended_at,
            whole.outcome.as_ref().expect("an outcome").ended_at
        );

        // A one-line result goes whole, and the lean task leaves out what it doesn't have.
        let mut short = whole;
        if let Some(outcome) = &mut short.outcome {
            outcome.summary = Some("Done.".into());
        }
        short.make_lean();
        let outcome = short.outcome.as_ref().expect("an outcome");
        assert!(!outcome.summary_cut);
        let json = serde_json::to_string(&short).expect("encodes");
        assert_eq!(
            json,
            r#"{"parent":1,"outcome":{"end":"completed","summary":"Done.","ended_at":1765000000123}}"#
        );
    }

    #[test]
    fn reads_how_a_notice_says_each_task_ended() {
        let notice = "Delegated task 384 (Server updates [by restart] (Windows 8 A)) [failed, 2h 7m, \
                      29 files changed +1913 -153, branch agentz/3d0c408b]:\nInternal error\n\n\
                      Delegated task 38 [completed, 1m 2s]. Use task_status with taskId 38 to \
                      read the result.\n\n\
                      Delegated task 5 reached a terminal state. Use task_status with taskId 5 \
                      to read the result.";
        assert_eq!(announced_end(notice, ThreadId(384)), Some(TaskEnd::Failed));
        assert_eq!(
            announced_end(notice, ThreadId(38)),
            Some(TaskEnd::Completed)
        );
        assert_eq!(announced_end(notice, ThreadId(5)), None);
        assert_eq!(announced_end(notice, ThreadId(3)), None);
    }
}
