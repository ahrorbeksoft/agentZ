//! Workspace mode in the shell (`design/small-and-wide`, topics 18 to 22): the thread open in
//! one mode is the one in the next, the sidebar's lines and what they mark, the files side,
//! the status line, and threads carried from the sidebar into the panes.

use agentz_protocol::Request;
use agentz_protocol::layout::{Direction, NavDirection, Node, PaneId};
use agentz_protocol::spaces::{
    Pane, PaneChanges, PaneContent, PanePlace, PaneTerminal, Space, SpaceId, SpaceRequest,
    SpacesSnapshot, Tab, TabId,
};
use gpui::{
    Bounds, Modifiers, MouseButton, Pixels, Point, TestAppContext, VisualTestContext, point,
};
use projects::{ProjectsSnapshot, ThreadId};

use super::modal_tests::demo_project;
use super::*;
use crate::agent_view::AgentViewEvent;
use crate::layout_mode::LayoutMode;
use crate::server_client::ServerClient;
use crate::spaces_view::PaneItem;

pub(super) fn key(thread: u64) -> ThreadKey {
    ThreadKey {
        machine: MachineId::Local,
        thread: ThreadId(thread),
    }
}

pub(super) fn shell_content() -> PaneContent {
    PaneContent::Terminal(PaneTerminal {
        folder: "/tmp/demo".into(),
        command: None,
    })
}

/// A tab with a pane for each content, side by side, numbered from `first`.
pub(super) fn tab(id: u64, first: u64, contents: &[PaneContent]) -> Tab {
    let panes: Vec<Pane> = contents
        .iter()
        .enumerate()
        .map(|(index, content)| Pane::new(PaneId(first + index as u64), content.clone()))
        .collect();
    let mut leaves = panes.iter().rev().map(|pane| Node::Pane(pane.id));
    let last = leaves.next().expect("a tab has a pane");
    let root = leaves.fold(last, |rest, leaf| Node::Split {
        direction: Direction::Horizontal,
        ratio: 0.5,
        first: Box::new(leaf),
        second: Box::new(rest),
    });
    Tab {
        id: TabId(id),
        name: None,
        root,
        panes,
    }
}

/// Threads 5, with subthreads 10 and 11 and a chat 12, and 6 with a subthread 13, over a
/// workspace of `tabs`.
pub(super) fn open_workspace(
    tabs: Vec<Tab>,
    cx: &mut TestAppContext,
) -> (Entity<Shell>, Entity<ServerClient>, &mut VisualTestContext) {
    let client = cx.update(|cx| {
        crate::init_for_test(cx);
        let spaces = SpacesSnapshot {
            spaces: vec![Space {
                id: SpaceId(1),
                name: None,
                folder: "/tmp/demo".into(),
                project_id: None,
                tabs,
                git: None,
                current: None,
            }],
        };
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), spaces, cx);
        let thread = |id: u64, title: &str, more: serde_json::Value| -> projects::Thread {
            let mut thread = serde_json::json!({
                "id": id,
                "project_id": 1,
                "title": title,
                "agent_id": "mock",
            });
            if let (Some(thread), Some(more)) = (thread.as_object_mut(), more.as_object()) {
                thread.extend(more.clone());
            }
            serde_json::from_value(thread).expect("a thread")
        };
        let task = |parent: u64| {
            serde_json::json!({ "task": {
                "parent": parent,
                "prompt": "Look into it",
                "outcome": null,
                "delivered": false,
            } })
        };
        let threads = vec![
            thread(5, "Checkout page", serde_json::json!({})),
            thread(6, "Fix the login", serde_json::json!({})),
            thread(10, "Port the icon picker", task(5)),
            thread(11, "Review the route", task(5)),
            thread(
                12,
                "Why the cart reloads",
                serde_json::json!({ "subchat": { "parent": 5, "entries": 0 } }),
            ),
            thread(13, "Read the logs", task(6)),
        ];
        client.update(cx, |client, cx| client.set_online_for_test(cx));
        let projects = client.read(cx).projects().clone();
        projects.update(cx, |store, cx| {
            store.set_snapshot(
                ProjectsSnapshot {
                    projects: vec![demo_project(1, "/tmp/demo")],
                    threads,
                    ..Default::default()
                },
                cx,
            )
        });
        crate::machines::init_for_test(vec![client.clone()], cx);
        crate::sidebar::init(cx);
        client
    });
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    cx.simulate_resize(gpui::size(px(1600.), px(1000.)));
    cx.run_until_parked();
    (shell, client, cx)
}

pub(super) fn switch(shell: &Entity<Shell>, mode: LayoutMode, cx: &mut VisualTestContext) {
    shell.update_in(cx, |shell, window, cx| shell.switch_mode(mode, window, cx));
    cx.run_until_parked();
}

fn open(shell: &Entity<Shell>, thread: u64, cx: &mut VisualTestContext) {
    shell.update_in(cx, |shell, window, cx| {
        shell.open_thread(key(thread), window, cx)
    });
    cx.run_until_parked();
}

pub(super) fn focused(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> Option<PaneItem> {
    shell.read_with(cx, |shell, cx| shell.spaces_view.read(cx).focused_item(cx))
}

pub(super) fn focus(shell: &Entity<Shell>, pane: u64, cx: &mut VisualTestContext) {
    let pane = PaneKey {
        machine: MachineId::Local,
        pane: PaneId(pane),
    };
    shell.update_in(cx, |shell, window, cx| {
        shell
            .spaces_view
            .update(cx, |view, cx| view.focus_pane(pane, window, cx))
    });
    cx.run_until_parked();
}

pub(super) fn requests(
    client: &Entity<ServerClient>,
    cx: &mut VisualTestContext,
) -> Vec<SpaceRequest> {
    client.read_with(cx, |client, _| {
        client
            .sent_for_test()
            .into_iter()
            .filter_map(|request| match request {
                Request::Spaces(request) => Some(request),
                _ => None,
            })
            .collect()
    })
}

pub(super) fn bounds(name: &'static str, cx: &mut VisualTestContext) -> Bounds<Pixels> {
    cx.debug_bounds(name)
        .unwrap_or_else(|| panic!("{name} is drawn"))
}

pub(super) fn is_drawn(name: &'static str, cx: &mut VisualTestContext) -> bool {
    cx.debug_bounds(name).is_some()
}

pub(super) fn click(name: &'static str, cx: &mut VisualTestContext) {
    let at = bounds(name, cx).center();
    cx.simulate_click(at, Modifiers::none());
    cx.run_until_parked();
}

/// A thread open in Side is in focus in Workspace, in the pane it has or a tab made for it,
/// and the one in focus there is open back in Side.
#[gpui::test]
fn the_open_thread_goes_with_the_mode(cx: &mut TestAppContext) {
    let tabs = vec![
        tab(2, 3, &[shell_content()]),
        tab(4, 7, &[PaneContent::Thread(ThreadId(5))]),
    ];
    let (shell, client, cx) = open_workspace(tabs, cx);
    open(&shell, 5, cx);
    switch(&shell, LayoutMode::Workspace, cx);
    assert_eq!(focused(&shell, cx), Some(PaneItem::Thread(key(5))));
    assert!(requests(&client, cx).is_empty());

    switch(&shell, LayoutMode::Side, cx);
    open(&shell, 6, cx);
    switch(&shell, LayoutMode::Workspace, cx);
    assert_eq!(
        requests(&client, cx),
        [SpaceRequest::OpenPane {
            content: PaneContent::Thread(ThreadId(6)),
            at: PanePlace::Tab {
                space: SpaceId(1),
                index: Some(2),
            },
        }]
    );
    // The server hasn't made its tab: thread 5's pane still has the focus.
    switch(&shell, LayoutMode::FullScreen, cx);
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.active_thread),
        Some(key(5))
    );
}

/// The threads with panes show their subthreads and chats, others only how many, until a click
/// on the chevron there. What has the focus is the one highlighted.
#[gpui::test]
fn the_sidebar_shows_what_belongs_to_threads_with_panes(cx: &mut TestAppContext) {
    let tabs = vec![tab(
        2,
        3,
        &[
            PaneContent::Thread(ThreadId(5)),
            PaneContent::Thread(ThreadId(10)),
            shell_content(),
        ],
    )];
    let (shell, client, cx) = open_workspace(tabs, cx);
    assert!(!is_drawn("sub-rows-5", cx), "only in Workspace mode");
    assert!(is_drawn("sidebar-foot", cx));
    switch(&shell, LayoutMode::Workspace, cx);
    assert!(!is_drawn("sidebar-foot", cx), "the status line has them");
    for row in ["sub-row-10", "sub-row-11", "sub-row-12"] {
        assert!(is_drawn(row, cx), "{row}");
    }
    assert!(!is_drawn("sub-row-13", cx));
    // The other thread's lines unfold and fold with its chevron.
    let (own, lines) = (bounds("thread-card-5", cx), bounds("sub-rows-5", cx));
    let other = bounds("thread-card-6", cx);
    assert!(own.bottom() <= lines.top());
    assert!(other.top() >= lines.bottom() || other.bottom() <= own.top());
    click("sub-rows-fold-6", cx);
    assert!(is_drawn("sub-row-13", cx));
    click("sub-rows-fold-6", cx);
    assert!(!is_drawn("sub-row-13", cx));

    let marked = |shell: &Entity<Shell>, cx: &mut VisualTestContext| {
        shell.read_with(cx, |shell, cx| {
            shell.sidebar.read(cx).marked_thread_for_test()
        })
    };
    focus(&shell, 3, cx);
    assert_eq!(marked(&shell, cx), Some(key(5)));
    // A subthread in focus doesn't light up its thread, and a terminal lights up nothing.
    focus(&shell, 4, cx);
    assert_eq!(marked(&shell, cx), Some(key(10)));
    focus(&shell, 5, cx);
    assert_eq!(marked(&shell, cx), None);

    // A line opens what it's of, where it is or in a tab of its own.
    click("sub-row-10", cx);
    assert_eq!(focused(&shell, cx), Some(PaneItem::Thread(key(10))));
    click("sub-row-12", cx);
    assert_eq!(
        requests(&client, cx),
        [SpaceRequest::OpenPane {
            content: PaneContent::Thread(ThreadId(12)),
            at: PanePlace::Tab {
                space: SpaceId(1),
                index: Some(1),
            },
        }]
    );

    switch(&shell, LayoutMode::Side, cx);
    assert!(!is_drawn("sub-rows-5", cx));
    assert_eq!(marked(&shell, cx), Some(key(5)), "its thread's card");
}

/// Changes what the server says of its threads.
pub(super) fn change(
    client: &Entity<ServerClient>,
    change: impl FnOnce(&mut ProjectsSnapshot),
    cx: &mut VisualTestContext,
) {
    client.update(cx, |client, cx| {
        client.projects().clone().update(cx, |store, cx| {
            let mut snapshot = store.snapshot();
            change(&mut snapshot);
            store.set_snapshot(snapshot, cx);
        })
    });
    cx.run_until_parked();
}

/// A thread with a pane folds too, and stays so as its server says, whatever starts, opens or
/// gets the focus. Folding opens nothing, and a folded subthread in focus lights up nothing.
#[gpui::test]
fn a_folded_thread_stays_folded(cx: &mut TestAppContext) {
    let tabs = vec![tab(
        2,
        3,
        &[PaneContent::Thread(ThreadId(5)), shell_content()],
    )];
    let (shell, client, cx) = open_workspace(tabs, cx);
    switch(&shell, LayoutMode::Workspace, cx);
    focus(&shell, 4, cx);
    assert!(is_drawn("sub-rows-5", cx));
    let fold = bounds("sub-rows-fold-5", cx);
    assert!(bounds("thread-card-5", cx).contains(&fold.center()));
    click("sub-rows-fold-5", cx);
    assert!(!is_drawn("sub-rows-5", cx));
    assert_eq!(bounds("sub-rows-fold-5", cx), fold, "it stays in place");
    let terminal = focused(&shell, cx);
    assert!(matches!(terminal, Some(PaneItem::Terminal)));
    assert!(requests(&client, cx).is_empty());
    let sent = client.read_with(cx, |client, _| client.sent_for_test());
    assert!(sent.contains(&Request::ShowChildren {
        thread_id: ThreadId(5),
        shows: false,
    }));

    // Another subthread starts, and one gets a pane and the focus.
    change(
        &client,
        |snapshot| {
            let mut started = snapshot
                .threads
                .iter()
                .find(|thread| thread.id == ThreadId(10))
                .expect("a subthread")
                .clone();
            started.id = ThreadId(14);
            snapshot.threads.push(started);
        },
        cx,
    );
    assert!(!is_drawn("sub-rows-5", cx));
    client.update(cx, |client, cx| {
        let mut spaces = client.spaces().clone();
        spaces.spaces[0]
            .tabs
            .push(tab(4, 7, &[PaneContent::Thread(ThreadId(10))]));
        client.set_spaces_for_test(spaces, cx);
    });
    cx.run_until_parked();
    focus(&shell, 7, cx);
    assert!(!is_drawn("sub-rows-5", cx));
    assert_eq!(
        shell.read_with(cx, |shell, cx| shell
            .sidebar
            .read(cx)
            .marked_thread_for_test()),
        Some(key(10)),
        "not its thread, whose card shows"
    );

    // Carried from the chevron, the card stays where it is.
    let at = bounds("sub-rows-fold-5", cx).center();
    let none = Modifiers::none();
    cx.simulate_mouse_down(at, MouseButton::Left, none);
    cx.simulate_mouse_move(at + point(px(0.), px(60.)), MouseButton::Left, none);
    cx.run_until_parked();
    assert!(!cx.update(|_, cx| cx.has_active_drag()));
    cx.simulate_mouse_up(at + point(px(0.), px(60.)), MouseButton::Left, none);

    click("sub-rows-fold-5", cx);
    assert!(is_drawn("sub-row-14", cx));
}

/// A thread with only chats has the chevron too, and folded, its count says that a chat needs
/// the user, which its card doesn't by itself.
#[gpui::test]
fn a_thread_with_only_chats_folds(cx: &mut TestAppContext) {
    let tabs = vec![tab(2, 3, &[PaneContent::Thread(ThreadId(6))])];
    let (shell, client, cx) = open_workspace(tabs, cx);
    change(
        &client,
        |snapshot| {
            snapshot.threads.retain(|thread| thread.id != ThreadId(13));
            for thread in &mut snapshot.threads {
                if let Some(subchat) = &mut thread.subchat {
                    subchat.parent = ThreadId(6);
                }
            }
        },
        cx,
    );
    assert!(!is_drawn("sub-rows-fold-6", cx), "only in Workspace mode");
    switch(&shell, LayoutMode::Workspace, cx);
    assert!(is_drawn("sub-row-12", cx));
    click("sub-rows-fold-6", cx);
    assert!(!is_drawn("sub-row-12", cx));
    assert!(!is_drawn("sub-rows-fold-waiting-6", cx));

    let wait = |snapshot: &mut ProjectsSnapshot| {
        snapshot.blocked_threads = vec![ThreadId(10), ThreadId(12)];
    };
    change(&client, wait, cx);
    assert!(!is_drawn("sub-row-12", cx));
    assert!(is_drawn("sub-rows-fold-waiting-6", cx));
    // A subthread's request too, while its line is hidden.
    assert!(is_drawn("sub-rows-fold-waiting-5", cx));
    click("sub-rows-fold-5", cx);
    assert!(!is_drawn("sub-rows-fold-waiting-5", cx), "its line says it");
    assert!(is_drawn("sub-row-10", cx));
}

/// A subthread has the mark of how it stands wherever it shows: under its thread's card, in its
/// tab and in its pane's header, which have no dot beside it. A chat has a chat's icon.
#[gpui::test]
fn a_subthread_has_its_mark(cx: &mut TestAppContext) {
    let tabs = vec![
        tab(2, 3, &[PaneContent::Thread(ThreadId(12))]),
        tab(4, 7, &[PaneContent::Thread(ThreadId(10))]),
    ];
    let (shell, _, cx) = open_workspace(tabs, cx);
    switch(&shell, LayoutMode::Workspace, cx);
    let mark = "subthread-mark-Working";
    focus(&shell, 3, cx);
    assert_eq!(bounds("workspace-tab-local-2-icon", cx).size.width, px(14.));
    assert_eq!(bounds("workspace-tab-local-4-icon", cx).size.width, px(22.));
    assert!(!is_drawn("workspace-tab-local-4-state", cx));
    // Its own mark is the last drawn: the bar's after the sidebar's, then the header's.
    assert!(bounds("workspace-tab-local-4", cx).contains(&bounds(mark, cx).center()));
    focus(&shell, 7, cx);
    assert!(bounds("pane-header-7", cx).contains(&bounds(mark, cx).center()));
}

/// A thread that only waits because its subthread does is one request, not two.
#[gpui::test]
fn a_subthreads_request_counts_once(cx: &mut TestAppContext) {
    let tabs = vec![tab(
        2,
        3,
        &[
            PaneContent::Thread(ThreadId(5)),
            PaneContent::Thread(ThreadId(10)),
        ],
    )];
    let (shell, client, cx) = open_workspace(tabs, cx);
    let waiting = |blocked: Vec<ThreadId>, cx: &mut VisualTestContext| {
        client.update(cx, |client, cx| {
            client.projects().clone().update(cx, |store, cx| {
                let mut snapshot = store.snapshot();
                snapshot.blocked_threads = blocked;
                store.set_snapshot(snapshot, cx);
            })
        });
        shell.read_with(cx, |shell, cx| shell.spaces_view.read(cx).waiting(cx).0)
    };
    assert_eq!(waiting(vec![], cx), 0);
    assert_eq!(waiting(vec![ThreadId(10)], cx), 1);
    // Asking for something of its own too, it's another.
    assert_eq!(waiting(vec![ThreadId(5), ThreadId(10)], cx), 2);
}

/// A thread's changes open in a tab of their own.
#[gpui::test]
fn a_panes_changes_open_in_a_tab(cx: &mut TestAppContext) {
    let tabs = vec![tab(2, 3, &[PaneContent::Thread(ThreadId(10))])];
    let (shell, client, cx) = open_workspace(tabs, cx);
    switch(&shell, LayoutMode::Workspace, cx);
    let view = shell.read_with(cx, |shell, cx| {
        shell.pane_view(key(10), cx).expect("its pane's view")
    });
    view.update(cx, |_, cx| cx.emit(AgentViewEvent::OpenChangesAgainstBase));
    cx.run_until_parked();
    assert_eq!(
        requests(&client, cx),
        [SpaceRequest::OpenPane {
            content: PaneContent::Changes(PaneChanges {
                machine: None,
                thread: ThreadId(10),
            }),
            at: PanePlace::Tab {
                space: SpaceId(1),
                index: Some(1),
            },
        }]
    );
}

/// Two buttons at the bottom left turn the sidebar to files and back.
#[gpui::test]
fn the_sidebar_turns_to_files_and_back(cx: &mut TestAppContext) {
    let tabs = vec![tab(2, 3, &[PaneContent::Thread(ThreadId(5))])];
    let (shell, _, cx) = open_workspace(tabs, cx);
    switch(&shell, LayoutMode::Workspace, cx);
    assert!(is_drawn("thread-card-5", cx));
    let mark = bounds("subthread-mark-Working", cx).center();
    assert!(bounds("sub-rows-5", cx).contains(&mark));
    click("status-files", cx);
    assert!(is_drawn("files-face", cx));
    assert!(!is_drawn("thread-card-5", cx));
    click("status-threads", cx);
    assert!(is_drawn("thread-card-5", cx));
    assert!(!is_drawn("files-face", cx));
    // Not in the other modes.
    click("status-files", cx);
    switch(&shell, LayoutMode::Side, cx);
    assert!(is_drawn("thread-card-5", cx));
    assert!(!is_drawn("status-line", cx));
}

/// The button at the right opens the focused thread's agent panel as a card, which goes while a
/// terminal has the focus.
#[gpui::test]
fn the_status_line_opens_the_agent_panel(cx: &mut TestAppContext) {
    let tabs = vec![tab(
        2,
        3,
        &[PaneContent::Thread(ThreadId(5)), shell_content()],
    )];
    let (shell, _, cx) = open_workspace(tabs, cx);
    switch(&shell, LayoutMode::Workspace, cx);
    focus(&shell, 3, cx);
    assert!(!is_drawn("agent-card", cx));
    click("status-agent-panel", cx);
    let card = bounds("agent-card", cx);
    let line = bounds("status-line", cx);
    assert!(card.bottom() <= line.top());
    assert!(is_drawn("status-agents", cx), "its subthreads are counted");
    focus(&shell, 4, cx);
    assert!(!is_drawn("agent-card", cx));
}

/// Presses on a row of the sidebar and carries it to `at`.
pub(super) fn carry(row: &'static str, at: Point<Pixels>, cx: &mut VisualTestContext) {
    let start = bounds(row, cx).center();
    let none = Modifiers::none();
    cx.simulate_mouse_down(start, MouseButton::Left, none);
    cx.simulate_mouse_move(start + point(px(0.), px(4.)), MouseButton::Left, none);
    cx.simulate_mouse_move(at, MouseButton::Left, none);
    cx.simulate_mouse_move(at, MouseButton::Left, none);
    // The card has become its label.
    for _ in 0..3 {
        cx.executor()
            .advance_clock(crate::slide_drag::SLIDE_DURATION);
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
    }
}

/// A thread, or a line under one, let go over a pane splits it, opens in it or goes in the tab
/// bar, as its label says, and Escape puts it back.
#[gpui::test]
fn threads_are_carried_into_the_panes(cx: &mut TestAppContext) {
    let tabs = vec![tab(2, 3, &[PaneContent::Empty, shell_content()])];
    let (shell, client, cx) = open_workspace(tabs, cx);
    switch(&shell, LayoutMode::Workspace, cx);
    click("sub-rows-fold-5", cx);
    let none = Modifiers::none();
    let empty = bounds("pane-3", cx);

    let below = point(empty.center().x, empty.bottom() - px(20.));
    carry("thread-card-6", below, cx);
    assert!(is_drawn("held-thread-does-Split Down", cx));
    assert!(is_drawn("pane-target", cx));
    cx.simulate_keystrokes("escape");
    cx.simulate_mouse_up(below, MouseButton::Left, none);
    cx.run_until_parked();
    assert!(!is_drawn("pane-target", cx));
    assert!(requests(&client, cx).is_empty());

    carry("thread-card-6", below, cx);
    cx.simulate_mouse_up(below, MouseButton::Left, none);
    cx.run_until_parked();
    carry("sub-row-10", empty.center(), cx);
    assert!(is_drawn("held-thread-does-Open Here", cx));
    cx.simulate_mouse_up(empty.center(), MouseButton::Left, none);
    cx.run_until_parked();
    let bar = bounds("new-workspace-tab", cx).center();
    carry("sub-row-12", bar, cx);
    assert!(is_drawn("held-thread-does-New Tab", cx));
    cx.simulate_mouse_up(bar, MouseButton::Left, none);
    cx.run_until_parked();
    let open = |thread, at| SpaceRequest::OpenPane {
        content: PaneContent::Thread(ThreadId(thread)),
        at,
    };
    assert_eq!(
        requests(&client, cx),
        [
            open(
                6,
                PanePlace::Beside {
                    target: PaneId(3),
                    edge: NavDirection::Down,
                }
            ),
            open(10, PanePlace::InPlaceOf(PaneId(3))),
            open(
                12,
                PanePlace::Tab {
                    space: SpaceId(1),
                    index: Some(1),
                }
            ),
        ]
    );
    // None of it organized the sidebar.
    let organized = client.read_with(cx, |client, _| {
        client.sent_for_test().into_iter().any(|request| {
            matches!(
                request,
                Request::PinThread { .. }
                    | Request::ArchiveThread(_)
                    | Request::ReorderThreads { .. }
            )
        })
    });
    assert!(!organized);
}

/// A dictation begun in Side goes on in Workspace, where Send sends its message once and leaves
/// none of its words in the pane's composer, which had those heard until then.
#[gpui::test]
fn a_dictation_sent_from_the_other_mode_leaves_no_words(cx: &mut TestAppContext) {
    use crate::dictation::session::{DictationPhase, DictationSession};
    use crate::dictation::{self, Support, models};

    let _microphone = dictation::microphone_test_lock()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    cx.executor().allow_parking();
    let tabs = vec![tab(4, 7, &[PaneContent::Thread(ThreadId(5))])];
    let (shell, client, cx) = open_workspace(tabs, cx);
    client.update(cx, |client, _| client.hold_unanswered_for_test());
    let directory = tempfile::tempdir().expect("temporary directory");
    let helper = directory.path().join("hearing");
    std::fs::write(
        &helper,
        r#"#!/bin/sh
echo '{"event":"languages","languages":["en-US"]}'
echo '{"event":"recording"}'
echo '{"event":"audio","samples":"AAAAPwAAgL8="}'
read command
echo '{"event":"stopped"}'
"#,
    )
    .expect("writing the fake helper");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&helper, std::fs::Permissions::from_mode(0o755))
            .expect("making it executable");
    }
    cx.update(|_, cx| {
        dictation::set_support_for_test(Support::Available, Some(helper), cx);
        models::set_recognizer_for_test(std::sync::Arc::new(models::FakeRecognizer), cx);
    });
    let until = |cx: &mut VisualTestContext, what: &str, done: &dyn Fn(&App) -> bool| {
        for _ in 0..500 {
            cx.run_until_parked();
            if cx.update(|_, cx| done(cx)) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("never {what}");
    };

    open(&shell, 5, cx);
    let in_side = shell
        .read_with(cx, |shell, _| shell.agent_view(key(5)))
        .expect("the thread's view");
    in_side.update(cx, |view, cx| assert!(view.start_dictation(cx)));
    let heard = vec![agentz_protocol::PromptPart::Text("hello".into())];
    until(cx, "heard a word", &|cx| {
        in_side.read(cx).composer_prompt_for_test(cx) == heard
    });

    switch(&shell, LayoutMode::Workspace, cx);
    let in_pane = shell
        .read_with(cx, |shell, cx| shell.pane_view(key(5), cx))
        .expect("its pane's view");
    let in_the_pane = |cx: &mut VisualTestContext| {
        in_pane.read_with(cx, |view, cx| view.composer_prompt_for_test(cx))
    };
    assert_eq!(in_the_pane(cx), heard);
    click("send-message", cx);
    until(cx, "finished", &|cx| {
        DictationSession::global(cx).read(cx).phase() == &DictationPhase::Idle
    });
    let sent: Vec<_> = client.read_with(cx, |client, _| {
        client
            .sent_for_test()
            .into_iter()
            .filter_map(|request| match request {
                Request::Prompt { prompt, .. } | Request::QueueMessage { prompt, .. } => {
                    Some(prompt)
                }
                _ => None,
            })
            .collect()
    });
    assert_eq!(sent, [agentz_protocol::PromptPart::text("Hello um world.")]);
    assert_eq!(in_the_pane(cx), []);
}
