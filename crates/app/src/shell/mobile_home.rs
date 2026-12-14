//! The phone's pages (`design/mobile-view`, topics 3 B, 4 C, 11 A): each a header and its body
//! as one piece, so Brief B's edge swipe can slide a page whole. The home body is the sidebar
//! drawn for a phone (`sidebar/phone_home.rs`); the shell keeps only the waiting banner's data,
//! pull-to-refresh and the back navigation here.

use gpui::{AnyElement, App, Context, Window};
use ui::prelude::*;

use super::Shell;
use crate::machines::{MachineId, ThreadKey};
use crate::project_store::ThreadStatus;

impl Shell {
    /// Another thread (not the currently visible one) that needs approval or input, for the slim
    /// banner under the mobile header (`design/mobile-view`, topic 11 A).
    pub(super) fn other_waiting_thread(&self, cx: &App) -> Option<(ThreadKey, SharedString)> {
        let machines = self.machines.read(cx);
        let mut best: Option<(ThreadKey, ThreadStatus, SharedString)> = None;
        for (machine, thread) in machines.active_threads(cx) {
            let key = ThreadKey {
                machine,
                thread: thread.id,
            };
            if self.mobile_showing_thread && self.active_thread == Some(key) {
                continue;
            }
            let Some(status) = machines
                .projects(machine, cx)
                .and_then(|store| store.read(cx).thread_status(thread.id))
            else {
                continue;
            };
            if !matches!(
                status,
                ThreadStatus::PendingApproval | ThreadStatus::AwaitingInput
            ) {
                continue;
            }
            let verb = match status {
                ThreadStatus::PendingApproval => "needs approval",
                _ => "needs input",
            };
            let agent = thread.agent_id.as_deref().unwrap_or("Agent");
            let machine_name = machines.label(machine, cx);
            let text: SharedString = if machine == MachineId::Local {
                format!("{agent} · {} {verb}", thread.title).into()
            } else {
                format!("{agent} on {machine_name} {verb}").into()
            };
            let is_more_urgent = status == ThreadStatus::PendingApproval;
            if best.is_none() || is_more_urgent {
                best = Some((key, status, text));
                if is_more_urgent {
                    break;
                }
            }
        }
        best.map(|(key, _, text)| (key, text))
    }

    /// Reconnects every machine and refreshes lists (mobile pull/tap-to-refresh, topic 14 D).
    /// Nothing calls it until Brief B's pull-to-refresh gesture hooks in.
    #[allow(dead_code)]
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
        self.sync_diff_panel(cx);
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    /// A phone page: its header and body as one piece, with the attention banner under the
    /// header, so a later swipe can slide the page whole (topic 3 B).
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

    /// The Agents list page's body: Welcome before there's a machine or a project, as the
    /// desktop's main area shows then, else the sidebar, which draws the phone home itself.
    pub(super) fn render_mobile_home_body(&self, cx: &mut Context<Self>) -> AnyElement {
        let machines = self.machines.read(cx);
        if machines.clients().is_empty() || machines.project_groups(cx).is_empty() {
            return self.render_welcome(cx).into_any_element();
        }
        self.sidebar.clone().into_any_element()
    }
}
