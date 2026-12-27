//! Tests of threads in no project in the sidebar: agents' in the Workspaces shelf, and
//! terminals and drafts among the others.

use gpui::{MouseButton, TestAppContext, VisualTestContext};
use projects::{ProjectId, ProjectsSnapshot, TerminalFolder, Thread, ThreadId};

use super::view_tests::{bounds, new_sidebar, show, show_snapshot, thread};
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

/// A terminal and a typed draft in no project are listed as any others are: a shell among the
/// Shells, one running an agent as a card, and the draft among the drafts.
#[gpui::test]
fn terminals_and_drafts_in_no_project_list_with_the_others(cx: &mut TestAppContext) {
    let (sidebar, store, cx) = new_sidebar(cx);
    sidebar.update(cx, |sidebar, _| sidebar.shells_expanded = true);
    let terminal = |id: u64| {
        let mut thread = workspaces_thread(id, "/tmp/docs");
        thread.terminal = Some(Default::default());
        thread
    };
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
}
