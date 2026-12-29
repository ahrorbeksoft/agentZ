//! The phone's pages and the edge swipe that carries a page back to the one under it: a pushed
//! thread to the home list, its changes to the thread.

use gpui::{AnyElement, Context, Entity, Hsla, Window};
use ui::prelude::*;

use super::Shell;
use crate::diff_panel::DiffPanel;
use crate::edge_swipe::{self, edge_swipe_layer, render_edge_swipe};
use crate::view_part::still;

impl Shell {
    /// One phone page at a time: the home list, or the pushed thread (or its Changes filling
    /// the page). While the edge swipe moves, the page slides over the one Back goes to.
    pub(super) fn render_mobile_agents_page(
        &mut self,
        main_background: Hsla,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let showing_thread = self.mobile_showing_thread && self.active_thread.is_some();
        if !showing_thread {
            return div()
                .flex_1()
                .min_h_0()
                .w_full()
                .child(self.render_mobile_home_page(cx))
                .into_any_element();
        }

        let changes = self.mobile_changes(cx);
        let shows_changes = changes.is_some();
        let page = self.render_mobile_thread_page(changes, main_background, cx);
        let width = window.viewport_size().width;
        let border = cx.theme().colors().border;
        let swiping = !self.edge_swipe.is_idle();
        let content = if swiping {
            let under_page = if shows_changes {
                self.render_mobile_thread_page(None, main_background, cx)
            } else {
                self.render_mobile_home_page(cx)
            };
            render_edge_swipe(
                // Both pages have a header with the same buttons, told apart by their page's id.
                div()
                    .id("mobile-page-under")
                    .size_full()
                    .child(under_page)
                    .into_any_element(),
                page,
                width,
                border,
                cx.theme().colors().background,
                self.edge_swipe.offset_for_render(),
            )
        } else {
            div().size_full().child(page).into_any_element()
        };
        let shell = cx.entity().downgrade();
        div()
            .flex_1()
            .min_h_0()
            .w_full()
            .relative()
            .child(content)
            .child(edge_swipe_layer(move |event, window, cx| {
                shell
                    .update(cx, |this, cx| {
                        edge_swipe::pan(
                            this,
                            |this| &mut this.edge_swipe,
                            Self::mobile_back,
                            event,
                            window,
                            cx,
                        )
                    })
                    .ok();
            }))
            .into_any_element()
    }

    /// The changes the phone shows over the thread: the only tab it has, as threads open full
    /// screen.
    fn mobile_changes(&self, cx: &App) -> Option<Entity<DiffPanel>> {
        self.diff_panel.clone().filter(|_| {
            self.shown_panel(cx)
                .is_some_and(|(_, tabs)| tabs.shows(&crate::tabbed_panel::PanelTab::Changes))
        })
    }

    /// Back, by the header's button or the edge swipe: from the changes to their thread, and
    /// from a thread to the list.
    pub(super) fn mobile_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.mobile_changes(cx).is_some() {
            self.toggle_diff(&crate::ToggleDiff, window, cx);
        } else {
            self.mobile_go_back(window, cx);
        }
    }

    fn render_mobile_home_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let body = self.render_mobile_home_body(cx);
        self.render_mobile_page(self.render_mobile_home_header(cx), None, body)
    }

    /// The pushed thread, or `changes` in its place.
    fn render_mobile_thread_page(
        &self,
        changes: Option<Entity<DiffPanel>>,
        main_background: Hsla,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let header = self.render_mobile_thread_header(changes.is_some(), cx);
        let content = match changes {
            Some(panel) => div()
                .debug_selector(|| "diff-panel".into())
                .size_full()
                .child(still(&panel))
                .into_any_element(),
            None => {
                let active_view = self
                    .active_thread
                    .and_then(|thread_id| self.open_threads.get(&thread_id))
                    .map(|open_thread| open_thread.view.clone());
                div()
                    .id("mobile-thread-pane")
                    .size_full()
                    .bg(main_background)
                    .map(|main| match active_view {
                        Some(view) => main.child(view.into_any_element()),
                        None => main.child(self.render_no_thread(cx)),
                    })
                    .into_any_element()
            }
        };
        let banner = self.render_mobile_attention_banner(cx);
        self.render_mobile_page(header, banner, content)
    }
}
