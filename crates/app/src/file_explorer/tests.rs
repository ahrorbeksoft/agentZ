use agentz_protocol::spaces::SpacesSnapshot;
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

fn open_explorer(cx: &mut TestAppContext) -> (Entity<FileExplorer>, &mut VisualTestContext) {
    let client = cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(
            MachineId::Local,
            "This Mac".into(),
            SpacesSnapshot::default(),
            cx,
        );
        client.update(cx, |client, cx| {
            client.set_online_for_test(cx);
            client.answer_for_test(|request| match request {
                Request::ListFiles(_) => Some(Response::Files(FileListing {
                    root: "/tmp/demo".into(),
                    entries: entries(&["src/", "src/pay.ts", "src/total.ts", "README.md"]),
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
            })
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
            if let FileExplorerEvent::Open(path) = event {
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
                FileExplorerEvent::Open(path) => path.display().to_string(),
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
            if let FileExplorerEvent::Open(path) = event {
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
