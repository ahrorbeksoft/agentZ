//! Tests of threads in no project in the sidebar and the phone's list: agents' in the
//! Workspaces shelf, and terminals and drafts among the others.

use agentz_protocol::Request;
use gpui::{
    MouseButton, ScrollDelta, ScrollEvent, ScrollSource, TestAppContext, TouchPhase,
    VisualContext as _, VisualTestContext, point, px, size,
};
use projects::{ProjectId, ProjectsSnapshot, TerminalFolder, Thread, ThreadId};

use super::view_tests::{bounds, new_sidebar, organizing_requests, show, show_snapshot, thread};
use crate::app_settings::AppSettingsStore;
use crate::machines::{Machines, Scope};

/// A thread in no project, working in `folder`.
fn workspaces_thread(id: u64, folder: &str) -> Thread {
    let mut thread = thread(id, false, None);
    thread.project_id = ProjectId::WORKSPACES;
    thread.workspace = Some(folder.into());
    thread
}

#[gpui::test]
fn threads_in_no_project_list_in_the_workspaces_shelf(cx: &mut TestAppContext) {
    let (sidebar, store, cx) = new_sidebar(cx);
    let shown = |name: &'static str, cx: &mut VisualTestContext| cx.debug_bounds(name).is_some();
    let threads = || {
        vec![
            thread(1, false, None),
            workspaces_thread(2, "/tmp/demo/src"),
            workspaces_thread(3, "/tmp/docs"),
        ]
    };
    // Not among the cards, and closed at first.
    show(&store, threads(), cx);
    assert!(shown("thread-card-1", cx));
    assert!(!shown("thread-card-2", cx));
    assert!(shown("workspaces-shelf-toggle", cx));
    assert!(!shown("workspaces-row-2", cx));

    let snapshot = ProjectsSnapshot {
        threads: threads(),
        workspaces_expanded: true,
        ..Default::default()
    };
    show_snapshot(&store, snapshot, cx);
    assert!(shown("workspaces-row-2", cx));
    assert!(shown("workspaces-row-3", cx));

    // Search finds them, named as Workspaces threads.
    sidebar.update(cx, |sidebar, cx| {
        sidebar
            .search
            .update(cx, |search, cx| search.set_text("Thread", cx))
    });
    cx.run_until_parked();
    assert!(shown("search-result-1", cx));
    assert!(!shown("search-list-Workspaces-1", cx));
    assert!(shown("search-list-Workspaces-2", cx));
    assert!(shown("search-list-Workspaces-3", cx));
    sidebar.update(cx, |sidebar, cx| {
        sidebar
            .search
            .update(cx, |search, cx| search.set_text("", cx))
    });

    // Under a project, only those whose folder is in it.
    cx.update(|_, cx| {
        let key = Machines::global(cx).read(cx).project_groups(cx)[0]
            .key
            .clone();
        Machines::set_scope(Scope::Group(key), cx);
    });
    cx.run_until_parked();
    assert!(shown("workspaces-row-2", cx));
    assert!(!shown("workspaces-row-3", cx));
}

fn terminal(id: u64) -> Thread {
    let mut thread = workspaces_thread(id, "/tmp/docs");
    thread.terminal = Some(Default::default());
    thread
}

/// A terminal and a typed draft in no project are listed as any others are: a shell among the
/// Shells, one running an agent as a card, and the draft among the drafts.
#[gpui::test]
fn terminals_and_drafts_in_no_project_list_with_the_others(cx: &mut TestAppContext) {
    let (sidebar, store, cx) = new_sidebar(cx);
    sidebar.update(cx, |sidebar, _| sidebar.shells_expanded = true);
    let mut draft = workspaces_thread(4, "/tmp/docs");
    draft.is_draft = true;
    draft.unsent_text = Some("Half typed".into());
    show_snapshot(
        &store,
        ProjectsSnapshot {
            threads: vec![terminal(2), terminal(3), draft],
            workspaces_expanded: true,
            terminal_agents: vec![(ThreadId(3), "Claude Code".to_string())],
            terminal_folders: vec![(
                ThreadId(2),
                TerminalFolder {
                    path: "/tmp/docs".into(),
                    branch: None,
                    is_repository: false,
                    repository: None,
                    display_path: None,
                },
            )],
            ..Default::default()
        },
        cx,
    );
    let shown = |name: &'static str, cx: &mut VisualTestContext| cx.debug_bounds(name).is_some();
    assert!(shown("shell-row-2", cx));
    assert!(shown("thread-card-3", cx));
    assert!(shown("draft-row-4", cx));
    assert!(!shown("workspaces-shelf-toggle", cx));

    // Its menu is any terminal's.
    let row = bounds(cx, "shell-row-2").center();
    cx.simulate_mouse_down(row, MouseButton::Right, Default::default());
    cx.simulate_mouse_up(row, MouseButton::Right, Default::default());
    cx.run_until_parked();
    assert!(shown("MENU_ITEM-Add Project", cx));
    assert!(!shown("MENU_ITEM-Move to Threads", cx));

    // It says so when the machine can't add the folder.
    let add = bounds(cx, "MENU_ITEM-Add Project").center();
    cx.simulate_click(add, Default::default());
    cx.run_until_parked();
    assert!(cx.has_pending_prompt());
}

/// Someone who only had workspaces has no project, and finds the shells kept from them, with
/// chats off too.
#[gpui::test]
fn terminals_are_listed_without_a_project(cx: &mut TestAppContext) {
    let (_, store, cx) = new_sidebar(cx);
    cx.update(|_, cx| {
        AppSettingsStore::global(cx).update(cx, |store, cx| {
            store.update(|settings| settings.chats = false, cx)
        })
    });
    store.update(cx, |store, cx| {
        store.set_snapshot(
            ProjectsSnapshot {
                threads: vec![terminal(2)],
                ..Default::default()
            },
            cx,
        )
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("shells-shelf-toggle").is_some());
}

/// The phone's list has the sidebar's shelves after its cards: nothing else there lists what's
/// in them. A swipe archives none of them, as their menus don't.
#[gpui::test]
fn the_phone_lists_shells_and_workspaces_threads(cx: &mut TestAppContext) {
    let (_, store, cx) = new_sidebar(cx);
    let threads = vec![
        thread(1, false, None),
        terminal(2),
        workspaces_thread(3, "/tmp/docs"),
    ];
    show(&store, threads, cx);
    cx.simulate_window_resize(cx.window_handle(), size(px(390.), px(844.)));
    cx.run_until_parked();
    let tops = [
        "phone-row-local-1",
        "phone-section-shells",
        "phone-row-local-2",
        "phone-section-workspaces",
        "phone-row-local-3",
    ]
    .map(|name| bounds(cx, name).top());
    assert!(tops.is_sorted(), "{tops:?}");

    for row in [
        "phone-row-local-2",
        "phone-row-local-3",
        "phone-row-local-1",
    ] {
        let position = bounds(cx, row).center();
        for (touch_phase, x) in [
            (TouchPhase::Started, -60.),
            (TouchPhase::Moved, -240.),
            (TouchPhase::Ended, 0.),
        ] {
            cx.simulate_event(ScrollEvent {
                position,
                delta: ScrollDelta::Pixels(point(px(x), px(0.))),
                touch_phase,
                source: ScrollSource::Touch,
                modifiers: Default::default(),
            });
            cx.run_until_parked();
        }
    }
    let archived: Vec<_> = organizing_requests(cx)
        .into_iter()
        .filter(|request| matches!(request, Request::ArchiveThread(_)))
        .collect();
    assert_eq!(archived, [Request::ArchiveThread(ThreadId(1))]);
}

/// A new thread not sent yet goes by what was typed in it, everywhere it's listed: every one's
/// title is "New thread".
#[gpui::test]
fn a_draft_is_called_by_its_first_line(cx: &mut TestAppContext) {
    let (_, store, cx) = new_sidebar(cx);
    let title = |thread: &Thread, cx: &mut VisualTestContext| {
        store.read_with(cx, |store, _| {
            crate::sidebar::thread_card::shown_title(store, thread).to_string()
        })
    };
    let typed = thread(1, true, Some("\n  \n**Fix** the cart\nand its tests"));
    assert_eq!(title(&typed, cx), "Fix the cart");
    let mut sent = thread(2, false, Some("And then"));
    sent.title = "Cart total".into();
    assert_eq!(title(&sent, cx), "Cart total");
    let blank = thread(3, true, None);
    assert_eq!(title(&blank, cx), blank.title);
}
