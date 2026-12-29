//! Taking the server's changes to the projects and threads, and noticing the threads that
//! need the user's attention after them: a turn finished or failed, a permission or input
//! asked for, or a turn ended with background work going on.

use std::time::SystemTime;

use collections::HashMap;
use gpui::Context;
use projects::{ProjectsSnapshot, ProjectsUpdate, ThreadId, TurnFailure};

use super::{ProjectStore, ProjectStoreEvent, ThreadStatus};

/// What a thread was before a change, for the threads it may have changed.
struct Before {
    blocked: bool,
    awaiting_input: bool,
    working: bool,
    waiting: bool,
    completed_at: Option<SystemTime>,
    failure: Option<TurnFailure>,
}

impl ProjectStore {
    /// Makes the server's change to the projects it last sent, in place.
    pub(crate) fn apply_update(&mut self, update: ProjectsUpdate, cx: &mut Context<Self>) {
        // Only these can need attention after it: the others' states and threads are as
        // they were.
        let candidates = update
            .changed
            .threads
            .iter()
            .map(|thread| thread.id)
            .chain(update.changed.blocked_threads.iter().copied())
            .chain(update.changed.awaiting_input_threads.iter().copied())
            .chain(update.changed.waiting_threads.iter().copied());
        let before = self.before(candidates);
        self.store.apply_update(update);
        self.changed(before, cx);
    }

    /// The projects kept from before, shown until the server's come: they aren't the first
    /// the server sent, so its changes from them aren't news.
    pub(crate) fn set_kept_snapshot(&mut self, snapshot: ProjectsSnapshot, cx: &mut Context<Self>) {
        self.store.replace_with_snapshot(snapshot);
        cx.notify();
    }

    /// The projects and threads as the app holds them.
    pub(crate) fn snapshot(&self) -> ProjectsSnapshot {
        self.store.snapshot()
    }

    pub(crate) fn set_snapshot(&mut self, snapshot: ProjectsSnapshot, cx: &mut Context<Self>) {
        let before = self.before(snapshot.threads.iter().map(|thread| thread.id));
        self.store.replace_with_snapshot(snapshot);
        self.changed(before, cx);
    }

    fn before(&self, candidates: impl Iterator<Item = ThreadId>) -> HashMap<ThreadId, Before> {
        let store = &self.store;
        candidates
            .map(|id| {
                let before = Before {
                    blocked: store.is_thread_blocked(id),
                    awaiting_input: store.is_thread_awaiting_input(id),
                    working: store.is_thread_working(id),
                    waiting: store.is_thread_waiting(id),
                    completed_at: store.thread(id).and_then(|thread| thread.completed_at),
                    failure: store.thread(id).and_then(|thread| thread.failure),
                };
                (id, before)
            })
            .collect()
    }

    fn changed(&mut self, before: HashMap<ThreadId, Before>, cx: &mut Context<Self>) {
        // The first snapshot only shows where things are; changes after it are news.
        if std::mem::replace(&mut self.has_snapshot, true) && !before.is_empty() {
            self.notice_attention(&before, cx);
        }
        self.schedule_wake(cx);
        cx.notify();
    }

    fn notice_attention(&self, before: &HashMap<ThreadId, Before>, cx: &mut Context<Self>) {
        let store = &self.store;
        // In the store's order, as the threads are listed.
        for thread in store.threads() {
            let Some(was) = before.get(&thread.id) else {
                continue;
            };
            let became_blocked = store.is_thread_blocked(thread.id) && !was.blocked;
            let became_awaiting_input =
                store.is_thread_awaiting_input(thread.id) && !was.awaiting_input;
            // A subthread is its parent's business: its requests show on its top-level
            // thread without a sound, and its end reaches the parent, which completes
            // after its last subthread.
            if thread.task.is_some() {
                continue;
            }
            let completed = !store.is_thread_working(thread.id)
                && thread.completed_at.is_some()
                && thread.completed_at != was.completed_at
                // A failed turn was told as it failed; this is what it left running ending.
                && !(was.waiting && was.failure.is_some());
            // With the turn's end, or without one: a message a login is needed for first.
            let failed = thread
                .failure
                .filter(|_| completed || was.failure.is_none())
                .filter(|_| !store.is_thread_working(thread.id));
            // The turn ended, and the agent goes on once its background work ends.
            let started_waiting = store.is_thread_waiting(thread.id)
                && !store.is_thread_working(thread.id)
                && (was.working || !was.waiting);
            let status = if became_blocked {
                ThreadStatus::PendingApproval
            } else if became_awaiting_input {
                ThreadStatus::AwaitingInput
            } else if let Some(failure) = failed {
                ThreadStatus::Failed(failure)
            } else if completed && store.is_thread_blocked(thread.id)
                || completed && thread.accepted_move().is_some()
            {
                // Its card waits, which was told; or the user accepted that it moves now.
                continue;
            } else if completed {
                ThreadStatus::finished(thread)
            } else if started_waiting {
                ThreadStatus::Waiting
            } else {
                continue;
            };
            // Left snoozed over the user's message, it comes back at its time or once it needs
            // them, and the answer to that message says neither.
            let needs_user = matches!(
                status,
                ThreadStatus::PendingApproval
                    | ThreadStatus::AwaitingInput
                    | ThreadStatus::Failed(_)
            );
            if !needs_user && store.is_snooze_kept(thread.id, crate::clock::now()) {
                continue;
            }
            cx.emit(ProjectStoreEvent::NeedsAttention(thread.id, status));
        }
    }
}
