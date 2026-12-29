//! Snoozing from the sidebar: the snooze menu a card's alarm clock opens and Wake Now. The
//! snoozing itself is `crate::snooze`'s, and its undo `undo`'s.

use std::rc::Rc;
use std::time::SystemTime;

use gpui::{App, Context, Point, Window};
use ui::{ContextMenu, prelude::*};

use super::card_menus::CardMenuKind;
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

    /// Opens the snooze menu under a card's alarm clock (t3code's `SnoozeMenuButton`).
    pub(super) fn open_snooze_menu(
        &mut self,
        thread: ThreadKey,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let limit_reset = self.limit_reset(thread, cx);
        let sidebar = cx.entity().downgrade();
        let menu = ContextMenu::build(window, cx, move |menu, _, cx| {
            let sidebar = sidebar.clone();
            snooze::snooze_menu(
                menu,
                Rc::from([thread]),
                limit_reset,
                move |_, cx| {
                    sidebar
                        .update(cx, |_, cx| {
                            cx.emit(SidebarEvent::CustomSnooze(vec![thread]))
                        })
                        .ok();
                },
                cx,
            )
        });
        self.open_card_menu(CardMenuKind::Snooze, thread, menu, position, window, cx);
    }
}
