//! Tests of the diff panel: its rows, and opening a file in the editor.

use agentz_protocol::diff::RestoreAvailability;

use super::*;
use crate::quick_loading::LOADING_SHOWS_AFTER;

#[test]
fn rows_number_lines_and_skip_collapsed_files() {
    let patch = "\
diff --git a/a.txt b/a.txt
--- a/a.txt
+++ b/a.txt
@@ -10,3 +10,3 @@
 keep
-old
+new
 keep
diff --git a/b.txt b/b.txt
--- a/b.txt
+++ b/b.txt
@@ -1 +1 @@
-x
+y
";
    let diff = ThreadDiff {
        status: DiffStatus::Ready,
        turns: 1,
        files: agentz_protocol::diff::parse_patch(patch),
        truncated: false,
        restore: RestoreAvailability::Available,
        finished_turns: Vec::new(),
        base_ref: None,
        added: 0,
        removed: 0,
        undo_revert: false,
    };
    let collapsed = HashSet::from_iter(["b.txt".to_string()]);
    let numbers: Vec<(Option<u32>, Option<u32>)> = build_rows(&diff, &collapsed)
        .into_iter()
        .filter_map(|row| match row {
            Row::Line { old, new, .. } => Some((old, new)),
            _ => None,
        })
        .collect();
    assert_eq!(
        numbers,
        vec![
            (Some(10), Some(10)),
            (Some(11), None),
            (None, Some(11)),
            (Some(12), Some(12)),
        ]
    );
    assert_eq!(build_rows(&diff, &collapsed).last(), Some(&Row::File(1)));
}

/// Each file's header has the editor Open in Editor would use beside Viewed
/// (`design/open-in-editor`, topic 4B): it opens the file at its first change without
/// collapsing it, and a deleted file has none.
#[gpui::test]
fn a_file_opens_in_the_editor_at_its_first_change(cx: &mut gpui::TestAppContext) {
    use std::cell::RefCell;

    let patch = "\
diff --git a/src/a.rs b/src/a.rs
--- a/src/a.rs
+++ b/src/a.rs
@@ -10,4 +10,4 @@
 keep
 keep
-old
+new
 keep
diff --git a/gone.txt b/gone.txt
deleted file mode 100644
--- a/gone.txt
+++ /dev/null
@@ -1 +0,0 @@
-bye
";
    let diff = ThreadDiff {
        status: DiffStatus::Ready,
        turns: 1,
        files: agentz_protocol::diff::parse_patch(patch),
        truncated: false,
        restore: RestoreAvailability::Available,
        finished_turns: Vec::new(),
        base_ref: None,
        added: 0,
        removed: 0,
        undo_revert: false,
    };
    let snapshot = projects::ProjectsSnapshot {
        projects: vec![projects::Project {
            share_project_skills: false,
            kept_off_skills: Vec::new(),
            id: projects::ProjectId(1),
            path: "/tmp/demo".into(),
            custom_name: None,
            icon: None,
            workspaces: Vec::new(),
            repository: None,
        }],
        threads: vec![
            serde_json::from_value(serde_json::json!({
                "id": 2,
                "project_id": 1,
                "title": "Fix it",
                "agent_id": "mock",
                "session_id": "session",
            }))
            .expect("a thread"),
        ],
        ..Default::default()
    };
    let client = cx.update(|cx| {
        crate::init_for_test(cx);
        let client =
            ServerClient::new_for_test(crate::machines::MachineId::Local, "This Mac".into(), cx);
        client.update(cx, |client, cx| {
            client.set_online_for_test(cx);
            client.set_editors_for_test(&["zed"], cx);
        });
        let projects = client.read(cx).projects().clone();
        projects.update(cx, |store, cx| store.set_snapshot(snapshot, cx));
        crate::machines::init_for_test(vec![client.clone()], cx);
        client
    });
    let requests: Rc<RefCell<Vec<Request>>> = Rc::default();
    client.update(cx, |client, _| {
        let requests = requests.clone();
        client.answer_for_test(move |request| match request {
            Request::ThreadDiff { .. } => Some(Response::ThreadDiff(diff.clone())),
            Request::OpenInEditor { .. } => {
                requests.borrow_mut().push(request.clone());
                Some(Response::Ok)
            }
            _ => None,
        });
    });
    let (panel, cx) = cx.add_window_view(|_, cx| DiffPanel::new(client.clone(), ThreadId(2), cx));
    cx.run_until_parked();

    assert!(cx.debug_bounds("diff-file-open-0").is_some());
    assert!(cx.debug_bounds("diff-file-open-1").is_none());
    let button = cx.debug_bounds("diff-file-open-0").expect("the button");
    cx.simulate_click(button.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(
        *requests.borrow(),
        [Request::OpenInEditor {
            editor: "zed".into(),
            path: "/tmp/demo/src/a.rs".into(),
            line: Some(12),
        }]
    );
    assert!(panel.read_with(cx, |panel, _| panel.collapsed.is_empty()));
}

struct DiffPanelHarness {
    panel: Entity<DiffPanel>,
}

impl Render for DiffPanelHarness {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .key_context(crate::shell::KEY_CONTEXT)
            .size_full()
            .child(self.panel.clone())
    }
}

fn ready_diff(patch: &str, undo_revert: bool) -> ThreadDiff {
    ThreadDiff {
        status: DiffStatus::Ready,
        turns: 1,
        files: agentz_protocol::diff::parse_patch(patch),
        truncated: false,
        restore: RestoreAvailability::Available,
        finished_turns: Vec::new(),
        base_ref: None,
        added: 0,
        removed: 0,
        undo_revert,
    }
}

fn test_client(cx: &mut gpui::TestAppContext) -> Entity<ServerClient> {
    cx.update(|cx| {
        crate::init_for_test(cx);
        let client =
            ServerClient::new_for_test(crate::machines::MachineId::Local, "This Mac".into(), cx);
        client.update(cx, |client, cx| client.set_online_for_test(cx));
        crate::machines::init_for_test(vec![client.clone()], cx);
        client
    })
}

fn patch_for(paths: &[&str]) -> String {
    paths
        .iter()
        .map(|path| {
            format!(
                "diff --git a/{path} b/{path}\n--- a/{path}\n+++ b/{path}\n@@ -1 +1 @@\n-old\n+new\n"
            )
        })
        .collect()
}

/// Line numbers past 9,999 stay on their one line, at any text size.
#[gpui::test]
fn long_line_numbers_do_not_wrap(cx: &mut gpui::TestAppContext) {
    let patch = "diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n\
        @@ -7 +7 @@\n-old\n+new\n@@ -10997 +10997 @@\n line\n";
    let diff = ready_diff(patch, false);
    let client = test_client(cx);
    client.update(cx, |client, _| {
        client.answer_for_test(move |request| match request {
            Request::ThreadDiff { .. } => Some(Response::ThreadDiff(diff.clone())),
            _ => None,
        });
    });
    let (panel, cx) = cx.add_window_view(|_, cx| DiffPanel::new(client.clone(), ThreadId(2), cx));
    for rem_size in [16., 25.] {
        cx.update(|window, _| window.set_rem_size(px(rem_size)));
        panel.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
        let short = cx.debug_bounds("diff-number-0-0").expect("a short number");
        let long = cx.debug_bounds("diff-number-0-1").expect("a long number");
        assert_eq!(long.size.height, short.size.height);
        // Five digits of the 12-pixel monospace text, each at least 0.6 of its size.
        assert!(long.size.width >= px(5. * 0.6 * 12. * rem_size / 16.));
    }
}

/// A later file's header keeps off the file above it, and its own lines off its foot.
#[gpui::test]
fn every_files_lines_start_as_far_under_its_header(cx: &mut gpui::TestAppContext) {
    let diff = ready_diff(&patch_for(&["a.txt", "b.txt"]), false);
    let client = test_client(cx);
    client.update(cx, |client, _| {
        client.answer_for_test(move |request| match request {
            Request::ThreadDiff { .. } => Some(Response::ThreadDiff(diff.clone())),
            _ => None,
        });
    });
    let (_, cx) = cx.add_window_view(|_, cx| DiffPanel::new(client.clone(), ThreadId(2), cx));
    cx.run_until_parked();
    let mut under = |header, line| {
        let header = cx.debug_bounds(header).expect("the header's button");
        cx.debug_bounds(line).expect("a line").top() - header.bottom()
    };
    let first = under("diff-file-view-0", "diff-number-0-0");
    assert_eq!(under("diff-file-view-1", "diff-number-1-0"), first);
}

/// A load fails while the machine is away, so Changes loads again once it's back.
#[gpui::test]
fn changes_load_again_once_the_machine_is_back(cx: &mut gpui::TestAppContext) {
    let client = test_client(cx);
    let (_panel, cx) = cx.add_window_view(|_, cx| DiffPanel::new(client.clone(), ThreadId(2), cx));
    cx.run_until_parked();
    let loads = |cx: &mut gpui::VisualTestContext| {
        client.read_with(cx, |client, _| {
            let sent = client.sent_for_test();
            sent.iter()
                .filter(|request| matches!(request, Request::ThreadDiff { .. }))
                .count()
        })
    };
    let before = loads(cx);
    client.update(cx, |client, cx| {
        client.set_status_for_test(crate::server_client::MachineStatus::Connecting, cx)
    });
    cx.run_until_parked();
    assert_eq!(loads(cx), before);
    client.update(cx, |client, cx| client.set_online_for_test(cx));
    cx.run_until_parked();
    assert_eq!(loads(cx), before + 1);
}

/// Until the first answer, the panel is shaped as files: four pulsing header placeholders
/// rather than a centred Loading label, which don't blink before changes that come at once.
#[gpui::test]
fn the_first_load_shows_file_header_skeletons(cx: &mut gpui::TestAppContext) {
    let client = test_client(cx);
    client.update(cx, |client, _| client.hold_unanswered_for_test());
    let (_, cx) = cx.add_window_view(|_, cx| DiffPanel::new(client.clone(), ThreadId(2), cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("diff-loading-header-0").is_none());

    cx.executor().advance_clock(LOADING_SHOWS_AFTER);
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    for selector in [
        "diff-loading-header-0",
        "diff-loading-header-1",
        "diff-loading-header-2",
        "diff-loading-header-3",
    ] {
        assert!(cx.debug_bounds(selector).is_some(), "{selector}");
    }
}

/// Refresh's ↻ turns until what it asked for is in, and holds still through the reload every
/// few seconds of a scope that shows the folder as it is.
#[gpui::test]
fn refresh_turns_only_for_what_it_asked(cx: &mut gpui::TestAppContext) {
    let answers = Rc::new(std::cell::Cell::new(true));
    let client = test_client(cx);
    client.update(cx, |client, _| {
        let diff = ready_diff(&patch_for(&["a.txt"]), false);
        let answers = answers.clone();
        client.answer_for_test(move |request| match request {
            Request::ThreadDiff { .. } if answers.get() => Some(Response::ThreadDiff(diff.clone())),
            _ => None,
        });
        client.hold_unanswered_for_test();
    });
    let (panel, cx) = cx.add_window_view(|_, cx| DiffPanel::new(client.clone(), ThreadId(2), cx));
    panel.update(cx, |panel, cx| panel.set_scope(DiffScope::WorkingTree, cx));
    cx.run_until_parked();
    assert!(!panel.read_with(cx, |panel, _| panel.loading));

    answers.set(false);
    cx.executor().advance_clock(LIVE_REFRESH_INTERVAL);
    cx.run_until_parked();
    let loads = |panel: &DiffPanel, _: &App| (panel.loading, panel.refreshing);
    assert_eq!(panel.read_with(cx, loads), (true, false));

    let refresh = cx.debug_bounds("diff-refresh").expect("Refresh");
    cx.simulate_click(refresh.center(), gpui::Modifiers::none());
    assert_eq!(panel.read_with(cx, loads), (true, true));

    answers.set(true);
    panel.update(cx, |panel, cx| panel.reload(cx));
    cx.run_until_parked();
    assert_eq!(panel.read_with(cx, loads), (false, false));
}

/// Another scope's changes mostly come at once too, so "Loading…" waits as well.
#[gpui::test]
fn a_quick_change_of_scope_doesnt_blink_loading(cx: &mut gpui::TestAppContext) {
    let diff = ready_diff(&patch_for(&["a.txt"]), false);
    let client = test_client(cx);
    client.update(cx, |client, _| {
        client.answer_for_test(move |request| match request {
            Request::ThreadDiff {
                scope: DiffScope::LatestTurn,
                ..
            } => Some(Response::ThreadDiff(diff.clone())),
            _ => None,
        });
        client.hold_unanswered_for_test();
    });
    let (panel, cx) = cx.add_window_view(|_, cx| DiffPanel::new(client.clone(), ThreadId(2), cx));
    cx.run_until_parked();
    panel.update(cx, |panel, cx| panel.set_scope(DiffScope::All, cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("diff-loading").is_none());

    cx.executor().advance_clock(LOADING_SHOWS_AFTER);
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    assert!(cx.debug_bounds("diff-loading").is_some());
}

/// The review keys mark the file at the top viewed, move through files without marking them,
/// and move back; the current file is the highlighted one.
#[gpui::test]
fn review_keys_mark_viewed_and_move_between_files(cx: &mut gpui::TestAppContext) {
    let diff = ready_diff(&patch_for(&["a.txt", "b.txt", "c.txt"]), false);
    let client = test_client(cx);
    client.update(cx, |client, _| {
        client.answer_for_test(move |request| match request {
            Request::ThreadDiff { .. } => Some(Response::ThreadDiff(diff.clone())),
            _ => None,
        });
    });
    let (panel, cx) = cx.add_window_view(|_, cx| DiffPanel::new(client.clone(), ThreadId(2), cx));
    cx.run_until_parked();
    panel.update_in(cx, |panel, window, cx| {
        window.focus(&panel.focus_handle(cx), cx)
    });

    cx.simulate_keystrokes("alt-down");
    cx.run_until_parked();
    panel.read_with(cx, |panel, _| {
        assert!(panel.viewed.contains_key("a.txt"));
        assert!(panel.collapsed.contains("a.txt"));
        assert_eq!(panel.current_file.as_deref(), Some("b.txt"));
    });
    assert!(cx.debug_bounds("diff-file-current-1").is_some());

    cx.simulate_keystrokes("shift-alt-down");
    cx.run_until_parked();
    panel.read_with(cx, |panel, _| {
        assert!(!panel.viewed.contains_key("b.txt"));
        assert_eq!(panel.current_file.as_deref(), Some("c.txt"));
    });

    cx.simulate_keystrokes("alt-up");
    cx.run_until_parked();
    panel.read_with(cx, |panel, _| {
        assert_eq!(panel.current_file.as_deref(), Some("b.txt"));
    });

    cx.simulate_keystrokes("alt-down");
    cx.run_until_parked();
    panel.read_with(cx, |panel, _| {
        assert!(panel.viewed.contains_key("b.txt"));
        assert_eq!(panel.current_file.as_deref(), Some("c.txt"));
    });
    assert!(cx.debug_bounds("diff-file-current-2").is_some());
}

/// Revert sends its request at once, the toast offers Undo, and once the toast times out the
/// header's Undo Revert and its key still work while the server keeps the checkpoint.
#[gpui::test]
fn revert_is_immediate_and_undo_outlives_the_toast(cx: &mut gpui::TestAppContext) {
    let before = ready_diff(&patch_for(&["a.txt"]), false);
    let reverted = ready_diff("", true);
    let undone = ready_diff(&patch_for(&["a.txt"]), false);
    let client = test_client(cx);
    let requests: Rc<std::cell::RefCell<Vec<Request>>> = Rc::default();
    client.update(cx, |client, _| {
        let before = before.clone();
        let reverted = reverted.clone();
        let undone = undone.clone();
        let requests = requests.clone();
        client.answer_for_test(move |request| {
            if matches!(
                request,
                Request::RestoreCheckpoint { .. } | Request::UndoRevert { .. }
            ) {
                requests.borrow_mut().push(request.clone());
            }
            match request {
                Request::ThreadDiff { .. } => Some(Response::ThreadDiff(before.clone())),
                Request::RestoreCheckpoint { .. } => Some(Response::ThreadDiff(reverted.clone())),
                Request::UndoRevert { .. } => Some(Response::ThreadDiff(undone.clone())),
                _ => None,
            }
        });
    });
    let panel = cx.update(|cx| cx.new(|cx| DiffPanel::new(client.clone(), ThreadId(2), cx)));
    let harness_panel = panel.clone();
    let (_, cx) = cx.add_window_view(move |_, _| DiffPanelHarness {
        panel: harness_panel,
    });
    cx.run_until_parked();
    panel.update_in(cx, |panel, window, cx| {
        window.focus(&panel.focus_handle(cx), cx)
    });

    let revert = cx.debug_bounds("diff-restore").expect("the revert button");
    cx.simulate_click(revert.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(
        requests
            .borrow()
            .iter()
            .any(|request| matches!(request, Request::RestoreCheckpoint { .. })),
        "revert is sent without a prompt"
    );
    assert!(cx.debug_bounds("diff-undo-notice").is_some());
    assert!(cx.debug_bounds("diff-header-undo-revert").is_some());

    let undo = cx
        .debug_bounds("diff-undo-revert")
        .expect("the toast's Undo");
    cx.simulate_click(undo.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(
        requests
            .borrow()
            .iter()
            .any(|request| matches!(request, Request::UndoRevert { .. }))
    );
    assert!(cx.debug_bounds("diff-undo-notice").is_none());
    assert!(cx.debug_bounds("diff-header-undo-revert").is_none());

    let revert = cx
        .debug_bounds("diff-restore")
        .expect("revert is back after undo");
    cx.simulate_click(revert.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("diff-undo-notice").is_some());

    // While the toast shows, Cmd-Z is its Undo even though the panel is what has focus.
    cx.simulate_keystrokes("secondary-z");
    cx.run_until_parked();
    assert_eq!(
        requests
            .borrow()
            .iter()
            .filter(|request| matches!(request, Request::UndoRevert { .. }))
            .count(),
        2
    );
    assert!(cx.debug_bounds("diff-undo-notice").is_none());

    let revert = cx
        .debug_bounds("diff-restore")
        .expect("revert is back after the key undo");
    cx.simulate_click(revert.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    let notice = cx.debug_bounds("diff-undo-notice").expect("the toast");

    // Hovering holds the toast still; leaving it counts down only what was left.
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(4));
    cx.run_until_parked();
    cx.simulate_mouse_move(notice.center(), None, gpui::Modifiers::none());
    cx.run_until_parked();
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(6));
    cx.run_until_parked();
    assert!(
        cx.debug_bounds("diff-undo-notice").is_some(),
        "hovering pauses the toast"
    );
    cx.simulate_mouse_move(
        gpui::point(gpui::px(1.), gpui::px(1.)),
        None,
        gpui::Modifiers::none(),
    );
    cx.run_until_parked();
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(5));
    cx.run_until_parked();
    assert!(
        cx.debug_bounds("diff-undo-notice").is_some(),
        "only the time before the hover has counted"
    );
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(2));
    cx.run_until_parked();
    assert!(cx.debug_bounds("diff-undo-notice").is_none());
    assert!(
        cx.debug_bounds("diff-header-undo-revert").is_some(),
        "the header keeps Undo Revert after the toast is gone"
    );
    assert!(panel.read_with(cx, |panel, _| panel.can_undo_revert()));

    cx.simulate_keystrokes("secondary-z");
    cx.run_until_parked();
    assert_eq!(
        requests
            .borrow()
            .iter()
            .filter(|request| matches!(request, Request::UndoRevert { .. }))
            .count(),
        3,
        "the header's key still undoes after the toast"
    );
    assert!(cx.debug_bounds("diff-header-undo-revert").is_none());
}

/// A thread whose latest turn was reverted by a click, its server answering as `answer` says
/// in place of the revert's and the diff's.
fn reverted_panel(
    answer: impl Fn(&Request) -> Option<Response> + 'static,
    cx: &mut gpui::TestAppContext,
) -> (
    Entity<ServerClient>,
    Entity<DiffPanel>,
    &mut gpui::VisualTestContext,
) {
    let before = ready_diff(&patch_for(&["a.txt"]), false);
    let client = test_client(cx);
    client.update(cx, |client, _| {
        client.answer_for_test(move |request| {
            answer(request).or_else(|| match request {
                Request::ThreadDiff { .. } => Some(Response::ThreadDiff(before.clone())),
                Request::RestoreCheckpoint { .. } => {
                    Some(Response::ThreadDiff(ready_diff("", true)))
                }
                _ => None,
            })
        });
    });
    let panel = cx.update(|cx| cx.new(|cx| DiffPanel::new(client.clone(), ThreadId(2), cx)));
    let harness_panel = panel.clone();
    let (_, cx) = cx.add_window_view(move |_, _| DiffPanelHarness {
        panel: harness_panel,
    });
    cx.run_until_parked();
    panel.update_in(cx, |panel, window, cx| {
        window.focus(&panel.focus_handle(cx), cx);
        panel.restore(window, cx);
    });
    (client, panel, cx)
}

/// Picking another scope while a revert runs doesn't lose its answer, and loads that scope only
/// once it's done: before, the server could answer with what's being reverted.
#[gpui::test]
fn a_scope_picked_during_a_revert_waits_for_it(cx: &mut gpui::TestAppContext) {
    let (client, panel, cx) = reverted_panel(|_| None, cx);
    let loads = |cx: &mut gpui::VisualTestContext| {
        let sent = client.read_with(cx, |client, _| client.sent_for_test());
        sent.into_iter()
            .filter_map(|request| match request {
                Request::ThreadDiff { scope, .. } => Some(scope),
                _ => None,
            })
            .collect::<Vec<DiffScope>>()
    };
    let drawn = std::rc::Rc::new(std::cell::Cell::new(false));
    let _drawn = cx.update(|_, cx| {
        let drawn = drawn.clone();
        cx.observe(&panel, move |_, _| drawn.set(true))
    });
    panel.update(cx, |panel, cx| panel.set_scope(DiffScope::All, cx));
    assert!(drawn.get(), "its header names the scope at once");
    assert_eq!(
        loads(cx),
        [DiffScope::LatestTurn],
        "the revert is on its way"
    );
    cx.run_until_parked();
    assert_eq!(loads(cx), [DiffScope::LatestTurn, DiffScope::All]);
    assert!(cx.debug_bounds("diff-undo-notice").is_some());
}

/// Files changed since a revert are in no checkpoint, so undoing it asks before it discards
/// them, and its key does nothing where the panel doesn't offer it.
#[gpui::test]
fn undoing_a_revert_asks_before_discarding_changes(cx: &mut gpui::TestAppContext) {
    let (client, panel, cx) = reverted_panel(
        |request| match request {
            Request::ThreadDiff { .. } => Some(Response::ThreadDiff(ready_diff("", true))),
            Request::UndoRevert {
                discard_changes, ..
            } => Some(if *discard_changes {
                Response::ThreadDiff(ready_diff(&patch_for(&["a.txt"]), false))
            } else {
                Response::ChangedFiles(vec!["mine.txt".into()])
            }),
            _ => None,
        },
        cx,
    );
    cx.run_until_parked();
    let undos = |cx: &mut gpui::VisualTestContext| {
        client.read_with(cx, |client, _| {
            client
                .sent_for_test()
                .iter()
                .filter_map(|request| match request {
                    Request::UndoRevert {
                        discard_changes, ..
                    } => Some(*discard_changes),
                    _ => None,
                })
                .collect::<Vec<bool>>()
        })
    };
    cx.executor()
        .advance_clock(crate::diff_panel::undo::UNDO_REVERT_DURATION);
    cx.run_until_parked();
    panel.update(cx, |panel, cx| panel.set_scope(DiffScope::WorkingTree, cx));
    cx.run_until_parked();
    cx.simulate_keystrokes("secondary-z");
    cx.run_until_parked();
    assert!(undos(cx).is_empty(), "nothing on screen offers it");

    panel.update(cx, |panel, cx| panel.set_scope(DiffScope::LatestTurn, cx));
    cx.run_until_parked();
    for answer in ["Cancel", "Undo Revert"] {
        cx.simulate_keystrokes("secondary-z");
        cx.run_until_parked();
        assert!(cx.has_pending_prompt());
        cx.simulate_prompt_answer(answer);
        cx.run_until_parked();
    }
    assert_eq!(undos(cx), [false, false, true]);
    assert!(!cx.has_pending_prompt());
    assert!(cx.debug_bounds("diff-header-undo-revert").is_none());
}
