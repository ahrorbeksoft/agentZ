//! Whether threads are working, waiting or blocked on the user.

use std::time::SystemTime;

use crate::{ProjectStore, ThreadId, TurnFailure};

impl ProjectStore {
    pub fn is_thread_working(&self, id: ThreadId) -> bool {
        self.working_threads.contains(&id)
    }

    /// Marks whether the thread's agent is running; either change counts as activity, and
    /// stopping completes the turn, unless its work goes on ([`Self::set_thread_waiting`]).
    pub fn set_thread_working(&mut self, id: ThreadId, working: bool) {
        let changed = if working {
            self.working_threads.insert(id)
        } else {
            self.working_threads.remove(&id)
        };
        if changed {
            if working {
                self.working_since.insert(id, crate::clock::now());
            } else {
                self.working_since.remove(&id);
            }
            self.update_busy_since(id);
            if !working && !self.waiting_threads.contains(&id) {
                self.complete_thread(id);
            }
            self.record_thread_activity(id);
        }
    }

    pub fn is_thread_waiting(&self, id: ThreadId) -> bool {
        self.waiting_threads.contains(&id)
    }

    /// Marks whether the thread's work goes on after its turn. Set before the turn ends, it
    /// holds the completion back until it's cleared.
    pub fn set_thread_waiting(&mut self, id: ThreadId, waiting: bool) {
        let changed = if waiting {
            self.thread(id).is_some() && self.waiting_threads.insert(id)
        } else {
            self.waiting_threads.remove(&id)
        };
        if !changed {
            return;
        }
        self.update_busy_since(id);
        if !waiting && !self.working_threads.contains(&id) {
            // A turn that stopped at a block completed there ([`Self::set_thread_stopped_at_block`]).
            if !self
                .thread(id)
                .is_some_and(|thread| thread.stopped_at_block)
            {
                self.complete_thread(id);
            }
            self.record_thread_activity(id);
        } else {
            self.runtime_changed();
        }
    }

    /// The threads whose work goes on after their turn.
    pub fn waiting_threads(&self) -> impl Iterator<Item = ThreadId> + '_ {
        self.waiting_threads.iter().copied()
    }

    /// When the thread started working, if it's working or waiting: a thread waiting on its
    /// subthreads goes on into the turn their results start without a pause, so this holds
    /// from the turn that started them until the one that takes the last result ends.
    pub fn busy_since(&self, id: ThreadId) -> Option<SystemTime> {
        self.busy_since.get(&id).copied()
    }

    /// When the working thread's turn started ([`crate::ProjectsSnapshot::working_since`]).
    pub fn working_since(&self, id: ThreadId) -> Option<SystemTime> {
        self.working_since.get(&id).copied()
    }

    /// Takes the turn's own start for a thread marked working: one that went on by itself, or
    /// was handed to this server, started before it was marked.
    pub fn set_working_since(&mut self, id: ThreadId, since: SystemTime) {
        if self.working_threads.contains(&id) && self.working_since.insert(id, since) != Some(since)
        {
            self.runtime_changed();
        }
    }

    fn update_busy_since(&mut self, id: ThreadId) {
        if self.working_threads.contains(&id) || self.waiting_threads.contains(&id) {
            self.busy_since.entry(id).or_insert_with(crate::clock::now);
        } else {
            self.busy_since.remove(&id);
        }
    }

    fn complete_thread(&mut self, id: ThreadId) {
        if let Some(thread) = self.threads.iter_mut().find(|thread| thread.id == id) {
            thread.completed_at = Some(crate::clock::now());
        }
    }

    /// Records why the thread's turn failed, or that the user went on from it.
    pub fn set_thread_failure(&mut self, id: ThreadId, failure: Option<TurnFailure>) {
        if let Some(thread) = self.threads.iter_mut().find(|thread| thread.id == id)
            && thread.failure != failure
        {
            thread.failure = failure;
            self.changed();
        }
    }

    /// Marks whether the thread's last turn ended on an action its agent blocked by itself. That
    /// completes it over the background work it left, as t3code has it: the work's end doesn't
    /// get the agent past the block.
    pub fn set_thread_stopped_at_block(&mut self, id: ThreadId, stopped: bool) {
        let waits = self.waiting_threads.contains(&id);
        if let Some(thread) = self.threads.iter_mut().find(|thread| thread.id == id)
            && thread.stopped_at_block != stopped
        {
            thread.stopped_at_block = stopped;
            if stopped && waits {
                self.complete_thread(id);
            }
            self.changed();
        }
    }

    pub fn is_thread_blocked(&self, id: ThreadId) -> bool {
        self.blocked_threads.contains(&id)
    }

    /// The thread, or a subthread of it at any depth, waits for the user's yes: a permission,
    /// or a change to allow. A subthread's requests are answered from its parent.
    pub fn is_thread_or_subthread_blocked(&self, id: ThreadId) -> bool {
        self.thread_and_subthreads(id)
            .into_iter()
            .any(|id| self.blocked_threads.contains(&id))
    }

    /// Marks whether the thread waits for the user's yes.
    pub fn set_thread_blocked(&mut self, id: ThreadId, blocked: bool) {
        let changed = if blocked {
            self.thread(id).is_some() && self.blocked_threads.insert(id)
        } else {
            self.blocked_threads.remove(&id)
        };
        if changed {
            self.runtime_changed();
        }
    }

    pub fn is_thread_awaiting_input(&self, id: ThreadId) -> bool {
        self.awaiting_input_threads.contains(&id)
    }

    /// The thread, or a subthread of it at any depth, waits for the user to answer a request
    /// for input: a question, a sign-in or a secret. A subthread's shows in its parent's
    /// conversation, where it's answered.
    pub fn is_thread_or_subthread_awaiting_input(&self, id: ThreadId) -> bool {
        self.thread_and_subthreads(id)
            .into_iter()
            .any(|id| self.awaiting_input_threads.contains(&id))
    }

    /// Marks whether the thread's agent waits for the user to answer a request for input.
    pub fn set_thread_awaiting_input(&mut self, id: ThreadId, awaiting_input: bool) {
        let changed = if awaiting_input {
            self.thread(id).is_some() && self.awaiting_input_threads.insert(id)
        } else {
            self.awaiting_input_threads.remove(&id)
        };
        if changed {
            self.runtime_changed();
        }
    }

    /// The thread itself has a secret card waiting.
    pub fn is_thread_asking_for_secret(&self, id: ThreadId) -> bool {
        self.secret_threads.contains(&id)
    }

    /// Marks whether the thread has a secret card waiting.
    pub fn set_thread_asking_for_secret(&mut self, id: ThreadId, asking: bool) {
        let changed = if asking {
            self.thread(id).is_some() && self.secret_threads.insert(id)
        } else {
            self.secret_threads.remove(&id)
        };
        if changed {
            self.runtime_changed();
        }
    }

    /// [`Self::record_thread_activity`] for a terminal's output, which goes on all day for a
    /// dev server's log: the time is saved with the next change that's saved, or as the store
    /// is flushed, rather than the whole state each time for it alone.
    pub fn record_terminal_activity(&mut self, id: ThreadId) {
        if let Some(thread) = self.threads.iter_mut().find(|thread| thread.id == id) {
            thread.last_activity_at = Some(crate::clock::now());
            self.has_unsaved_activity = true;
            self.runtime_changed();
        }
    }

    pub fn record_thread_activity(&mut self, id: ThreadId) {
        if let Some(thread) = self.threads.iter_mut().find(|thread| thread.id == id) {
            thread.last_activity_at = Some(crate::clock::now());
            self.changed();
        }
    }
}
