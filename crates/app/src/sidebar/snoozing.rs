//! Snoozing from the sidebar: the snooze menu a card's alarm clock opens and Wake Now. The
//! snoozing itself is `crate::snooze`'s, and its undo `undo`'s.

use std::rc::Rc;
use std::time::SystemTime;

use gpui::{
    Anchor, AnyElement, App, Context, DismissEvent, Entity, Focusable as _, Point, Subscription,
    Window, anchored, deferred,
};
use ui::{ContextMenu, prelude::*};

use super::{Sidebar, SidebarEvent};
use crate::machines::ThreadKey;
use crate::snooze;

/// What the thread menu offers for snoozing: the snooze menu, with the time the thread's
/// account's used-up limit resets, or Wake Now for a snoozed thread.
#[derive(Clone, Copy)]
pub(super) enum SnoozeItem {
    Snooze(Option<SystemTime>),
    WakeNow,
}

/// The snooze menu a card's alarm clock opened, where it was clicked.
pub(super) struct SnoozeMenu {
    pub(super) thread: ThreadKey,
    menu: Entity<ContextMenu>,
    position: Point<Pixels>,
    _subscription: Subscription,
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
        snooze::limit_reset(thread, client.read(cx), crate::clock::now())
    }

    /// The thread menu's snooze item, when the thread has one.
    pub(super) fn snooze_item(&self, key: ThreadKey, cx: &App) -> Option<SnoozeItem> {
        let store = self.store(key.machine, cx)?;
        let store = store.read(cx);
        if store.is_thread_snoozed(key.thread, crate::clock::now()) {
            Some(SnoozeItem::WakeNow)
        } else if store.can_snooze_thread(key.thread) {
            Some(SnoozeItem::Snooze(self.limit_reset(key, cx)))
        } else {
            None
        }
    }

    /// Opens the snooze menu from a card's alarm clock, where it was clicked (t3code's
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
            snooze::snooze_menu(menu, Rc::from([thread]), limit_reset, move |_, cx| {
                sidebar
                    .update(cx, |_, cx| {
                        cx.emit(SidebarEvent::CustomSnooze(vec![thread]))
                    })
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
}
