//! How long a working thread has worked, beside Working on its card, as t3code's
//! `WorkingDuration` has it. The sidebar draws again only when one it shows changes.

use std::time::Duration;

use gpui::{Context, Entity, SharedString};
use projects::ThreadId;
use util::ResultExt as _;

use super::Sidebar;
use crate::project_store::ProjectStore;
use crate::times::{format_working, until_working_changes};

impl Sidebar {
    /// How long the thread has worked, "5m", while it shows as Working.
    pub(super) fn working_time(
        &self,
        store: &Entity<ProjectStore>,
        thread: ThreadId,
        cx: &mut Context<Self>,
    ) -> Option<SharedString> {
        let store = store.read(cx);
        let worked = store.running_for(store.working_since(thread)?);
        self.draw_again_in(until_working_changes(worked), cx);
        Some(format_working(worked).into())
    }

    /// Draws the sidebar again after `wait`, or sooner when a card already asked for that. Each
    /// drawing asks anew, so a sidebar that's hidden or has nothing working waits for nothing.
    fn draw_again_in(&self, wait: Duration, cx: &mut Context<Self>) {
        let at = crate::clock::now() + wait;
        let mut tick = self.working_time_tick.borrow_mut();
        if tick.as_ref().is_some_and(|(sooner, _)| *sooner <= at) {
            return;
        }
        let task = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            this.update(cx, |this, cx| {
                this.working_time_tick.take();
                cx.notify();
            })
            .log_err();
        });
        *tick = Some((at, task));
    }
}
