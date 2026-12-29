//! The menu a parent card's subthreads badge opens: its subthreads, each opening the one picked.

use gpui::{
    Anchor, AnyElement, Context, DismissEvent, Entity, Focusable as _, Point, Subscription, Window,
    anchored, deferred,
};
use ui::{ContextMenu, prelude::*};

use super::parts::listed_subthreads;
use super::{Sidebar, SidebarEvent};
use crate::machines::ThreadKey;

/// The subthreads menu a parent card's badge opened, where it was clicked.
pub(super) struct SubthreadsMenu {
    pub(super) thread: ThreadKey,
    menu: Entity<ContextMenu>,
    position: Point<Pixels>,
    _subscription: Subscription,
}

impl Sidebar {
    /// Opens the subthreads menu from a parent card's badge, where it was clicked.
    pub(super) fn deploy_subthreads_menu(
        &mut self,
        thread: ThreadKey,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let entries: Vec<(crate::machines::ThreadKey, SharedString)> = self
            .store(thread.machine, cx)
            .map(|store| {
                listed_subthreads(store.read(cx), thread.thread)
                    .into_iter()
                    .map(|subthread| {
                        (
                            ThreadKey {
                                machine: thread.machine,
                                thread: subthread.id,
                            },
                            SharedString::from(subthread.title.clone()),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        if entries.is_empty() {
            return;
        }
        let sidebar = cx.entity().downgrade();
        let menu = ContextMenu::build(window, cx, move |mut menu, _, _| {
            for (key, title) in entries {
                let sidebar = sidebar.clone();
                menu = menu.entry(title, None, move |_, cx| {
                    sidebar
                        .update(cx, |_, cx| cx.emit(SidebarEvent::OpenThread(key)))
                        .ok();
                });
            }
            menu
        });
        let previous_focus = window.focused(cx);
        let subscription = cx.subscribe_in(
            &menu,
            window,
            move |this, menu, _: &DismissEvent, window, cx| {
                if menu.focus_handle(cx).contains_focused(window, cx)
                    && let Some(previous_focus) = &previous_focus
                {
                    window.focus(previous_focus, cx);
                }
                this.subthreads_menu = None;
                cx.notify();
            },
        );
        window.focus(&menu.focus_handle(cx), cx);
        self.hide_details(cx);
        self.subthreads_menu = Some(SubthreadsMenu {
            thread,
            menu,
            position,
            _subscription: subscription,
        });
        cx.notify();
    }

    pub(super) fn render_subthreads_menu(&self) -> Option<AnyElement> {
        let subthreads_menu = self.subthreads_menu.as_ref()?;
        Some(
            deferred(
                anchored()
                    .position(subthreads_menu.position)
                    .anchor(Anchor::TopRight)
                    .snap_to_window_with_margin(px(8.))
                    .child(subthreads_menu.menu.clone()),
            )
            .with_priority(1)
            .into_any_element(),
        )
    }
}
