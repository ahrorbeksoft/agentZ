//! The phone's pages and the edge swipe that carries a pushed thread back to the
//! home page.

use gpui::{AnyElement, Context, Hsla, ScrollEvent, Window};
use ui::prelude::*;

use super::Shell;
use crate::edge_swipe::{EdgeSwipeStep, SETTLE_DURATION, edge_swipe_layer, render_edge_swipe};
use crate::view_part::still;

impl Shell {
    /// One phone page at a time: the home list, or the pushed thread (or its Changes filling
    /// the page). While the edge swipe moves, the thread page slides over the home page.
    pub(super) fn render_mobile_agents_page(
        &mut self,
        main_background: Hsla,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let showing_thread = self.mobile_showing_thread && self.active_thread.is_some();
        if !showing_thread {
            let body = self.render_mobile_home_body(cx);
            let page = self.render_mobile_page(self.render_mobile_home_header(cx), body, cx);
            return div()
                .flex_1()
                .min_h_0()
                .w_full()
                .child(page)
                .into_any_element();
        }

        let active_view = self
            .active_thread
            .and_then(|thread_id| self.open_threads.get(&thread_id))
            .map(|open_thread| open_thread.view.clone());
        // A phone shows only the Changes tab, over the thread; threads open full screen.
        let shows_changes = self
            .shown_panel(cx)
            .is_some_and(|(_, tabs)| tabs.shows(&crate::tabbed_panel::PanelTab::Changes));
        let content = if let Some(panel) = self.diff_panel.clone().filter(|_| shows_changes) {
            div()
                .debug_selector(|| "diff-panel".into())
                .size_full()
                .child(still(&panel))
                .into_any_element()
        } else {
            div()
                .id("mobile-thread-pane")
                .size_full()
                .bg(main_background)
                .map(|main| match active_view {
                    Some(view) => main.child(view.into_any_element()),
                    None => main.child(self.render_no_thread(cx)),
                })
                .into_any_element()
        };
        let page = self.render_mobile_page(
            self.render_mobile_thread_header(cx.theme().colors().panel_background, None, cx),
            content,
            cx,
        );
        let width = window.viewport_size().width;
        let border = cx.theme().colors().border;
        let swiping = !self.edge_swipe.is_idle();
        let content = if swiping {
            let under_body = self.render_mobile_home_body(cx);
            let under_page =
                self.render_mobile_page(self.render_mobile_home_header(cx), under_body, cx);
            render_edge_swipe(
                under_page,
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
                    .update(cx, |this, cx| this.mobile_edge_swipe_pan(event, window, cx))
                    .ok();
            }))
            .into_any_element()
    }

    /// One touch event in the pushed page's edge swipe. Claimed events stop here, so they can't
    /// also scroll the thread sideways-as-vertical.
    fn mobile_edge_swipe_pan(
        &mut self,
        event: &ScrollEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let width = window.viewport_size().width;
        match self.edge_swipe.step(event, width) {
            EdgeSwipeStep::Changed => {
                cx.stop_propagation();
                cx.notify();
            }
            EdgeSwipeStep::Released { generation, .. } => {
                cx.stop_propagation();
                let task = cx.spawn_in(window, async move |this, cx| {
                    cx.background_executor().timer(SETTLE_DURATION).await;
                    this.update_in(cx, |this, window, cx| {
                        match this.edge_swipe.finish_settle(generation) {
                            Some(true) => this.mobile_go_back(window, cx),
                            Some(false) => cx.notify(),
                            None => {}
                        }
                    })
                    .ok();
                });
                self.edge_swipe.settle_task = Some(task);
                cx.notify();
            }
            EdgeSwipeStep::Ignored => {
                if self.edge_swipe.is_active() {
                    cx.stop_propagation();
                }
            }
        }
    }
}
