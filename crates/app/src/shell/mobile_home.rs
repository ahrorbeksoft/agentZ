//! The phone's pages (`design/mobile-view`, topics 3 B, 4 C, 11 A): each a header and its body
//! as one piece, so the edge swipe can slide a page whole. The home body is the sidebar
//! drawn for a phone (`sidebar/phone_home.rs`); the shell keeps pull-to-refresh
//! and the back navigation here.

use gpui::{AnyElement, Context, Window};
use ui::prelude::*;

use super::Shell;
use crate::agent_view::unreachable_text;
use crate::server_client::MachineStatus;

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
        self.phone_file = None;
        self.active_thread = None;
        self.sidebar
            .update(cx, |sidebar, cx| sidebar.set_active_thread(None, cx));
        self.trim_kept_threads(cx);
        self.sync_panel(cx);
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    /// A phone page: its header and body as one piece, with a thread's attention banner under
    /// the header, so the edge swipe slides the page whole (topic 3 B).
    pub(super) fn render_mobile_page(
        &self,
        header: AnyElement,
        banner: Option<AnyElement>,
        body: AnyElement,
    ) -> AnyElement {
        v_flex()
            .size_full()
            .child(header)
            .children(banner)
            .child(div().flex_1().min_h_0().child(body))
            .into_any_element()
    }

    /// Whether the home page has its list, rather than Welcome or a machine to wait for.
    pub(super) fn shows_mobile_list(&self, cx: &App) -> bool {
        let machines = self.machines.read(cx);
        !machines.project_groups(cx).is_empty() || machines.has_threads(cx)
    }

    /// The thread list page's body: Welcome before there's a machine, or a project or a thread in
    /// none, else the sidebar, which draws the phone home itself. While a machine that may have
    /// some hasn't answered, it says so in place of Welcome.
    pub(super) fn render_mobile_home_body(&self, cx: &mut Context<Self>) -> AnyElement {
        if self.shows_mobile_list(cx) {
            return self.sidebar.clone().into_any_element();
        }
        match self.unanswered_machine(cx) {
            Some((label, status)) => self.render_mobile_waiting(&label, &status, cx),
            None => self.render_welcome(cx).into_any_element(),
        }
    }

    /// With nothing to list, the machine to wait for: one still connecting, or, when none has
    /// answered, one that can't be reached.
    fn unanswered_machine(&self, cx: &App) -> Option<(SharedString, MachineStatus)> {
        let clients = self.machines.read(cx).clients();
        let mut has_answer = false;
        let mut unreachable = None;
        for client in clients {
            let client = client.read(cx);
            if client.projects().read(cx).has_snapshot() {
                has_answer = true;
                continue;
            }
            let label = client.label().clone();
            match client.status() {
                // Connected, its threads are still on their way.
                MachineStatus::Connecting | MachineStatus::Online => {
                    return Some((label, MachineStatus::Connecting));
                }
                status => {
                    unreachable.get_or_insert_with(|| (label, status.clone()));
                }
            }
        }
        unreachable.filter(|_| !has_answer)
    }

    fn render_mobile_waiting(
        &self,
        label: &str,
        status: &MachineStatus,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let is_connecting = matches!(status, MachineStatus::Connecting);
        v_flex()
            .debug_selector(|| "mobile-home-waiting".into())
            .size_full()
            .items_center()
            .justify_center()
            .gap_3()
            .px_4()
            .child(
                div().text_center().child(
                    Label::new(unreachable_text(label, status))
                        .size(LabelSize::Custom(rems_from_px(15_f32)))
                        .color(Color::Muted),
                ),
            )
            .when(!is_connecting, |this| {
                this.child(
                    div().debug_selector(|| "mobile-home-retry".into()).child(
                        Button::new("mobile-home-retry", "Retry Now")
                            .style(ButtonStyle::Outlined)
                            .on_click(cx.listener(|this, _, _, cx| this.mobile_refresh_all(cx))),
                    ),
                )
            })
            .into_any_element()
    }
}
