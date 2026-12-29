//! Threads moving to and from other machines ([`crate::ThreadMove`]).

use crate::{MoveId, MoveState, ProjectStore, Thread, ThreadId, ThreadMove};

impl ProjectStore {
    /// The thread a move takes away, or took.
    pub fn thread_moved_by(&self, id: &MoveId) -> Option<&Thread> {
        self.threads.iter().find(|thread| {
            thread
                .moving_to
                .as_ref()
                .is_some_and(|moving| moving.id == *id)
        })
    }

    pub fn set_moving_to(&mut self, id: ThreadId, moving_to: Option<ThreadMove>) {
        if let Some(thread) = self.threads.iter_mut().find(|thread| thread.id == id)
            && thread.moving_to != moving_to
        {
            thread.moving_to = moving_to;
            self.changed();
        }
    }

    pub fn set_move_state(&mut self, id: ThreadId, state: MoveState) {
        if let Some(moving) = self
            .threads
            .iter_mut()
            .find(|thread| thread.id == id)
            .and_then(|thread| thread.moving_to.as_mut())
            && moving.state != state
        {
            moving.state = state;
            self.changed();
        }
    }
}
