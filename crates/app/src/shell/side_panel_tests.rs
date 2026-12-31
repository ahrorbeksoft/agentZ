//! Tests of the side panel's one state (`design/december-26`, topics 1 to 4 and 17): its icon and
//! key, what they do with what has the thread's place, full screen with the thread as a tab,
//! going to another thread, and dragging the thread's tab.

use std::time::Duration;

use agentz_protocol::diff::{DiffStatus, RestoreAvailability, ThreadDiff};
use agentz_protocol::terminal::{TerminalExit, TerminalFrame};
use agentz_protocol::{Request, Response};
use gpui::{Modifiers, MouseButton, TestAppContext, VisualTestContext, point};
use projects::{ProjectId, Thread, ThreadId};

use super::full_place::tests::{
    bounds, click, is_shown, key, open_file, open_five, press, resize, settle, view,
};
use super::panel_tests::support::{hold_from, let_go, thread_has_focus};
use super::panel_tests::{open, set_panel};
use super::terminal_tests::terminal;
use super::*;
use crate::server_client::ServerClient;
use crate::tabbed_panel::{PanelState, PanelTab};
use crate::{ToggleDiff, ToggleSidePanel, ToggleTerminal};

const PAY: &str = "/tmp/demo/src/pay.ts";
const PAY_TAB: &str = "panel-tab-file-/tmp/demo/src/pay.ts";

fn pay() -> PanelTab {
    PanelTab::file(MachineId::Local, std::path::Path::new(PAY))
}

fn state(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> PanelState {
    shell.read_with(cx, |shell, cx| shell.panel_state(cx))
}

/// Each group's tabs that are drawn, while the panel shows.
fn drawn_tabs(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> Vec<Vec<PanelTab>> {
    shell.read_with(cx, |shell, cx| {
        let Some((_, tabs)) = shell.side_panel(cx) else {
            return Vec::new();
        };
        tabs.visible_groups()
            .into_iter()
            .filter_map(|id| {
                let group = tabs.group(id)?;
                Some(
                    tabs.drawn_tabs(id)
                        .into_iter()
                        .filter_map(|index| group.tabs.get(index).cloned())
                        .collect(),
                )
            })
            .collect()
    })
}

fn shown_tabs(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> Vec<PanelTab> {
    shell.read_with(cx, |shell, cx| {
        shell
            .side_panel(cx)
            .map(|(_, tabs)| tabs.shown_tabs().into_iter().cloned().collect())
            .unwrap_or_default()
    })
}

fn file_has_focus(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> bool {
    let viewer = shell
        .read_with(cx, |shell, _| shell.panel_file(&pay()).cloned())
        .expect("the file's viewer");
    viewer.update_in(cx, |viewer, window, cx| {
        viewer.focus_handle(cx).contains_focused(window, cx)
    })
}

/// Adds threads to those [`open_five`] has.
fn add_threads(threads: impl IntoIterator<Item = serde_json::Value>, cx: &mut VisualTestContext) {
    let store = cx.update(|_, cx| Machines::local(cx).read(cx).projects().clone());
    store.update(cx, |store, cx| {
        let mut snapshot = store.snapshot();
        for thread in threads {
            let thread: Thread = serde_json::from_value(thread).expect("a thread");
            snapshot.threads.push(thread);
        }
        store.set_snapshot(snapshot, cx);
    });
    cx.run_until_parked();
}

/// What waits for the next frames, as a menu taking the focus does.
fn next_frames(cx: &mut VisualTestContext) {
    for _ in 0..4 {
        cx.executor().advance_clock(Duration::from_millis(16));
        cx.update(|window, cx| window.simulate_next_frame(cx));
        cx.run_until_parked();
    }
}

/// A new install's panel is closed. The icon, last in the thread's header after the agent
/// details' (the user's word of December 31, 2026), and its key open it at the thread's changes and leave the thread alone again.
#[gpui::test]
fn the_icon_opens_and_closes_the_panel(cx: &mut TestAppContext) {
    let (shell, cx) = open_five(cx);
    assert_eq!(state(&shell, cx), PanelState::Closed);
    let assert_last_before = |end: Pixels, cx: &mut VisualTestContext| {
        let icon = bounds("toggle-side-panel", cx);
        assert!(icon.right() <= end && end - icon.right() <= px(12.));
        assert!(icon.left() >= bounds("thread-header-details", cx).right());
    };
    let width = cx.update(|window, _| window.viewport_size().width);
    assert_last_before(width, cx);
    shell.update_in(cx, |shell, window, cx| shell.focus_main(window, cx));

    click("toggle-side-panel", cx);
    assert_eq!(state(&shell, cx), PanelState::Open);
    assert_eq!(drawn_tabs(&shell, cx), [[PanelTab::Changes]]);
    assert!(is_shown("agent-conversation", cx));
    assert!(!is_shown("panel-close-1", cx), "the icon closes it");
    assert_last_before(bounds("tabbed-panel", cx).left(), cx);
    click("toggle-side-panel", cx);
    assert_eq!(state(&shell, cx), PanelState::Closed);
    assert!(!is_shown("tabbed-panel", cx));

    assert!(thread_has_focus(&shell, cx));
    for expected in [PanelState::Open, PanelState::Closed] {
        cx.simulate_keystrokes(crate::platform_keys("cmd-alt-b", "ctrl-alt-b"));
        cx.run_until_parked();
        assert_eq!(state(&shell, cx), expected);
        assert!(thread_has_focus(&shell, cx), "typing goes on");
    }
}

/// On a laptop the thread's panel makes way for the side panel, and the files' field in it gives
/// the keys back to the message box, where the icon's key is heard again.
#[gpui::test]
fn the_files_give_the_keys_back(cx: &mut TestAppContext) {
    let (shell, cx) = open_five(cx);
    press(crate::BrowseFiles, cx);
    assert!(is_shown("file-explorer", cx) && !thread_has_focus(&shell, cx));
    for expected in [PanelState::Open, PanelState::Closed] {
        cx.simulate_keystrokes(crate::platform_keys("cmd-alt-b", "ctrl-alt-b"));
        cx.run_until_parked();
        assert_eq!(state(&shell, cx), expected);
        assert!(thread_has_focus(&shell, cx));
    }
}

/// Closed, what's opened takes the thread's place and leaves the panel closed. The icon brings
/// the thread back with it beside, selected and with the keys, and again leaves the thread
/// alone, its tabs there for the next time.
#[gpui::test]
fn the_icon_moves_what_is_open_beside_the_thread(cx: &mut TestAppContext) {
    let (shell, cx) = open_five(cx);
    type Show = fn(&Entity<Shell>, &mut VisualTestContext);
    let things: [(PanelTab, Show); 3] = [
        (pay(), |shell, cx| open_file(shell, PAY, cx)),
        (PanelTab::Changes, |_, cx| press(ToggleDiff, cx)),
        (terminal(5, 1), |_, cx| press(ToggleTerminal, cx)),
    ];
    let mut tabs = Vec::new();
    for (tab, show) in things {
        show(&shell, cx);
        assert_eq!(state(&shell, cx), PanelState::Closed);
        assert!(!is_shown("agent-conversation", cx), "{tab:?}");
        assert!(!is_shown("tabbed-panel", cx), "{tab:?}");

        click("toggle-side-panel", cx);
        assert!(!is_shown("full-place", cx), "{tab:?}");
        assert!(is_shown("agent-conversation", cx), "{tab:?}");
        tabs.push(tab.clone());
        assert_eq!(drawn_tabs(&shell, cx), std::slice::from_ref(&tabs));
        assert_eq!(shown_tabs(&shell, cx), std::slice::from_ref(&tab));
        assert!(!thread_has_focus(&shell, cx), "{tab:?} keeps the keys");

        click("toggle-side-panel", cx);
        assert!(is_shown("agent-conversation", cx), "{tab:?}");
        assert!(!is_shown("tabbed-panel", cx), "{tab:?}");
        assert!(!is_shown("full-place", cx), "{tab:?}");
        assert!(thread_has_focus(&shell, cx), "{tab:?}");
    }
    // With nothing in the thread's place, the tabs as they were left.
    click("toggle-side-panel", cx);
    assert_eq!(drawn_tabs(&shell, cx), [tabs]);
    assert_eq!(shown_tabs(&shell, cx), [terminal(5, 1)]);
}

/// A subthread in its parent's place moves beside it as a file does, in the view it has, with
/// what's typed in it.
#[gpui::test]
fn the_icon_moves_a_subthread_beside_its_parent(cx: &mut TestAppContext) {
    let (shell, cx) = open_five(cx);
    shell.update_in(cx, |shell, window, cx| {
        shell.open_in_panel(PanelTab::thread(key(7)), window, cx)
    });
    cx.run_until_parked();
    settle(cx);
    let subthread = view(&shell, cx);
    subthread.update(cx, |view, cx| view.type_for_test("Half a thought", cx));

    click("toggle-side-panel", cx);
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.active_thread),
        Some(key(5))
    );
    assert_eq!(drawn_tabs(&shell, cx), [[PanelTab::thread(key(7))]]);
    let beside = shell.read_with(cx, |shell, _| {
        match shell.panel_views.get(&key(7)).map(|open| &open.view) {
            Some(ThreadView::Agent(view)) => view.clone(),
            _ => panic!("the subthread's tab"),
        }
    });
    assert_eq!(beside, subthread);
    let draft = beside.read_with(cx, |view, cx| view.composer_text_for_test(cx));
    assert_eq!(draft, "Half a thought");
    // One header, the parent's: a tab has its name.
    assert!(is_shown("thread-header-title", cx));
    assert!(!is_shown("thread-lineage-crumbs", cx));

    click("toggle-side-panel", cx);
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.active_thread),
        Some(key(5))
    );
    assert!(!is_shown("tabbed-panel", cx));
}

/// Full screen the thread is the first tab, with no × and no header: its Details are at the end
/// of the tabs. What was selected stays in front, and the thread is the same one, as it was
/// left, there and back beside the panel.
#[gpui::test]
fn full_screen_has_the_thread_as_its_first_tab(cx: &mut TestAppContext) {
    let (shell, cx) = open_five(cx);
    let thread = view(&shell, cx);
    thread.update(cx, |view, cx| {
        view.type_for_test("Half a thought", cx);
        view.scroll_to_for_test(20, cx);
    });
    open_file(&shell, PAY, cx);
    click("toggle-side-panel", cx);
    let sidebar = bounds("sidebar", cx);
    // The keys are in the message box, which pay.ts will cover.
    shell.update_in(cx, |shell, window, cx| shell.focus_main(window, cx));

    click("panel-full-screen-1", cx);
    assert_eq!(state(&shell, cx), PanelState::FullScreen);
    assert_eq!(drawn_tabs(&shell, cx), [[PanelTab::Own, pay()]]);
    assert_eq!(shown_tabs(&shell, cx), [pay()]);
    assert_eq!(bounds("sidebar", cx), sidebar);
    let panel = bounds("tabbed-panel", cx);
    assert_eq!((panel.left(), panel.right()), (sidebar.right(), px(1440.)));
    assert!(!is_shown("agent-conversation", cx));
    assert!(!is_shown("own-tab-tools", cx));
    assert!(!thread_has_focus(&shell, cx), "it isn't drawn");
    assert!(is_shown(&*format!("{PAY_TAB}-close").leak(), cx));

    click("panel-tab-own", cx);
    assert!(is_shown("agent-conversation", cx));
    assert!(!is_shown("panel-tab-own-close", cx));
    assert!(!is_shown("thread-header-title", cx), "its tab has its name");
    let details = bounds("thread-header-details", cx);
    assert!(details.left() > bounds(PAY_TAB, cx).right());
    assert!(details.right() <= bounds("panel-new-tab-1", cx).left());
    assert_eq!(details.center().y, bounds("panel-tab-own", cx).center().y);
    assert!(is_shown("thread-inspector", cx));
    click("thread-header-details", cx);
    assert!(!is_shown("thread-inspector", cx));
    assert!(thread_has_focus(&shell, cx));

    // The way back is where Full Screen was.
    click("panel-full-screen-1", cx);
    assert_eq!(state(&shell, cx), PanelState::Open);
    assert_eq!(drawn_tabs(&shell, cx), [[pay()]]);
    assert!(is_shown("thread-header-title", cx));
    assert!(is_shown("agent-conversation", cx));
    assert!(thread_has_focus(&shell, cx));
    assert_eq!(view(&shell, cx), thread);
    let (item, draft) = thread.read_with(cx, |view, cx| {
        (
            view.scroll_top_for_test().0,
            view.composer_text_for_test(cx),
        )
    });
    assert_eq!((item, draft.as_str()), (20, "Half a thought"));

    // From full screen the icon leaves the thread alone too.
    set_panel(&shell, PanelState::FullScreen, cx);
    click("toggle-side-panel", cx);
    assert_eq!(state(&shell, cx), PanelState::Closed);
    assert!(is_shown("agent-conversation", cx));
    assert_eq!(view(&shell, cx), thread);
}

/// Going to another thread leaves the panel as it is, with that thread's own tabs: one with
/// nothing opened yet has its changes, behind the thread itself where that's a tab. Its icon
/// alone opens and closes it.
#[gpui::test]
fn another_thread_has_its_own_tabs_in_the_same_panel(cx: &mut TestAppContext) {
    let (shell, cx) = open_five(cx);
    add_threads(
        [serde_json::json!({"id": 8, "project_id": 1, "title": "Third", "agent_id": "mock"})],
        cx,
    );
    open_file(&shell, PAY, cx);
    click("toggle-side-panel", cx);

    open(&shell, 6, cx);
    assert_eq!(state(&shell, cx), PanelState::Open);
    assert_eq!(drawn_tabs(&shell, cx), [[PanelTab::Changes]]);
    assert!(is_shown("agent-conversation", cx));
    open(&shell, 5, cx);
    assert_eq!(drawn_tabs(&shell, cx), [[pay()]]);

    set_panel(&shell, PanelState::FullScreen, cx);
    // One given its changes beside it is no more behind them than one gone to only now.
    open(&shell, 6, cx);
    assert_eq!(drawn_tabs(&shell, cx), [[PanelTab::Own, PanelTab::Changes]]);
    assert_eq!(shown_tabs(&shell, cx), [PanelTab::Own]);
    open(&shell, 8, cx);
    assert_eq!(state(&shell, cx), PanelState::FullScreen);
    assert_eq!(drawn_tabs(&shell, cx), [[PanelTab::Own, PanelTab::Changes]]);
    assert_eq!(shown_tabs(&shell, cx), [PanelTab::Own]);
    open(&shell, 5, cx);
    assert_eq!(shown_tabs(&shell, cx), [pay()]);
    // Asked for by its own card, the thread comes to the front.
    open(&shell, 5, cx);
    assert_eq!(shown_tabs(&shell, cx), [PanelTab::Own]);

    set_panel(&shell, PanelState::Closed, cx);
    for thread in [6, 8, 5] {
        open(&shell, thread, cx);
        assert_eq!(state(&shell, cx), PanelState::Closed);
        assert!(!is_shown("tabbed-panel", cx));
    }
}

/// A chat has no changes: with nothing opened it's alone, in every state, which it leaves as it
/// is, its icon doing nothing. What's opened from it is a tab as anything else.
#[gpui::test]
fn a_chat_with_nothing_opened_is_alone(cx: &mut TestAppContext) {
    let (shell, cx) = open_five(cx);
    let chat = serde_json::json!({
        "id": 9, "project_id": ProjectId::CHATS.0, "title": "Release notes", "agent_id": "mock",
    });
    add_threads([chat], cx);
    for kept in [PanelState::Closed, PanelState::Open, PanelState::FullScreen] {
        open(&shell, 5, cx);
        set_panel(&shell, kept, cx);
        open(&shell, 9, cx);
        assert!(is_shown("thread-header-chat", cx), "{kept:?}");
        assert!(!is_shown("tabbed-panel", cx), "{kept:?}");
        click("toggle-side-panel", cx);
        press(ToggleSidePanel, cx);
        assert_eq!(state(&shell, cx), kept);
        assert!(!is_shown("tabbed-panel", cx), "{kept:?}");
    }
    // Still full screen.
    open_file(&shell, PAY, cx);
    assert_eq!(drawn_tabs(&shell, cx), [[PanelTab::Own, pay()]]);
}

/// With every other tab closed there's nothing beside the thread, which is itself again, and the
/// panel is as it was for what's opened next.
#[gpui::test]
fn the_last_tab_closed_leaves_the_thread_alone(cx: &mut TestAppContext) {
    let (shell, cx) = open_five(cx);
    for kept in [PanelState::Open, PanelState::FullScreen] {
        set_panel(&shell, kept, cx);
        open_file(&shell, PAY, cx);
        assert!(is_shown("tabbed-panel", cx));
        click(&*format!("{PAY_TAB}-close").leak(), cx);
        assert!(!is_shown("tabbed-panel", cx), "{kept:?}");
        assert!(is_shown("agent-conversation", cx), "{kept:?}");
        assert!(is_shown("thread-header-title", cx), "{kept:?}");
        assert!(thread_has_focus(&shell, cx), "{kept:?}");
        assert_eq!(state(&shell, cx), kept);
        // The icon brings the changes, in the same state.
        click("toggle-side-panel", cx);
        assert_eq!(shown_tabs(&shell, cx), [PanelTab::Changes]);
        assert_eq!(state(&shell, cx), kept);
        press(ToggleDiff, cx);
        assert!(!is_shown("tabbed-panel", cx), "{kept:?}");
    }
}

/// The thread's own tab drags as any other: to an edge of its group, where it has a half of its
/// own, back into the other group, and along the line. Beside the thread its place is kept, a
/// group it has for itself gone meanwhile.
#[gpui::test]
fn the_threads_tab_is_dragged_as_any_other(cx: &mut TestAppContext) {
    let (shell, cx) = open_five(cx);
    let thread = view(&shell, cx);
    set_panel(&shell, PanelState::Open, cx);
    open_file(&shell, PAY, cx);
    press(ToggleDiff, cx);
    set_panel(&shell, PanelState::FullScreen, cx);
    let line = [PanelTab::Own, pay(), PanelTab::Changes];
    assert_eq!(drawn_tabs(&shell, cx), [line]);

    // Over the group's right edge, that half lights up, and letting go there splits it.
    let group = bounds("panel-group-1", cx);
    let right = point(group.right() - px(20.), group.center().y);
    let own = bounds("panel-tab-own", cx).center();
    hold_from(own, right, cx);
    let target = bounds("panel-tab-target", cx);
    assert_eq!(target.right(), group.right());
    assert!((target.size.width - group.size.width / 2.).abs() < px(2.));
    let_go(right, cx);
    let split = [vec![pay(), PanelTab::Changes], vec![PanelTab::Own]];
    assert_eq!(drawn_tabs(&shell, cx), split);
    assert!(is_shown("agent-conversation", cx));
    assert_eq!(view(&shell, cx), thread);
    assert!(!is_shown("panel-close-2", cx), "the thread doesn't close");
    let close = bounds("panel-close-1", cx);
    assert!(close.right() <= bounds("panel-full-screen-1", cx).left());

    // Beside the thread there's only the other group; the next time both are back.
    let way_back = bounds("panel-full-screen-2", cx).center();
    click("panel-full-screen-2", cx);
    let full_screen = bounds("panel-full-screen-1", cx).center();
    assert!((way_back - full_screen).magnitude() < 2., "a second click");
    assert_eq!(
        drawn_tabs(&shell, cx),
        [vec![pay(), PanelTab::Changes]],
        "beside the thread"
    );
    assert!(!is_shown("panel-group-2", cx));
    assert_eq!(
        bounds("panel-group-1", cx).right(),
        bounds("tabbed-panel", cx).right(),
        "the group has all of the panel"
    );
    click("panel-full-screen-1", cx);
    assert_eq!(drawn_tabs(&shell, cx), split);

    // Into the other group's line, between its tabs, where its own group goes with it.
    let between = bounds("panel-tab-changes", cx).left() + px(4.);
    let line = point(between, bounds("panel-tab-changes", cx).center().y);
    let own = bounds("panel-tab-own", cx).center();
    hold_from(own, line, cx);
    let_go(line, cx);
    let order = [pay(), PanelTab::Own, PanelTab::Changes];
    assert_eq!(drawn_tabs(&shell, cx), std::slice::from_ref(&order));

    // Along the line, then back beside the thread and full screen again: it stays there.
    let own = bounds("panel-tab-own", cx).center();
    let end = point(bounds("panel-tab-changes", cx).right() + px(20.), own.y);
    hold_from(own, end, cx);
    let_go(end, cx);
    let order = [pay(), PanelTab::Changes, PanelTab::Own];
    assert_eq!(drawn_tabs(&shell, cx), std::slice::from_ref(&order));
    set_panel(&shell, PanelState::Open, cx);
    set_panel(&shell, PanelState::FullScreen, cx);
    assert_eq!(drawn_tabs(&shell, cx), [order]);
    assert_eq!(view(&shell, cx), thread);
}

/// A dropped tab has the keys, and a press on the line of tabs gives them to what shows under
/// it, rather than to the panel, where typing goes nowhere.
#[gpui::test]
fn a_dropped_tab_has_the_keys(cx: &mut TestAppContext) {
    let (shell, cx) = open_five(cx);
    set_panel(&shell, PanelState::FullScreen, cx);
    open_file(&shell, PAY, cx);
    press(ToggleDiff, cx);
    click(PAY_TAB, cx);
    assert!(!thread_has_focus(&shell, cx));

    let group = bounds("panel-group-1", cx);
    let right = point(group.right() - px(20.), group.center().y);
    hold_from(bounds("panel-tab-own", cx).center(), right, cx);
    let_go(right, cx);
    settle(cx);
    assert!(thread_has_focus(&shell, cx));

    // Let go where it was, the other group's tab has them.
    let file = bounds(PAY_TAB, cx).center();
    hold_from(file, point(px(20.), px(500.)), cx);
    let_go(point(px(20.), px(500.)), cx);
    settle(cx);
    assert!(file_has_focus(&shell, cx));
    let blank = bounds("panel-group-2", cx);
    let blank = point(blank.center().x, blank.top() + px(18.));
    cx.simulate_click(blank, Modifiers::none());
    cx.run_until_parked();
    settle(cx);
    assert!(thread_has_focus(&shell, cx));
}

/// The group outlined as the focused one is the one with the keys, also as a tab of another
/// closes, by a press there.
#[gpui::test]
fn the_group_with_the_keys_is_outlined(cx: &mut TestAppContext) {
    let (shell, cx) = open_five(cx);
    set_panel(&shell, PanelState::FullScreen, cx);
    open_file(&shell, PAY, cx);
    press(ToggleDiff, cx);
    shell.update(cx, |shell, cx| {
        shell.split_panel_tab(1, 0, crate::tabbed_panel::layout::Direction::Horizontal, cx)
    });
    cx.run_until_parked();
    settle(cx);
    let split = [vec![pay(), PanelTab::Changes], vec![PanelTab::Own]];
    assert_eq!(drawn_tabs(&shell, cx), split);
    assert!(thread_has_focus(&shell, cx), "split off, it has the keys");
    let focused = |cx: &mut VisualTestContext| {
        shell.read_with(cx, |shell, cx| {
            shell.panel_tabs(cx).map(|(_, tabs)| tabs.focused())
        })
    };
    assert_eq!(focused(cx), Some(2));

    click("panel-tab-changes-close", cx);
    assert!(thread_has_focus(&shell, cx));
    assert_eq!(focused(cx), Some(2));

    // The last of a group's tabs, which had the keys, gives them back to the thread.
    press(ToggleDiff, cx);
    shell.update(cx, |shell, cx| shell.close_panel_group(2, cx));
    click(PAY_TAB, cx);
    assert!(file_has_focus(&shell, cx));
    assert_eq!(focused(cx), Some(1));
    click(&*format!("{PAY_TAB}-close").leak(), cx);
    assert!(thread_has_focus(&shell, cx));
    assert_eq!(
        shell.read_with(cx, |shell, cx| shell
            .panel_tabs(cx)
            .and_then(|(_, tabs)| tabs.selected_tab(tabs.focused()).cloned())),
        Some(PanelTab::Own)
    );
}

/// Beside the thread a group is outlined only while the keys go to it, not to the thread.
#[gpui::test]
fn no_group_is_outlined_while_the_thread_has_the_keys(cx: &mut TestAppContext) {
    let (shell, cx) = open_five(cx);
    set_panel(&shell, PanelState::Open, cx);
    open_file(&shell, PAY, cx);
    press(ToggleDiff, cx);
    shell.update(cx, |shell, cx| {
        let (group, index) = shell
            .panel_tabs(cx)
            .and_then(|(_, tabs)| tabs.find(&pay()))
            .expect("the file's tab");
        let direction = crate::tabbed_panel::layout::Direction::Horizontal;
        shell.split_panel_tab(group, index, direction, cx)
    });
    cx.run_until_parked();
    settle(cx);
    let outlined = |cx: &mut VisualTestContext| {
        shell.update_in(cx, |shell, window, cx| {
            let (_, tabs) = shell.panel_tabs(cx)?;
            shell.outlined_group(&tabs, window, cx)
        })
    };
    assert!(file_has_focus(&shell, cx));
    assert_eq!(outlined(cx), Some(2));
    shell.update_in(cx, |shell, window, cx| shell.focus_main(window, cx));
    cx.run_until_parked();
    assert!(thread_has_focus(&shell, cx));
    assert_eq!(outlined(cx), None);
}

/// A thread has one view: a tab of another's panel, its own place and hidden, each has what's
/// typed in it and where it's scrolled.
#[gpui::test]
fn a_thread_keeps_its_view_as_a_tab_and_by_itself(cx: &mut TestAppContext) {
    let (shell, cx) = open_five(cx);
    open(&shell, 6, cx);
    let six = view(&shell, cx);
    open(&shell, 5, cx);
    set_panel(&shell, PanelState::Open, cx);
    let open_six = |cx: &mut VisualTestContext| {
        shell.update_in(cx, |shell, window, cx| {
            shell.open_in_panel(PanelTab::thread(key(6)), window, cx)
        });
        cx.run_until_parked();
        settle(cx);
    };
    let tab_view = |cx: &mut VisualTestContext| {
        shell.read_with(cx, |shell, _| {
            match shell.panel_views.get(&key(6)).map(|open| &open.view) {
                Some(ThreadView::Agent(view)) => Some(view.clone()),
                _ => None,
            }
        })
    };
    let draft =
        |cx: &mut VisualTestContext| six.read_with(cx, |view, cx| view.composer_text_for_test(cx));
    open_six(cx);
    assert_eq!(tab_view(cx).as_ref(), Some(&six), "kept hidden until now");
    cx.simulate_input("Typed in the tab");

    open(&shell, 6, cx);
    assert_eq!(view(&shell, cx), six);
    assert_eq!(draft(cx), "Typed in the tab");
    // By itself again, with its header and panel.
    assert!(is_shown("thread-header-title", cx));
    click("thread-header-details", cx);
    assert!(is_shown("thread-inspector", cx));

    open(&shell, 5, cx);
    assert_eq!(tab_view(cx).as_ref(), Some(&six));
    let close = &*format!("panel-tab-{}-6-close", MachineId::Local.slug()).leak();
    click(close, cx);
    assert_eq!(tab_view(cx), None);
    assert_eq!(
        shell.read_with(cx, |shell, cx| shell.is_kept(key(6), cx)),
        Some(true)
    );
    open_six(cx);
    assert_eq!(tab_view(cx).as_ref(), Some(&six));
    assert_eq!(draft(cx), "Typed in the tab");
}

/// Beside the thread, where its own tab isn't drawn, the others drag among themselves as they
/// show, and its place among them is kept.
#[gpui::test]
fn dragging_beside_the_thread_goes_by_the_tabs_drawn(cx: &mut TestAppContext) {
    let (shell, cx) = open_five(cx);
    set_panel(&shell, PanelState::FullScreen, cx);
    open_file(&shell, PAY, cx);
    press(ToggleDiff, cx);
    set_panel(&shell, PanelState::Open, cx);
    assert_eq!(drawn_tabs(&shell, cx), [[pay(), PanelTab::Changes]]);

    let first = bounds(PAY_TAB, cx);
    let past = point(
        bounds("panel-tab-changes", cx).right() + px(10.),
        first.center().y,
    );
    hold_from(first.center(), past, cx);
    let_go(past, cx);
    assert_eq!(drawn_tabs(&shell, cx), [[PanelTab::Changes, pay()]]);
    let first = bounds("panel-tab-changes", cx).left();
    let from = bounds(PAY_TAB, cx).center();
    let to = point(first + px(4.), from.y);
    hold_from(from, to, cx);
    let_go(to, cx);
    assert_eq!(drawn_tabs(&shell, cx), [[pay(), PanelTab::Changes]]);

    set_panel(&shell, PanelState::FullScreen, cx);
    assert_eq!(
        drawn_tabs(&shell, cx),
        [[PanelTab::Own, pay(), PanelTab::Changes]]
    );
}

/// A tab held while its group's others come or go, as by ⌘D, is let go of there and then: its
/// place among them is another's, which would go where it was aimed.
#[gpui::test]
fn only_the_tab_held_is_dropped(cx: &mut TestAppContext) {
    let (shell, cx) = open_five(cx);
    let readme = PanelTab::file(
        MachineId::Local,
        std::path::Path::new("/tmp/demo/README.md"),
    );
    set_panel(&shell, PanelState::Open, cx);
    press(ToggleDiff, cx);
    open_file(&shell, PAY, cx);
    open_file(&shell, "/tmp/demo/README.md", cx);
    click("panel-tab-changes", cx);
    let group = bounds("panel-group-1", cx);
    let right = point(group.right() - px(20.), group.center().y);
    hold_from(bounds(PAY_TAB, cx).center(), right, cx);
    assert!(is_shown("panel-tab-target", cx));
    cx.dispatch_action(ToggleDiff);
    cx.run_until_parked();
    let_go(right, cx);
    assert_eq!(drawn_tabs(&shell, cx), [[pay(), readme]]);
}

/// The half a dropped tab takes lights up over a terminal, a file and a conversation alike, and
/// letting go over each splits it there.
#[gpui::test]
fn a_drop_lights_up_over_whatever_shows(cx: &mut TestAppContext) {
    let (shell, cx) = open_five(cx);
    set_panel(&shell, PanelState::FullScreen, cx);
    open_file(&shell, PAY, cx);
    press(ToggleTerminal, cx);
    for (over, tab, held) in [
        (
            terminal(5, 1),
            "panel-tab-terminal-5-1",
            "panel-tab-changes",
        ),
        (pay(), PAY_TAB, "panel-tab-changes"),
        (PanelTab::Own, "panel-tab-own", "panel-tab-changes"),
    ] {
        press(ToggleDiff, cx);
        click(tab, cx);
        assert_eq!(shown_tabs(&shell, cx), std::slice::from_ref(&over));
        let group = bounds("panel-group-1", cx);
        for (y, top, bottom) in [
            (group.top() + px(60.), false, true),
            (group.bottom() - px(20.), true, false),
        ] {
            let at = point(group.center().x, y);
            hold_from(bounds(held, cx).center(), at, cx);
            let target = bounds("panel-tab-target", cx);
            assert_eq!(target.size.width, group.size.width, "{over:?}");
            assert!(target.size.height < group.size.height / 2., "{over:?}");
            assert_eq!(target.bottom() < group.bottom(), bottom, "{over:?}");
            assert_eq!(target.top() > group.center().y, top, "{over:?}");
            cx.simulate_keystrokes("escape");
            let_go(at, cx);
            assert_eq!(drawn_tabs(&shell, cx).len(), 1, "Escape puts it back");
        }
        let bottom = point(group.center().x, group.bottom() - px(20.));
        hold_from(bounds(held, cx).center(), bottom, cx);
        let_go(bottom, cx);
        assert_eq!(drawn_tabs(&shell, cx).len(), 2, "over {over:?}");
        assert_eq!(shown_tabs(&shell, cx), [over, PanelTab::Changes]);
        press(ToggleDiff, cx);
        assert_eq!(drawn_tabs(&shell, cx).len(), 1);
    }
}

/// The thread's tab has its title's menu, without Close Tab: Rename opens where its header was,
/// and Split Right gives it a half.
#[gpui::test]
fn the_threads_tab_has_its_titles_menu(cx: &mut TestAppContext) {
    let (shell, cx) = open_five(cx);
    set_panel(&shell, PanelState::FullScreen, cx);
    press(ToggleDiff, cx);
    click("panel-tab-own", cx);
    let open_menu = |cx: &mut VisualTestContext| {
        let tab = bounds("panel-tab-own", cx).center();
        cx.simulate_mouse_down(tab, MouseButton::Right, Modifiers::none());
        cx.simulate_mouse_up(tab, MouseButton::Right, Modifiers::none());
        for _ in 0..3 {
            cx.update(|window, _| window.refresh());
            cx.run_until_parked();
        }
        next_frames(cx);
    };
    open_menu(cx);
    assert!(is_shown("MENU_ITEM-Archive", cx));
    assert!(!is_shown("MENU_ITEM-Close Tab", cx));
    // Outside the thread's view, where its header's menu had its Escape.
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(!is_shown("MENU_ITEM-Archive", cx));
    // Also with another tab over the thread, which its field is in.
    click("panel-tab-changes", cx);
    open_menu(cx);
    click("MENU_ITEM-Rename", cx);
    assert_eq!(shown_tabs(&shell, cx), [PanelTab::Own]);
    let rename = bounds("header-rename", cx);
    assert!(rename.top() > bounds("panel-tab-own", cx).bottom());
    // The field takes the focus after the menu gives it back.
    next_frames(cx);
    cx.simulate_input("Port the picker");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(!is_shown("header-rename", cx));
    let sent = cx.update(|_, cx| Machines::local(cx).read(cx).sent_for_test());
    let renamed = sent.into_iter().rev().find_map(|request| match request {
        Request::RenameThread { thread_id, title } => Some((thread_id, title)),
        _ => None,
    });
    assert_eq!(renamed, Some((ThreadId(5), "Port the picker".into())));

    open_menu(cx);
    click("MENU_ITEM-Split Right", cx);
    assert_eq!(
        drawn_tabs(&shell, cx),
        [vec![PanelTab::Changes], vec![PanelTab::Own]]
    );
}

/// The thread finishes, as its machine says.
fn finish(thread: u64, cx: &mut VisualTestContext) {
    let store = cx.update(|_, cx| Machines::local(cx).read(cx).projects().clone());
    store.update(cx, |store, cx| {
        let mut snapshot = store.snapshot();
        for one in &mut snapshot.threads {
            if one.id == ThreadId(thread) {
                one.completed_at = Some(crate::clock::now());
            }
        }
        store.set_snapshot(snapshot, cx);
    });
    cx.run_until_parked();
}

/// Whether the thread finished since it was last seen.
fn is_unread(thread: u64, cx: &mut VisualTestContext) -> bool {
    let store = cx.update(|_, cx| Machines::local(cx).read(cx).projects().clone());
    store
        .read_with(cx, |store, _| store.thread_status(ThreadId(thread)))
        .is_some()
}

/// Of two threads side by side each is seen as it finishes, and one in a tab behind another
/// once that's picked.
#[gpui::test]
fn a_thread_in_a_tab_is_seen(cx: &mut TestAppContext) {
    let (shell, cx) = open_five(cx);
    cx.update(|window, _| window.activate_window());
    set_panel(&shell, PanelState::Open, cx);
    shell.update_in(cx, |shell, window, cx| {
        shell.open_in_panel(PanelTab::thread(key(6)), window, cx)
    });
    cx.run_until_parked();
    for thread in [5, 6] {
        finish(thread, cx);
        assert!(!is_unread(thread, cx), "{thread}");
    }
    press(ToggleDiff, cx);
    assert_eq!(shown_tabs(&shell, cx), [PanelTab::Changes]);
    finish(6, cx);
    assert!(is_unread(6, cx));
    click("panel-tab-local-6", cx);
    assert!(!is_unread(6, cx));
}

/// A thread finishing behind another tab counts as unread, and its tab picked is it seen.
#[gpui::test]
fn a_covered_thread_is_not_seen(cx: &mut TestAppContext) {
    let (shell, cx) = open_five(cx);
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    let is_visible = |cx: &mut VisualTestContext| {
        shell.update_in(cx, |shell, window, cx| {
            shell.is_thread_visible(key(5), window, cx)
        })
    };
    assert!(is_visible(cx));
    set_panel(&shell, PanelState::Open, cx);
    open_file(&shell, PAY, cx);
    assert!(is_visible(cx), "beside the panel");
    set_panel(&shell, PanelState::FullScreen, cx);
    assert!(!is_visible(cx));

    finish(5, cx);
    assert!(is_unread(5, cx));
    click("panel-tab-own", cx);
    assert!(is_visible(cx));
    assert!(!is_unread(5, cx));
}

/// The open thread deleted full screen gives way to the next one, as a tab of its own panel
/// there, and what its panel was like is let go of.
#[gpui::test]
fn deleting_the_thread_full_screen_goes_to_the_next(cx: &mut TestAppContext) {
    let (shell, cx) = open_five(cx);
    open_file(&shell, PAY, cx);
    click("toggle-side-panel", cx);
    set_panel(&shell, PanelState::FullScreen, cx);
    click("panel-tab-own", cx);
    let store = cx.update(|_, cx| Machines::local(cx).read(cx).projects().clone());
    store.update(cx, |store, cx| store.delete_thread(ThreadId(5), cx));
    cx.run_until_parked();
    assert_eq!(state(&shell, cx), PanelState::FullScreen);
    let active = shell.read_with(cx, |shell, _| shell.active_thread);
    assert_eq!(active, Some(key(6)));
    assert_eq!(drawn_tabs(&shell, cx), [[PanelTab::Own, PanelTab::Changes]]);
    assert!(thread_has_focus(&shell, cx));
    let kept = cx.update(|_, cx| PanelLayouts::tabs(key(5), cx).is_empty());
    assert!(kept, "5's tabs are gone");
}

/// The open thread is a tab of its own panel while another thread's panel has it as one of its
/// tabs: going between them, each is where it was.
#[gpui::test]
fn a_thread_can_be_a_tab_of_its_own_panel_and_anothers(cx: &mut TestAppContext) {
    let (shell, cx) = open_five(cx);
    set_panel(&shell, PanelState::FullScreen, cx);
    press(ToggleDiff, cx);
    open(&shell, 6, cx);
    shell.update_in(cx, |shell, window, cx| {
        shell.open_in_panel(PanelTab::thread(key(5)), window, cx)
    });
    cx.run_until_parked();
    let of_six = [PanelTab::Own, PanelTab::thread(key(5)), PanelTab::Changes];
    assert_eq!(drawn_tabs(&shell, cx), std::slice::from_ref(&of_six));
    assert_eq!(shown_tabs(&shell, cx), [PanelTab::thread(key(5))]);
    assert!(is_shown("agent-conversation", cx));

    open(&shell, 5, cx);
    assert_eq!(drawn_tabs(&shell, cx), [[PanelTab::Own, PanelTab::Changes]]);
    open(&shell, 6, cx);
    assert_eq!(drawn_tabs(&shell, cx), [of_six]);
}

/// A thread's tab whose machine is switched off in Settings has no view of it, which wouldn't
/// hear of the thread again, and once it's back a new one.
#[gpui::test]
fn a_tab_of_a_machine_gone_has_a_view_once_its_back(cx: &mut TestAppContext) {
    let (shell, cx) = open_five(cx);
    set_panel(&shell, PanelState::Open, cx);
    let other = ThreadKey {
        machine: MachineId::Remote(1),
        thread: ThreadId(8),
    };
    let set_machines = |has_other: bool, cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let mut clients = vec![Machines::local(cx)];
            if has_other {
                let client = ServerClient::new_for_test(other.machine, "devbox".into(), cx);
                let store = client.read(cx).projects().clone();
                let thread = serde_json::json!({
                    "id": 8, "project_id": 1, "title": "Elsewhere", "agent_id": "mock",
                });
                store.update(cx, |store, cx| {
                    let snapshot = projects::ProjectsSnapshot {
                        projects: vec![super::modal_tests::demo_project(1, "/tmp/demo")],
                        threads: vec![serde_json::from_value(thread).expect("a thread")],
                        ..Default::default()
                    };
                    store.set_snapshot(snapshot, cx)
                });
                clients.push(client);
            }
            Machines::global(cx).update(cx, |machines, cx| {
                machines.set_clients_for_test(clients, cx)
            });
        });
        cx.run_until_parked();
    };
    let tab_view = |cx: &mut VisualTestContext| {
        shell.read_with(cx, |shell, _| {
            match shell.panel_views.get(&other).map(|open| &open.view) {
                Some(ThreadView::Agent(view)) => Some(view.entity_id()),
                _ => None,
            }
        })
    };
    set_machines(true, cx);
    shell.update_in(cx, |shell, window, cx| {
        shell.open_in_panel(PanelTab::thread(other), window, cx)
    });
    cx.run_until_parked();
    let before = tab_view(cx).expect("the tab's view");
    assert!(!thread_has_focus(&shell, cx));

    set_machines(false, cx);
    assert_eq!(tab_view(cx), None);
    assert_eq!(shown_tabs(&shell, cx), [PanelTab::thread(other)]);
    assert!(thread_has_focus(&shell, cx));

    set_machines(true, cx);
    assert!(tab_view(cx).is_some_and(|view| view != before));
}

/// ⌘D under Settings opens nothing behind them, where it would have the keys.
#[gpui::test]
fn changes_do_not_open_under_settings(cx: &mut TestAppContext) {
    let (shell, cx) = open_five(cx);
    press(crate::OpenSettings, cx);
    press(ToggleDiff, cx);
    let page = shell.read_with(cx, |shell, _| {
        let (page, _) = shell.settings_page.as_ref().expect("Settings");
        page.clone()
    });
    let has_keys = page.update_in(cx, |page, window, cx| {
        page.search_focus_handle(cx).is_focused(window)
    });
    assert!(has_keys);
    assert!(!shell.read_with(cx, |shell, cx| shell.shows_changes_for_test(cx)));
}

/// A terminal thread is a tab too: once its shell has ended Restart is at the end of the tabs,
/// and its name's menu, with Restart and Close Terminal, is in the tab's.
#[gpui::test]
fn a_terminal_threads_tab_has_its_tools(cx: &mut TestAppContext) {
    let (shell, cx) = open_five(cx);
    add_threads(
        [serde_json::json!({"id": 9, "project_id": 1, "title": "Build", "terminal": {}})],
        cx,
    );
    let client = cx.update(|_, cx| Machines::local(cx));
    client.update(cx, |client, _| {
        client.answer_for_test(|request| {
            matches!(request, Request::SubscribeTerminal(_)).then(|| {
                Response::TerminalFrame(TerminalFrame {
                    exited: Some(TerminalExit {
                        code: Some(1),
                        signal: None,
                    }),
                    ..Default::default()
                })
            })
        })
    });
    open(&shell, 9, cx);
    click("thread-header-title", cx);
    assert!(is_shown("MENU_ITEM-Close Terminal", cx));
    cx.simulate_keystrokes("escape");
    set_panel(&shell, PanelState::FullScreen, cx);
    press(ToggleDiff, cx);
    click("panel-tab-own", cx);
    assert!(!is_shown("terminal-thread-header", cx));
    assert!(is_shown("restart-terminal", cx));
    let tools = bounds("own-tab-tools", cx);
    assert!(tools.size.width > px(40.), "Restart");
    assert!(tools.right() <= bounds("panel-new-tab-1", cx).left());
    let tab = bounds("panel-tab-own", cx).center();
    cx.simulate_mouse_down(tab, MouseButton::Right, Modifiers::none());
    cx.simulate_mouse_up(tab, MouseButton::Right, Modifiers::none());
    for _ in 0..3 {
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
    }
    assert!(is_shown("MENU_ITEM-Restart", cx));
    assert!(is_shown("MENU_ITEM-Close Terminal", cx));
    cx.simulate_keystrokes("escape");
    set_panel(&shell, PanelState::Open, cx);
    assert!(is_shown("terminal-thread-header", cx));
}

/// The count in a terminal thread's header is of all its turns, and that's what it opens, not
/// the latest one.
#[gpui::test]
fn a_terminals_count_opens_what_it_counts(cx: &mut TestAppContext) {
    let (shell, cx) = open_five(cx);
    let client = cx.update(|_, cx| Machines::local(cx));
    let store = client.read_with(cx, |client, _| client.projects().clone());
    let changes = projects::TaskChanges {
        files: 3,
        additions: 12,
        deletions: 3,
    };
    store.update(cx, |store, _| {
        store.keep_changes(ThreadId(9), crate::agent_view::ChangeStat::of_task(changes))
    });
    add_threads(
        [serde_json::json!({"id": 9, "project_id": 1, "title": "Build", "terminal": {}})],
        cx,
    );
    open(&shell, 9, cx);
    click("header-changes", cx);
    let scope = shell.read_with(cx, |shell, cx| {
        shell
            .diff_panel
            .as_ref()
            .map(|panel| panel.read(cx).scope())
    });
    assert_eq!(scope, Some(agentz_protocol::diff::DiffScope::All));
}

/// A phone has no panel, whatever a wider window left it at: its key does nothing, and changes
/// cover the thread. Wide again, the panel is as it was left.
#[gpui::test]
fn a_phone_has_no_panel(cx: &mut TestAppContext) {
    let (shell, cx) = open_five(cx);
    for kept in [PanelState::Closed, PanelState::Open] {
        set_panel(&shell, kept, cx);
        cx.simulate_resize(gpui::size(px(390.), px(844.)));
        cx.run_until_parked();
        assert!(!is_shown("toggle-side-panel", cx));
        assert!(!is_shown("tabbed-panel", cx));
        cx.dispatch_action(ToggleDiff);
        cx.run_until_parked();
        assert!(is_shown("diff-panel", cx));
        assert!(!is_shown("full-place", cx));
        cx.dispatch_action(ToggleSidePanel);
        cx.run_until_parked();
        assert!(is_shown("diff-panel", cx));
        cx.dispatch_action(ToggleDiff);
        cx.run_until_parked();
        assert!(!is_shown("diff-panel", cx));

        resize(1440., cx);
        assert_eq!(state(&shell, cx), kept);
        assert!(!is_shown("full-place", cx));
    }
}

/// A window narrowed to a phone's width has its thread, not the file that had its place, which a
/// phone doesn't draw. The changes it shows over the thread aren't there again once a wider
/// window had the panel in place of them.
#[gpui::test]
fn a_phone_keeps_only_what_it_draws(cx: &mut TestAppContext) {
    let (shell, cx) = open_five(cx);
    cx.update(|window, _| window.activate_window());
    let to_phone = |cx: &mut VisualTestContext| {
        cx.simulate_resize(gpui::size(px(390.), px(844.)));
        cx.run_until_parked();
    };
    open_file(&shell, PAY, cx);
    to_phone(cx);
    assert!(is_shown("agent-conversation", cx));
    assert!(shell.update_in(cx, |shell, window, cx| {
        shell.is_thread_visible(key(5), window, cx)
    }));
    resize(1440., cx);
    assert!(!is_shown("full-place", cx));

    press(ToggleDiff, cx);
    to_phone(cx);
    assert!(is_shown("diff-panel", cx), "a phone has them too");
    shell.update(cx, |_, cx| {
        PanelLayouts::set_side_panel(PanelState::Open, cx)
    });
    resize(1440., cx);
    assert!(!is_shown("diff-panel", cx));
    to_phone(cx);
    assert!(!is_shown("diff-panel", cx));
}

/// Has the server say that a revert can be undone, and undo it when asked.
fn answer_undo(client: &Entity<ServerClient>, cx: &mut VisualTestContext) {
    client.update(cx, |client, _| {
        client.answer_for_test(|request| match request {
            Request::ThreadDiff { .. } | Request::UndoRevert { .. } => {
                Some(Response::ThreadDiff(ThreadDiff {
                    status: DiffStatus::Ready,
                    turns: 1,
                    files: Vec::new(),
                    truncated: false,
                    restore: RestoreAvailability::Available,
                    finished_turns: Vec::new(),
                    base_ref: None,
                    added: 0,
                    removed: 0,
                    undo_revert: true,
                    version: None,
                }))
            }
            _ => None,
        });
    });
}

/// Undo Revert's key works from the whole window while Changes shows it, but not under Settings
/// or behind another tab, where nothing says what it would bring back.
#[gpui::test]
fn undo_reverts_key_works_while_changes_shows_it(cx: &mut TestAppContext) {
    let (shell, cx) = open_five(cx);
    let client = cx.update(|_, cx| Machines::local(cx));
    answer_undo(&client, cx);
    let undos = |cx: &mut VisualTestContext| {
        let sent = client.read_with(cx, |client, _| client.sent_for_test());
        sent.iter()
            .filter(|request| matches!(request, Request::UndoRevert { .. }))
            .count()
    };
    let press_undo = |cx: &mut VisualTestContext| {
        shell.update_in(cx, |shell, window, cx| {
            window.focus(&shell.focus_handle, cx)
        });
        press(UndoRevert, cx);
    };
    press_undo(cx);
    assert_eq!(undos(cx), 0, "Changes is closed");
    press(ToggleSidePanel, cx);
    assert_eq!(drawn_tabs(&shell, cx), [[PanelTab::Changes]]);
    press_undo(cx);
    assert_eq!(undos(cx), 1);

    press(crate::OpenSettings, cx);
    press_undo(cx);
    assert_eq!(undos(cx), 1, "under Settings");
    shell.update_in(cx, |shell, window, cx| shell.close_settings(window, cx));
    cx.run_until_parked();
    open_file(&shell, PAY, cx);
    press_undo(cx);
    assert_eq!(undos(cx), 1, "behind a file");
}

/// Details counts what the thread changed again once a revert, or its undo, changed it: no turn
/// ends then.
#[gpui::test]
fn details_counts_the_changes_again_after_a_revert(cx: &mut TestAppContext) {
    let (shell, cx) = open_five(cx);
    let client = cx.update(|_, cx| Machines::local(cx));
    answer_undo(&client, cx);
    press(ToggleSidePanel, cx);
    let counts = |cx: &mut VisualTestContext| {
        let sent = client.read_with(cx, |client, _| client.sent_for_test());
        sent.iter()
            .filter(|request| matches!(request, Request::ThreadChanges { .. }))
            .count()
    };
    // Whether Details shows beside the panel or only once it's closed.
    let counts_on_return = |cx: &mut VisualTestContext| {
        press(ToggleSidePanel, cx);
        let counted = counts(cx);
        press(ToggleSidePanel, cx);
        counted
    };
    let before = counts_on_return(cx);
    assert_eq!(counts_on_return(cx), before, "nothing changed");
    shell.update_in(cx, |shell, window, cx| {
        window.focus(&shell.focus_handle, cx)
    });
    press(UndoRevert, cx);
    assert_eq!(counts_on_return(cx), before + 1);
}
