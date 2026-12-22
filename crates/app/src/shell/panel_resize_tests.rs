//! Tests of panels resized where room is short (`design/panels`, topics 3 to 5): an edge moves
//! only its own panel and keeps only what shows, full screen can be left again, and the
//! window's own frame counts.

use gpui::{Decorations, Modifiers, MouseButton, TestAppContext, Tiling, VisualTestContext, point};
use projects::ThreadId;

use super::panel_tests::{drag, open, open_shell, width};
use super::*;
use crate::ToggleDiff;
use crate::app_settings::PanelWidths;
use crate::panel_layouts::{DEFAULT_SIDEBAR_WIDTH, DEFAULT_TABBED_PANEL_WIDTH, ThreadPanel};
use crate::tabbed_panel::PanelTab;

fn resize(width: f32, cx: &mut VisualTestContext) {
    cx.simulate_resize(gpui::size(px(width), px(800.)));
    cx.run_until_parked();
}

fn bounds(selector: &'static str, cx: &mut VisualTestContext) -> gpui::Bounds<Pixels> {
    cx.debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is shown"))
}

fn click(selector: &'static str, cx: &mut VisualTestContext) {
    let center = bounds(selector, cx).center();
    cx.simulate_click(center, Modifiers::none());
    cx.run_until_parked();
}

fn key(thread: u64) -> ThreadKey {
    ThreadKey {
        machine: MachineId::Local,
        thread: ThreadId(thread),
    }
}

fn open_tab(shell: &Entity<Shell>, thread: u64, cx: &mut VisualTestContext) {
    shell.update_in(cx, |shell, window, cx| {
        shell.open_in_panel(PanelTab::thread(key(thread)), window, cx)
    });
    cx.run_until_parked();
}

/// Dragging an edge past where the panels stop moves nothing, and keeps nothing: the width set
/// is still there once the window grows, not one never shown.
#[gpui::test]
fn a_drag_past_the_room_there_is_keeps_the_width_set(cx: &mut TestAppContext) {
    let (shell, cx) = open_shell(cx);
    open(&shell, 5, cx);
    cx.dispatch_action(ToggleDiff);
    // The conversation keeps 560 px beside the thread panel's 280, so Changes has 370 left.
    resize(1500., cx);
    assert_eq!(width("tabbed-panel", cx), Some(px(370.)));
    drag("tabbed-panel-resize-edge", -200., cx);
    assert_eq!(width("tabbed-panel", cx), Some(px(370.)));

    // The sidebar's widens as far as the others give way: Changes to 360, the thread panel to
    // 240.
    drag("sidebar-resize-edge", 300., cx);
    assert_eq!(width("sidebar", cx), Some(px(340.)));

    resize(2400., cx);
    assert_eq!(width("tabbed-panel", cx), Some(DEFAULT_TABBED_PANEL_WIDTH));
    assert_eq!(width("sidebar", cx), Some(px(340.)));

    // Full screen, Changes has no width of its own to leave.
    resize(1440., cx);
    click("panel-full-screen-1", cx);
    drag("sidebar-resize-edge", 40., cx);
    assert_eq!(width("sidebar", cx), Some(px(380.)));
}

/// With Changes narrowed for want of room, the thread panel narrows by as far as its edge is
/// dragged, though Changes takes the room and moves it; dragged back, it's as it was.
#[gpui::test]
fn the_thread_panel_follows_its_edge_beside_a_squeezed_panel(cx: &mut TestAppContext) {
    let (shell, cx) = open_shell(cx);
    open(&shell, 5, cx);
    cx.dispatch_action(ToggleDiff);
    resize(1600., cx);
    assert_eq!(width("thread-inspector", cx), Some(px(280.)));
    assert_eq!(width("tabbed-panel", cx), Some(px(470.)));

    // On the panel's very edge, so its width follows to the pixel.
    let edge = point(
        bounds("thread-inspector", cx).left(),
        bounds("thread-panel-resize-edge", cx).center().y,
    );
    let none = Modifiers::none();
    cx.simulate_mouse_down(edge, MouseButton::Left, none);
    for by in [4., 10., 16., 20., 20., 20.] {
        cx.simulate_mouse_move(edge + point(px(by), px(0.)), MouseButton::Left, none);
    }
    cx.run_until_parked();
    assert_eq!(width("thread-inspector", cx), Some(px(260.)));
    assert_eq!(width("tabbed-panel", cx), Some(px(490.)));

    for by in [10., 0., 0.] {
        cx.simulate_mouse_move(edge + point(px(by), px(0.)), MouseButton::Left, none);
    }
    cx.simulate_mouse_up(edge, MouseButton::Left, none);
    cx.run_until_parked();
    assert_eq!(width("thread-inspector", cx), Some(px(280.)));
    assert_eq!(width("tabbed-panel", cx), Some(px(470.)));
}

/// A thread in a tab beside the one whose panel is dragged doesn't take the drag as its own,
/// which would keep a width for it, or, with one width for every thread, undo the drag.
#[gpui::test]
fn dragging_a_thread_panel_leaves_the_thread_in_a_tab_alone(cx: &mut TestAppContext) {
    let (shell, cx) = open_shell(cx);
    open(&shell, 5, cx);
    open_tab(&shell, 6, cx);
    drag("thread-panel-resize-edge", -60., cx);
    assert_eq!(width("thread-inspector", cx), Some(px(340.)));
    let other = cx.update(|_, cx| PanelLayouts::width(key(6), ThreadPanel::Agent, cx));
    assert_eq!(other, None);

    cx.update(|_, cx| {
        AppSettingsStore::global(cx).update(cx, |store, cx| {
            store.update(|settings| settings.panel_widths = PanelWidths::Shared, cx)
        })
    });
    cx.run_until_parked();
    drag("thread-panel-resize-edge", -60., cx);
    assert_eq!(width("thread-inspector", cx), Some(px(340.)));
}

/// Full Screen's button stays while the tabbed panel fills the thread's area, though the
/// sidebar takes its width back there: it's the way out.
#[gpui::test]
fn full_screen_can_be_left_in_a_small_window(cx: &mut TestAppContext) {
    let (shell, cx) = open_shell(cx);
    open(&shell, 5, cx);
    click("thread-header-details", cx);
    cx.dispatch_action(ToggleDiff);
    resize(950., cx);
    let beside = width("tabbed-panel", cx);
    assert_eq!(beside, Some(px(360.)));

    click("panel-full-screen-1", cx);
    assert_eq!(width("sidebar", cx), Some(DEFAULT_SIDEBAR_WIDTH));
    assert_eq!(
        width("tabbed-panel", cx),
        Some(px(950.) - DEFAULT_SIDEBAR_WIDTH)
    );
    click("panel-full-screen-1", cx);
    assert_eq!(width("tabbed-panel", cx), beside);
}

/// On Linux the window's size counts the shadow and border agentZ draws around it, which the
/// panels don't have: taken for room, the thread panel hid while the others still gave way for
/// it.
#[gpui::test]
fn the_windows_own_frame_is_no_room_for_panels(cx: &mut TestAppContext) {
    let (shell, cx) = open_shell(cx);
    open(&shell, 5, cx);
    cx.dispatch_action(ToggleDiff);
    let window = cx.window_handle();
    cx.simulate_window_decorations_change(
        window,
        Decorations::Client {
            tiling: Tiling::default(),
        },
    );
    resize(1420., cx);
    // 11 px at each side leaves 1398.
    let panel = bounds("thread-inspector", cx);
    assert_eq!(width("thread-inspector", cx), Some(px(240.)));
    assert_eq!(width("tabbed-panel", cx), Some(px(360.)));
    assert!(panel.right() <= bounds("tabbed-panel", cx).left() + px(1.));
    let title_bar = bounds("title-bar", cx);
    assert_eq!(bounds("tabbed-panel", cx).right(), title_bar.right());
    assert_eq!(title_bar.size.width, px(1398.));
}
