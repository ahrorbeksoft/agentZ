//! The phone's pages and the edge swipe that carries a page back to the one under it: a pushed
//! thread to the home list or the thread it belongs to, what covers a thread to the thread.

use gpui::{AnyElement, Context, Hsla, Window};
use ui::prelude::*;

use super::Shell;
use super::mobile_layers::MobileLayer;
use crate::edge_swipe::{self, edge_swipe_layer, render_edge_swipe};
use crate::machines::ThreadKey;
use crate::responsive::SafeAreaInsets;
use crate::view_part::still;

/// A page lower than this keeps its height for the conversation.
const LOW_PAGE_HEIGHT: Pixels = px(540.);
/// One lower than this has no room for its header over a message being typed.
const TYPING_PAGE_HEIGHT: Pixels = px(240.);

impl Shell {
    /// One phone page at a time: the home list, or the pushed thread (or what covers it
    /// filling the page). While the edge swipe moves, the page slides over the one Back goes to.
    pub(super) fn render_mobile_agents_page(
        &mut self,
        main_background: Hsla,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let showing_thread = self.mobile_showing_thread && self.active_thread.is_some();
        // Held sideways, the page stays clear of the notch and the rounded corners.
        let insets = SafeAreaInsets::current();
        if !showing_thread {
            return div()
                .flex_1()
                .min_h_0()
                .w_full()
                .bg(cx.theme().colors().panel_background)
                .pl(insets.left)
                .pr(insets.right)
                .child(self.render_mobile_home_page(window, cx))
                .into_any_element();
        }

        let layer = self.mobile_layer(cx);
        let covers_thread = layer.is_some();
        let has_file = matches!(layer, Some(MobileLayer::File(_)));
        let page = self.render_mobile_thread_page(layer, main_background, window, cx);
        let width = window.viewport_size().width;
        let border = cx.theme().colors().border;
        let swiping = !self.edge_swipe.is_idle();
        let content = if swiping {
            let under_page = if has_file {
                let under = self.mobile_layer_under_file(cx);
                self.render_mobile_thread_page(under, main_background, window, cx)
            } else if covers_thread {
                self.render_mobile_thread_page(None, main_background, window, cx)
            } else if let Some(parent) = self.mobile_parent(cx) {
                self.render_mobile_parent_page(parent, main_background, cx)
            } else {
                self.render_mobile_home_page(window, cx)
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
            .bg(cx.theme().colors().panel_background)
            .pl(insets.left)
            .pr(insets.right)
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

    fn render_mobile_home_page(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        // Searching or renaming, the list has the room over the keyboard.
        let sidebar = self.sidebar.read(cx);
        let is_list = self.shows_mobile_list(cx)
            && !sidebar.is_searching_on_phone(window, cx)
            && !sidebar.is_renaming();
        let body = self.render_mobile_home_body(cx);
        let page = self.render_mobile_page(self.render_mobile_home_header(cx), None, body);
        div()
            .relative()
            .size_full()
            .child(page)
            .when(is_list, |home| {
                home.child(self.render_mobile_new_button(cx))
            })
            .into_any_element()
    }

    /// The pushed thread, or `layer` in its place.
    fn render_mobile_thread_page(
        &self,
        layer: Option<MobileLayer>,
        main_background: Hsla,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let covers_thread = layer.is_some();
        // Sideways or over a keyboard there's no height for it.
        let is_low = window.viewport_size().height < LOW_PAGE_HEIGHT;
        let header = self.render_mobile_thread_header(layer.as_ref(), cx);
        let content = match layer {
            Some(MobileLayer::File(viewer)) => div()
                .debug_selector(|| "mobile-file".into())
                .size_full()
                .child(viewer)
                .into_any_element(),
            Some(MobileLayer::Changes(panel)) => div()
                .debug_selector(|| "diff-panel".into())
                .size_full()
                .child(still(&panel))
                .into_any_element(),
            // The thread's view draws its terminals in the conversation's place.
            Some(MobileLayer::Terminals(_)) | None => {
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
        // What covers a thread, or a message being written, has the page to itself.
        let banner = if covers_thread || is_low || self.is_mobile_typing(cx) {
            None
        } else {
            self.render_mobile_attention_banner(cx)
        };
        // Sideways over a keyboard the message is all there's room for.
        if window.viewport_size().height < TYPING_PAGE_HEIGHT && self.is_mobile_typing(cx) {
            return div().size_full().child(content).into_any_element();
        }
        self.render_mobile_page(header, banner, content)
    }

    /// The thread Back leads to from a subthread, under the page the edge swipe moves.
    fn render_mobile_parent_page(
        &self,
        parent: ThreadKey,
        main_background: Hsla,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let title = self
            .thread(parent, cx)
            .map(|thread| thread.title)
            .unwrap_or_default();
        let header = self.render_mobile_bar_under(title.into(), cx);
        let view = self
            .open_threads
            .get(&parent)
            .map(|open| open.view.clone().into_any_element());
        self.render_mobile_page(
            header,
            None,
            div()
                .size_full()
                .bg(main_background)
                .children(view)
                .into_any_element(),
        )
    }
}
