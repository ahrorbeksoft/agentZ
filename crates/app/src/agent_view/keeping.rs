//! A view the shell keeps hidden after the user leaves its thread, so going back to it shows
//! the conversation at once, as it was left, rather than loading it again.

use gpui::Context;

use super::AgentView;

impl AgentView {
    /// Hides the view to show it again later, or shows it again. Kept, it saves what's typed
    /// as closing it would, its thread no longer counts as open on the server (its agent stops
    /// once idle), and its terminals stop streaming; its conversation still follows the
    /// thread.
    pub(crate) fn set_kept(&mut self, kept: bool, cx: &mut Context<Self>) {
        if self.is_kept == kept {
            return;
        }
        self.is_kept = kept;
        // Saved before the server hears the draft was left, or it would remove it as empty.
        if kept {
            self.save_unsent_text_now(cx);
            self.hovered_image = None;
            self.turn_rail_hover = Default::default();
            if let Some(inspector) = &self.inspector {
                inspector.update(cx, |inspector, cx| inspector.clear_hover_card(cx));
            }
        }
        self.thread
            .update(cx, |thread, cx| thread.set_view_kept(kept, cx));
        for terminal in self.tool_terminals.values() {
            terminal.update(cx, |terminal, cx| terminal.set_hidden(kept, cx));
        }
        if let Some((drawer, _)) = &self.drawer {
            drawer.update(cx, |drawer, cx| drawer.set_hidden(kept, cx));
        }
        if let Some(side_thread) = &self.side_thread {
            side_thread
                .view
                .update(cx, |view, cx| view.set_kept(kept, cx));
        }
    }

    #[cfg(test)]
    pub(crate) fn is_kept(&self) -> bool {
        self.is_kept
    }

    #[cfg(test)]
    pub(crate) fn composer_text_for_test(&self, cx: &gpui::App) -> String {
        self.composer.read(cx).text().to_string()
    }
}
