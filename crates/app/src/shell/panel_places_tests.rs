//! Tests of what the tabbed panel keeps and where focus goes: files and Changes left as they
//! were while the panel or its thread is hidden, the selected tab in view, focus back on the
//! thread as a tab closes.

use std::time::Duration;

use agentz_protocol::browser_files::{BrowserFilesRequest, BrowserFilesResponse};
use agentz_protocol::diff::DiffScope;
use agentz_protocol::{Request, Response};
use base64::Engine as _;
use gpui::{Modifiers, TestAppContext, VisualTestContext, point, size};
use projects::ThreadId;

use super::full_place::tests::open_five;
use super::panel_tests::{open, open_beside, open_shell, set_panel};
use super::terminal_tests::{list, terminal};
use super::*;
use crate::tabbed_panel::{PanelState, PanelTab};
use crate::{ToggleDiff, ToggleSidePanel};

const PAY: &str = "/tmp/demo/src/pay.ts";

fn key(thread: u64) -> ThreadKey {
    ThreadKey {
        machine: MachineId::Local,
        thread: ThreadId(thread),
    }
}

fn file(path: &str) -> PanelTab {
    PanelTab::file(MachineId::Local, std::path::Path::new(path))
}

fn open_tab(shell: &Entity<Shell>, tab: PanelTab, cx: &mut VisualTestContext) {
    shell.update_in(cx, |shell, window, cx| shell.open_in_panel(tab, window, cx));
    cx.run_until_parked();
}

/// Every file reads as 200 lines.
fn answer_files(shell: &Entity<Shell>, cx: &mut VisualTestContext) {
    let lines: String = (1..=200).map(|line| format!("line {line}\n")).collect();
    let data = base64::engine::general_purpose::STANDARD.encode(lines);
    shell.update(cx, |shell, cx| {
        let client = shell
            .machines
            .read(cx)
            .client(MachineId::Local, cx)
            .expect("This Mac");
        client.update(cx, |client, cx| {
            client.set_online_for_test(cx);
            client.answer_for_test(move |request| match request {
                Request::BrowserFiles(BrowserFilesRequest::ReadFile(path)) => {
                    Some(Response::BrowserFiles(BrowserFilesResponse::File {
                        name: path.display().to_string(),
                        data: data.clone(),
                    }))
                }
                _ => None,
            })
        });
    });
}

/// Closes the shown tab with its ×.
fn close_tab(selector: &'static str, cx: &mut VisualTestContext) {
    let tab = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is shown"));
    let close = point(tab.right() - px(14.), tab.center().y);
    cx.simulate_click(close, Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds(selector).is_none(), "{selector} closed");
}

fn thread_has_focus(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> bool {
    shell.update_in(cx, |shell, window, cx| {
        let view = &shell
            .open_threads
            .get(&shell.active_thread.expect("a thread"))
            .expect("its view")
            .view;
        view.focus_handle(cx).is_focused(window)
    })
}

/// A file stays at its line while the panel is hidden, and while another thread is open.
#[gpui::test]
fn a_file_is_where_it_was_left(cx: &mut TestAppContext) {
    let (shell, cx) = open_shell(cx);
    answer_files(&shell, cx);
    open_beside(&shell, 5, cx);
    shell.update_in(cx, |shell, window, cx| {
        let path = std::path::Path::new("/tmp/demo/pay.ts");
        shell.open_file_in_panel(MachineId::Local, path, Some(150), window, cx)
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("file-line-150").is_some());

    for _ in 0..2 {
        cx.dispatch_action(ToggleSidePanel);
        cx.run_until_parked();
    }
    assert!(cx.debug_bounds("file-line-150").is_some(), "shown again");

    open(&shell, 6, cx);
    assert!(cx.debug_bounds("file-line-150").is_none());
    open(&shell, 5, cx);
    assert!(cx.debug_bounds("file-line-150").is_some(), "back in 5");

    // Its closed tab lets go of it.
    close_tab("panel-tab-file-/tmp/demo/pay.ts", cx);
    assert!(shell.read_with(cx, |shell, _| shell.panel_files.is_empty()));
}

/// Changes comes back at its scope, and doesn't load while its thread is hidden. It goes with
/// the thread's view.
#[gpui::test]
fn changes_are_as_they_were_left(cx: &mut TestAppContext) {
    let (shell, cx) = open_shell(cx);
    open_beside(&shell, 5, cx);
    cx.dispatch_action(ToggleDiff);
    cx.run_until_parked();
    let panel = shell
        .read_with(cx, |shell, _| shell.diff_panel.clone())
        .expect("Changes");
    panel.update(cx, |panel, cx| panel.set_scope(DiffScope::WorkingTree, cx));

    open(&shell, 6, cx);
    let client = panel.read_with(cx, |panel, _| panel.client().clone());
    let loads = |cx: &mut VisualTestContext| {
        client.read_with(cx, |client, _| {
            client
                .sent_for_test()
                .into_iter()
                .filter(|request| matches!(request, Request::ThreadDiff { .. }))
                .count()
        })
    };
    let before = loads(cx);
    cx.executor().advance_clock(Duration::from_secs(30));
    cx.run_until_parked();
    assert_eq!(loads(cx), before, "hidden, it doesn't load");

    open(&shell, 5, cx);
    let shown = shell.read_with(cx, |shell, _| shell.diff_panel.clone());
    assert_eq!(shown, Some(panel));
    assert!(loads(cx) > before, "shown again, it loads");

    // Closed too, until its thread's view goes.
    shell.update(cx, |shell, cx| {
        shell.update_panel(|tabs| tabs.remove(&PanelTab::Changes), cx);
    });
    cx.run_until_parked();
    let is_kept = |cx: &mut VisualTestContext| {
        shell.read_with(cx, |shell, _| {
            shell.hidden_diff_panels.contains_key(&key(5))
        })
    };
    assert!(is_kept(cx));
    shell.update(cx, |shell, cx| {
        shell.open_threads.remove(&key(5));
        shell.sync_panel(cx);
    });
    assert!(!is_kept(cx));
}

/// Behind another tab or under Settings, Changes asks for nothing, though the folder is read
/// every few seconds in front and a turn ends meanwhile. In front again it loads what changed,
/// and a finished turn's changes, which can't have, not at all.
#[gpui::test]
fn changes_load_only_while_they_show(cx: &mut TestAppContext) {
    let (shell, cx) = open_five(cx);
    set_panel(&shell, PanelState::Open, cx);
    open_tab(&shell, PanelTab::Changes, cx);
    let client = cx.update(|_, cx| Machines::local(cx));
    let loads = |cx: &mut VisualTestContext| {
        client.read_with(cx, |client, _| {
            let sent = client.sent_for_test();
            sent.iter()
                .filter(|request| matches!(request, Request::ThreadDiff { .. }))
                .count()
        })
    };
    let end_a_turn = |cx: &mut VisualTestContext| {
        let store = client.read_with(cx, |client, _| client.projects().clone());
        store.update(cx, |store, cx| {
            let mut snapshot = store.snapshot();
            for thread in &mut snapshot.threads {
                thread.completed_at = Some(
                    thread.completed_at.unwrap_or(std::time::UNIX_EPOCH) + Duration::from_secs(60),
                );
            }
            store.set_snapshot(snapshot, cx);
        });
        cx.run_until_parked();
    };
    let wait = |cx: &mut VisualTestContext| {
        cx.executor().advance_clock(Duration::from_secs(11));
        cx.run_until_parked();
    };

    // The latest turn's changes stay as they are while no turn ends.
    let mut expected = loads(cx);
    open_tab(&shell, file(PAY), cx);
    open_tab(&shell, PanelTab::Changes, cx);
    assert_eq!(loads(cx), expected);
    open_tab(&shell, file(PAY), cx);
    end_a_turn(cx);
    assert_eq!(loads(cx), expected, "out of sight");
    open_tab(&shell, PanelTab::Changes, cx);
    expected += 1;
    assert_eq!(loads(cx), expected);

    let changes = shell
        .read_with(cx, |shell, _| shell.diff_panel.clone())
        .expect("Changes");
    changes.update(cx, |changes, cx| {
        changes.set_scope(DiffScope::WorkingTree, cx)
    });
    wait(cx);
    assert!(loads(cx) > expected + 1, "in front, every few seconds");
    let cover_with_settings = |cx: &mut VisualTestContext| {
        shell.update_in(cx, |shell, window, cx| {
            shell.open_settings(&OpenSettings, window, cx)
        })
    };
    let close_settings = |cx: &mut VisualTestContext| {
        shell.update_in(cx, |shell, window, cx| shell.close_settings(window, cx))
    };
    type Step<'a> = &'a dyn Fn(&mut VisualTestContext);
    let covers: [(Step, Step); 2] = [
        (&|cx| open_tab(&shell, file(PAY), cx), &|cx| {
            open_tab(&shell, PanelTab::Changes, cx)
        }),
        (&cover_with_settings, &close_settings),
    ];
    for (cover, uncover) in covers {
        cover(cx);
        cx.run_until_parked();
        expected = loads(cx);
        wait(cx);
        assert_eq!(loads(cx), expected, "out of sight");
        uncover(cx);
        cx.run_until_parked();
        assert_eq!(loads(cx), expected + 1, "at once as it shows");
        wait(cx);
        assert!(loads(cx) > expected + 1);
    }
}

/// The bar scrolls to a tab opened, or selected, past its end.
#[gpui::test]
fn the_selected_tab_is_in_view(cx: &mut TestAppContext) {
    let (shell, cx) = open_shell(cx);
    answer_files(&shell, cx);
    open_beside(&shell, 5, cx);
    for index in 0..16 {
        open_tab(
            &shell,
            file(&format!("/tmp/demo/a_long_name_{index}.ts")),
            cx,
        );
    }
    let in_view = |tab: &'static str, cx: &mut VisualTestContext| {
        let tab = cx.debug_bounds(tab).expect("the tab");
        let bar = shell.read_with(cx, |shell, _| shell.panel_bars[&1].scroll.bounds());
        tab.left() >= bar.left() - px(1.) && tab.right() <= bar.right() + px(1.)
    };
    assert!(in_view("panel-tab-file-/tmp/demo/a_long_name_15.ts", cx));
    open_tab(&shell, file("/tmp/demo/a_long_name_0.ts"), cx);
    assert!(in_view("panel-tab-file-/tmp/demo/a_long_name_0.ts", cx));
    assert!(!in_view("panel-tab-file-/tmp/demo/a_long_name_15.ts", cx));
}

/// A focused tab that closes beside others gives focus back to the thread, where the app's
/// shortcuts work.
#[gpui::test]
fn focus_leaves_a_closed_tab(cx: &mut TestAppContext) {
    let (shell, cx) = open_shell(cx);
    answer_files(&shell, cx);
    list(5, &[(1, None)], cx);
    for (tab, selector) in [
        (terminal(5, 1), "panel-tab-terminal-5-1"),
        (PanelTab::Changes, "panel-tab-changes"),
    ] {
        open_beside(&shell, 5, cx);
        open_tab(&shell, file("/tmp/demo/pay.ts"), cx);
        open_tab(&shell, tab, cx);
        assert!(!thread_has_focus(&shell, cx));
        close_tab(selector, cx);
        assert!(cx.debug_bounds("tabbed-panel").is_some());
        assert!(thread_has_focus(&shell, cx), "after {selector}");
    }
}

/// ⌘D over a focused file shows Changes in its place, which takes the focus, and the app's
/// shortcuts still work; from the thread, the focus stays there.
#[gpui::test]
fn the_tab_that_takes_a_tabs_place_takes_its_focus(cx: &mut TestAppContext) {
    let (shell, cx) = open_shell(cx);
    answer_files(&shell, cx);
    open_beside(&shell, 5, cx);
    open_tab(&shell, file("/tmp/demo/pay.ts"), cx);
    cx.dispatch_action(ToggleDiff);
    cx.run_until_parked();
    let (has_focus, shows) = shell.update_in(cx, |shell, window, cx| {
        let panel = shell.diff_panel.as_ref().expect("Changes");
        (
            panel.focus_handle(cx).is_focused(window),
            shell.shows_changes_for_test(cx),
        )
    });
    assert!(has_focus && shows);
    // The icon hides both, and shows them again with the focus where it is.
    cx.dispatch_action(ToggleSidePanel);
    cx.run_until_parked();
    assert!(cx.debug_bounds("tabbed-panel").is_none());
    assert!(thread_has_focus(&shell, cx));
    cx.dispatch_action(ToggleSidePanel);
    cx.run_until_parked();
    assert!(cx.debug_bounds("tabbed-panel").is_some());
    assert!(thread_has_focus(&shell, cx));
}

/// Closing a tab of one group leaves focus where it is in another.
#[gpui::test]
fn focus_stays_in_another_group(cx: &mut TestAppContext) {
    let (shell, cx) = open_shell(cx);
    answer_files(&shell, cx);
    open_beside(&shell, 5, cx);
    open_tab(&shell, file("/tmp/demo/pay.ts"), cx);
    open_tab(&shell, file("/tmp/demo/login.ts"), cx);
    shell.update(cx, |shell, cx| {
        shell.split_panel_tab(1, 1, crate::tabbed_panel::layout::Direction::Vertical, cx)
    });
    open_tab(&shell, PanelTab::Changes, cx);
    open_tab(&shell, file("/tmp/demo/pay.ts"), cx);
    let has_focus = |cx: &mut VisualTestContext| {
        shell.update_in(cx, |shell, window, cx| {
            shell
                .panel_file(&file("/tmp/demo/pay.ts"))
                .is_some_and(|viewer| viewer.focus_handle(cx).is_focused(window))
        })
    };
    assert!(has_focus(cx));
    shell.update(cx, |shell, cx| {
        shell.update_panel(|tabs| tabs.remove(&PanelTab::Changes), cx);
    });
    cx.run_until_parked();
    assert!(has_focus(cx));
}

/// Add to Prompt focuses the thread's composer and ⌘⇧E its files, so in a full screen panel the
/// thread's own tab comes to the front. ⌘J's terminals are a tab there.
#[gpui::test]
fn what_takes_the_focus_is_not_behind_the_panel(cx: &mut TestAppContext) {
    let (shell, cx) = open_shell(cx);
    answer_files(&shell, cx);
    list(5, &[(1, None)], cx);
    // Wide enough for the panel beside the thread.
    cx.simulate_resize(size(px(1600.), px(900.)));
    open_beside(&shell, 5, cx);
    set_panel(&shell, PanelState::FullScreen, cx);
    let pay = file("/tmp/demo/pay.ts");
    let shown = |cx: &mut VisualTestContext| {
        shell.read_with(cx, |shell, cx| {
            let (_, tabs) = shell.side_panel(cx).expect("the panel");
            tabs.shown_tabs().into_iter().cloned().collect::<Vec<_>>()
        })
    };

    open_tab(&shell, pay.clone(), cx);
    assert_eq!(shown(cx), std::slice::from_ref(&pay));
    cx.dispatch_action(crate::ToggleTerminal);
    cx.run_until_parked();
    assert_eq!(shown(cx), [terminal(5, 1)]);
    let terminal_has_focus = shell.update_in(cx, |shell, window, cx| {
        let view = shell.terminal_view_of(&terminal(5, 1)).expect("its view");
        view.focus_handle(cx).is_focused(window)
    });
    assert!(terminal_has_focus);

    open_tab(&shell, pay.clone(), cx);
    let line = cx.debug_bounds("file-line-3").expect("a line");
    cx.simulate_click(line.center(), Modifiers::none());
    cx.simulate_keystrokes(crate::platform_keys("cmd-l", "ctrl-l"));
    cx.run_until_parked();
    assert_eq!(shown(cx), [PanelTab::Own]);
    assert!(thread_has_focus(&shell, cx));

    open_tab(&shell, pay, cx);
    cx.dispatch_action(crate::BrowseFiles);
    cx.run_until_parked();
    assert_eq!(shown(cx), [PanelTab::Own]);
    assert!(cx.debug_bounds("file-explorer").is_some());
    let search_has_focus = shell.update_in(cx, |shell, window, cx| {
        let view = shell.active_agent_view().expect("5's view");
        let explorer = view.read(cx).file_explorer().expect("the explorer");
        explorer.focus_handle(cx).contains_focused(window, cx)
    });
    assert!(search_has_focus);
}
