//! Where a subthread or subchat of this thread opens: a click opens it where the shell opens
//! things (`Shell::open_in_panel`), as a tab of the side panel while that's open and else in
//! this thread's place, as ⌘-click or a middle click always does.

use gpui::Context;
use projects::ThreadId;

use crate::machines::ThreadKey;
use crate::subthread_rows::working_thread;

use super::{AgentView, AgentViewEvent};

impl AgentView {
    pub(super) fn open_subthread(
        &mut self,
        thread_id: ThreadId,
        other_place: bool,
        cx: &mut Context<Self>,
    ) {
        // A task delegated to another machine works there.
        let key = match self.store.read(cx).thread(thread_id) {
            Some(subthread) => {
                let (client, working) = working_thread(&self.client, subthread, cx);
                ThreadKey {
                    machine: client.read(cx).machine(),
                    thread: working,
                }
            }
            None => ThreadKey {
                machine: self.client.read(cx).machine(),
                thread: thread_id,
            },
        };
        if other_place {
            self.open_thread(key, cx);
        } else {
            cx.emit(AgentViewEvent::OpenInPanel(key));
        }
    }

    /// Shows the view as a tab of the side panel, without a header or a thread panel of its
    /// own. What it opens as a tab opens beside it.
    pub fn show_in_panel_tab(&mut self, cx: &mut Context<Self>) {
        if self.is_panel_tab {
            return;
        }
        self.is_panel_tab = true;
        self.terminal_place = None;
        self.inspector = None;
        self._inspector_events.clear();
        cx.notify();
    }

    /// Shows the view as the thread itself again, with its header and panel.
    pub(crate) fn show_in_main_area(&mut self, cx: &mut Context<Self>) {
        if !self.is_panel_tab {
            return;
        }
        self.is_panel_tab = false;
        self.make_inspector(cx);
        cx.notify();
    }

    /// The tabbed panel's New Subchat: a subchat of this thread, which opens where subchats
    /// open. False where this thread can't have one (a draft, a subthread, an archived one).
    pub(crate) fn new_subchat_beside(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.can_start_subchat(cx) {
            return false;
        }
        self.start_subchat(cx);
        true
    }

    pub(crate) fn can_start_subchat_beside(&self, cx: &gpui::App) -> bool {
        self.can_start_subchat(cx)
    }
}
