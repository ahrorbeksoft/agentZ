//! Tests of the phone's thread header (`design/mobile-view`, topics 3 B, 11 A, mock
//! `conversation-A`): the 52 px bar with its 44 × 44 Back and ⋯ targets, no ± toggle, the
//! Thread sheet the ⋯ opens, and Back closing the changes before it leaves the thread.
use gpui::{Modifiers, TestAppContext, size};
use projects::{Project, ProjectId, ProjectsSnapshot, ThreadId};

use super::*;
use crate::server_client::ServerClient;

fn init_shell_with_thread(cx: &mut TestAppContext) -> ThreadKey {
    init_shell(cx, false)
}

fn init_shell(cx: &mut TestAppContext, with_blocked_thread: bool) -> ThreadKey {
    let thread_id = ThreadId(10);
    cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        let projects = client.read(cx).projects().clone();
        projects.update(cx, |store, cx| {
            store.set_snapshot(
                ProjectsSnapshot {
                    projects: vec![Project {
                        share_project_skills: false,
                        kept_off_skills: Vec::new(),
                        id: ProjectId(1),
                        path: "/tmp/demo".into(),
                        custom_name: None,
                        icon: None,
                        workspaces: Vec::new(),
                        repository: None,
                    }],
                    threads: vec![
                        serde_json::from_value(serde_json::json!({
                            "id": thread_id.0,
                            "project_id": 1,
                            "title": "Fix mobile layout"
                        }))
                        .expect("test thread"),
                        serde_json::from_value(serde_json::json!({
                            "id": 11,
                            "project_id": 1,
                            "title": "Another thread"
                        }))
                        .expect("test thread"),
                    ],
                    blocked_threads: if with_blocked_thread {
                        vec![ThreadId(11)]
                    } else {
                        Vec::new()
                    },
                    ..Default::default()
                },
                cx,
            );
        });
        crate::machines::init_for_test(vec![client], cx);
        crate::sidebar::init(cx);
        crate::new_thread_modal::init(cx);
    });
    ThreadKey {
        machine: MachineId::Local,
        thread: thread_id,
    }
}

#[gpui::test]
fn the_thread_header_is_a_52px_bar_of_touch_targets(cx: &mut TestAppContext) {
    let key = init_shell_with_thread(cx);
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    cx.simulate_window_resize(cx.window_handle(), size(px(390.), px(660.)));
    cx.run_until_parked();
    shell.update_in(cx, |shell, window, cx| {
        shell.open_thread(key, window, cx);
    });
    cx.run_until_parked();

    let header = cx
        .debug_bounds("mobile-thread-header")
        .expect("the thread header is shown");
    let bar_end = header.origin.y + px(52.);
    // The bar is 52 px high (the safe-area inset is zero in tests).
    let back = cx
        .debug_bounds("mobile-back-button")
        .expect("the Back button is shown");
    assert!(back.origin.y >= header.origin.y && back.bottom() <= bar_end);
    assert!(back.size.width >= px(44.) && back.size.height >= px(44.));
    let menu = cx
        .debug_bounds("mobile-thread-menu")
        .expect("the ⋯ is shown");
    assert!(menu.size.width >= px(44.) && menu.size.height >= px(44.));
    assert!(
        cx.debug_bounds("mobile-diff-toggle").is_none(),
        "the ± is gone"
    );

    // The ⋯ opens the Thread sheet with its labelled rows.
    cx.simulate_click(menu.center(), Modifiers::none());
    cx.run_until_parked();
    assert!(
        cx.debug_bounds("phone-sheet").is_some(),
        "the sheet is shown"
    );
    let title = cx
        .debug_bounds("phone-sheet-title")
        .expect("the sheet has its title");
    assert!(title.size.width > px(0.));
    let review = cx
        .debug_bounds("thread-menu-review-changes")
        .expect("Review Changes is a row");
    assert!(review.size.height >= px(44.));

    // Tapping Back shows the home screen again.
    let scrim = cx
        .debug_bounds("phone-sheet-scrim")
        .expect("the scrim is shown");
    cx.simulate_click(
        scrim.origin + gpui::point(px(5.), px(5.)),
        Modifiers::none(),
    );
    cx.run_until_parked();
    let back = cx
        .debug_bounds("mobile-back-button")
        .expect("the Back button is shown");
    cx.simulate_click(back.center(), Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("mobile-home").is_some());
    assert!(cx.debug_bounds("mobile-thread-header").is_none());
}

#[gpui::test]
fn the_attention_banner_waits_under_the_header(cx: &mut TestAppContext) {
    let key = init_shell(cx, true);
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    cx.simulate_window_resize(cx.window_handle(), size(px(390.), px(660.)));
    cx.run_until_parked();
    // The list has the thread at its top already.
    assert!(cx.debug_bounds("mobile-attention-banner").is_none());
    shell.update_in(cx, |shell, window, cx| {
        shell.open_thread(key, window, cx);
    });
    cx.run_until_parked();

    let banner = cx
        .debug_bounds("mobile-attention-banner")
        .expect("another thread's approval waits under the header");
    assert_eq!(banner.size.height, px(44.));
    let header = cx
        .debug_bounds("mobile-thread-header")
        .expect("the thread header is shown");
    assert!(banner.origin.y >= header.origin.y);

    // Tapping the banner opens the waiting thread.
    cx.simulate_click(banner.center(), Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("mobile-thread-header").is_some());
    assert!(cx.debug_bounds("mobile-attention-banner").is_none());
}

/// The banner of one that waits leads to the next, so going on through them reaches each.
#[gpui::test]
fn the_attention_banner_goes_through_all_that_wait(cx: &mut TestAppContext) {
    let key = init_shell(cx, true);
    cx.update(|cx| {
        let store = Machines::local(cx).read(cx).projects().clone();
        store.update(cx, |store, cx| {
            let mut snapshot = store.snapshot();
            for id in [12, 13] {
                snapshot.threads.push(
                    serde_json::from_value(serde_json::json!({
                        "id": id, "project_id": 1, "title": "One more"
                    }))
                    .expect("test thread"),
                );
                snapshot.blocked_threads.push(ThreadId(id));
            }
            store.set_snapshot(snapshot, cx);
        });
    });
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    cx.simulate_window_resize(cx.window_handle(), size(px(390.), px(660.)));
    cx.run_until_parked();
    shell.update_in(cx, |shell, window, cx| shell.open_thread(key, window, cx));
    cx.run_until_parked();
    let mut opened = Vec::new();
    for _ in 0..4 {
        let banner = cx
            .debug_bounds("mobile-attention-banner")
            .expect("others wait");
        cx.simulate_click(banner.center(), Modifiers::none());
        cx.run_until_parked();
        opened.extend(shell.read_with(cx, |shell, _| shell.active_thread.map(|key| key.thread.0)));
    }
    assert_eq!(opened[0], opened[3], "round again: {opened:?}");
    opened.truncate(3);
    opened.sort_unstable();
    assert_eq!(opened, [11, 12, 13]);
}

/// A terminal is headed by the CLI running in it, or as a terminal, never as an agent.
#[gpui::test]
fn a_terminals_header_names_what_runs_in_it(cx: &mut TestAppContext) {
    init_shell_with_thread(cx);
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    let subline = |agents: Vec<(ThreadId, String)>, cx: &mut gpui::VisualTestContext| {
        cx.update(|_, cx| {
            let store = Machines::local(cx).read(cx).projects().clone();
            store.update(cx, |store, cx| {
                let mut snapshot = store.snapshot();
                snapshot.threads = vec![
                    serde_json::from_value(serde_json::json!({
                        "id": 12,
                        "project_id": 1,
                        "title": "demo shell",
                        "terminal": {},
                    }))
                    .expect("a terminal thread"),
                ];
                snapshot.terminal_agents = agents;
                store.set_snapshot(snapshot, cx);
            });
        });
        shell.read_with(cx, |shell, cx| {
            let key = ThreadKey {
                machine: MachineId::Local,
                thread: ThreadId(12),
            };
            let thread = shell.thread(key, cx).expect("the terminal");
            shell.thread_subline(key.machine, &thread, cx).to_string()
        })
    };
    assert_eq!(subline(Vec::new(), cx), "Terminal · demo");
    assert_eq!(
        subline(vec![(ThreadId(12), "Claude Code".into())], cx),
        "Claude Code · demo"
    );
}
