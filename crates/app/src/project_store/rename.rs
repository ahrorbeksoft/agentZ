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
        store.update(cx, |store, cx| {
            // At once: what was typed would otherwise show until the server answers.
            store.store.set_custom_title(id, title.clone());
            cx.notify();
            store.set_custom_title(id, title, cx)
        });
    }
}

#[cfg(test)]
mod tests {
    use agentz_protocol::spaces::SpacesSnapshot;
    use gpui::TestAppContext;

    use super::*;
    use crate::machines::MachineId;
    use crate::server_client::ServerClient;

    /// Taking a rename back shows at once: what was typed stayed in the sidebar and the
    /// header until the server answered.
    #[gpui::test]
    fn a_cancelled_rename_shows_the_old_title_at_once(cx: &mut TestAppContext) {
        let client = cx.update(|cx| {
            crate::init_for_test(cx);
            let label = "This Mac".into();
            ServerClient::new_for_test(MachineId::Local, label, SpacesSnapshot::default(), cx)
        });
        let store = client.read_with(cx, |client, _| client.projects().clone());
        let dir = tempfile::tempdir().expect("temp dir");
        let mut server = projects::ProjectStore::load(None).expect("loads");
        let project = server.add_project(dir.path().to_path_buf());
        let id = server.add_thread(project, "Mock", None).expect("thread");
        server.rename_thread(id, "Fix the login".into());
        store.update(cx, |store, cx| store.set_snapshot(server.snapshot(), cx));
        let title = |cx: &mut TestAppContext| {
            store.read_with(cx, |store, _| {
                store.thread(id).map(|thread| thread.title.clone())
            })
        };

        let mut rename = store.read_with(cx, |store, _| {
            RenameStart::new(store.thread(id).expect("the thread"))
        });
        store.update(cx, |store, cx| {
            store.set_custom_title(id, "Fix the lo".into(), cx)
        });
        rename.note_renamed();
        server.set_custom_title(id, "Fix the lo".into());
        store.update(cx, |store, cx| store.set_snapshot(server.snapshot(), cx));
        assert_eq!(title(cx).as_deref(), Some("Fix the lo"));
        cx.update(|cx| rename.restore(&store, id, cx));
        assert_eq!(title(cx).as_deref(), Some("Fix the login"));
    }
}
