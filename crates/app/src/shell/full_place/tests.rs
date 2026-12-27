//! Tests of Full Screen: each thing takes the thread's place and gives it back, by its key, ‹,
//! Escape and the header, with the thread as it was left; its own list beside it; the fade;
//! small windows; and what Side and Full Screen carry between them.

use agentz_protocol::browser_files::{BrowserFilesRequest, BrowserFilesResponse};
use agentz_protocol::diff::{DiffStatus, RestoreAvailability, ThreadDiff};
use agentz_protocol::{FileEntry, FileListing, Request, Response};
use base64::Engine as _;
use gpui::{Focusable as _, Modifiers, MouseButton, TestAppContext, VisualTestContext, point};
use projects::{ProjectId, ProjectsSnapshot, ThreadId};

use super::*;
use crate::machines::{MachineId, Machines};
use crate::shell::draft_tests::install_mock_agent;
use crate::shell::modal_tests::demo_project;
use crate::shell::panel_tests::{open, open_shell, width};
use crate::thread_terminals::{list_for_test, numbers_from};
use crate::{ToggleDiff, ToggleTerminalDrawer};

const PATCH: &str = "\
diff --git a/src/pay.ts b/src/pay.ts
--- a/src/pay.ts
+++ b/src/pay.ts
@@ -1,2 +1,2 @@
-let a = 1;
+let a = 2;
 let b = 2;
diff --git a/README.md b/README.md
--- a/README.md
+++ b/README.md
@@ -1 +1,2 @@
 # Demo
+More
";

fn key(thread: u64) -> ThreadKey {
    ThreadKey {
        machine: MachineId::Local,
        thread: ThreadId(thread),
    }
}

fn resize(width: f32, cx: &mut VisualTestContext) {
    cx.simulate_resize(gpui::size(px(width), px(900.)));
    cx.run_until_parked();
}

/// Lets a fade finish: frames are drawn 16 ms apart while something asks for them.
fn settle(cx: &mut VisualTestContext) {
    // Past the fade at once, so only a frame or two is left to draw.
    cx.executor().advance_clock(Duration::from_millis(200));
    for _ in 0..30 {
        if cx.update(|window, cx| window.simulate_next_frame(cx)) == 0 {
            break;
        }
        cx.executor().advance_clock(Duration::from_millis(16));
        cx.run_until_parked();
    }
}

fn is_shown(selector: &'static str, cx: &mut VisualTestContext) -> bool {
    cx.debug_bounds(selector).is_some()
}

fn bounds(selector: &'static str, cx: &mut VisualTestContext) -> gpui::Bounds<Pixels> {
    cx.debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is shown"))
}

fn click(selector: &'static str, cx: &mut VisualTestContext) {
    let center = bounds(selector, cx).center();
    cx.simulate_click(center, Modifiers::none());
    cx.run_until_parked();
    settle(cx);
}

fn press(action: impl gpui::Action, cx: &mut VisualTestContext) {
    cx.dispatch_action(action);
    cx.run_until_parked();
    settle(cx);
}

fn escape(cx: &mut VisualTestContext) {
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    settle(cx);
}

fn set_mode(shell: &Entity<Shell>, mode: LayoutMode, cx: &mut VisualTestContext) {
    shell.update_in(cx, |shell, window, cx| shell.set_mode(mode, window, cx));
    cx.run_until_parked();
    settle(cx);
}

fn open_file(shell: &Entity<Shell>, path: &str, cx: &mut VisualTestContext) {
    shell.update_in(cx, |shell, window, cx| {
        shell.open_file_in_panel(
            MachineId::Local,
            std::path::Path::new(path),
            None,
            window,
            cx,
        )
    });
    cx.run_until_parked();
    settle(cx);
}

fn view(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> Entity<crate::agent_view::AgentView> {
    shell
        .read_with(cx, |shell, _| shell.active_agent_view())
        .expect("the thread's view")
}

fn thread_json(id: u64, title: &str, parent: Option<u64>) -> projects::Thread {
    serde_json::from_value(serde_json::json!({
        "id": id,
        "project_id": 1,
        "title": title,
        "agent_id": "mock",
        "session_id": format!("session-{id}"),
        "task": parent.map(|parent| serde_json::json!({
            "parent": parent,
            "prompt": "Look into it",
        })),
    }))
    .expect("a thread")
}

/// The shell in Full Screen at 1,440 px with thread 5 open: its folder has `src/pay.ts` and a
/// README, both changed, 7 is its subthread, and 6 is another thread.
fn open_full_screen(cx: &mut TestAppContext) -> (Entity<Shell>, &mut VisualTestContext) {
    let (shell, cx) = open_shell(cx);
    resize(1440., cx);
    let client = cx.update(|_, cx| Machines::local(cx));
    client.update(cx, |client, cx| {
        client.set_online_for_test(cx);
        let start_terminal = numbers_from(2);
        client.answer_for_test(move |request| match request {
            Request::ListFiles(_) => Some(Response::Files(FileListing {
                root: "/tmp/demo".into(),
                entries: [
                    ("src", true),
                    ("src/pay.ts", false),
                    ("src/total.ts", false),
                    ("README.md", false),
                ]
                .map(|(path, is_dir)| FileEntry {
                    path: path.into(),
                    is_dir,
                })
                .into(),
            })),
            Request::FileStatuses(_) => Some(Response::FileStatuses(Vec::new())),
            Request::BrowserFiles(BrowserFilesRequest::ReadFile(path)) => {
                Some(Response::BrowserFiles(BrowserFilesResponse::File {
                    name: path.display().to_string(),
                    data: base64::engine::general_purpose::STANDARD
                        .encode("let a = 2;\nlet b = 2;\n"),
                }))
            }
            Request::ThreadDiff { .. } => Some(Response::ThreadDiff(ThreadDiff {
                status: DiffStatus::Ready,
                turns: 1,
                files: agentz_protocol::diff::parse_patch(PATCH),
                truncated: false,
                restore: RestoreAvailability::Available,
                finished_turns: Vec::new(),
                base_ref: None,
                added: 2,
                removed: 1,
                undo_revert: false,
            })),
            _ => start_terminal(request),
        });
    });
    let projects = client.read_with(cx, |client, _| client.projects().clone());
    projects.update(cx, |store, cx| {
        store.set_snapshot(
            ProjectsSnapshot {
                projects: vec![demo_project(1, "/tmp/demo")],
                threads: vec![
                    thread_json(5, "Fix the login", None),
                    thread_json(6, "Add a test", None),
                    thread_json(7, "Research the page", Some(5)),
                ],
                ..Default::default()
            },
            cx,
        )
    });
    open(&shell, 5, cx);
    set_mode(&shell, LayoutMode::FullScreen, cx);
    view(&shell, cx).update(cx, |view, cx| view.fill_for_test(60, cx));
    cx.run_until_parked();
    (shell, cx)
}

/// The conversation is there, and nothing in its place.
fn assert_thread_shows(what: &str, cx: &mut VisualTestContext) {
    assert!(is_shown("agent-conversation", cx), "after {what}");
    assert!(!is_shown("full-place", cx), "after {what}");
    assert!(!is_shown("tabbed-panel", cx), "after {what}");
}

/// Each thing takes the whole of the thread's area, its list in the panel's column with the
/// way back over it, and goes by its key, ‹ in the column, the thread's title in the header and
/// Escape. The sidebar doesn't move and no tabbed panel shows.
#[gpui::test]
fn each_thing_takes_the_threads_place_and_gives_it_back(cx: &mut TestAppContext) {
    let (shell, cx) = open_full_screen(cx);
    let sidebar = bounds("sidebar", cx);
    let panel = bounds("thread-inspector", cx);
    assert_thread_shows("opening it", cx);

    type Show = fn(&Entity<Shell>, &mut VisualTestContext);
    let things: [(&str, &'static str, Show); 3] = [
        ("Changes", "changed-files", |_, cx| press(ToggleDiff, cx)),
        ("the terminals", "terminal-list", |_, cx| {
            press(ToggleTerminalDrawer, cx)
        }),
        ("a file", "file-explorer", |shell, cx| {
            open_file(shell, "/tmp/demo/src/pay.ts", cx)
        }),
    ];
    type GoBack = fn(&mut VisualTestContext);
    let ways: [(&str, GoBack); 3] = [
        ("the column's ‹", |cx| click("back-line", cx)),
        ("the header's title", |cx| click("full-place-back", cx)),
        ("Escape", escape),
    ];
    for (thing, list, show) in things {
        for (way, go_back) in ways {
            // Escape in a terminal is its program's.
            if thing == "the terminals" && way == "Escape" {
                continue;
            }
            show(&shell, cx);
            assert!(!is_shown("agent-conversation", cx), "{thing}");
            assert!(!is_shown("tabbed-panel", cx), "{thing}");
            assert!(is_shown(list, cx), "{thing}'s list");
            assert_eq!(bounds("sidebar", cx), sidebar, "{thing}");
            let place = bounds("full-place", cx);
            assert_eq!(place.left(), sidebar.right());
            assert_eq!(place.right(), px(1440.));
            // The column is where the thread's panel was.
            let column = bounds("full-place-column", cx);
            assert_eq!(
                (column.left(), column.right()),
                (panel.left(), panel.right())
            );
            let content = bounds("full-place-content", cx);
            assert_eq!(content.right(), column.left());

            go_back(cx);
            assert_thread_shows(&format!("{thing}, by {way}"), cx);
            assert_eq!(bounds("thread-inspector", cx), panel);
        }
    }
    // Their own keys go back too.
    for toggle in [
        |cx: &mut VisualTestContext| press(ToggleDiff, cx),
        |cx: &mut VisualTestContext| press(ToggleTerminalDrawer, cx),
    ] {
        toggle(cx);
        assert!(is_shown("full-place", cx));
        toggle(cx);
        assert_thread_shows("its key", cx);
    }
}

/// The keys go to what opened, and back to the thread, whose place and draft are as they were.
#[gpui::test]
fn the_thread_is_as_it_was_left(cx: &mut TestAppContext) {
    let (shell, cx) = open_full_screen(cx);
    let view = view(&shell, cx);
    view.update(cx, |view, cx| {
        view.type_for_test("Half a thought", cx);
        view.scroll_to_for_test(20, cx);
    });
    cx.run_until_parked();
    let left_at = view.read_with(cx, |view, _| view.scroll_top_for_test());
    assert_eq!(left_at.0, 20);
    let has_focus = |cx: &mut VisualTestContext| {
        view.update_in(cx, |view, window, cx| {
            view.focus_handle(cx).is_focused(window)
        })
    };

    open_file(&shell, "/tmp/demo/src/pay.ts", cx);
    assert!(!has_focus(cx));
    let file = PanelTab::file(
        MachineId::Local,
        std::path::Path::new("/tmp/demo/src/pay.ts"),
    );
    let file_has_focus = shell.update_in(cx, |shell, window, cx| {
        shell
            .panel_file(&file)
            .is_some_and(|viewer| viewer.focus_handle(cx).is_focused(window))
    });
    assert!(file_has_focus);
    // From one thing to another, then back.
    press(ToggleDiff, cx);
    assert!(is_shown("changed-files", cx));
    escape(cx);

    assert_thread_shows("both", cx);
    assert!(has_focus(cx));
    let (now_at, draft) = view.read_with(cx, |view, cx| {
        (view.scroll_top_for_test(), view.composer_text_for_test(cx))
    });
    assert_eq!(now_at, left_at);
    assert_eq!(draft, "Half a thought");
    // Escape there is the thread's again, and leaves it open.
    escape(cx);
    assert_thread_shows("a second Escape", cx);
}

/// The explorer opens to the file, and one picked there takes its place at once.
#[gpui::test]
fn a_files_explorer_is_opened_to_it(cx: &mut TestAppContext) {
    let (shell, cx) = open_full_screen(cx);
    open_file(&shell, "/tmp/demo/src/pay.ts", cx);
    assert!(is_shown("file-row-src/pay.ts", cx), "its folder is open");
    assert!(is_shown("file-line-1", cx));

    let row = bounds("file-row-src/total.ts", cx).center();
    cx.simulate_click(row, Modifiers::none());
    cx.run_until_parked();
    assert!(!is_shown("full-place-fade", cx));
    let open = shell.read_with(cx, |shell, cx| shell.thing_in_place(cx));
    let total = PanelTab::file(
        MachineId::Local,
        std::path::Path::new("/tmp/demo/src/total.ts"),
    );
    assert_eq!(open, Some((key(5), total)));

    // One step back is the thread, not the file before.
    escape(cx);
    assert_thread_shows("the second file", cx);
}

/// The changed files' list goes to a file in the changes and marks it.
#[gpui::test]
fn the_changed_files_go_to_their_changes(cx: &mut TestAppContext) {
    let (_shell, cx) = open_full_screen(cx);
    press(ToggleDiff, cx);
    assert!(is_shown("changed-file-0", cx) || is_shown("changed-file-current-0", cx));
    click("changed-file-1", cx);
    assert!(is_shown("changed-file-current-1", cx));
}

/// The terminals' list shows and adds shells, and stands in for their strip of tabs.
#[gpui::test]
fn the_terminals_list_switches_shells(cx: &mut TestAppContext) {
    let (_shell, cx) = open_full_screen(cx);
    press(ToggleTerminalDrawer, cx);
    assert!(is_shown("terminal-list-1", cx));
    assert!(!is_shown("terminal-list-2", cx));
    click("terminal-list-new", cx);
    assert!(is_shown("terminal-list-2", cx));
    assert!(is_shown("full-place", cx));
    click("terminal-list-1", cx);
    assert!(is_shown("full-place", cx));
    press(ToggleTerminalDrawer, cx);
    assert_thread_shows("⌘J", cx);
}

/// A click on a terminal in the thread's panel gives it the thread's place, focused, and a new
/// one from there or from `/terminal` too. The list beside it marks the same one.
#[gpui::test]
fn the_panels_terminals_take_the_threads_place(cx: &mut TestAppContext) {
    let (shell, cx) = open_full_screen(cx);
    cx.update(|_, cx| {
        let client = Machines::local(cx);
        list_for_test(&client, ThreadId(5), &[(1, None), (2, Some("cargo"))], cx);
    });
    cx.run_until_parked();
    let shown = |cx: &mut VisualTestContext| {
        shell.update_in(cx, |shell, window, cx| {
            let drawer = shell.terminal_drawer(cx)?;
            let is_focused = drawer.focus_handle(cx).is_focused(window);
            Some((drawer.read(cx).active(), is_focused))
        })
    };
    click("panel-terminal-2", cx);
    assert!(is_shown("terminal-list-2", cx));
    assert!(!is_shown("agent-conversation", cx));
    assert_eq!(shown(cx), Some((2, true)));

    click("back-line", cx);
    assert_thread_shows("a terminal", cx);
    let is_lit = view(&shell, cx).read_with(cx, |view, cx| view.is_terminal_shown(2, cx));
    assert!(!is_lit, "none is on screen");
    click("panel-terminal-new", cx);
    assert!(is_shown("full-place", cx));
    assert_eq!(shown(cx).map(|(_, focused)| focused), Some(true));
    let new = shown(cx).map(|(number, _)| number);

    click("back-line", cx);
    view(&shell, cx).update(cx, |view, cx| view.run_command_for_test("terminal", cx));
    cx.run_until_parked();
    settle(cx);
    assert!(is_shown("full-place", cx));
    let newer = shown(cx).map(|(number, _)| number);
    assert!(newer > new, "{newer:?} {new:?}");
}

/// The header over what's open is a subthread's: the project, the thread and what's open, each
/// where a subthread's are.
#[gpui::test]
fn the_header_is_a_subthreads(cx: &mut TestAppContext) {
    let (shell, cx) = open_full_screen(cx);
    let crumbs = |parent: &'static str, cx: &mut VisualTestContext| {
        let of = |selector: &'static str, cx: &mut VisualTestContext| {
            let bounds = bounds(selector, cx);
            (bounds.left(), bounds.top(), bounds.size.height)
        };
        [
            of("thread-header-project", cx),
            of("thread-header-project-name", cx),
            of(parent, cx),
        ]
    };
    shell.update_in(cx, |shell, window, cx| {
        shell.open_in_panel(PanelTab::thread(key(7)), window, cx)
    });
    cx.run_until_parked();
    settle(cx);
    let subthreads = crumbs("thread-header-parent", cx);
    let slash = bounds("thread-header-crumb-slash", cx);

    // Over the subthread's own changes its parent stays where it was, and goes there.
    press(ToggleDiff, cx);
    assert_eq!(crumbs("full-place-parent", cx), subthreads);
    assert!(bounds("full-place-back", cx).left() > bounds("full-place-parent", cx).right());
    click("full-place-parent", cx);
    let active = shell.read_with(cx, |shell, _| shell.active_thread);
    assert_eq!(active, Some(key(5)));
    assert!(!is_shown("full-place-header", cx));

    press(ToggleDiff, cx);
    assert!(!is_shown("full-place-parent", cx));
    assert_eq!(crumbs("full-place-back", cx), subthreads);
    assert_eq!(bounds("thread-header-crumb-slash", cx), slash);
    assert!(bounds("full-place-name", cx).left() > bounds("full-place-back", cx).right());

    // The project starts a thread there, as in the thread's own header.
    cx.update(|_, cx| install_mock_agent(cx));
    click("thread-header-project", cx);
    let sent = cx.update(|_, cx| Machines::local(cx).read(cx).sent_for_test());
    assert!(sent.iter().any(|request| matches!(
        request,
        Request::CreateThread { project_id, .. } if *project_id == ProjectId(1)
    )));
}

/// A subthread has its parent's place; its header goes back, and Escape too, and its panel has
/// no way back over it, as its lineage has the parent. Another thread leaves what was open
/// behind.
#[gpui::test]
fn a_subthread_goes_back_to_its_parent(cx: &mut TestAppContext) {
    let (shell, cx) = open_full_screen(cx);
    let active = |cx: &mut VisualTestContext| shell.read_with(cx, |shell, _| shell.active_thread);
    let show_subthread = |cx: &mut VisualTestContext| {
        shell.update_in(cx, |shell, window, cx| {
            shell.open_in_panel(PanelTab::thread(key(7)), window, cx)
        });
        cx.run_until_parked();
        settle(cx);
    };
    show_subthread(cx);
    assert_eq!(active(cx), Some(key(7)));
    assert!(!is_shown("tabbed-panel", cx));
    assert!(is_shown("thread-inspector", cx));
    assert!(!is_shown("back-line", cx));
    click("thread-header-parent", cx);
    assert_eq!(active(cx), Some(key(5)));

    show_subthread(cx);
    escape(cx);
    assert_eq!(active(cx), Some(key(5)));

    press(ToggleDiff, cx);
    open(&shell, 6, cx);
    settle(cx);
    assert_thread_shows("opening 6", cx);
    open(&shell, 5, cx);
    settle(cx);
    assert_thread_shows("back in 5", cx);
}

/// What opens fades in over the thread in 180 ms, the going fades the other way, and turned
/// back halfway it goes on from there. Nothing moves meanwhile.
#[gpui::test]
fn it_fades_in_and_out(cx: &mut TestAppContext) {
    let (shell, cx) = open_full_screen(cx);
    let frame = |cx: &mut VisualTestContext| {
        cx.executor().advance_clock(Duration::from_millis(16));
        cx.update(|window, cx| window.simulate_next_frame(cx));
        cx.run_until_parked();
    };
    let covers = |cx: &mut VisualTestContext| {
        shell.read_with(cx, |shell, cx| {
            let now = cx.background_executor().now();
            shell.full_place.fade.as_ref().map(|fade| fade.opacity(now))
        })
    };
    let conversation = bounds("agent-conversation", cx);
    cx.dispatch_action(ToggleDiff);
    cx.run_until_parked();
    assert!(is_shown("full-place-fade", cx));
    assert_eq!(bounds("agent-conversation", cx), conversation);
    let place = bounds("full-place", cx);
    let mut last = 0.;
    for _ in 0..5 {
        frame(cx);
        let opacity = covers(cx).expect("still fading");
        assert!(opacity > last, "{opacity} after {last}");
        last = opacity;
        assert_eq!(bounds("full-place", cx), place);
    }

    // Back at once: the thread comes in from where the changes had got to.
    cx.dispatch_action(ToggleDiff);
    cx.run_until_parked();
    let opacity = covers(cx).expect("fading back");
    assert!(
        (opacity - (1. - last)).abs() < 0.15,
        "{opacity} from {last}"
    );
    settle(cx);
    assert!(!is_shown("full-place-fade", cx));
    assert_thread_shows("the fade", cx);
}

/// With Reduce Motion it's there at once.
#[gpui::test]
fn reduce_motion_shows_it_at_once(cx: &mut TestAppContext) {
    let (_shell, cx) = open_full_screen(cx);
    cx.update(|_, cx| cx.set_reduce_motion(true));
    cx.dispatch_action(ToggleDiff);
    cx.run_until_parked();
    assert!(is_shown("full-place", cx));
    assert!(!is_shown("full-place-fade", cx));
    assert!(!is_shown("agent-conversation", cx));
}

/// Where the column has no room beside the content, the header's button floats it over, and a
/// click outside or Escape puts it away before anything goes back.
#[gpui::test]
fn the_column_floats_in_a_small_window(cx: &mut TestAppContext) {
    let (_shell, cx) = open_full_screen(cx);
    resize(1000., cx);
    press(ToggleDiff, cx);
    assert!(!is_shown("full-place-column", cx));
    assert_eq!(
        bounds("full-place-content", cx).right(),
        px(1000.),
        "the changes have all of it"
    );
    click("full-place-details", cx);
    let column = bounds("full-place-column", cx);
    assert!(column.right() < px(1000.));
    escape(cx);
    assert!(!is_shown("full-place-column", cx));
    assert!(is_shown("full-place", cx));

    click("full-place-details", cx);
    let content = bounds("full-place-content", cx);
    cx.simulate_click(
        point(content.left() + px(40.), content.bottom() - px(40.)),
        Modifiers::none(),
    );
    cx.run_until_parked();
    assert!(!is_shown("full-place-column", cx));
    click("full-place-details", cx);
    click("back-line", cx);
    assert_thread_shows("the floating column", cx);
}

/// ⌘⇧E goes back to the thread, whose panel shows its files.
#[gpui::test]
fn browse_files_shows_the_threads_own_files(cx: &mut TestAppContext) {
    let (_shell, cx) = open_full_screen(cx);
    press(ToggleDiff, cx);
    assert!(is_shown("full-place", cx));
    press(crate::BrowseFiles, cx);
    assert_thread_shows("⌘⇧E", cx);
    assert!(is_shown("file-explorer", cx));
}

/// On a wide window the content takes what the column leaves, at any width.
#[gpui::test]
fn it_fills_a_wide_window(cx: &mut TestAppContext) {
    let (_shell, cx) = open_full_screen(cx);
    resize(3440., cx);
    press(ToggleDiff, cx);
    assert_eq!(width("full-place-column", cx), Some(px(280.)));
    assert_eq!(
        width("full-place-content", cx),
        Some(px(3440. - 290. - 280.))
    );
}

/// What's open goes along between Side and Full Screen, and what Side had open beside a thread
/// is there again.
#[gpui::test]
fn what_is_open_goes_along_with_the_mode(cx: &mut TestAppContext) {
    let (shell, cx) = open_full_screen(cx);
    press(ToggleDiff, cx);
    set_mode(&shell, LayoutMode::Side, cx);
    assert!(is_shown("tabbed-panel", cx));
    assert!(is_shown("panel-tab-changes", cx));
    assert!(is_shown("agent-conversation", cx));

    open_file(&shell, "/tmp/demo/src/pay.ts", cx);
    set_mode(&shell, LayoutMode::FullScreen, cx);
    assert!(is_shown("file-explorer", cx));
    assert!(!is_shown("tabbed-panel", cx));
    escape(cx);
    assert_thread_shows("Side's file", cx);

    // Its tabs are still Side's.
    set_mode(&shell, LayoutMode::Side, cx);
    assert!(is_shown("panel-tab-changes", cx));
    assert!(is_shown("panel-tab-file-/tmp/demo/src/pay.ts", cx));
}

/// A thread held from the sidebar can only go to the message box: the right side takes none, as
/// it does in Side, and a message box covered by what's open takes none either.
#[gpui::test]
fn only_the_message_box_takes_a_held_thread(cx: &mut TestAppContext) {
    let (shell, cx) = open_full_screen(cx);
    let hold = |cx: &mut VisualTestContext| {
        let card = bounds("thread-card-6", cx).center();
        let over = bounds("sidebar", cx);
        let over = point(over.right() + px(200.), over.center().y);
        cx.simulate_mouse_down(card, MouseButton::Left, Modifiers::none());
        for at in [card + point(px(0.), px(4.)), over, over] {
            cx.simulate_mouse_move(at, MouseButton::Left, Modifiers::none());
        }
        let offered = (is_shown("composer-drop", cx), is_shown("side-drop", cx));
        cx.simulate_mouse_up(over, MouseButton::Left, Modifiers::none());
        cx.run_until_parked();
        offered
    };
    assert_eq!(hold(cx), (true, false));
    press(ToggleDiff, cx);
    assert_eq!(hold(cx), (false, false));
    press(ToggleDiff, cx);
    set_mode(&shell, LayoutMode::Side, cx);
    assert_eq!(hold(cx), (true, true));
}
