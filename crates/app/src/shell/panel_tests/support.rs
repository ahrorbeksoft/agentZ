//! What several of the shell's tests do to its window: a click, a drag, a tab opened.

use gpui::{Modifiers, MouseButton, Pixels, Point, VisualTestContext, point};

use super::super::*;
use crate::tabbed_panel::PanelTab;

pub(in crate::shell) use super::super::full_place::tests::{bounds, key};

/// A click with no fade awaited after it: what's drawn right then is the test's to look at.
pub(in crate::shell) fn click(selector: &'static str, cx: &mut VisualTestContext) {
    let center = bounds(selector, cx).center();
    cx.simulate_click(center, Modifiers::none());
    cx.run_until_parked();
}

pub(in crate::shell) fn open_tab(shell: &Entity<Shell>, tab: PanelTab, cx: &mut VisualTestContext) {
    shell.update_in(cx, |shell, window, cx| shell.open_in_panel(tab, window, cx));
    cx.run_until_parked();
}

/// Whether the open thread's message box has the focus.
pub(in crate::shell) fn thread_has_focus(
    shell: &Entity<Shell>,
    cx: &mut VisualTestContext,
) -> bool {
    shell.update_in(cx, |shell, window, cx| {
        let view = &shell
            .open_threads
            .get(&shell.active_thread.expect("a thread"))
            .expect("its view")
            .view;
        view.focus_handle(cx).is_focused(window)
    })
}

/// Holds what's at `from` and moves it to `to`, as a drag does.
pub(in crate::shell) fn hold_from(
    from: Point<Pixels>,
    to: Point<Pixels>,
    cx: &mut VisualTestContext,
) {
    let none = Modifiers::none();
    cx.simulate_mouse_down(from, MouseButton::Left, none);
    cx.simulate_mouse_move(from + point(px(0.), px(4.)), MouseButton::Left, none);
    hold(to, cx);
}

pub(in crate::shell) fn hold(at: Point<Pixels>, cx: &mut VisualTestContext) {
    for _ in 0..2 {
        cx.simulate_mouse_move(at, MouseButton::Left, Modifiers::none());
    }
}

pub(in crate::shell) fn let_go(at: Point<Pixels>, cx: &mut VisualTestContext) {
    cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
}
