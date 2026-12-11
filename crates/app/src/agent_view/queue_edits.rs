//! Editing a queued message in the composer, keeping its place in the queue (t3code's
//! `useQueuedRunEdit`, `design/composer-subthreads` topic 3 A): its row shows it's being
//! edited, Send becomes "Update queued message", and what was typed before comes back once
//! the edit is sent or cancelled.

use agentz_protocol::PromptPart;
use gpui::{Context, Focusable, Window};

use super::AgentView;

/// The queued message being edited in the composer.
pub(super) struct EditingQueued {
    pub(super) id: u64,
    /// What the composer held before, given back once the edit is done.
    draft: Vec<PromptPart>,
    /// The message as it was queued, to tell whether it was edited.
    original: Vec<PromptPart>,
}

impl AgentView {
    /// Puts a queued message in the composer, its mentions as chips again, keeping it in the
    /// queue and what was typed for after.
    pub(super) fn edit_queued_message(
        &mut self,
        id: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(message) = self
            .thread
            .read(cx)
            .state
            .queued_messages
            .iter()
            .find(|message| message.id == id)
            .cloned()
        else {
            return;
        };
        self.cancel_edit(cx);
        let draft = match self.editing_queued.take() {
            Some(editing) => editing.draft,
            None => self.composer_prompt(cx),
        };
        self.restore_prompt(&message.prompt, cx);
        self.editing_queued = Some(EditingQueued {
            id,
            draft,
            original: message.prompt,
        });
        window.focus(&self.composer.focus_handle(cx), cx);
        cx.notify();
    }

    /// Leaves the queued message as it was, giving the composer back what was typed before.
    /// Whether one was being edited.
    pub(super) fn cancel_queued_edit(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(editing) = self.editing_queued.take() else {
            return false;
        };
        self.restore_prompt(&editing.draft, cx);
        cx.notify();
        true
    }

    /// Puts the edited message in the queued one's place, and gives the composer back what
    /// was typed before.
    pub(super) fn send_queued_edit(&mut self, prompt: Vec<PromptPart>, cx: &mut Context<Self>) {
        let Some(editing) = self.editing_queued.take() else {
            return;
        };
        let id = editing.id;
        self.thread.update(cx, |thread, cx| {
            thread.update_queued_message(id, prompt, cx)
        });
        self.restore_prompt(&editing.draft, cx);
        cx.notify();
    }

    /// Ends the edit of a message that left the queue meanwhile (sent, or removed elsewhere),
    /// as t3code recovers it: an edit that changed nothing gives the composer back what was
    /// typed before; a changed one stays as the composer's text if nothing was typed before,
    /// and is dropped otherwise.
    pub(super) fn drop_gone_queued_edit(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.editing_queued.as_ref().map(|editing| editing.id) else {
            return;
        };
        let is_queued = self
            .thread
            .read(cx)
            .state
            .queued_messages
            .iter()
            .any(|message| message.id == id);
        if is_queued {
            return;
        }
        let Some(editing) = self.editing_queued.take() else {
            return;
        };
        let was_edited = self.composer_prompt(cx) != editing.original;
        let had_draft = editing.draft.iter().any(|part| match part {
            PromptPart::Text(text) => !text.trim().is_empty(),
            _ => true,
        });
        if !was_edited || had_draft {
            self.restore_prompt(&editing.draft, cx);
        }
        cx.notify();
    }
}
