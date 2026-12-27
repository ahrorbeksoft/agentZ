//! The phone's pages (`design/mobile-view`, topics 3 B, 4 C, 11 A): each a header and its body
//! as one piece, so the edge swipe can slide a page whole. The home body is the sidebar
//! drawn for a phone (`sidebar/phone_home.rs`); the shell keeps pull-to-refresh
//! and the back navigation here.

use gpui::{AnyElement, Context, Window};
use ui::prelude::*;

use super::Shell;

impl Shell {
    /// Reconnects every machine and refreshes lists (mobile pull-to-refresh, topic 14 D).
    pub(super) fn mobile_refresh_all(&mut self, cx: &mut Context<Self>) {
        let clients = self.machines.read(cx).clients().to_vec();
        for client in clients {
            client.update(cx, |client, _| client.retry());
        }
        if let Some(account) = crate::user_account::UserAccountStore::try_global(cx) {
            account.update(cx, |account, cx| account.sync_now(cx));
        }
        cx.notify();
    }

    /// Back to the threads list from a pushed thread. The thread closes as the active one, as
    /// t3code's index route has no open thread: its view is kept hidden, so returning to it is
    /// instant, and the server stops counting it open. A no-op unless a thread is pushed, so
    /// the browser's Back at the list doesn't clear state the list doesn't have.
    pub(super) fn mobile_go_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.mobile_showing_thread {
            return;
        }
        self.mobile_showing_thread = false;
        self.active_thread = None;
        self.sidebar
            .update(cx, |sidebar, cx| sidebar.set_active_thread(None, cx));
        self.trim_kept_threads(cx);
        self.sync_panel(cx);
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    /// A phone page: its header and body as one piece, with the attention banner under the
    /// header, so the edge swipe slides the page whole (topic 3 B).
    pub(super) fn render_mobile_page(
        &self,
        header: AnyElement,
        body: AnyElement,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        v_flex()
            .size_full()
            .child(header)
            .children(self.render_mobile_attention_banner(cx))
            .child(div().flex_1().min_h_0().child(body))
            .into_any_element()
    }

    /// The thread list page's body: Welcome before there's a machine, or a project or a thread in
    /// none, as the desktop's main area shows then, else the sidebar, which draws the phone home
    /// itself.
    pub(super) fn render_mobile_home_body(&self, cx: &mut Context<Self>) -> AnyElement {
        let machines = self.machines.read(cx);
        if machines.clients().is_empty()
            || machines.project_groups(cx).is_empty() && !machines.has_threads(cx)
        {
            return self.render_welcome(cx).into_any_element();
        }
        self.sidebar.clone().into_any_element()
    }
}
