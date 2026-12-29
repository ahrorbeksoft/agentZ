//! Adding a secret to the message (`design/upstream-features`, topic 5 A): the paperclip's
//! Secret… and `/secret` open Add a secret in the shell's modal layer, and the secret it saved
//! goes in at the cursor as a key chip naming it and its file.

use agentz_protocol::thread::secret_answer_error;
use gpui::{App, AppContext as _, Context, Task};
use text_input::ChipPreview;
use ui::prelude::*;

use crate::mention_menu::Mention;
use crate::message_secret::{AddSecretDialog, SaveSecret, SecretAdded};
use crate::project_switcher::compact_path;

use super::{AgentView, AgentViewEvent};

impl AgentView {
    /// The secret goes to a file on the thread's machine, so it takes a thread whose server
    /// is there and that takes messages.
    pub(super) fn can_add_secret(&self, cx: &App) -> bool {
        // The server deletes an archived thread's secrets, so one added before the message that
        // brings it back could be gone by then.
        !self.is_archived && self.thread.read(cx).connection().is_some()
    }

    /// Opens Add a secret over the thread.
    pub(super) fn add_secret(&mut self, cx: &mut Context<Self>) {
        if !self.can_add_secret(cx) {
            return;
        }
        self.forget_removed_mentions(cx);
        let taken_names = self
            .mentions
            .values()
            .filter_map(|mention| match mention {
                Mention::Secret { name, .. } => Some(name.clone()),
                _ => None,
            })
            .collect();
        let thread = self.thread.downgrade();
        let save: SaveSecret = Box::new(move |value, cx| {
            thread
                .update(cx, |thread, cx| thread.save_message_secret(value, cx))
                .unwrap_or_else(|_| Task::ready(Err(secret_answer_error(""))))
        });
        let dialog = cx.new(|cx| AddSecretDialog::new(taken_names, save, cx));
        // It lasts as long as the dialog.
        cx.subscribe(&dialog, |this, _, added: &SecretAdded, cx| {
            this.insert_secret(added, cx)
        })
        .detach();
        cx.emit(AgentViewEvent::OpenAddSecret(dialog));
    }

    fn insert_secret(&mut self, added: &SecretAdded, cx: &mut Context<Self>) {
        let preview = ChipPreview::Text(compact_path(&added.path).into());
        let mention = Mention::Secret {
            name: added.name.clone(),
            path: added.path.clone(),
        };
        self.insert_mention(None, &added.name, IconName::Key, preview, mention, cx);
    }
}
