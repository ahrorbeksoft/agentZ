//! Where a subthread or subchat of this thread opens: a click opens it where the layout mode
//! says (`Shell::open_in_panel`), beside this thread in Side, ⌘-click or a middle click in this
//! thread's place. From a workspace pane, which has no panel, always in the main view.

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
        let has_panel = !self.is_in_pane || self.is_panel_tab;
        if has_panel && !other_place {
            cx.emit(AgentViewEvent::OpenInPanel(key));
        } else {
            self.open_thread(key, cx);
        }
    }

    /// Shows the view as a tab of the tabbed panel: as in a pane, without a header or a
    /// thread panel of its own, but what it opens as a tab opens beside it.
    pub fn show_in_panel_tab(&mut self, cx: &mut Context<Self>) {
        self.is_panel_tab = true;
        self.inspector = None;
        self._inspector_events.clear();
        self.show_in_pane(cx);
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
