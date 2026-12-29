//! Moving a thread to another machine from the shell: the dialog, and the thread there once
//! it's arrived.

use gpui::{Context, Window};
use ui::prelude::*;

use super::{OverlayKind, Shell, ThreadView};
use crate::machines::{MachineId, ThreadKey};
use crate::move_thread_dialog::{MoveThreadDialog, MoveThreadDialogEvent};
use crate::move_thread_form::Picks;

impl Shell {
    pub(super) fn open_move_dialog(
        &mut self,
        thread: ThreadKey,
        to: Option<MachineId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.make_room_for(OverlayKind::MoveThread, window, cx) {
            return;
        }
        let is_chat = self
            .machines
            .read(cx)
            .thread(thread, cx)
            .is_some_and(|thread| thread.is_chat());
        let picks = to.map_or(Picks::First, Picks::Machine);
        let dialog = cx.new(|cx| MoveThreadDialog::new(thread, picks, is_chat, window, cx));
        let moves = cx.subscribe_in(&dialog, window, |this, _, event, window, cx| match event {
            MoveThreadDialogEvent::Move(new) => {
                // What's typed and not sent goes along.
                this.save_unsent_text_of(new.key, cx);
                let new = new.clone();
                this.machines
                    .update(cx, |machines, cx| machines.move_thread(new, cx));
                this.dismiss_modal(window, cx);
            }
        });
        // Gone with the dialog.
        moves.detach();
        self.open_overlay(OverlayKind::MoveThread, dialog, None, window, cx);
    }

    fn save_unsent_text_of(&self, thread: ThreadKey, cx: &mut Context<Self>) {
        let views = self
            .open_threads
            .get(&thread)
            .into_iter()
            .chain(self.panel_views.get(&thread));
        for open in views {
            if let ThreadView::Agent(view) = &open.view {
                view.update(cx, |view, cx| view.save_unsent_text_now(cx));
            }
        }
    }

    /// The thread is on the other machine: shown in place of the one it left, if that's still
    /// on screen.
    pub(super) fn follow_moved_thread(
        &mut self,
        from: ThreadKey,
        to: ThreadKey,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.active_thread == Some(from) && self.settings_page.is_none() {
            self.open_thread(to, window, cx);
        }
    }
}

#[cfg(test)]
mod tests;
