//! Tests of the side panel's line of tabs (`design/december-29`, topic 8 A): names that stay
//! readable, the list of a line that scrolls, what its menus close, and its keys.

use agentz_protocol::Request;
use gpui::{Modifiers, TestAppContext, VisualTestContext};
use projects::{Thread, ThreadId};

use super::full_place::tests::{
    bounds, click, is_shown, key, open_file, open_five, resize, settle,
};
use super::panel_tests::set_panel;
use super::tabbed_panel_tests::choose_in_tab_menu;
use super::*;
use crate::tabbed_panel::{PanelState, PanelTab};

const PAY: &str = "/tmp/demo/src/pay.ts";
const PAY_TAB: &str = "panel-tab-file-/tmp/demo/src/pay.ts";

fn pay() -> PanelTab {
    PanelTab::file(MachineId::Local, std::path::Path::new(PAY))
}

fn open_tab(shell: &Entity<Shell>, tab: PanelTab, cx: &mut VisualTestContext) {
    shell.update_in(cx, |shell, window, cx| shell.open_in_panel(tab, window, cx));
    cx.run_until_parked();
    settle(cx);
}

/// The first group's tabs, the thread's own among them.
fn tabs(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> Vec<PanelTab> {
    shell.read_with(cx, |shell, cx| {
        shell
            .panel_tabs(cx)
            .and_then(|(_, tabs)| tabs.group(1).map(|group| group.tabs.clone()))
            .unwrap_or_default()
    })
}

fn shows(shell: &Entity<Shell>, tab: &PanelTab, cx: &mut VisualTestContext) -> bool {
    shell.read_with(cx, |shell, cx| {
        shell
            .panel_tabs(cx)
            .is_some_and(|(_, tabs)| tabs.shows(tab))
    })
}

fn press_key(mac: &'static str, linux: &'static str, cx: &mut VisualTestContext) {
    cx.simulate_keystrokes(crate::platform_keys(mac, linux));
    cx.run_until_parked();
    settle(cx);
}

/// With seven tabs in a panel as wide as a laptop's a cut name still says what it is, and a list
/// has them all, the one picked there coming into view; with room for them there's no list. A
/// tab has its ×'s place, so pointing at it covers nothing.
#[gpui::test]
fn names_stay_readable_and_a_list_has_them_all(cx: &mut TestAppContext) {
    let (shell, cx) = open_five(cx);
    resize(2000., cx);
    set_panel(&shell, PanelState::Open, cx);
    shell.update(cx, |shell, cx| shell.set_panel_width(Some(px(588.)), cx));
    open_tab(&shell, PanelTab::Changes, cx);
    open_file(&shell, PAY, cx);
    assert!(!is_shown("panel-tab-list-1", cx));
    let changes = bounds("panel-tab-changes", cx);
    cx.simulate_mouse_move(changes.center(), None, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(bounds("panel-tab-changes", cx), changes);
    let title = bounds("panel-tab-changes-title", cx);
    assert!(title.right() <= bounds("panel-tab-changes-close", cx).left());

    let names = ["one", "two", "three", "four", "five"];
    for name in names {
        open_file(&shell, &format!("/tmp/demo/{name}_with_a_long_name.rs"), cx);
    }
    for name in names {
        let title = format!("panel-tab-file-/tmp/demo/{name}_with_a_long_name.rs-title");
        assert!(bounds(title.leak(), cx).size.width >= px(75.), "{name}");
    }
    let list = bounds("panel-tab-list-1", cx);
    assert!(list.right() <= bounds("panel-new-tab-1", cx).left());
    assert!(is_shown("tab-line-fade-start", cx));
    let group = bounds("panel-group-1", cx);
    assert!(bounds("panel-tab-changes", cx).left() < group.left());

    click("panel-tab-list-1", cx);
    settle(cx);
    let place = tabs(&shell, cx)
        .iter()
        .position(|tab| *tab == PanelTab::Changes)
        .expect("Changes");
    click(format!("panel-tab-list-row-{place}").leak(), cx);
    settle(cx);
    assert!(shows(&shell, &PanelTab::Changes, cx));
    assert!(bounds("panel-tab-changes", cx).left() >= group.left());
    assert!(!is_shown("tab-line-fade-start", cx));
    assert!(is_shown("tab-line-fade-end", cx));
}

/// Close Others keeps the tab it's asked of, Close All none, and both the thread's own.
#[gpui::test]
fn a_tabs_menu_closes_the_others_or_all(cx: &mut TestAppContext) {
    let (shell, cx) = open_five(cx);
    set_panel(&shell, PanelState::FullScreen, cx);
    open_tab(&shell, PanelTab::Changes, cx);
    open_file(&shell, PAY, cx);
    open_file(&shell, "/tmp/demo/src/cart.ts", cx);
    choose_in_tab_menu(PAY_TAB, "MENU_ITEM-Close Others", cx);
    settle(cx);
    assert_eq!(tabs(&shell, cx), [PanelTab::Own, pay()]);
    assert!(shows(&shell, &pay(), cx));

    open_tab(&shell, PanelTab::Changes, cx);
    choose_in_tab_menu(PAY_TAB, "MENU_ITEM-Close All", cx);
    assert_eq!(tabs(&shell, cx), [PanelTab::Own]);
}

/// Zed's keys go through the panel's tabs, round from the last to the first, close the one that
/// shows, and make the panel full screen and back, where the thread's own tab doesn't close.
#[gpui::test]
fn the_panels_keys_act_on_its_tabs(cx: &mut TestAppContext) {
    let (shell, cx) = open_five(cx);
    set_panel(&shell, PanelState::Open, cx);
    open_tab(&shell, PanelTab::Changes, cx);
    open_file(&shell, PAY, cx);
    press_key("cmd-{", "ctrl-pageup", cx);
    assert!(shows(&shell, &PanelTab::Changes, cx));
    for tab in [pay(), PanelTab::Changes, pay()] {
        press_key("cmd-}", "ctrl-pagedown", cx);
        assert!(shows(&shell, &tab, cx), "{tab:?}");
    }

    let state = |cx: &mut VisualTestContext| shell.read_with(cx, |shell, cx| shell.panel_state(cx));
    press_key("shift-escape", "shift-escape", cx);
    assert_eq!(state(cx), PanelState::FullScreen);
    let before = tabs(&shell, cx);
    click("panel-tab-own", cx);
    settle(cx);
    press_key("cmd-w", "ctrl-w", cx);
    assert_eq!(tabs(&shell, cx), before);
    click(PAY_TAB, cx);
    settle(cx);
    press_key("shift-escape", "shift-escape", cx);
    assert_eq!(state(cx), PanelState::Open);
    press_key("cmd-w", "ctrl-w", cx);
    assert!(!tabs(&shell, cx).contains(&pay()));
}

/// A terminal thread in a tab closes as any tab does, its shell running on; where it's the thread
/// itself, the same key is Close Terminal.
#[gpui::test]
fn a_terminal_threads_key_closes_its_tab(cx: &mut TestAppContext) {
    let (shell, cx) = open_five(cx);
    let store = cx.update(|_, cx| Machines::local(cx).read(cx).projects().clone());
    store.update(cx, |store, cx| {
        let mut snapshot = store.snapshot();
        let thread: Thread = serde_json::from_value(serde_json::json!({
            "id": 9, "project_id": 1, "title": "Build", "terminal": {},
        }))
        .expect("a terminal thread");
        snapshot.threads.push(thread);
        store.set_snapshot(snapshot, cx);
    });
    cx.run_until_parked();
    let deletes = |cx: &mut VisualTestContext| {
        let sent = cx.update(|_, cx| Machines::local(cx).read(cx).sent_for_test());
        sent.iter()
            .filter(|request| matches!(request, Request::DeleteThread(ThreadId(9))))
            .count()
    };
    set_panel(&shell, PanelState::Open, cx);
    let tab = PanelTab::thread(key(9));
    open_tab(&shell, tab.clone(), cx);
    assert!(shows(&shell, &tab, cx));
    press_key("cmd-w", "ctrl-shift-w", cx);
    assert!(!tabs(&shell, cx).contains(&tab));
    assert_eq!(deletes(cx), 0);

    super::panel_tests::open(&shell, 9, cx);
    shell.update_in(cx, |shell, window, cx| shell.focus_main(window, cx));
    cx.run_until_parked();
    press_key("cmd-w", "ctrl-shift-w", cx);
    assert_eq!(deletes(cx), 1);
}
