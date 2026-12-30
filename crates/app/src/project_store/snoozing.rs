//! Snoozing and waking threads (`crate::snooze` has the menus): the change shows at once and
//! goes to the thread's server, and what the user's messages do to a snoozed one.

use std::time::SystemTime;

use agentz_protocol::Request;
use anyhow::{Result, bail};
use gpui::Context;
use projects::{Thread, ThreadId};

use super::{ProjectStore, ProjectStoreEvent, ThreadStatus, ThreadUndo};
use crate::app_settings::AppSettingsStore;

impl ProjectStore {
    /// A snoozed thread's state is worked out from the time (t3code's `effectiveSnoozed`), and
    /// nothing else changes as its snooze ends, so this notifies then.
    pub(super) fn schedule_wake(&mut self, cx: &mut Context<Self>) {
        let now = crate::clock::now();
        let soonest = self
            .store
            .threads()
            .iter()
            .filter_map(|thread| thread.snoozed_until)
            .filter(|until| *until > now && !projects::is_indefinite(*until))
            .min();
        self._wake_timer = soonest.map(|until| {
            let delay = until.duration_since(now).unwrap_or_default();
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(delay).await;
                this.update(cx, |this, cx| {
                    this.schedule_wake(cx);
                    cx.notify();
                })
                .ok();
            })
        });
    }

    /// Whether the thread stays snoozed though its turn ended, until it needs the user.
    pub fn is_snooze_kept(&self, id: ThreadId) -> bool {
        self.store.is_snooze_kept(id, crate::clock::now())
    }

    /// Whether Snooze is offered for the thread (t3code's `canSnooze`): an agent thread in the
    /// list, neither snoozed already nor waiting for the user, which would hide what it asks.
    pub fn can_snooze_thread(&self, id: ThreadId) -> bool {
        self.can_snooze_with_status(id, self.thread_status(id))
    }

    /// [`Self::can_snooze_thread`] when the caller already computed the thread's status.
    pub fn can_snooze_with_status(&self, id: ThreadId, status: Option<ThreadStatus>) -> bool {
        self.store.thread(id).is_some_and(Thread::can_snooze)
            && !self.store.is_thread_snoozed(id, crate::clock::now())
            && !matches!(
                status,
                Some(ThreadStatus::PendingApproval | ThreadStatus::AwaitingInput)
            )
    }

    /// Refused here as the server would refuse it, so whatever asked can say why at once.
    pub fn snooze_thread(
        &mut self,
        id: ThreadId,
        until: SystemTime,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        self.snooze_without_undo(id, until, cx)?;
        cx.emit(ProjectStoreEvent::Undoable(id, ThreadUndo::Snoozed));
        Ok(())
    }

    pub(super) fn snooze_without_undo(
        &mut self,
        id: ThreadId,
        until: SystemTime,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        if !self.take_change(cx) {
            bail!("its machine is offline");
        }
        self.store.snooze_thread(id, until)?;
        self.schedule_wake(cx);
        cx.notify();
        self.send_change(
            Request::SnoozeThread {
                thread_id: id,
                until,
            },
            cx,
        );
        Ok(())
    }

    /// As the user sends the thread a message: it wakes a snoozed one on the server, unless the
    /// setting keeps it snoozed until its time or until it needs the user. Which one holds is
    /// decided here, by the app that sends the message, just before it goes.
    pub(crate) fn sending_message(&mut self, id: ThreadId, cx: &mut Context<Self>) {
        let now = crate::clock::now();
        if !self.store.is_thread_snoozed(id, now) || !self.takes_changes(cx) {
            return;
        }
        let keeps = AppSettingsStore::global(cx)
            .read(cx)
            .settings()
            .keep_snoozed;
        match (keeps, self.store.is_snooze_kept(id, now)) {
            (true, false) => {
                self.store.keep_snoozed(id);
                cx.notify();
                self.send_change(Request::KeepSnoozed(id), cx);
            }
            // An earlier message left it snoozed, and this one doesn't.
            (false, true) => self.wake_thread(id, cx),
            _ => {}
        }
    }

    /// Wake Now for a snoozed thread, or the end of a woken one's mark.
    pub fn wake_thread(&mut self, id: ThreadId, cx: &mut Context<Self>) {
        if self
            .store
            .thread(id)
            .is_none_or(|thread| thread.snoozed_until.is_none())
        {
            return;
        }
        if !self.take_change(cx) {
            return;
        }
        self.store.wake_thread(id);
        cx.notify();
        self.send_change(Request::WakeThread(id), cx)
    }
}
