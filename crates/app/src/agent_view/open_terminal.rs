//! Showing one of the thread's terminals, or a new one, from its panel's Terminals or
//! `/terminal`, where ⌘J opens them: the side panel's Terminal tab, or with that closed the
//! thread's place. On a phone, and for a thread in another's panel, it's the drawer under the
//! conversation.

use gpui::{App, Context, Window};

use super::{AgentView, AgentViewEvent};
use crate::thread_terminals::request_close;

impl AgentView {
    /// Whether the thread has terminals: a chat's folder, where they'd run, is never shown.
    pub(super) fn can_have_terminals(&self, cx: &App) -> bool {
        !self.is_chat(cx)
    }

    /// Shows the terminal, focused. Without a number, starts another, the first if the thread
    /// has none.
    pub(super) fn open_terminal(&mut self, number: Option<u32>, cx: &mut Context<Self>) {
        if !self.can_have_terminals(cx) {
            return;
        }
        self.is_inspector_floating = false;
        cx.notify();
        // A drawer made for a thread without any starts the first by itself.
        let starts_first = self.drawer.is_none()
            && self
                .store
                .read(cx)
                .drawer_terminals(self.thread_id)
                .next()
                .is_none();
        let drawer = self.ensure_drawer(cx);
        drawer.update(cx, |drawer, cx| match number {
            Some(number) => drawer.show(number, cx),
            None if starts_first => drawer.focus_when_drawn(cx),
            None => drawer.new_terminal(cx),
        });
        if self.is_terminal_in_panel {
            cx.emit(AgentViewEvent::ShowTerminalTab);
        } else {
            self.is_drawer_open = true;
        }
    }

    /// Ends the terminal, asking first while a program runs in it.
    pub(super) fn close_terminal(
        &mut self,
        number: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match &self.drawer {
            Some((drawer, _)) => drawer.update(cx, |drawer, cx| {
                drawer.request_close(number, window, cx);
            }),
            None => request_close(&self.client.clone(), self.thread_id, number, window, cx),
        }
    }

    /// Whether the terminal is on screen, which its row in the panel is lit for.
    pub(crate) fn is_terminal_shown(&self, number: u32, cx: &App) -> bool {
        let is_drawer_shown = self.is_drawer_open || self.is_terminal_tab_shown;
        is_drawer_shown
            && self
                .drawer
                .as_ref()
                .is_some_and(|(drawer, _)| drawer.read(cx).active() == number)
    }
}
