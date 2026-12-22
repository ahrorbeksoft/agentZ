//! Tests of the tabbed panel (`design/panels`, topics 6 to 11): Changes and threads as tabs,
//! each thread's own, groups split, zoomed and closed, a tab dragged to a group's edge, and a
//! thread's card dropped on the panel or its outline.

use gpui::{Modifiers, MouseButton, TestAppContext, VisualTestContext, point};
use projects::ThreadId;

use super::panel_tests::{open, open_shell};
use super::*;
use crate::ToggleDiff;
use crate::tabbed_panel::PanelTab;

fn key(thread: u64) -> ThreadKey {
    ThreadKey {
        machine: MachineId::Local,
        thread: ThreadId(thread),
    }
}

fn click(selector: &'static str, cx: &mut VisualTestContext) {
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is shown"));
    cx.simulate_click(bounds.center(), Modifiers::none());
    cx.run_until_parked();
}

fn open_tab(shell: &Entity<Shell>, tab: PanelTab, cx: &mut VisualTestContext) {
    shell.update_in(cx, |shell, window, cx| shell.open_in_panel(tab, window, cx));
    cx.run_until_parked();
}

/// Holds the element and moves it to `to`, as a drag does.
fn drag_to(
    from: gpui::Point<Pixels>,
    to: gpui::Point<Pixels>,
    release: bool,
    cx: &mut VisualTestContext,
) {
    let none = Modifiers::none();
    cx.simulate_mouse_down(from, MouseButton::Left, none);
    cx.simulate_mouse_move(from + point(px(0.), px(4.)), MouseButton::Left, none);
    for _ in 0..2 {
        cx.simulate_mouse_move(to, MouseButton::Left, none);
    }
    if release {
        cx.simulate_mouse_up(to, MouseButton::Left, none);
    }
    cx.run_until_parked();
}

/// ⌘D opens Changes as a tab, and closes the panel when it shows, keeping its tabs.
#[gpui::test]
fn cmd_d_opens_the_changes_tab_and_closes_the_panel(cx: &mut TestAppContext) {
    let (shell, cx) = open_shell(cx);
    open(&shell, 5, cx);
    assert!(cx.debug_bounds("tabbed-panel").is_none());
    cx.dispatch_action(ToggleDiff);
    cx.run_until_parked();
    let panel = cx.debug_bounds("tabbed-panel").expect("the panel opens");
    let tab = cx
        .debug_bounds("panel-tab-changes")
        .expect("Changes is a tab");
    assert!(panel.contains(&tab.center()));
    assert!(shell.read_with(cx, |shell, _| shell.diff_panel.is_some()));

    cx.dispatch_action(ToggleDiff);
    cx.run_until_parked();
    assert!(cx.debug_bounds("tabbed-panel").is_none());
    let tabs = shell.read_with(cx, |shell, cx| shell.panel_tabs(cx).map(|(_, tabs)| tabs));
    assert!(tabs.is_some_and(|tabs| tabs.find(&PanelTab::Changes).is_some()));
}

/// The thread header's panel button opens the panel at Changes and hides it, and its own
/// button beside it shows the thread's details.
#[gpui::test]
fn the_header_button_shows_and_hides_the_panel(cx: &mut TestAppContext) {
    let (shell, cx) = open_shell(cx);
    open(&shell, 5, cx);
    assert!(cx.debug_bounds("thread-header-details").is_some());
    click("thread-header-panel", cx);
    assert!(cx.debug_bounds("tabbed-panel").is_some());
    assert!(cx.debug_bounds("panel-tab-changes").is_some());
    click("thread-header-panel", cx);
    assert!(cx.debug_bounds("tabbed-panel").is_none());
    let tabs = shell.read_with(cx, |shell, cx| shell.panel_tabs(cx).map(|(_, tabs)| tabs));
    assert!(tabs.is_some_and(|tabs| tabs.find(&PanelTab::Changes).is_some()));
}

/// A thread opens as a tab with its own live view; the tabs are the thread's own, so another
/// thread has none, and coming back finds them.
#[gpui::test]
fn a_thread_tab_is_live_and_each_threads_own(cx: &mut TestAppContext) {
    let (shell, cx) = open_shell(cx);
    open(&shell, 5, cx);
    open_tab(&shell, PanelTab::thread(key(6)), cx);
    assert!(cx.debug_bounds("panel-tab-local-6").is_some());
    shell.read_with(cx, |shell, cx| {
        let view = shell.panel_views.get(&key(6)).expect("the tab's view");
        let ThreadView::Agent(view) = &view.view else {
            panic!("an agent's thread");
        };
        assert_eq!(view.read(cx).thread_key(cx), key(6));
    });
    // The active thread itself opens in the main view, not beside itself.
    open_tab(&shell, PanelTab::thread(key(5)), cx);
    assert!(cx.debug_bounds("panel-tab-local-5").is_none());

    open(&shell, 6, cx);
    assert!(cx.debug_bounds("tabbed-panel").is_none());
    assert!(shell.read_with(cx, |shell, _| shell.panel_views.is_empty()));
    open(&shell, 5, cx);
    assert!(cx.debug_bounds("panel-tab-local-6").is_some());

    // A tab's × closes it, and the last one the panel.
    click("panel-tab-local-6", cx);
    let close = cx
        .debug_bounds("panel-tab-local-6")
        .expect("the tab")
        .right()
        - px(14.);
    let tab = cx.debug_bounds("panel-tab-local-6").expect("the tab");
    cx.simulate_click(point(close, tab.center().y), Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("panel-tab-local-6").is_none());
    assert!(cx.debug_bounds("tabbed-panel").is_none());
}

/// Split Right moves the selected tab to a group beside; Zoom shows one group alone; a
/// group's Close takes it with its tabs.
#[gpui::test]
fn groups_split_zoom_and_close(cx: &mut TestAppContext) {
    let (shell, cx) = open_shell(cx);
    open(&shell, 5, cx);
    cx.dispatch_action(ToggleDiff);
    open_tab(&shell, PanelTab::thread(key(6)), cx);
    assert!(cx.debug_bounds("panel-group-2").is_none());

    click("panel-split-right-1", cx);
    let first = cx.debug_bounds("panel-group-1").expect("the first group");
    let second = cx.debug_bounds("panel-group-2").expect("the new group");
    assert!(second.left() > first.left());
    assert!(second.contains(&cx.debug_bounds("panel-tab-local-6").expect("6").center()));
    assert!(
        first.contains(
            &cx.debug_bounds("panel-tab-changes")
                .expect("Changes")
                .center()
        )
    );
    assert!(cx.debug_bounds("panel-divider-").is_some());

    click("panel-zoom-2", cx);
    assert!(cx.debug_bounds("panel-group-1").is_none());
    click("panel-zoom-2", cx);
    assert!(cx.debug_bounds("panel-group-1").is_some());

    click("panel-close-2", cx);
    assert!(cx.debug_bounds("panel-group-2").is_none());
    assert!(cx.debug_bounds("panel-tab-local-6").is_none());
    assert!(cx.debug_bounds("panel-tab-changes").is_some());
}

/// A tab dragged to the bottom of a group's area goes to a new group below it.
#[gpui::test]
fn a_tab_dragged_to_an_edge_makes_a_group_there(cx: &mut TestAppContext) {
    let (shell, cx) = open_shell(cx);
    open(&shell, 5, cx);
    cx.dispatch_action(ToggleDiff);
    open_tab(&shell, PanelTab::thread(key(6)), cx);
    let group = cx.debug_bounds("panel-group-1").expect("the group");
    let tab = cx.debug_bounds("panel-tab-changes").expect("Changes");
    let bottom = point(group.center().x, group.bottom() - px(20.));
    drag_to(tab.center(), bottom, false, cx);
    assert!(cx.debug_bounds("panel-tab-target").is_some());
    cx.simulate_mouse_up(bottom, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();

    let first = cx.debug_bounds("panel-group-1").expect("the first group");
    let below = cx.debug_bounds("panel-group-2").expect("the new group");
    assert!(below.top() > first.top());
    assert!(
        below.contains(
            &cx.debug_bounds("panel-tab-changes")
                .expect("Changes")
                .center()
        )
    );
}

/// Escape leaves a dragged tab where it was.
#[gpui::test]
fn escape_cancels_a_dragged_tab(cx: &mut TestAppContext) {
    let (shell, cx) = open_shell(cx);
    open(&shell, 5, cx);
    cx.dispatch_action(ToggleDiff);
    open_tab(&shell, PanelTab::thread(key(6)), cx);
    let group = cx.debug_bounds("panel-group-1").expect("the group");
    let tab = cx.debug_bounds("panel-tab-changes").expect("Changes");
    let bottom = point(group.center().x, group.bottom() - px(20.));
    drag_to(tab.center(), bottom, false, cx);
    assert!(cx.debug_bounds("panel-tab-target").is_some());
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("panel-tab-target").is_none());
    cx.simulate_mouse_up(bottom, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("panel-group-2").is_none());
    assert_eq!(cx.debug_bounds("panel-tab-changes"), Some(tab));
}

/// A thread's card held at the window's right, with the panel closed, opens there as a tab
/// when let go, and isn't moved in the sidebar.
#[gpui::test]
fn a_held_thread_opens_beside(cx: &mut TestAppContext) {
    let (shell, cx) = open_shell(cx);
    open(&shell, 5, cx);
    assert!(cx.debug_bounds("side-drop").is_none());
    let card = cx.debug_bounds("thread-card-6").expect("6's card");
    let window = cx.debug_bounds("sidebar").expect("the sidebar");
    let right = point(px(1950.), window.center().y);
    drag_to(card.center(), right, false, cx);
    assert!(cx.debug_bounds("side-room").is_some(), "room opens for it");
    cx.simulate_mouse_up(right, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("side-room").is_none());
    assert!(cx.debug_bounds("panel-tab-local-6").is_some());
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.active_thread),
        Some(key(5))
    );
}

/// A thread deleted leaves its tab.
#[gpui::test]
fn a_deleted_threads_tab_goes(cx: &mut TestAppContext) {
    let (shell, cx) = open_shell(cx);
    open(&shell, 5, cx);
    open_tab(&shell, PanelTab::thread(key(6)), cx);
    assert!(cx.debug_bounds("panel-tab-local-6").is_some());
    let store = cx.update(|_, cx| {
        crate::machines::Machines::global(cx)
            .read(cx)
            .projects(MachineId::Local, cx)
            .expect("this Mac's store")
    });
    store.update(cx, |store, cx| store.delete_thread(ThreadId(6), cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("panel-tab-local-6").is_none());
}

/// A tab dragged along its bar slides past the others and stays where it's let go.
#[gpui::test]
fn a_tab_slides_along_its_bar(cx: &mut TestAppContext) {
    let (shell, cx) = open_shell(cx);
    open(&shell, 5, cx);
    cx.dispatch_action(ToggleDiff);
    open_tab(&shell, PanelTab::thread(key(6)), cx);
    let changes = cx.debug_bounds("panel-tab-changes").expect("Changes");
    let thread = cx.debug_bounds("panel-tab-local-6").expect("6");
    let past = point(thread.right() + px(10.), changes.center().y);
    drag_to(changes.center(), past, true, cx);
    let tabs = shell.read_with(cx, |shell, cx| shell.panel_tabs(cx).map(|(_, tabs)| tabs));
    let order = tabs
        .and_then(|tabs| tabs.group(1).map(|group| group.tabs.clone()))
        .unwrap_or_default();
    assert_eq!(order, [PanelTab::thread(key(6)), PanelTab::Changes]);
}

/// The thread's terminals move into the panel as a tab, where ⌘J then goes, and back under
/// the conversation once the tab closes.
#[gpui::test]
fn the_terminals_move_into_a_tab_and_back(cx: &mut TestAppContext) {
    let (shell, cx) = open_shell(cx);
    open(&shell, 5, cx);
    open_tab(&shell, PanelTab::Terminal, cx);
    assert!(cx.debug_bounds("panel-tab-terminal").is_some());
    let in_panel = |shell: &Entity<Shell>, cx: &mut VisualTestContext| {
        shell.read_with(cx, |shell, cx| shell.terminal_drawer(cx).is_some())
    };
    assert!(in_panel(&shell, cx));

    // ⌘J hides the panel at its tab, and shows it again.
    cx.dispatch_action(crate::ToggleTerminalDrawer);
    cx.run_until_parked();
    assert!(cx.debug_bounds("tabbed-panel").is_none());
    shell.update_in(cx, |shell, window, cx| {
        // Focus went back to the thread, whose composer isn't drawn without its agent.
        assert!(!shell.panel_focus.contains_focused(window, cx));
        window.focus(&shell.focus_handle, cx);
    });
    cx.dispatch_action(crate::ToggleTerminalDrawer);
    cx.run_until_parked();
    assert!(cx.debug_bounds("panel-tab-terminal").is_some());

    click("panel-close-1", cx);
    shell.update(cx, |shell, cx| {
        shell.update_panel(|tabs| tabs.remove(&PanelTab::Terminal), cx);
    });
    cx.run_until_parked();
    assert!(!in_panel(&shell, cx));
}
