//! The menus of a thread's row: the ones a card's own buttons open under them, its alarm
//! clock's snooze menu (`snoozing.rs` fills it) and its badge's list of subthreads, and what
//! holds for those of a right click too: while one is open its row stays lit, and no other
//! row's details open beside it.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    Anchor, AnyElement, App, Bounds, ClickEvent, Context, DismissEvent, Entity, Focusable as _,
    Point, Subscription, WeakEntity, Window, anchored, canvas, deferred, point,
};
use ui::{ContextMenu, prelude::*, utils::touch_menu_backdrop};

use super::parts::listed_subthreads;
use super::{Sidebar, SidebarEvent};
use crate::machines::ThreadKey;

/// Which of a card's buttons opened its menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CardMenuKind {
    Snooze,
    Subthreads,
}

/// The menu a card's button opened, its top right corner at `position`.
pub(super) struct CardMenu {
    kind: CardMenuKind,
    thread: ThreadKey,
    menu: Entity<ContextMenu>,
    position: Point<Pixels>,
    _subscription: Subscription,
}

/// The row whose right-click menu is open. The row holds the menu, which goes with it if the
/// thread leaves the list.
pub(super) struct RowMenu {
    thread: ThreadKey,
    menu: WeakEntity<ContextMenu>,
    _subscription: Subscription,
}

/// Where a button was last drawn, so its menu opens under it rather than under the pointer,
/// where it hid the button.
#[derive(Clone, Default)]
pub(super) struct ButtonPlace(Rc<Cell<Option<Bounds<Pixels>>>>);

impl ButtonPlace {
    /// Laid over the button, which is `relative`.
    pub(super) fn measure(&self) -> impl IntoElement + use<> {
        let place = self.0.clone();
        canvas(move |bounds, _, _| place.set(Some(bounds)), |_, _, _, _| {})
            .absolute()
            .inset_0()
    }

    /// Where the menu's top right corner goes for this click.
    pub(super) fn menu_corner(&self, event: &ClickEvent) -> Point<Pixels> {
        self.0.get().map_or(event.position(), |bounds| {
            point(bounds.right(), bounds.bottom() + px(4.))
        })
    }
}

impl Sidebar {
    pub(super) fn is_card_menu_open(&self, kind: CardMenuKind, thread: ThreadKey) -> bool {
        self.card_menu
            .as_ref()
            .is_some_and(|menu| menu.kind == kind && menu.thread == thread)
    }

    pub(super) fn has_open_menu(&self) -> bool {
        self.card_menu.is_some()
            || self
                .row_menu
                .as_ref()
                .is_some_and(|menu| menu.menu.upgrade().is_some())
    }

    /// Whether the row's right-click menu is open, which keeps the row lit.
    pub(super) fn is_row_menu_open(&self, thread: ThreadKey) -> bool {
        self.row_menu
            .as_ref()
            .is_some_and(|menu| menu.thread == thread && menu.menu.upgrade().is_some())
    }

    /// Notes that the row's right-click menu opened, until it closes.
    pub(super) fn row_menu_opened(
        &mut self,
        thread: ThreadKey,
        menu: &Entity<ContextMenu>,
        cx: &mut Context<Self>,
    ) {
        let subscription = cx.subscribe(menu, |this, menu, _: &DismissEvent, cx| {
            // Another row's may be open by now.
            if this
                .row_menu
                .as_ref()
                .is_some_and(|open| open.menu == menu.downgrade())
            {
                this.row_menu = None;
                cx.notify();
            }
        });
        self.hide_details(cx);
        self.row_menu = Some(RowMenu {
            thread,
            menu: menu.downgrade(),
            _subscription: subscription,
        });
        cx.notify();
    }

    /// Focuses a menu the sidebar draws itself, and gives the focus back as it closes, once
    /// `closed` has forgotten it.
    pub(super) fn focus_menu(
        &mut self,
        menu: &Entity<ContextMenu>,
        closed: impl Fn(&mut Self) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Subscription {
        let previous_focus = window.focused(cx);
        let subscription = cx.subscribe_in(
            menu,
            window,
            move |this, menu, _: &DismissEvent, window, cx| {
                // What the entry opened may have taken the focus from the menu, and keeps it,
                // as the Custom… snooze dialog does.
                if menu.focus_handle(cx).contains_focused(window, cx)
                    && let Some(previous_focus) = &previous_focus
                {
                    window.focus(previous_focus, cx);
                }
                closed(this);
                cx.notify();
            },
        );
        window.focus(&menu.focus_handle(cx), cx);
        self.hide_details(cx);
        cx.notify();
        subscription
    }

    pub(super) fn open_card_menu(
        &mut self,
        kind: CardMenuKind,
        thread: ThreadKey,
        menu: Entity<ContextMenu>,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let subscription = self.focus_menu(&menu, |this| this.card_menu = None, window, cx);
        self.card_menu = Some(CardMenu {
            kind,
            thread,
            menu,
            position,
            _subscription: subscription,
        });
    }

    pub(super) fn render_card_menu(&self, window: &Window, cx: &App) -> Option<AnyElement> {
        let card_menu = self.card_menu.as_ref()?;
        Some(
            deferred(
                div()
                    .absolute()
                    .children(touch_menu_backdrop(window, cx))
                    .child(
                        anchored()
                            .position(card_menu.position)
                            .anchor(Anchor::TopRight)
                            .snap_to_window_with_margin(px(8.))
                            .child(card_menu.menu.clone()),
                    ),
            )
            .with_priority(1)
            .into_any_element(),
        )
    }

    /// Opens the list of a parent card's subthreads from its badge, each opening the one
    /// picked.
    pub(super) fn open_subthreads_menu(
        &mut self,
        thread: ThreadKey,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let entries = self.subthread_entries(thread, cx);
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
        self.open_card_menu(CardMenuKind::Subthreads, thread, menu, position, window, cx);
    }

    fn subthread_entries(&self, thread: ThreadKey, cx: &App) -> Vec<(ThreadKey, SharedString)> {
        let Some(store) = self.store(thread.machine, cx) else {
            return Vec::new();
        };
        listed_subthreads(store.read(cx), thread.thread)
            .into_iter()
            .map(|subthread| {
                let key = ThreadKey {
                    machine: thread.machine,
                    thread: subthread.id,
                };
                (key, SharedString::from(subthread.title.clone()))
            })
            .collect()
    }
}
