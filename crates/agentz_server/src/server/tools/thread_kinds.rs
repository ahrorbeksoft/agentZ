//! What a thread is and how it stands, as the thread tools say it: a main thread, or one under
//! another (a subthread an agent delegated, a subchat opened beside it), and whether it's
//! active, snoozed or archived. The list keeps to main threads, as the sidebar does; those under
//! one are listed by its id.

use std::time::SystemTime;

use projects::{Thread, ThreadId, is_indefinite};
use serde_json::{Value, json};

use super::{Server, timestamp};

/// The states a list can be asked for; the first is the one without asking.
pub(super) const STATES: [&str; 4] = ["active", "snoozed", "archived", "any"];

/// What the thread is.
pub(super) fn kind(thread: &Thread) -> &'static str {
    if thread.task.is_some() {
        "subthread"
    } else if thread.is_subchat() {
        "subchat"
    } else if thread.terminal.is_some() {
        "terminal"
    } else if thread.forked_from.is_some() {
        "fork"
    } else {
        "thread"
    }
}

impl Server {
    /// Whether it's active, snoozed or archived.
    pub(super) fn thread_state(&self, thread: &Thread) -> &'static str {
        if thread.archived_at.is_some() {
            "archived"
        } else if self
            .projects
            .is_thread_snoozed(thread.id, SystemTime::now())
        {
            "snoozed"
        } else {
            "active"
        }
    }

    /// Whether the thread stands by itself, as in the sidebar: a subthread never does, and a
    /// subchat only once the thread it was opened beside is gone.
    pub(super) fn is_main_thread(&self, thread: &Thread) -> bool {
        thread.task.is_none()
            && thread
                .parent()
                .is_none_or(|parent| self.projects.thread(parent).is_none())
    }

    /// Adds what the thread is, how it stands, and what's under it.
    pub(super) fn describe_kind(&self, thread: &Thread, summary: &mut Value) {
        let state = self.thread_state(thread);
        summary["kind"] = json!(kind(thread));
        summary["state"] = json!(state);
        if let Some(until) = thread.snoozed_until.filter(|_| state == "snoozed") {
            summary["snoozedUntil"] = match is_indefinite(until) {
                true => json!("woken by the user"),
                false => json!(timestamp(until)),
            };
        }
        if let Some(fork) = &thread.forked_from {
            summary["forkedFromThreadId"] = json!(fork.thread.0);
        }
        let under: Vec<&Thread> = self.threads_under(thread.id).collect();
        for (name, kind_there) in [("subthreads", "subthread"), ("subchats", "subchat")] {
            let count = under.iter().filter(|it| kind(it) == kind_there).count();
            if count > 0 {
                summary[name] = json!(count);
            }
        }
    }

    /// The subthreads and subchats of the thread.
    pub(super) fn threads_under(&self, thread_id: ThreadId) -> impl Iterator<Item = &Thread> {
        self.projects
            .threads()
            .iter()
            .filter(move |thread| thread.parent() == Some(thread_id) && !thread.has_moved())
    }
}
