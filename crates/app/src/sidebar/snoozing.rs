//! Snoozing from the sidebar: the snooze menu a card's clock opens, Wake Now, and t3code's undo
//! notice for the threads just snoozed. The snoozing itself is `crate::snooze`'s.

use std::time::{Duration, SystemTime};

use gpui::{
    Anchor, AnyElement, App, Context, DismissEvent, Entity, Focusable as _, Point, Subscription,
    Task, Window, anchored, deferred,
};
use ui::{ContextMenu, prelude::*};

use super::{Sidebar, SidebarEvent};
use crate::machines::ThreadKey;
use crate::snooze;

/// How long t3code's undo notice stays after the last thread snoozed.
pub(super) const UNDO_DURATION: Duration = Duration::from_secs(5);

/// What the thread menu offers for snoozing: the snooze menu, with the time the thread's
/// account's used-up limit resets, or Wake Now for a snoozed thread.
#[derive(Clone, Copy)]
pub(super) enum SnoozeItem {
    Snooze(Option<SystemTime>),
    WakeNow,
}

/// The snooze menu a card's clock opened, where it was clicked.
pub(super) struct SnoozeMenu {
    pub(super) thread: ThreadKey,
    menu: Entity<ContextMenu>,
    position: Point<Pixels>,
    _subscription: Subscription,
}

/// t3code's undo notice at the bottom of the sidebar: the threads just snoozed from this app,
/// until a while after the last.
pub(super) struct UndoNotice {
    threads: Vec<ThreadKey>,
    _expiry: Task<()>,
}

impl Sidebar {
    pub(super) fn wake_thread(&mut self, key: ThreadKey, cx: &mut Context<Self>) {
        if let Some(store) = self.store(key.machine, cx) {
            store.update(cx, |store, cx| store.wake_thread(key.thread, cx));
        }
    }

    /// When the thread's account's used-up limit resets, which the snooze menu offers first.
    fn limit_reset(&self, key: ThreadKey, cx: &App) -> Option<SystemTime> {
        let client = self.machines.read(cx).client(key.machine, cx)?;
        let store = self.store(key.machine, cx)?;
        let store = store.read(cx);
        let thread = store.thread(key.thread)?;
        snooze::limit_reset(thread, client.read(cx), SystemTime::now())
    }

    /// The thread menu's snooze item, when the thread has one.
    pub(super) fn snooze_item(&self, key: ThreadKey, cx: &App) -> Option<SnoozeItem> {
        let store = self.store(key.machine, cx)?;
        let store = store.read(cx);
        if store.is_thread_snoozed(key.thread, SystemTime::now()) {
            Some(SnoozeItem::WakeNow)
        } else if store.can_snooze_thread(key.thread) {
            Some(SnoozeItem::Snooze(self.limit_reset(key, cx)))
        } else {
            None
        }
    }

    /// Opens the snooze menu from a card's clock, where it was clicked (t3code's
    /// `SnoozeMenuButton`).
    pub(super) fn deploy_snooze_menu(
        &mut self,
        thread: ThreadKey,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let limit_reset = self.limit_reset(thread, cx);
        let sidebar = cx.entity().downgrade();
        let menu = ContextMenu::build(window, cx, move |menu, _, _| {
            let sidebar = sidebar.clone();
            snooze::snooze_menu(menu, thread, limit_reset, move |_, cx| {
                sidebar
                    .update(cx, |_, cx| cx.emit(SidebarEvent::CustomSnooze(thread)))
                    .ok();
            })
        });
        let previous_focus = window.focused(cx);
        let subscription = cx.subscribe_in(
            &menu,
            window,
            move |this, menu, _: &DismissEvent, window, cx| {
                // Custom…'s dialog takes the focus from the menu, and keeps it.
                if menu.focus_handle(cx).contains_focused(window, cx)
                    && let Some(previous_focus) = &previous_focus
                {
                    window.focus(previous_focus, cx);
                }
                this.snooze_menu = None;
                cx.notify();
            },
        );
        window.focus(&menu.focus_handle(cx), cx);
        self.hide_details(cx);
        self.snooze_menu = Some(SnoozeMenu {
            thread,
            menu,
            position,
            _subscription: subscription,
        });
        cx.notify();
    }

    pub(super) fn render_snooze_menu(&self) -> Option<AnyElement> {
        let snooze_menu = self.snooze_menu.as_ref()?;
        Some(
            deferred(
                anchored()
                    .position(snooze_menu.position)
                    .anchor(Anchor::TopRight)
                    .snap_to_window_with_margin(px(8.))
                    .child(snooze_menu.menu.clone()),
            )
            .with_priority(1)
            .into_any_element(),
        )
    }

    /// A thread snoozed from this app joins the undo notice, which stays a while longer, as
    /// t3code's groups the same action done in a row.
    pub(super) fn offer_undo(&mut self, thread: ThreadKey, cx: &mut Context<Self>) {
        let mut threads = self
            .undo_notice
            .take()
            .map(|notice| notice.threads)
            .unwrap_or_default();
        if !threads.contains(&thread) {
            threads.push(thread);
        }
        let expiry = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(UNDO_DURATION).await;
            this.update(cx, |this, cx| {
                this.undo_notice = None;
                cx.notify();
            })
            .ok();
        });
        self.undo_notice = Some(UndoNotice {
            threads,
            _expiry: expiry,
        });
        cx.notify();
    }

    /// The undo notice's Undo: every thread it counts wakes.
    fn undo_snoozes(&mut self, cx: &mut Context<Self>) {
        let Some(notice) = self.undo_notice.take() else {
            return;
        };
        for thread in notice.threads {
            if let Some(store) = self.store(thread.machine, cx) {
                store.update(cx, |store, cx| store.wake_thread(thread.thread, cx));
            }
        }
        cx.notify();
    }

    /// t3code's notice: "Snoozed 2 threads, Undo", over the sidebar's footer.
    pub(super) fn render_undo_notice(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let count = self.undo_notice.as_ref()?.threads.len();
        let colors = cx.theme().colors();
        Some(
            div()
                .flex_none()
                .px_2()
                .pb_2()
                .child(
                    h_flex()
                        .debug_selector(|| "snooze-undo-notice".into())
                        .pl_2()
                        .pr_1()
                        .py_0p5()
                        .gap_0p5()
                        .rounded_md()
                        .border_1()
                        .border_color(colors.border)
                        .bg(colors.elevated_surface_background)
                        .child(
                            Label::new(format!(
                                "Snoozed {count} {},",
                                if count == 1 { "thread" } else { "threads" }
                            ))
                            .size(LabelSize::Small)
                            .color(Color::Muted),
                        )
                        .child(
                            div().debug_selector(|| "undo-snooze".into()).child(
                                Button::new("undo-snooze", "Undo")
                                    .label_size(LabelSize::Small)
                                    .color(Color::Accent)
                                    .on_click(cx.listener(|this, _, _, cx| this.undo_snoozes(cx))),
                            ),
                        ),
                )
                .into_any_element(),
        )
    }
}
