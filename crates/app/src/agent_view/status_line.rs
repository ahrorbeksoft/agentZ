//! The thread's part of Workspace mode's status line, and its panel as the card over it
//! (`design/small-and-wide`, topic 18 A): where it works, its branch and changes, and what's
//! left of its account's usage. Each does what its row in the panel does. The shell draws the
//! line and places the card (`shell/status_line.rs`, `shell/workspace.rs`).

use gpui::{AnyElement, Context, Pixels, Window};

use super::AgentView;
use super::thread_panel::PanelPlacement;

impl AgentView {
    /// Where the thread works, its branch and its changes. While its panel shows, the branch's
    /// menu opens there.
    pub(crate) fn render_status_place(
        &self,
        is_panel_shown: bool,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let Some(inspector) = self.inspector.clone() else {
            return Vec::new();
        };
        // A new thread may start a checkout of its own, which its composer's pickers say.
        let has_checkout = self.replacing.is_none() && self.planned_workspace(cx).is_none();
        let has_turns = self.has_turns(cx);
        inspector.update(cx, |inspector, cx| {
            let mut place = vec![inspector.render_status_machine(cx)];
            if has_checkout {
                place.extend(inspector.render_status_branch(is_panel_shown, cx));
                place.extend(inspector.render_status_changes(has_turns, cx));
            }
            place
        })
    }

    pub(crate) fn render_status_usage(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.render_usage_gauge(true, cx)
    }

    /// The thread's panel as a card up to `max_height` tall.
    pub(crate) fn render_panel_card(
        &self,
        max_height: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        self.render_thread_panel(
            self.is_on_new_thread_screen,
            PanelPlacement::OverPanes { max_height },
            window,
            cx,
        )
    }
}
