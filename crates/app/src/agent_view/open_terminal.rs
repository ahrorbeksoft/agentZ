//! Showing one of the thread's terminals, or a new one, from its panel's Terminals, `/terminal`
//! or a terminal's own menu: the shell shows it (`shell/terminals.rs`), as a tab of the side
//! panel or with that closed in the thread's place (`terminal_place.rs`). A phone has them in a
//! drawer under the conversation (`panes.rs`).

use gpui::{App, Context, SharedString, Window};
use util::ResultExt as _;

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
        if !self.is_phone() {
            cx.emit(AgentViewEvent::OpenTerminal(number));
            return;
        }
        // A drawer made for a thread without any starts the first by itself.
        let starts_first = self.drawer.is_none()
            && self
                .store
                .read(cx)
                .drawer_terminals(self.thread_id)
                .next()
                .is_none();
        self.is_drawer_open = true;
        self.ensure_drawer(cx).update(cx, |drawer, cx| {
            drawer.set_open(true, cx);
            if starts_first {
                drawer.focus_when_drawn(cx)
            } else {
                drawer.new_terminal(cx)
            }
        });
    }

    /// Another terminal was asked for: what the last attempt said goes.
    pub(crate) fn terminal_starts(&mut self, cx: &mut Context<Self>) {
        if self.continue_error.take().is_some() {
            cx.notify();
        }
    }

    /// Says by the composer why the terminal asked for didn't open.
    pub(crate) fn terminal_failed(&mut self, reason: &str, cx: &mut Context<Self>) {
        let error: SharedString = format!("Couldn't start a terminal: {reason}").into();
        // Dismissed before, it's news again: the user asked again.
        self.dismissed_errors.remove(&error);
        self.continue_error = Some(error);
        cx.notify();
    }

    /// Ends the terminal, asking first while a program runs in it.
    pub(super) fn close_terminal(
        &mut self,
        number: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let view = cx.weak_entity();
        request_close(
            &self.client.clone(),
            self.thread_id,
            number,
            // An idle shell closes at once, while this view is still being updated.
            move |cx| {
                cx.defer(move |cx| {
                    view.update(cx, |_, cx| cx.emit(AgentViewEvent::TerminalClosed(number)))
                        .log_err();
                })
            },
            window,
            cx,
        );
    }

    /// The thread's terminals on screen, whose rows in the panel are lit.
    pub(crate) fn set_shown_terminals(&mut self, numbers: Vec<u32>, cx: &mut Context<Self>) {
        if self.shown_terminals != numbers {
            self.shown_terminals = numbers;
            cx.notify();
        }
    }

    pub(crate) fn is_terminal_shown(&self, number: u32) -> bool {
        self.shown_terminals.contains(&number)
    }
}
