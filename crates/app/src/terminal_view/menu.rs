//! The menu a right click opens in a terminal: Copy, Paste, Select All and Clear, each running
//! the action its key does. While the program takes the mouse the click is the program's, and
//! Shift opens the menu, as in other terminals. On a touch screen a long press opens it, which
//! no program hears of.

use gpui::{Context, DismissEvent, Entity, Focusable as _, Pixels, Point, Subscription, Window};
use text_input::{anchored_menu, touch_menu_entry};
use ui::{ContextMenu, prelude::*};

use super::{Clear, Copy, Paste, SelectAll, TerminalView};
use crate::responsive::is_touch_layout;
use crate::touch_pan::long_press_layer;

pub(super) struct OpenMenu {
    menu: Entity<ContextMenu>,
    position: Point<Pixels>,
    from_touch: bool,
    _dismissed: Subscription,
}

impl TerminalView {
    pub(crate) fn open_menu(
        &mut self,
        position: Point<Pixels>,
        from_touch: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let can_copy = self.terminal.read(cx).has_selection();
        let can_paste = !self.terminal.read(cx).has_exited() && may_have_text(cx);
        let focus = self.focus_handle.clone();
        let view = cx.weak_entity();
        let menu = ContextMenu::build(window, cx, |menu, _, _| {
            if !from_touch {
                return menu
                    .context(focus)
                    .action_disabled_when(!can_copy, "Copy", Box::new(Copy))
                    .action_disabled_when(!can_paste, "Paste", Box::new(Paste))
                    .action("Select All", Box::new(SelectAll))
                    .separator()
                    .action("Clear", Box::new(Clear));
            }
            // Without moving the focus, which would bring up or hide the software keyboard.
            let run = |act: fn(&mut Self, &mut Window, &mut Context<Self>)| {
                let view = view.clone();
                move |window: &mut Window, cx: &mut App| {
                    view.update(cx, |view, cx| act(view, window, cx)).ok();
                }
            };
            let menu = touch_menu_entry(
                menu,
                "Copy",
                !can_copy,
                run(|view, window, cx| view.copy(&Copy, window, cx)),
            );
            let menu = touch_menu_entry(
                menu,
                "Paste",
                !can_paste,
                run(|view, window, cx| view.paste(&Paste, window, cx)),
            );
            let menu = touch_menu_entry(
                menu,
                "Select All",
                false,
                run(|view, window, cx| view.select_all(&SelectAll, window, cx)),
            );
            touch_menu_entry(
                menu.separator(),
                "Clear",
                false,
                run(|view, window, cx| view.clear(&Clear, window, cx)),
            )
        });
        // A tap on the menu gives it the focus as well.
        let previous_focus = window.focused(cx);
        let dismissed = cx.subscribe_in(
            &menu,
            window,
            move |this, dismissed, _: &DismissEvent, window, cx| {
                if this
                    .menu
                    .as_ref()
                    .is_none_or(|open| open.menu != *dismissed)
                {
                    return;
                }
                this.menu = None;
                if dismissed.focus_handle(cx).is_focused(window) {
                    match &previous_focus {
                        Some(focus) => window.focus(focus, cx),
                        None => window.blur(cx),
                    }
                }
                cx.notify();
            },
        );
        if !from_touch {
            window.focus(&menu.focus_handle(cx), cx);
        }
        self.menu = Some(OpenMenu {
            menu,
            position,
            from_touch,
            _dismissed: dismissed,
        });
        cx.notify();
    }

    pub(super) fn render_menu(&self) -> Option<AnyElement> {
        let open = self.menu.as_ref()?;
        Some(anchored_menu(
            open.menu.clone(),
            open.position,
            open.from_touch,
        ))
    }

    pub(super) fn render_long_press(
        &self,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<impl IntoElement> {
        if !is_touch_layout(window) {
            return None;
        }
        let view = cx.weak_entity();
        Some(long_press_layer(move |event, _, window, cx| {
            if event.phase != gpui::TouchPhase::Started || window.default_prevented() {
                return;
            }
            // Claimed, the touch becomes neither a click nor a scroll.
            window.prevent_default();
            cx.stop_propagation();
            view.update(cx, |view, cx| {
                view.open_menu(event.start_position, true, window, cx)
            })
            .ok();
        }))
    }
}

/// Whether there may be something to paste. A browser tells only once it's asked to paste.
fn may_have_text(cx: &App) -> bool {
    cfg!(target_family = "wasm")
        || cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .is_some_and(|text| !text.is_empty())
}
