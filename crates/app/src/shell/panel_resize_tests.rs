//! Tests of panels resized where room is short (`design/panels`, topics 3 to 5): an edge moves
//! only its own panel and keeps only what shows, full screen can be left again, the window's
//! own frame counts, a tab bar keeps its selected tab whole, and groups above one another keep
//! a height to work in.

use gpui::{Decorations, Modifiers, MouseButton, TestAppContext, Tiling, VisualTestContext, point};
use projects::{ProjectsSnapshot, ThreadId};

use super::modal_tests::demo_project;
use super::panel_tests::{double_click, drag, open_beside, open_shell, width};
use super::terminal_tests::{list, terminal};
use super::*;
use crate::ToggleDiff;
use crate::app_settings::PanelWidths;
use crate::panel_layouts::{DEFAULT_SIDEBAR_WIDTH, ThreadPanel};
use crate::tabbed_panel::PanelTab;
use crate::tabbed_panel::layout::Direction;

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
    open_beside(&shell, 5, cx);
    cx.dispatch_action(ToggleDiff);
    cx.run_until_parked();
    // As wide as leaves the conversation 560 px beside the thread panel's 280.
    drag("tabbed-panel-resize-edge", -400., cx);
    assert_eq!(width("tabbed-panel", cx), Some(px(872.)));
    // Those leave Changes 570 here.
    resize(1700., cx);
    assert_eq!(width("tabbed-panel", cx), Some(px(570.)));
    drag("tabbed-panel-resize-edge", -200., cx);
    assert_eq!(width("tabbed-panel", cx), Some(px(570.)));

    // The sidebar's widens as far as the others give way: Changes to 360, the thread panel to
    // 240.
    drag("sidebar-resize-edge", 300., cx);
    assert_eq!(width("sidebar", cx), Some(px(540.)));

    resize(2400., cx);
    assert_eq!(width("tabbed-panel", cx), Some(px(872.)));
    assert_eq!(width("sidebar", cx), Some(px(540.)));

    // Full screen, Changes has no width of its own to leave.
    resize(1440., cx);
    click("panel-full-screen-1", cx);
    drag("sidebar-resize-edge", 40., cx);
    assert_eq!(width("sidebar", cx), Some(px(580.)));
}

/// With Changes narrowed for want of room, the thread panel narrows by as far as its edge is
/// dragged, though Changes takes the room and moves it; dragged back, it's as it was.
#[gpui::test]
fn the_thread_panel_follows_its_edge_beside_a_squeezed_panel(cx: &mut TestAppContext) {
    let (shell, cx) = open_shell(cx);
    open_beside(&shell, 5, cx);
    cx.dispatch_action(ToggleDiff);
    cx.run_until_parked();
    drag("tabbed-panel-resize-edge", -400., cx);
    resize(1700., cx);
    assert_eq!(width("thread-inspector", cx), Some(px(280.)));
    assert_eq!(width("tabbed-panel", cx), Some(px(570.)));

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
    assert_eq!(width("tabbed-panel", cx), Some(px(590.)));

    for by in [10., 0., 0.] {
        cx.simulate_mouse_move(edge + point(px(by), px(0.)), MouseButton::Left, none);
    }
    cx.simulate_mouse_up(edge, MouseButton::Left, none);
    cx.run_until_parked();
    assert_eq!(width("thread-inspector", cx), Some(px(280.)));
    assert_eq!(width("tabbed-panel", cx), Some(px(570.)));
}

/// A thread in a tab beside the one whose panel is dragged doesn't take the drag as its own,
/// which would keep a width for it, or, with one width for every thread, undo the drag.
#[gpui::test]
fn dragging_a_thread_panel_leaves_the_thread_in_a_tab_alone(cx: &mut TestAppContext) {
    let (shell, cx) = open_shell(cx);
    open_beside(&shell, 5, cx);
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
    open_beside(&shell, 5, cx);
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
    open_beside(&shell, 5, cx);
    cx.dispatch_action(ToggleDiff);
    let window = cx.window_handle();
    cx.simulate_window_decorations_change(
        window,
        Decorations::Client {
            tiling: Tiling::default(),
        },
    );
    // 11 px at each side leaves 1640, just enough for all of them.
    resize(1662., cx);
    let panel = bounds("thread-inspector", cx);
    assert_eq!(width("thread-inspector", cx), Some(px(280.)));
    assert_eq!(width("tabbed-panel", cx), Some(px(510.)));
    assert!(panel.right() <= bounds("tabbed-panel", cx).left() + px(1.));
    let title_bar = bounds("title-bar", cx);
    assert_eq!(bounds("tabbed-panel", cx).right(), title_bar.right());
    assert_eq!(title_bar.size.width, px(1640.));

    // Any less, and the thread panel makes way for the other.
    resize(1652., cx);
    assert_eq!(width("thread-inspector", cx), None);
    assert_eq!(width("tabbed-panel", cx), Some(px(1630. - 290. - 560.)));
}

/// Renames the threads, thread 6 waiting for an answer, so its tab has a state dot.
fn with_long_titles(shell: &Entity<Shell>, cx: &mut VisualTestContext) {
    let store = shell
        .read_with(cx, |shell, cx| {
            shell.machines.read(cx).projects(MachineId::Local, cx)
        })
        .expect("this machine");
    store.update(cx, |store, cx| {
        let thread = |id: u64, title: &str| -> projects::Thread {
            serde_json::from_value(serde_json::json!({
                "id": id,
                "project_id": 1,
                "title": title,
                "agent_id": "mock",
            }))
            .expect("a thread")
        };
        store.set_snapshot(
            ProjectsSnapshot {
                projects: vec![demo_project(1, "/tmp/demo")],
                threads: vec![
                    thread(5, "Fix the login"),
                    thread(6, "Work out why the checkout page is slow on phones"),
                    thread(7, "Rewrite the payment form's validation messages"),
                ],
                blocked_threads: vec![ThreadId(6)],
                ..Default::default()
            },
            cx,
        )
    });
    cx.run_until_parked();
}

/// The selected tab's icon and × both show, between the bar's start and its +.
fn assert_tab_is_whole(tab: &'static str, cx: &mut VisualTestContext) {
    let group = bounds("panel-group-1", cx);
    let new_tab = bounds("panel-new-tab-1", cx);
    let icon = bounds(format!("{tab}-icon").leak(), cx);
    let close = bounds(format!("{tab}-close").leak(), cx);
    let tab = bounds(tab, cx);
    assert!(tab.left() >= group.left(), "{tab:?} in {group:?}");
    assert!(icon.left() >= tab.left(), "{icon:?} in {tab:?}");
    assert!(
        close.right() <= new_tab.left(),
        "{close:?} of {tab:?} by {new_tab:?} in {group:?}"
    );
}

/// On a laptop the bar is narrower than its tabs: the selected one is scrolled into view, whole,
/// as it's opened, selected, or the panel narrows; one the user scrolled away stays away.
#[gpui::test]
fn the_selected_tab_stays_whole_in_a_narrow_bar(cx: &mut TestAppContext) {
    let (shell, cx) = open_shell(cx);
    open_beside(&shell, 5, cx);
    with_long_titles(&shell, cx);
    cx.dispatch_action(ToggleDiff);
    open_tab(&shell, 6, cx);
    assert_tab_is_whole("panel-tab-local-6", cx);

    resize(1440., cx);
    drag("tabbed-panel-resize-edge", 400., cx);
    assert_eq!(width("tabbed-panel", cx), Some(px(360.)));
    assert_tab_is_whole("panel-tab-local-6", cx);
    open_tab(&shell, 7, cx);
    assert_tab_is_whole("panel-tab-local-7", cx);

    let bar = bounds("panel-tab-local-7", cx).center();
    cx.simulate_event(gpui::ScrollEvent {
        position: bar,
        delta: gpui::ScrollDelta::Pixels(point(px(500.), px(0.))),
        ..Default::default()
    });
    cx.run_until_parked();
    shell.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    let group = bounds("panel-group-1", cx);
    assert!(bounds("panel-tab-changes", cx).left() >= group.left());
    shell.update(cx, |shell, cx| shell.select_panel_tab(1, 0, cx));
    cx.run_until_parked();
    assert_tab_is_whole("panel-tab-changes", cx);
}

/// A tab let go over another group's bar goes where it was aimed among the tabs showing, though
/// the bar is scrolled past others.
#[gpui::test]
fn a_tab_dropped_in_a_scrolled_bar_goes_where_it_was_aimed(cx: &mut TestAppContext) {
    let (shell, cx) = open_shell(cx);
    open_beside(&shell, 5, cx);
    with_long_titles(&shell, cx);
    cx.dispatch_action(ToggleDiff);
    cx.run_until_parked();
    // Too narrow for its tabs once split.
    drag("tabbed-panel-resize-edge", 195., cx);
    open_tab(&shell, 6, cx);
    open_tab(&shell, 7, cx);
    list(5, &[(1, None)], cx);
    shell.update_in(cx, |shell, window, cx| {
        shell.open_in_panel(terminal(5, 1), window, cx)
    });
    cx.run_until_parked();
    shell.update(cx, |shell, cx| {
        shell.split_panel_tab(1, 3, Direction::Horizontal, cx)
    });
    cx.run_until_parked();
    shell.update(cx, |shell, cx| shell.select_panel_tab(1, 2, cx));
    cx.run_until_parked();
    assert_tab_is_whole("panel-tab-local-7", cx);

    let from = bounds("panel-tab-terminal-5-1", cx).center();
    let to = point(bounds("panel-new-tab-1", cx).left() - px(6.), from.y);
    let none = Modifiers::none();
    cx.simulate_mouse_down(from, MouseButton::Left, none);
    cx.simulate_mouse_move(from + point(px(0.), px(4.)), MouseButton::Left, none);
    cx.simulate_mouse_move(to, MouseButton::Left, none);
    cx.simulate_mouse_move(to, MouseButton::Left, none);
    cx.simulate_mouse_up(to, MouseButton::Left, none);
    cx.run_until_parked();
    let tabs = shell.read_with(cx, |shell, cx| shell.panel_tabs(cx).map(|(_, tabs)| tabs));
    let order = tabs
        .and_then(|tabs| tabs.group(1).map(|group| group.tabs.clone()))
        .unwrap_or_default();
    assert_eq!(
        order,
        [
            PanelTab::Changes,
            PanelTab::thread(key(6)),
            PanelTab::thread(key(7)),
            terminal(5, 1),
        ]
    );
}

/// Groups above one another share the height evenly after a double-click on the divider they
/// were dragged by, and each keeps enough for its composer, however far that's dragged.
#[gpui::test]
fn groups_above_one_another_keep_a_height(cx: &mut TestAppContext) {
    let (shell, cx) = open_shell(cx);
    open_beside(&shell, 5, cx);
    cx.dispatch_action(ToggleDiff);
    open_tab(&shell, 6, cx);
    list(5, &[(1, None)], cx);
    shell.update(cx, |shell, cx| shell.open_terminal(key(5), Some(1), cx));
    cx.simulate_resize(gpui::size(px(1440.), px(1400.)));
    for index in [2, 1] {
        shell.update(cx, |shell, cx| {
            shell.split_panel_tab(1, index, Direction::Vertical, cx)
        });
        cx.run_until_parked();
    }
    let heights = |cx: &mut VisualTestContext| {
        ["panel-group-1", "panel-group-3", "panel-group-2"]
            .map(|group| bounds(group, cx).size.height)
    };
    let drag_up = |by: f32, cx: &mut VisualTestContext| {
        let from = bounds("panel-divider-0", cx).center();
        let to = from - point(px(0.), px(by));
        let none = Modifiers::none();
        cx.simulate_mouse_down(from, MouseButton::Left, none);
        cx.simulate_mouse_move(from - point(px(0.), px(4.)), MouseButton::Left, none);
        cx.simulate_mouse_move(to, MouseButton::Left, none);
        cx.simulate_mouse_move(to, MouseButton::Left, none);
        cx.simulate_mouse_up(to, MouseButton::Left, none);
        cx.run_until_parked();
    };
    drag_up(100., cx);
    let [first, second, _] = heights(cx);
    assert!(second - first > px(150.), "{first:?} over {second:?}");
    double_click("panel-divider-0", cx);
    let [first, second, _] = heights(cx);
    assert!(
        (second - first).abs() <= px(1.),
        "{first:?} over {second:?}"
    );

    cx.simulate_resize(gpui::size(px(1440.), px(700.)));
    cx.run_until_parked();
    drag_up(300., cx);
    let heights = heights(cx);
    assert!(
        heights.iter().all(|height| *height > px(190.)),
        "{heights:?}"
    );
}
