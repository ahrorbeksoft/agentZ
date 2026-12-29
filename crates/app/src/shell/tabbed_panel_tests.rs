//! Tests of the side panel's tabs (`design/panels`, topics 6 to 11): Changes and threads as
//! tabs, each thread's own, groups split, zoomed and closed, a tab dragged to a group's edge,
//! and a thread's card dropped on the panel or its outline.

use gpui::{Modifiers, MouseButton, TestAppContext, VisualTestContext, point};
use projects::ThreadId;

use super::panel_tests::{open, open_beside, open_shell, set_panel};
use super::terminal_tests::{list, terminal};
use super::*;
use crate::ToggleDiff;
use crate::tabbed_panel::{PanelState, PanelTab};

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

/// Opens the tab's right-click menu and picks an entry of it.
pub(super) fn choose_in_tab_menu(
    tab: &'static str,
    entry: &'static str,
    cx: &mut VisualTestContext,
) {
    let tab = cx.debug_bounds(tab).expect("the tab").center();
    cx.simulate_mouse_down(tab, MouseButton::Right, Modifiers::none());
    cx.simulate_mouse_up(tab, MouseButton::Right, Modifiers::none());
    // The menu takes the focus two frames after it's drawn.
    for _ in 0..3 {
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
    }
    click(entry, cx);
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

/// ⌘D opens Changes as a tab of the open panel and closes it again, which leaves the panel as
/// it is for what's opened next: only its icon closes that. The changes come back as they were
/// left.
#[gpui::test]
fn cmd_d_opens_the_changes_tab_and_closes_it(cx: &mut TestAppContext) {
    let (shell, cx) = open_shell(cx);
    open_beside(&shell, 5, cx);
    assert!(cx.debug_bounds("tabbed-panel").is_none());
    cx.dispatch_action(ToggleDiff);
    cx.run_until_parked();
    let panel = cx.debug_bounds("tabbed-panel").expect("the panel shows");
    let tab = cx
        .debug_bounds("panel-tab-changes")
        .expect("Changes is a tab");
    assert!(panel.contains(&tab.center()));
    let changes = shell.read_with(cx, |shell, _| shell.diff_panel.clone());
    assert!(changes.is_some());

    cx.dispatch_action(ToggleDiff);
    cx.run_until_parked();
    assert!(cx.debug_bounds("tabbed-panel").is_none());
    assert_eq!(
        shell.read_with(cx, |shell, cx| shell.panel_state(cx)),
        PanelState::Open
    );
    cx.dispatch_action(ToggleDiff);
    cx.run_until_parked();
    assert_eq!(cx.debug_bounds("tabbed-panel"), Some(panel));
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.diff_panel.clone()),
        changes
    );
}

/// A subthread's tab has the mark of its state in the icon's place, whole in the tab, and no
/// dot beside it.
#[gpui::test]
fn a_subthreads_tab_has_its_mark(cx: &mut TestAppContext) {
    let (shell, cx) = open_shell(cx);
    open_beside(&shell, 5, cx);
    open_tab(&shell, PanelTab::thread(key(6)), cx);
    assert!(cx.debug_bounds("subthread-mark-Working").is_none());
    shell.update(cx, |shell, cx| {
        let projects = shell
            .machines
            .read(cx)
            .projects(MachineId::Local, cx)
            .expect("This Mac");
        projects.update(cx, |store, cx| {
            let mut snapshot = store.snapshot();
            let thread = snapshot
                .threads
                .iter_mut()
                .find(|thread| thread.id == ThreadId(6))
                .expect("thread 6");
            thread.task = Some(projects::Task {
                parent: ThreadId(5),
                prompt: "Look into it".into(),
                client_request_id: None,
                outcome: None,
                delivered: false,
                agent_session: None,
                runs_on: None,
                parent_machine: None,
                stoppable: false,
                can_delegate: false,
                changes: None,
            });
            store.set_snapshot(snapshot, cx);
        });
    });
    cx.run_until_parked();
    let tab = cx.debug_bounds("panel-tab-local-6").expect("the tab");
    let icon = cx.debug_bounds("panel-tab-local-6-icon").expect("its icon");
    let title = cx
        .debug_bounds("panel-tab-local-6-title")
        .expect("its title");
    assert_eq!(icon.size.width, px(22.));
    assert!(tab.left() < icon.left() && icon.right() <= title.left());
    assert!(cx.debug_bounds("panel-tab-local-6-state").is_none());
    assert!(cx.debug_bounds("subthread-mark-Working").is_some());
}

/// A thread opens as a tab with its own live view; the tabs are the thread's own, so another
/// thread has its changes alone, and coming back finds them.
#[gpui::test]
fn a_thread_tab_is_live_and_each_threads_own(cx: &mut TestAppContext) {
    let (shell, cx) = open_shell(cx);
    open_beside(&shell, 5, cx);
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
    assert!(cx.debug_bounds("panel-tab-changes").is_some());
    assert!(cx.debug_bounds("panel-tab-local-6").is_none());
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

/// Split Right in a tab's menu moves it to a group beside; Zoom In there shows one group
/// alone, which the bar's button leaves again; a group's Close takes it with its tabs.
#[gpui::test]
fn groups_split_zoom_and_close(cx: &mut TestAppContext) {
    let (shell, cx) = open_shell(cx);
    open_beside(&shell, 5, cx);
    cx.dispatch_action(ToggleDiff);
    open_tab(&shell, PanelTab::thread(key(6)), cx);
    assert!(cx.debug_bounds("panel-group-2").is_none());

    choose_in_tab_menu("panel-tab-local-6", "MENU_ITEM-Split Right", cx);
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

    choose_in_tab_menu("panel-tab-local-6", "MENU_ITEM-Zoom In", cx);
    assert!(cx.debug_bounds("panel-group-1").is_none());
    click("panel-full-screen-2", cx);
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
    open_beside(&shell, 5, cx);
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
    open_beside(&shell, 5, cx);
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

/// A thread's card held at the window's right, with nothing beside the thread, opens there as a
/// tab when let go, and isn't moved in the sidebar.
#[gpui::test]
fn a_held_thread_opens_beside(cx: &mut TestAppContext) {
    let (shell, cx) = open_shell(cx);
    open_beside(&shell, 5, cx);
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
    open_beside(&shell, 5, cx);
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
    open_beside(&shell, 5, cx);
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

/// Held at the end of a bar with tabs out of sight past it, a dragged tab scrolls there, and
/// stays where it's let go.
#[gpui::test]
fn a_held_tab_scrolls_its_bar(cx: &mut TestAppContext) {
    let (shell, cx) = open_shell(cx);
    open_beside(&shell, 5, cx);
    cx.simulate_resize(gpui::size(px(1440.), px(900.)));
    shell.update(cx, |shell, cx| shell.set_panel_width(Some(px(360.)), cx));
    cx.dispatch_action(ToggleDiff);
    let file = |name: usize| {
        let path = format!("/tmp/demo/{name}.rs");
        PanelTab::file(MachineId::Local, std::path::Path::new(&path))
    };
    for name in 1..=8 {
        open_tab(&shell, file(name), cx);
    }
    let group = cx.debug_bounds("panel-group-1").expect("the group");
    let changes = cx.debug_bounds("panel-tab-changes").expect("Changes");
    assert!(changes.left() < group.left(), "scrolled away");
    let last = cx
        .debug_bounds("panel-tab-file-/tmp/demo/8.rs")
        .expect("the last tab")
        .center();
    let start = point(group.left() + px(4.), last.y);
    drag_to(last, start, false, cx);
    for _ in 0..100 {
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(16));
        cx.run_until_parked();
    }
    cx.simulate_mouse_up(start, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    let tabs = shell.read_with(cx, |shell, cx| shell.panel_tabs(cx).map(|(_, tabs)| tabs));
    let order = tabs
        .and_then(|tabs| tabs.group(1).map(|group| group.tabs.clone()))
        .unwrap_or_default();
    assert_eq!(order[..2], [file(8), PanelTab::Changes]);
}

/// A middle click closes a tab, as in Zed.
#[gpui::test]
fn a_middle_click_closes_a_tab(cx: &mut TestAppContext) {
    let (shell, cx) = open_shell(cx);
    open_beside(&shell, 5, cx);
    cx.dispatch_action(ToggleDiff);
    open_tab(&shell, PanelTab::thread(key(6)), cx);
    let tab = cx
        .debug_bounds("panel-tab-changes")
        .expect("Changes")
        .center();
    cx.simulate_mouse_down(tab, MouseButton::Middle, Modifiers::none());
    cx.simulate_mouse_up(tab, MouseButton::Middle, Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("panel-tab-changes").is_none());
    assert!(cx.debug_bounds("panel-tab-local-6").is_some());
}

/// ⌘J shows the thread's terminal as a tab of the open panel and closes it again, the focus
/// going back to the thread; it's the same view the next time, as it is once the panel closes
/// and it has the thread's place.
#[gpui::test]
fn a_terminal_moves_into_a_tab_and_back(cx: &mut TestAppContext) {
    let (shell, cx) = open_shell(cx);
    open_beside(&shell, 5, cx);
    list(5, &[(1, None)], cx);
    let toggle = |cx: &mut VisualTestContext| {
        shell.update_in(cx, |shell, window, cx| {
            // Focus went back to the thread, whose composer isn't drawn without its agent.
            assert!(!shell.panel_focus.contains_focused(window, cx));
            window.focus(&shell.focus_handle, cx);
        });
        cx.dispatch_action(crate::ToggleTerminal);
        cx.run_until_parked();
    };
    let view = |cx: &mut VisualTestContext| {
        shell
            .read_with(cx, |shell, _| {
                shell.terminal_view_of(&terminal(5, 1)).cloned()
            })
            .expect("the terminal's view")
    };
    toggle(cx);
    assert!(cx.debug_bounds("panel-tab-terminal-5-1").is_some());
    let first = view(cx);
    cx.dispatch_action(crate::ToggleTerminal);
    cx.run_until_parked();
    assert!(cx.debug_bounds("panel-tab-terminal-5-1").is_none());
    toggle(cx);
    assert!(cx.debug_bounds("panel-tab-terminal-5-1").is_some());
    assert_eq!(view(cx), first);

    set_panel(&shell, PanelState::Closed, cx);
    toggle(cx);
    assert!(cx.debug_bounds("terminal-place").is_some());
    assert_eq!(view(cx), first);
}

/// In a bar too narrow for its tabs a long title gives way first: a short one beside it is
/// whole, two long ones share what's left, and every tab keeps its icon, the selected its ×.
#[gpui::test]
fn long_titles_give_way_before_short_ones(cx: &mut TestAppContext) {
    let (shell, cx) = open_shell(cx);
    open_beside(&shell, 5, cx);
    let long = |name: &str| {
        let path = format!("/tmp/demo/{name}_with_quite_a_long_name_for_a_file.rs");
        PanelTab::file(MachineId::Local, std::path::Path::new(&path))
    };
    cx.dispatch_action(ToggleDiff);
    open_tab(&shell, long("one"), cx);
    open_tab(&shell, long("two"), cx);
    let width = |selector: &'static str, cx: &mut VisualTestContext| {
        cx.debug_bounds(selector).expect(selector).size.width
    };
    let one = "panel-tab-file-/tmp/demo/one_with_quite_a_long_name_for_a_file.rs";
    let two = "panel-tab-file-/tmp/demo/two_with_quite_a_long_name_for_a_file.rs";
    // The ultrawide's panel has room for them all, each cut at the widest a tab gets.
    cx.simulate_resize(gpui::size(px(3440.), px(1000.)));
    shell.update(cx, |shell, cx| shell.set_panel_width(Some(px(900.)), cx));
    cx.run_until_parked();
    let changes = width("panel-tab-changes", cx);
    assert_eq!(width(one, cx), px(220.));
    assert_eq!(width(two, cx), px(220.));

    shell.update(cx, |shell, cx| shell.set_panel_width(Some(px(460.)), cx));
    cx.run_until_parked();
    assert_eq!(width("panel-tab-changes", cx), changes);
    assert!(width(one, cx) > changes);
    assert!(width(two, cx) < px(220.));
    // The selected one is wider by its ×: as much of both titles shows.
    let titles =
        |cx: &mut VisualTestContext| [one, two].map(|tab| width(format!("{tab}-title").leak(), cx));
    let [first, second] = titles(cx);
    assert!((first - second).abs() <= px(1.));

    // Too narrow for that too: no title is cut shorter than another.
    cx.simulate_resize(gpui::size(px(1440.), px(900.)));
    shell.update(cx, |shell, cx| shell.set_panel_width(Some(px(360.)), cx));
    cx.run_until_parked();
    let short = width("panel-tab-changes-title", cx);
    assert!(
        titles(cx)
            .iter()
            .all(|long| (*long - short).abs() <= px(1.))
    );

    // Far too narrow for them: the icons and the × still show, in a bar that scrolls.
    for name in ["three", "four", "five", "six", "seven"] {
        open_tab(&shell, long(name), cx);
    }
    let tab = "panel-tab-file-/tmp/demo/seven_with_quite_a_long_name_for_a_file.rs";
    let bounds = cx.debug_bounds(tab).expect("the selected tab");
    for part in ["-icon", "-close"] {
        let part = cx
            .debug_bounds(&*format!("{tab}{part}").leak())
            .expect("a part of the tab");
        assert!(bounds.left() <= part.left() && part.right() <= bounds.right());
    }
    let buttons = cx.debug_bounds("panel-new-tab-1").expect("+");
    assert!(bounds.right() <= buttons.left());
}
