//! Threads moving to and from other machines ([`crate::ThreadMove`]).

use crate::{LeftFolder, MoveId, MoveState, ProjectStore, Thread, ThreadId, ThreadMove};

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

    /// The id of a thread about to come from another machine, which nothing else gets.
    pub fn reserve_thread_id(&mut self) -> ThreadId {
        ThreadId(self.allocate_id())
    }

    /// Gives `id` to no other thread: what an import that was cut short made is named by it.
    pub fn skip_thread_id(&mut self, id: ThreadId) {
        self.next_id = self.next_id.max(id.0 + 1);
    }

    /// Adds a thread that came from another machine, whole.
    pub fn add_moved_thread(&mut self, thread: Thread) {
        self.skip_thread_id(thread.id);
        self.threads.push(thread);
        self.changed();
    }

    /// Has the copy that stayed of a thread be the thread again, as it comes back. What's
    /// returned is the copy, to have it back.
    pub fn take_up_thread(&mut self, thread: Thread) -> Option<Thread> {
        let copy = self.threads.iter_mut().find(|copy| copy.id == thread.id)?;
        let copy = std::mem::replace(copy, thread);
        self.changed();
        Some(copy)
    }

    /// The user closed the notice of how the move brought the thread. Whether there's one.
    pub fn forget_move_notes(&mut self, id: &MoveId) -> bool {
        let moved = self
            .threads
            .iter_mut()
            .flat_map(|thread| &mut thread.moves)
            .find(|moved| moved.id == *id && !moved.notes.is_empty());
        let Some(moved) = moved else {
            return false;
        };
        moved.notes.clear();
        self.changed();
        true
    }

    /// Notes what was sent of the folder of a thread that moves.
    pub fn set_left_folder(&mut self, id: ThreadId, left: Option<LeftFolder>) {
        if let Some(moving) = self
            .threads
            .iter_mut()
            .find(|thread| thread.id == id)
            .and_then(|thread| thread.moving_to.as_mut())
        {
            moving.left = left;
            self.changed();
        }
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
