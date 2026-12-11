//! Tests of the diff panel: its rows, and opening a file in the editor.

use agentz_protocol::diff::RestoreAvailability;

use super::*;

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
        let client = ServerClient::new_for_test(
            crate::machines::MachineId::Local,
            "This Mac".into(),
            agentz_protocol::spaces::SpacesSnapshot::default(),
            cx,
        );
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
