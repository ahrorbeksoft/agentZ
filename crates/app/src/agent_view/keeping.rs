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
            self.hovered_file = None;
            // Nothing on screen could stop it (t3code stops as its thread is left too).
            self.reading_aloud = None;
            self.turn_rail_hover = Default::default();
            self.clear_panel_hover(cx);
            if let Some(inspector) = &self.inspector {
                inspector.update(cx, |inspector, cx| inspector.set_shown(false, cx));
            }
        }
        self.thread
            .update(cx, |thread, cx| thread.set_view_kept(kept, cx));
        for terminal in self.tool_terminals.values() {
            terminal.update(cx, |terminal, cx| terminal.set_hidden(kept, cx));
        }
        self.tell_explorer_if_shown(cx);
        if let Some((drawer, _)) = &self.drawer {
            drawer.update(cx, |drawer, cx| drawer.set_hidden(kept, cx));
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

    #[cfg(test)]
    pub(crate) fn thread_for_test(&self) -> gpui::Entity<crate::thread_entity::AgentThread> {
        self.thread.clone()
    }

    #[cfg(test)]
    pub(crate) fn composer_for_test(&self) -> gpui::Entity<text_input::TextInput> {
        self.composer.clone()
    }

    #[cfg(test)]
    pub(crate) fn parts_for_test(&self) -> [(&'static str, gpui::EntityId); 3] {
        self.parts.ids_for_test()
    }

    /// Gives the thread `count` messages, one under the other.
    #[cfg(test)]
    pub(crate) fn fill_for_test(&self, count: usize, cx: &mut Context<Self>) {
        let messages = (0..count)
            .map(|index| agentz_protocol::thread::Entry::UserMessage(format!("Message {index}")))
            .collect();
        self.thread
            .update(cx, |thread, cx| thread.set_entries_for_test(messages, cx));
    }

    /// Opens every folded turn and run, for tests of the rows folded in them.
    #[cfg(test)]
    pub(crate) fn open_work_for_test(&mut self, cx: &mut Context<Self>) {
        use super::Row;
        loop {
            let mut has_closed = false;
            for row in self.rows.clone() {
                has_closed |= match row {
                    Row::TurnHead(head) => !head.is_open && self.opened_turns.insert(head.start),
                    Row::Group(group) => {
                        !group.is_open && self.opened_groups.insert(group.entries.start)
                    }
                    _ => false,
                };
            }
            if !has_closed {
                break;
            }
            self.lay_out_rows(&[], cx);
        }
        cx.notify();
    }

    #[cfg(test)]
    pub(crate) fn scroll_to_for_test(&self, item: usize, cx: &mut Context<Self>) {
        self.list_state.scroll_to(gpui::ListOffset {
            item_ix: item,
            offset_in_item: gpui::px(6.),
        });
        cx.notify();
    }

    #[cfg(test)]
    pub(crate) fn scroll_top_for_test(&self) -> (usize, gpui::Pixels) {
        let top = self.list_state.logical_scroll_top();
        (top.item_ix, top.offset_in_item)
    }

    #[cfg(test)]
    pub(crate) fn type_for_test(&self, text: &str, cx: &mut Context<Self>) {
        self.composer
            .update(cx, |composer, cx| composer.set_text(text, cx));
    }
}
