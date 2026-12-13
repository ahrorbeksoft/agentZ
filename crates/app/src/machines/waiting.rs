//! The threads waiting for the user across the machines: a permission or an answer, or a
//! finished turn this client hasn't seen, oldest first for the title bar's Waiting list
//! (`design/next-ideas`, topic 3 B).

use std::time::SystemTime;

use gpui::App;
use projects::{Project, Thread};

use super::{Machines, ThreadKey};
use crate::project_store::ThreadStatus;

/// A thread in the Waiting list. `since` is when its turn started waiting on the user: the
/// server's `busy_since` for a permission or question, and the turn's completion for one not
/// yet seen. A snapshot missing `busy_since` falls back to the thread's activity rather than
/// dropping what it knows waits.
#[derive(Clone, Debug)]
pub(crate) struct WaitingThread {
    pub(crate) key: ThreadKey,
    pub(crate) thread: Thread,
    pub(crate) project: Option<Project>,
    pub(crate) status: ThreadStatus,
    pub(crate) since: SystemTime,
}

impl Machines {
    /// Every thread waiting for the user, across projects and machines, oldest first.
    /// Subthreads are left out: their requests are answered from their parent. So is a
    /// subchat waiting for an answer, which its parent's status already stands for; one
    /// finished unseen is listed itself, since finishing it doesn't finish its parent.
    /// Plain shells and drafts have no agent's turn to wait on; everything else is listed
    /// wherever it lives, even one archived, hidden with chats, or in Workspaces: putting it
    /// away doesn't answer what it asks or show what it finished.
    pub(crate) fn waiting_for_user(&self, cx: &App) -> Vec<WaitingThread> {
        let mut waiting = Vec::new();
        for client in &self.clients {
            let client = client.read(cx);
            let machine = client.machine();
            let store = client.projects().read(cx);
            for thread in store.threads() {
                let is_shell =
                    thread.terminal.is_some() && store.terminal_agent(thread.id).is_none();
                if thread.task.is_some() || thread.is_draft || is_shell {
                    continue;
                }
                let Some(status) = store.thread_status(thread.id) else {
                    continue;
                };
                if !matches!(
                    status,
                    ThreadStatus::PendingApproval
                        | ThreadStatus::AwaitingInput
                        | ThreadStatus::Completed
                ) || (thread.is_subchat() && status != ThreadStatus::Completed)
                {
                    continue;
                }
                let since = match status {
                    ThreadStatus::Completed => thread.completed_at,
                    ThreadStatus::PendingApproval | ThreadStatus::AwaitingInput => store
                        .thread_and_subthreads(thread.id)
                        .into_iter()
                        .filter_map(|id| store.busy_since(id))
                        .min(),
                    ThreadStatus::Working | ThreadStatus::Waiting => None,
                }
                .or(thread.last_activity_at)
                .or(thread.created_at)
                .unwrap_or_else(crate::clock::now);
                waiting.push(WaitingThread {
                    key: ThreadKey {
                        machine,
                        thread: thread.id,
                    },
                    thread: thread.clone(),
                    project: self
                        .thread_project(machine, thread, cx)
                        .and_then(|project| store.project(project).cloned()),
                    status,
                    since,
                });
            }
        }
        waiting.sort_by(|a, b| {
            a.since
                .cmp(&b.since)
                .then(a.key.machine.cmp(&b.key.machine))
                .then(a.key.thread.cmp(&b.key.thread))
        });
        waiting
    }
}
