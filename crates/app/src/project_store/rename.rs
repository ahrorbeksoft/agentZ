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
    /// The last title sent. What's typed is compared with it rather than with the app's copy,
    /// where the server's answer to an earlier letter can still come in after a later one.
    sent: Option<String>,
}

impl RenameStart {
    pub fn new(thread: &Thread) -> Self {
        Self {
            title: thread.title.clone(),
            was_custom: thread.has_custom_title,
            sent: None,
        }
    }

    /// Renames the thread to `title` as typed, unless that's what it has. An empty one goes
    /// back to the automatic title.
    pub fn rename(
        &mut self,
        title: String,
        store: &Entity<ProjectStore>,
        id: ThreadId,
        cx: &mut App,
    ) {
        if self.sent.as_deref().unwrap_or(&self.title) == title {
            return;
        }
        self.sent = Some(title.clone());
        // Typed back to what it was, an automatic title stays one.
        let title = if title == self.title {
            self.original()
        } else {
            title
        };
        store.update(cx, |store, cx| store.set_custom_title(id, title, cx));
    }

    /// Takes back what was typed: the user's own title the thread had, or else the automatic
    /// one, which an empty title goes back to.
    pub fn restore(self, store: &Entity<ProjectStore>, id: ThreadId, cx: &mut App) {
        if self.sent.is_none() {
            return;
        }
        let title = self.original();
        store.update(cx, |store, cx| store.set_custom_title(id, title, cx));
    }

    /// The title to send for the one the thread had: empty for an automatic one.
    fn original(&self) -> String {
        if self.was_custom {
            self.title.clone()
        } else {
            String::new()
        }
    }
}

#[cfg(test)]
mod tests {
    use agentz_protocol::Request;
    use gpui::TestAppContext;

    use super::*;
    use crate::machines::MachineId;
    use crate::server_client::ServerClient;

    fn thread_named(
        custom_title: Option<&str>,
        cx: &mut TestAppContext,
    ) -> (Entity<ServerClient>, projects::ProjectStore, ThreadId) {
        let client = cx.update(|cx| {
            crate::init_for_test(cx);
            let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
            client.update(cx, |client, cx| client.set_online_for_test(cx));
            client
        });
        let dir = tempfile::tempdir().expect("temp dir");
        let mut server = projects::ProjectStore::load(None).expect("loads");
        let project = server.add_project(dir.path().to_path_buf());
        let id = server.add_thread(project, "Mock", None).expect("thread");
        server.rename_thread(id, "Fix the login".into());
        if let Some(title) = custom_title {
            server.set_custom_title(id, title.into());
        }
        let store = client.read_with(cx, |client, _| client.projects().clone());
        store.update(cx, |store, cx| store.set_snapshot(server.snapshot(), cx));
        (client, server, id)
    }

    fn renames(client: &Entity<ServerClient>, cx: &mut TestAppContext) -> Vec<String> {
        client.read_with(cx, |client, _| {
            client
                .sent_for_test()
                .into_iter()
                .filter_map(|request| match request {
                    Request::RenameThread { title, .. } => Some(title),
                    _ => None,
                })
                .collect()
        })
    }

    /// A rename and taking it back both show at once: what was there stayed in the sidebar
    /// and the header until the server answered.
    #[gpui::test]
    fn a_cancelled_rename_shows_the_old_title_at_once(cx: &mut TestAppContext) {
        let (client, _, id) = thread_named(None, cx);
        let store = client.read_with(cx, |client, _| client.projects().clone());
        let title = |cx: &mut TestAppContext| {
            store.read_with(cx, |store, _| {
                store.thread(id).map(|thread| thread.title.clone())
            })
        };
        let mut rename = store.read_with(cx, |store, _| {
            RenameStart::new(store.thread(id).expect("the thread"))
        });
        cx.update(|cx| rename.rename("Fix the lo".into(), &store, id, cx));
        assert_eq!(title(cx).as_deref(), Some("Fix the lo"));
        cx.update(|cx| rename.restore(&store, id, cx));
        assert_eq!(title(cx).as_deref(), Some("Fix the login"));
        assert_eq!(renames(&client, cx), ["Fix the lo", ""]);
    }

    /// A letter typed and taken away within one round trip: the title goes back to what it
    /// was, though the app's copy has the first answer, or none, by then.
    #[gpui::test]
    fn a_title_corrected_before_the_server_answers_is_sent(cx: &mut TestAppContext) {
        let (client, mut server, id) = thread_named(Some("Fix bug"), cx);
        let store = client.read_with(cx, |client, _| client.projects().clone());
        let mut rename = store.read_with(cx, |store, _| {
            RenameStart::new(store.thread(id).expect("the thread"))
        });
        cx.update(|cx| rename.rename("Fix bugd".into(), &store, id, cx));
        // An older change's news, still with the title from before.
        store.update(cx, |store, cx| store.set_snapshot(server.snapshot(), cx));
        cx.update(|cx| rename.rename("Fix bug".into(), &store, id, cx));
        assert_eq!(renames(&client, cx), ["Fix bugd", "Fix bug"]);
        // Its answer comes in after the correction, and the next letter still counts.
        server.set_custom_title(id, "Fix bugs".into());
        store.update(cx, |store, cx| store.set_snapshot(server.snapshot(), cx));
        cx.update(|cx| rename.rename("Fix bugs".into(), &store, id, cx));
        assert_eq!(
            renames(&client, cx).last().map(String::as_str),
            Some("Fix bugs")
        );
    }
}
