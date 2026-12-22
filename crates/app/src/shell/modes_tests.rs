//! Tests of the layout modes' switch and keys (`design/small-and-wide`, topic 12 A): where a
//! new install starts, a click on each side, ⌘⌥1 to ⌘⌥3, what goes to threads or workspaces
//! changing the mode, and a phone, which keeps its own switch.

use gpui::{Modifiers, TestAppContext, VisualTestContext, point};

use super::panel_tests::{open, open_shell};
use super::*;
use crate::ToggleDiff;
use crate::layout_mode::LayoutMode;

fn mode(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> LayoutMode {
    shell.read_with(cx, |shell, cx| shell.mode(cx))
}

fn shows_workspaces(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> bool {
    shell.read_with(cx, |shell, cx| shell.view(cx) == MainView::Workspaces)
}

/// Clicks the switch's side for `mode`, at its place in the row.
fn click_side(mode: LayoutMode, cx: &mut VisualTestContext) {
    let switch = cx
        .debug_bounds("layout-mode-switch")
        .expect("the title bar's switch");
    let x = match mode {
        LayoutMode::FullScreen => switch.left() + px(14.),
        LayoutMode::Side => switch.left() + switch.size.width * 0.45,
        LayoutMode::Workspace => switch.right() - px(14.),
    };
    cx.simulate_click(point(x, switch.center().y), Modifiers::none());
    cx.run_until_parked();
}

/// The switch starts at Side and each side of it goes to its mode, with names or, in a narrow
/// window, icons alone.
#[gpui::test]
fn the_switch_goes_to_each_mode(cx: &mut TestAppContext) {
    let (shell, cx) = open_shell(cx);
    open(&shell, 5, cx);
    assert!(mode(&shell, cx) == LayoutMode::Side);
    let mut widths = Vec::new();
    for window in [3440., 1440., 780.] {
        cx.simulate_resize(gpui::size(px(window), px(800.)));
        cx.run_until_parked();
        for to in LayoutMode::ALL {
            click_side(to, cx);
            assert!(mode(&shell, cx) == to, "{to:?} at {window}");
            assert_eq!(shows_workspaces(&shell, cx), to == LayoutMode::Workspace);
        }
        let switch = cx.debug_bounds("layout-mode-switch").expect("the switch");
        widths.push(switch.size.width);
    }
    assert_eq!(widths[0], widths[1]);
    assert!(widths[2] < widths[1], "icons alone: {widths:?}");
}

/// ⌘⌥1, ⌘⌥2 and ⌘⌥3 (Ctrl+Alt elsewhere), with the composer focused as a mode is left with it,
/// and from Workspaces too. ⌥ alone types what it does on the keyboard.
#[gpui::test]
fn the_keys_go_to_each_mode(cx: &mut TestAppContext) {
    let (shell, cx) = open_shell(cx);
    // Connected, so the conversation has the composer that takes the focus.
    cx.update(|_, cx| Machines::local(cx).update(cx, |client, cx| client.set_online_for_test(cx)));
    open(&shell, 5, cx);
    for (mac, linux, to) in [
        ("cmd-alt-1", "ctrl-alt-1", LayoutMode::FullScreen),
        ("cmd-alt-2", "ctrl-alt-2", LayoutMode::Side),
        ("cmd-alt-3", "ctrl-alt-3", LayoutMode::Workspace),
        ("cmd-alt-1", "ctrl-alt-1", LayoutMode::FullScreen),
    ] {
        cx.simulate_keystrokes(crate::platform_keys(mac, linux));
        cx.run_until_parked();
        assert!(mode(&shell, cx) == to, "{mac}");
    }
    cx.simulate_keystrokes("alt-2");
    cx.run_until_parked();
    assert!(mode(&shell, cx) == LayoutMode::FullScreen);
}

/// What opens a thread from Workspaces goes back to the last of Full Screen and Side, and what
/// goes to Workspaces is in its mode.
#[gpui::test]
fn a_thread_comes_back_in_the_last_mode_for_threads(cx: &mut TestAppContext) {
    let (shell, cx) = open_shell(cx);
    for last in [LayoutMode::FullScreen, LayoutMode::Side] {
        open(&shell, 5, cx);
        let go = |view: MainView, cx: &mut VisualTestContext| {
            shell.update_in(cx, |shell, window, cx| shell.set_view(view, window, cx));
            cx.run_until_parked();
        };
        shell.update_in(cx, |shell, window, cx| shell.set_mode(last, window, cx));
        go(MainView::Workspaces, cx);
        assert!(mode(&shell, cx) == LayoutMode::Workspace);
        open(&shell, 6, cx);
        assert!(mode(&shell, cx) == last, "back in {last:?}");
        assert!(cx.debug_bounds("agent-conversation").is_some());
    }
}

/// A phone has no room for modes: Full Screen kept from a wider window is Side there, and its
/// switch still has the two views. Wide again, it's Full Screen.
#[gpui::test]
fn a_phone_keeps_what_it_has(cx: &mut TestAppContext) {
    let (shell, cx) = open_shell(cx);
    open(&shell, 5, cx);
    shell.update_in(cx, |shell, window, cx| {
        shell.set_mode(LayoutMode::FullScreen, window, cx)
    });
    cx.run_until_parked();
    cx.simulate_resize(gpui::size(px(390.), px(844.)));
    cx.run_until_parked();
    assert!(cx.debug_bounds("layout-mode-switch").is_none());
    assert!(mode(&shell, cx) == LayoutMode::Side);
    cx.dispatch_action(ToggleDiff);
    cx.run_until_parked();
    assert!(cx.debug_bounds("full-place").is_none());

    cx.simulate_resize(gpui::size(px(1440.), px(900.)));
    cx.run_until_parked();
    assert!(mode(&shell, cx) == LayoutMode::FullScreen);
    assert!(cx.debug_bounds("tabbed-panel").is_none());
}
