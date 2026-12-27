//! Tests of the widths beside the side panel (`design/small-and-wide`, topics 24 and 25): on a laptop
//! the thread panel is a card while something is open beside the thread, on a wide window the
//! tabbed panel widens with it, and what's opened is a tab until it's split off.

use gpui::{Modifiers, MouseButton, TestAppContext, VisualTestContext, point};
use projects::ThreadId;

use super::panel_tests::{drag, open, open_beside, open_shell, width};
use super::tabbed_panel_tests::choose_in_tab_menu;
use super::*;
use crate::app_settings::ThreadPanelStyle;
use crate::panel_layouts::DEFAULT_SIDEBAR_WIDTH;
use crate::tabbed_panel::PanelTab;
use crate::{ToggleDiff, ToggleSidePanel};

fn resize(width: f32, cx: &mut VisualTestContext) {
    cx.simulate_resize(gpui::size(px(width), px(900.)));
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

/// The side panel's icon, which opens it at the thread's changes and closes it.
fn toggle_panel(cx: &mut VisualTestContext) {
    cx.dispatch_action(ToggleSidePanel);
    cx.run_until_parked();
}

/// At 1,440 px the thread panel makes way for what's opened, its button brings it over the
/// thread and a click outside puts it away, and it docks again once nothing is open. The
/// sidebar stays whole.
#[gpui::test]
fn on_a_laptop_the_thread_panel_is_a_card_while_something_is_open(cx: &mut TestAppContext) {
    let (shell, cx) = open_shell(cx);
    resize(1440., cx);
    open(&shell, 5, cx);
    let docked = bounds("thread-inspector", cx);
    assert_eq!(docked.right(), px(1440.));

    toggle_panel(cx);
    assert_eq!(width("sidebar", cx), Some(DEFAULT_SIDEBAR_WIDTH));
    assert_eq!(width("tabbed-panel", cx), Some(px(1440. - 290. - 560.)));
    assert!(cx.debug_bounds("thread-inspector").is_none());

    click("thread-header-details", cx);
    let card = bounds("thread-inspector", cx);
    let panel = bounds("tabbed-panel", cx);
    assert!(card.right() < panel.left(), "{card:?} over the thread");
    assert_eq!(panel.size.width, px(590.), "the panel didn't move");
    // Outside it, in the conversation.
    cx.simulate_click(
        point(DEFAULT_SIDEBAR_WIDTH + px(20.), card.bottom() + px(40.)),
        Modifiers::none(),
    );
    cx.run_until_parked();
    assert!(cx.debug_bounds("thread-inspector").is_none());

    // Left open as a card, it isn't one the next time.
    click("thread-header-details", cx);
    toggle_panel(cx);
    assert_eq!(bounds("thread-inspector", cx), docked);
    toggle_panel(cx);
    assert!(cx.debug_bounds("thread-inspector").is_none());
}

/// Where the docked thread panel has narrowed the sidebar, opening something and closing it
/// again leave the sidebar as it is, from the first frame.
#[gpui::test]
fn the_sidebar_stays_still_in_a_narrow_window(cx: &mut TestAppContext) {
    let (shell, cx) = open_shell(cx);
    open(&shell, 5, cx);
    for (window, sidebar) in [(1000., 220.), (1060., 260.), (1200., 290.)] {
        resize(window, cx);
        assert_eq!(width("sidebar", cx), Some(px(sidebar)), "at {window}");
        toggle_panel(cx);
        assert_eq!(width("sidebar", cx), Some(px(sidebar)), "open at {window}");
        assert!(cx.debug_bounds("tabbed-panel").is_some());
        shell.update_in(cx, |shell, window, cx| {
            let open = shell.set_widths(window, cx);
            let closed = panel_sizes::SetWidths {
                changes: None,
                is_agent_panel_undocked: false,
                ..open
            };
            assert_eq!(open.fit().sidebar, closed.fit().sidebar);
        });
        toggle_panel(cx);
        assert_eq!(
            width("sidebar", cx),
            Some(px(sidebar)),
            "closed at {window}"
        );
    }
}

/// The room that opens for a thread held at the right takes the thread panel's place as it
/// opens, also where a panel dragged narrow would leave the two side by side: letting go moves
/// nothing.
#[gpui::test]
fn a_held_threads_room_undocks_the_thread_panel(cx: &mut TestAppContext) {
    let (shell, cx) = open_shell(cx);
    resize(1600., cx);
    open_beside(&shell, 5, cx);
    cx.dispatch_action(ToggleDiff);
    cx.run_until_parked();
    drag("tabbed-panel-resize-edge", 350., cx);
    let narrow = bounds("tabbed-panel", cx).size.width;
    assert!(narrow < px(1600. - 290. - 560. - 280.), "{narrow:?}");
    cx.dispatch_action(ToggleDiff);
    cx.run_until_parked();
    assert!(cx.debug_bounds("thread-inspector").is_some());

    let card = bounds("thread-card-6", cx).center();
    let edge = point(px(1596.), px(400.));
    cx.simulate_mouse_down(card, MouseButton::Left, Modifiers::none());
    for at in [card + point(px(0.), px(4.)), edge, edge] {
        cx.simulate_mouse_move(at, MouseButton::Left, Modifiers::none());
    }
    for _ in 0..3 {
        cx.executor()
            .advance_clock(crate::slide_drag::SLIDE_DURATION);
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
    }
    let room = bounds("side-room", cx);
    assert_eq!(room.size.width, narrow);
    assert!(cx.debug_bounds("thread-inspector").is_none());

    cx.simulate_mouse_up(edge, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(bounds("tabbed-panel", cx), room);
    assert!(cx.debug_bounds("thread-inspector").is_none());
}

/// A thread panel hidden while docked still comes as a card with one click, and stays hidden
/// once there's room to dock it.
#[gpui::test]
fn the_button_brings_a_hidden_thread_panel_as_a_card(cx: &mut TestAppContext) {
    let (shell, cx) = open_shell(cx);
    resize(1440., cx);
    open(&shell, 5, cx);
    click("thread-header-details", cx);
    assert!(cx.debug_bounds("thread-inspector").is_none());
    toggle_panel(cx);
    click("thread-header-details", cx);
    assert!(cx.debug_bounds("thread-inspector").is_some());
    toggle_panel(cx);
    assert!(cx.debug_bounds("thread-inspector").is_none());
}

/// Dragging the panel's edge as far as it goes either way doesn't dock the thread panel, or
/// move the sidebar.
#[gpui::test]
fn dragging_on_a_laptop_docks_nothing(cx: &mut TestAppContext) {
    let (shell, cx) = open_shell(cx);
    resize(1600., cx);
    open(&shell, 5, cx);
    toggle_panel(cx);
    drag("tabbed-panel-resize-edge", 500., cx);
    assert_eq!(width("tabbed-panel", cx), Some(px(360.)));
    assert!(cx.debug_bounds("thread-inspector").is_none());
    drag("tabbed-panel-resize-edge", -900., cx);
    assert_eq!(width("tabbed-panel", cx), Some(px(1600. - 290. - 320.)));
    assert_eq!(width("sidebar", cx), Some(DEFAULT_SIDEBAR_WIDTH));
}

/// On wide windows everything shows: the thread with its panel, and the tabbed panel in half
/// the room, then in all the conversation has no use for.
#[gpui::test]
fn a_wide_window_gives_the_panel_its_room(cx: &mut TestAppContext) {
    let (shell, cx) = open_shell(cx);
    open(&shell, 5, cx);
    toggle_panel(cx);
    for (window, panel) in [
        (1640., 510.),
        (1920., 676.),
        (2560., 1130.),
        (3440., 3440. - 290. - 280. - 860.),
    ] {
        resize(window, cx);
        assert_eq!(width("tabbed-panel", cx), Some(px(panel)), "at {window}");
        assert_eq!(width("thread-inspector", cx), Some(px(280.)));
        assert_eq!(width("sidebar", cx), Some(DEFAULT_SIDEBAR_WIDTH));
        // The thread and its panel are one unit, with what's open after it.
        assert_eq!(
            bounds("thread-inspector", cx).right(),
            bounds("tabbed-panel", cx).left()
        );
    }

    // Hiding the thread panel gives its room to the conversation and moves nothing else.
    let panel = bounds("tabbed-panel", cx);
    click("thread-header-details", cx);
    assert!(cx.debug_bounds("thread-inspector").is_none());
    assert_eq!(bounds("tabbed-panel", cx), panel);
}

/// With the thread panel as a card, it stays over the conversation while there's room for both
/// beside the tabbed panel.
#[gpui::test]
fn a_card_makes_way_too(cx: &mut TestAppContext) {
    let (shell, cx) = open_shell(cx);
    cx.update(|_, cx| {
        AppSettingsStore::global(cx).update(cx, |store, cx| {
            store.update(
                |settings| settings.thread_panel = ThreadPanelStyle::Card,
                cx,
            )
        })
    });
    open(&shell, 5, cx);
    toggle_panel(cx);
    assert!(cx.debug_bounds("thread-inspector").is_some());
    resize(1440., cx);
    assert!(cx.debug_bounds("thread-inspector").is_none());
    assert_eq!(width("tabbed-panel", cx), Some(px(590.)));
    toggle_panel(cx);
    assert!(cx.debug_bounds("thread-inspector").is_some());
}

/// What's opened is a tab in the one panel, however wide the window is; Split Right gives one
/// a column of its own, and the next opens as a tab again.
#[gpui::test]
fn what_opens_is_a_tab_until_its_split_off(cx: &mut TestAppContext) {
    let (shell, cx) = open_shell(cx);
    resize(3440., cx);
    open_beside(&shell, 5, cx);
    let open_tab = |tab: PanelTab, cx: &mut VisualTestContext| {
        shell.update_in(cx, |shell, window, cx| shell.open_in_panel(tab, window, cx));
        cx.run_until_parked();
    };
    let groups = |cx: &mut VisualTestContext| {
        shell
            .read_with(cx, |shell, cx| shell.panel_tabs(cx))
            .map(|(_, tabs)| tabs.visible_groups().len())
    };
    let thread = |id| {
        PanelTab::thread(ThreadKey {
            machine: MachineId::Local,
            thread: ThreadId(id),
        })
    };
    open_tab(PanelTab::Changes, cx);
    open_tab(thread(6), cx);
    assert_eq!(groups(cx), Some(1));

    choose_in_tab_menu("panel-tab-local-6", "MENU_ITEM-Split Right", cx);
    cx.run_until_parked();
    assert_eq!(groups(cx), Some(2));
    let columns = [bounds("panel-group-1", cx), bounds("panel-group-2", cx)];
    assert_eq!(columns[0].top(), columns[1].top());
    assert!(columns[0].right() < columns[1].left());

    let file = std::path::Path::new("/tmp/demo/pay.ts");
    open_tab(PanelTab::file(MachineId::Local, file), cx);
    assert_eq!(groups(cx), Some(2));
}
