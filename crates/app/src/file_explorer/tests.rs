use agentz_protocol::{FileEntry, FileListing, FileStatus, GitFileStatus, Request, Response};
use collections::HashSet;
use gpui::{Entity, TestAppContext, VisualTestContext};
use projects::ThreadId;

use super::tree::FileTree;
use super::*;
use crate::machines::MachineId;

fn entries(paths: &[&str]) -> Vec<FileEntry> {
    paths
        .iter()
        .map(|path| FileEntry {
            path: path.trim_end_matches('/').to_string(),
            is_dir: path.ends_with('/'),
        })
        .collect()
}

fn paths(rows: &[Row]) -> Vec<&str> {
    rows.iter().map(|row| row.path.as_str()).collect()
}

/// Folders before files, by name, those with a dot last, and a folder only its files name still
/// shows.
#[test]
fn the_tree_lists_folders_first_and_opens_them_in_place() {
    let tree = FileTree::new(&entries(&[
        "README.md",
        ".github/ci.yml",
        "src/",
        "src/pay.ts",
        "src/lib/total.ts",
        "src/.cache/",
        ".gitignore",
        "assets/",
    ]));
    assert_eq!(
        paths(&tree.visible_rows(&HashSet::default())),
        ["assets", "src", ".github", ".gitignore", "README.md"]
    );
    let expanded: HashSet<String> = ["src".to_string(), "src/lib".to_string()]
        .into_iter()
        .collect();
    let rows = tree.visible_rows(&expanded);
    assert_eq!(
        paths(&rows),
        [
            "assets",
            "src",
            "src/lib",
            "src/lib/total.ts",
            "src/.cache",
            "src/pay.ts",
            ".github",
            ".gitignore",
            "README.md"
        ]
    );
    let depths: Vec<usize> = rows.iter().map(|row| row.depth).collect();
    assert_eq!(depths, [0, 0, 1, 2, 1, 1, 0, 0, 0]);
    assert!(rows[1].is_expanded && !rows[0].is_expanded);
}

/// A name's match before a path's, the matched letters split between name and folder.
#[test]
fn a_search_ranks_names_before_paths() {
    let tree = FileTree::new(&entries(&[
        "src/pay.ts",
        "payments/notes.md",
        "docs/plan.md",
    ]));
    let rows = tree.search("pay");
    assert_eq!(paths(&rows), ["src/pay.ts", "payments/notes.md"]);
    assert_eq!(rows[0].name_matches, [0, 1, 2]);
    assert!(rows[0].folder_matches.is_empty());
    assert!(rows[1].name_matches.is_empty());
    assert_eq!(rows[1].folder_matches, [0, 1, 2]);
    assert_eq!(paths(&tree.search("dplan")), ["docs/plan.md"]);
    assert_eq!(tree.search("dplan")[0].folder_matches, [0]);
}

/// The client's server lists `listed` in /tmp/demo from now on.
fn list_files(client: &mut ServerClient, listed: &'static [&'static str]) {
    client.answer_for_test(move |request| match request {
        Request::ListFiles(_) => Some(Response::Files(FileListing {
            root: "/tmp/demo".into(),
            entries: entries(listed),
        })),
        Request::FileStatuses(_) => Some(Response::FileStatuses(vec![
            FileStatus {
                path: "src/pay.ts".into(),
                status: GitFileStatus::Modified,
            },
            FileStatus {
                path: "README.md".into(),
                status: GitFileStatus::Untracked,
            },
        ])),
        _ => None,
    });
}

/// The explorer's thread finishes a turn at `seconds`, which left `listed` in its folder.
fn finish_turn(
    explorer: &Entity<FileExplorer>,
    seconds: u64,
    listed: &'static [&'static str],
    cx: &mut VisualTestContext,
) {
    let client = explorer.read_with(cx, |explorer, _| explorer.client.clone());
    client.update(cx, |client, cx| {
        list_files(client, listed);
        let mut thread: projects::Thread = serde_json::from_value(serde_json::json!({
            "id": 1,
            "project_id": 1,
            "title": "Thread",
            "agent_id": "mock",
        }))
        .expect("a thread");
        // One without its project isn't kept.
        let project = serde_json::from_value(serde_json::json!({"id": 1, "path": "/tmp/demo"}))
            .expect("a project");
        thread.completed_at =
            Some(SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(seconds));
        client.projects().clone().update(cx, |store, cx| {
            store.set_snapshot(
                projects::ProjectsSnapshot {
                    projects: vec![project],
                    threads: vec![thread],
                    ..Default::default()
                },
                cx,
            )
        });
    });
    cx.run_until_parked();
}

fn open_explorer(cx: &mut TestAppContext) -> (Entity<FileExplorer>, &mut VisualTestContext) {
    let client = cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        client.update(cx, |client, cx| {
            client.set_online_for_test(cx);
            list_files(client, &["src/", "src/pay.ts", "src/total.ts", "README.md"]);
        });
        crate::machines::init_for_test(vec![client.clone()], cx);
        client
    });
    let (explorer, cx) =
        cx.add_window_view(|_, cx| FileExplorer::new(client, FilesOf::Thread(ThreadId(1)), cx));
    let focus = explorer.read_with(cx, |explorer, cx| explorer.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    cx.run_until_parked();
    (explorer, cx)
}

/// The rows show as git sees them, a folder taking what changed inside; a click opens a
/// folder in place, and a file opens by its whole path.
#[gpui::test]
fn rows_take_gits_colors_and_open_on_click(cx: &mut TestAppContext) {
    let (explorer, cx) = open_explorer(cx);
    let colors = explorer.read_with(cx, |explorer, _| {
        explorer
            .rows()
            .iter()
            .map(|row| (row.path.clone(), explorer.status_color(row)))
            .collect::<Vec<_>>()
    });
    assert_eq!(
        colors,
        [
            ("src".to_string(), Some(Color::Modified)),
            ("README.md".to_string(), Some(Color::Created)),
        ]
    );
    let opened = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    cx.update(|_, cx| {
        let opened = opened.clone();
        cx.subscribe(&explorer, move |_, event: &FileExplorerEvent, _| {
            if let FileExplorerEvent::Open { path, .. } = event {
                opened.borrow_mut().push(path.clone());
            }
        })
        .detach();
    });
    let click = |selector: &'static str, cx: &mut VisualTestContext| {
        let bounds = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is shown"));
        cx.simulate_click(bounds.center(), gpui::Modifiers::none());
        cx.run_until_parked();
    };
    click("file-row-src", cx);
    let shown = explorer.read_with(cx, |explorer, _| {
        explorer
            .rows()
            .iter()
            .map(|row| row.path.clone())
            .collect::<Vec<_>>()
    });
    assert_eq!(shown, ["src", "src/pay.ts", "src/total.ts", "README.md"]);
    click("file-row-src/pay.ts", cx);
    assert_eq!(
        *opened.borrow(),
        [std::path::PathBuf::from("/tmp/demo/src/pay.ts")]
    );
}

/// Typing lists the matching files flat; Enter opens the best, and Escape clears, then goes
/// back.
#[gpui::test]
fn typing_finds_files_and_escape_goes_back(cx: &mut TestAppContext) {
    let (explorer, cx) = open_explorer(cx);
    let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    cx.update(|_, cx| {
        let events = events.clone();
        cx.subscribe(&explorer, move |_, event: &FileExplorerEvent, _| {
            events.borrow_mut().push(match event {
                FileExplorerEvent::Open { path, .. } => path.display().to_string(),
                FileExplorerEvent::Back => "back".to_string(),
            });
        })
        .detach();
    });
    cx.simulate_input("tot");
    cx.run_until_parked();
    let shown = explorer.read_with(cx, |explorer, _| {
        explorer
            .rows()
            .iter()
            .map(|row| row.path.clone())
            .collect::<Vec<_>>()
    });
    assert_eq!(shown, ["src/total.ts"]);
    assert!(cx.debug_bounds("file-row-src/total.ts").is_some());
    cx.simulate_keystrokes("enter");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    let shown = explorer.read_with(cx, |explorer, _| explorer.rows().len());
    assert_eq!(shown, 2, "the tree comes back");
    cx.simulate_keystrokes("escape");
    assert_eq!(*events.borrow(), ["/tmp/demo/src/total.ts", "back"]);
}

/// The line is between the top folder's last folder, with what's open in it, and its first
/// file, and takes no row's place: the last file is still drawn, and each row opens its own.
#[gpui::test]
fn a_line_sets_the_folders_apart_from_the_files(cx: &mut TestAppContext) {
    let (explorer, cx) = open_explorer(cx);
    explorer.update(cx, |explorer, cx| explorer.activate(0, cx));
    cx.run_until_parked();
    let mut top = |selector: &'static str| {
        let bounds = cx.debug_bounds(selector);
        bounds.unwrap_or_else(|| panic!("no {selector}")).top()
    };
    let drawn = [
        top("file-row-src"),
        top("file-row-src/pay.ts"),
        top("file-row-src/total.ts"),
        top("file-explorer-line"),
        top("file-row-README.md"),
    ];
    assert!(drawn.is_sorted(), "out of order: {drawn:?}");
    let opened = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    cx.update(|_, cx| {
        let opened = opened.clone();
        cx.subscribe(&explorer, move |_, event: &FileExplorerEvent, _| {
            if let FileExplorerEvent::Open { path, .. } = event {
                opened.borrow_mut().push(path.clone());
            }
        })
        .detach();
    });
    let last = cx.debug_bounds("file-row-README.md");
    let last = last.expect("the last file is drawn").center();
    cx.simulate_click(last, gpui::Modifiers::none());
    assert_eq!(*opened.borrow(), [PathBuf::from("/tmp/demo/README.md")]);
    // A search's results are all files.
    cx.simulate_input("pay");
    cx.run_until_parked();
    assert!(cx.debug_bounds("file-row-src/pay.ts").is_some());
    assert!(cx.debug_bounds("file-explorer-line").is_none());
}

/// What a turn left in the folder shows as it ends, with the selection still on its file. A
/// hidden explorer waits until it's opened.
#[gpui::test]
fn a_finished_turn_lists_the_files_again(cx: &mut TestAppContext) {
    let (explorer, cx) = open_explorer(cx);
    explorer.update(cx, |explorer, cx| explorer.move_selection(-1, cx));
    let shown = |cx: &mut VisualTestContext| {
        explorer.read_with(cx, |explorer, _| {
            let selected = explorer.selected.expect("a row is selected");
            assert_eq!(explorer.rows()[selected].path, "README.md");
            explorer
                .rows()
                .iter()
                .map(|row| row.path.clone())
                .collect::<Vec<_>>()
        })
    };
    assert_eq!(shown(cx), ["src", "README.md"]);

    finish_turn(&explorer, 1, &["api/", "src/", "README.md"], cx);
    assert_eq!(shown(cx), ["api", "src", "README.md"]);

    explorer.update(cx, |explorer, cx| explorer.set_shown(false, cx));
    finish_turn(&explorer, 2, &["src/", "README.md"], cx);
    assert_eq!(shown(cx), ["api", "src", "README.md"]);
    explorer.update(cx, |explorer, cx| explorer.set_shown(true, cx));
    cx.run_until_parked();
    assert_eq!(shown(cx), ["src", "README.md"]);
}

/// A file opened from the conversation that the agent has just written is found in the tree,
/// and a listing that failed while the machine was away comes with it.
#[gpui::test]
fn a_new_file_and_a_machine_back_list_the_files_again(cx: &mut TestAppContext) {
    use crate::server_client::MachineStatus;

    let (explorer, cx) = open_explorer(cx);
    let client = explorer.read_with(cx, |explorer, _| explorer.client.clone());
    client.update(cx, |client, _| {
        list_files(client, &["src/", "src/new.ts", "README.md"])
    });
    explorer.update(cx, |explorer, cx| {
        explorer.reveal(Path::new("/tmp/demo/src/new.ts"), cx)
    });
    cx.run_until_parked();
    explorer.read_with(cx, |explorer, _| {
        assert_eq!(paths(explorer.rows()), ["src", "src/new.ts", "README.md"]);
        assert_eq!(explorer.open_file_row(), Some(1));
    });

    client.update(cx, |client, cx| {
        client.answer_for_test(|_| None);
        client.set_status_for_test(MachineStatus::Reconnecting("away".into()), cx);
    });
    explorer.update(cx, |explorer, cx| explorer.reload(cx));
    cx.run_until_parked();
    assert!(explorer.read_with(cx, |explorer, _| explorer.error.is_some()));
    client.update(cx, |client, cx| {
        list_files(client, &["README.md"]);
        client.set_online_for_test(cx);
    });
    cx.run_until_parked();
    explorer.read_with(cx, |explorer, _| {
        assert!(explorer.error.is_none());
        assert_eq!(paths(explorer.rows()), ["README.md"]);
    });
}

/// A path as a compiler prints it opens at its line.
#[gpui::test]
fn a_typed_line_opens_the_file_there(cx: &mut TestAppContext) {
    let (explorer, cx) = open_explorer(cx);
    let opened = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    cx.update(|_, cx| {
        let opened = opened.clone();
        cx.subscribe(&explorer, move |_, event: &FileExplorerEvent, _| {
            if let FileExplorerEvent::Open { path, line } = event {
                opened.borrow_mut().push((path.clone(), *line));
            }
        })
        .detach();
    });
    cx.simulate_input("./src/total.ts:42:7");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(
        *opened.borrow(),
        [(PathBuf::from("/tmp/demo/src/total.ts"), Some(42))]
    );
}
