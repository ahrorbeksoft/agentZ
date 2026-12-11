//! Renaming a thread as its title is typed, in the sidebar and in its header, and going back
//! to the title it had when the rename is cancelled.

use gpui::{App, Entity};
use projects::{Thread, ThreadId};

use super::ProjectStore;

/// A thread's title as a rename started. The rename is sent as it's typed, so Escape sends
/// this back, as t3code's Escape leaves the title as it was.
pub struct RenameStart {
    title: String,
    was_custom: bool,
    renamed: bool,
}

impl RenameStart {
    pub fn new(thread: &Thread) -> Self {
        Self {
            title: thread.title.clone(),
            was_custom: thread.has_custom_title,
            renamed: false,
        }
    }

    /// Notes that a title typed was sent, which a cancel then takes back.
    pub fn note_renamed(&mut self) {
        self.renamed = true;
    }

    /// Takes back what was typed: the user's own title the thread had, or else the automatic
    /// one, which an empty title goes back to.
    pub fn restore(self, store: &Entity<ProjectStore>, id: ThreadId, cx: &mut App) {
        if !self.renamed {
            return;
        }
        let title = if self.was_custom {
            self.title
        } else {
            String::new()
        };
        store.update(cx, |store, cx| store.set_custom_title(id, title, cx));
    }
}
