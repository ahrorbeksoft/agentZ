//! Settings › Storage's tests: the groups biggest first, deleting after asking, what a
//! checkout's row says meanwhile, the cleanup rules, and how sizes and ages read.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use agentz_protocol::agents::AgentId;
use agentz_protocol::storage::{
    AgentStorage, CheckoutStorage, CleanupEntry, CleanupOutcome, CleanupReport, CleanupRules,
    IdleCleanup, NodeStorage, ThreadStorage, WorkspaceCleanup,
};
use agentz_protocol::workspace::WorkspaceRemoval;
use agentz_protocol::{Request, Response};
use gpui::{TestAppContext, VisualTestContext};
use projects::{ProjectsSnapshot, Thread, ThreadId, WorkspaceKind};

use super::super::rows::LAZY_ROWS_MADE;
use super::super::{Section, SettingsPageEvent};
use super::groups::version_major;
use super::*;
use crate::confirm_dialog::ConfirmRequest;
use crate::server_client::ServerClient;

fn thread(id: u64, project_id: ProjectId, title: &str, workspace: Option<&str>) -> Thread {
    let time = serde_json::json!({ "secs_since_epoch": 1_000, "nanos_since_epoch": 0 });
    serde_json::from_value(serde_json::json!({
        "id": id,
        "project_id": project_id,
        "title": title,
        "agent_id": "mock",
        "created_at": time,
        "last_activity_at": time,
        "workspace": workspace,
    }))
    .expect("a thread")
}

fn checkout(path: &str, kind: WorkspaceKind, branch: &str, changed_files: u32) -> CheckoutStorage {
    CheckoutStorage {
        path: path.into(),
        kind,
        project_id: Some(ProjectId(1)),
        repository: "agentz".into(),
        branch: Some(branch.into()),
        bytes: 300 * 1024 * 1024,
        changed_files,
        own_work: None,
        thread_deleted: false,
        build_bytes: 0,
    }
}

/// agentz with three threads, one of them working in its worktree, and a chat; a clean
/// pasture and one with changes; Node.js and the registry's cache, and an empty log.
fn storage() -> Storage {
    let thread = |id, bytes| ThreadStorage {
        thread_id: ThreadId(id),
        bytes,
    };
    Storage {
        data_folder: "~/.agentz".into(),
        measured: true,
        threads: vec![
            thread(1, 2 * 1024 * 1024),
            thread(2, 90 * 1024 * 1024),
            thread(3, 5 * 1024 * 1024),
            thread(4, 1024 * 1024),
        ],
        checkouts: vec![
            checkout(
                "/data/worktrees/agentz/fix",
                WorkspaceKind::Worktree,
                "fix",
                0,
            ),
            checkout(
                "/data/pastures/agentz/old",
                WorkspaceKind::Pasture,
                "old",
                0,
            ),
            checkout(
                "/data/pastures/agentz/wip",
                WorkspaceKind::Pasture,
                "wip",
                3,
            ),
        ],
        agents: vec![AgentStorage {
            agent_id: AgentId::new("mock"),
            bytes: 200 * 1024 * 1024,
        }],
        registry_cache: 600 * 1024,
        node: Some(NodeStorage {
            version: "v24.11.0".into(),
            bytes: 120 * 1024 * 1024,
            in_use: false,
        }),
        server_log: 0,
        cleanup: WorkspaceCleanup::default(),
    }
}

#[gpui::test]
fn storage_lists_the_biggest_first_and_deletes_after_asking(cx: &mut TestAppContext) {
    let requests: Rc<RefCell<Vec<Request>>> = Rc::default();
    let client = cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        client.update(cx, |client, cx| client.set_online_for_test(cx));
        let project = serde_json::from_value(serde_json::json!({
            "id": 1,
            "path": "/work/agentz",
        }))
        .expect("a project");
        client.read(cx).projects().clone().update(cx, |store, cx| {
            store.set_snapshot(
                ProjectsSnapshot {
                    projects: vec![project],
                    threads: vec![
                        thread(1, ProjectId(1), "Small thread", None),
                        thread(2, ProjectId(1), "Big thread", None),
                        thread(3, ProjectId::CHATS, "A chat", None),
                        thread(
                            4,
                            ProjectId(1),
                            "Working thread",
                            Some("/data/worktrees/agentz/fix"),
                        ),
                    ],
                    working_threads: vec![ThreadId(4)],
                    ..Default::default()
                },
                cx,
            )
        });
        let requests = requests.clone();
        client.update(cx, |client, _| {
            client.answer_for_test(move |request| {
                requests.borrow_mut().push(request.clone());
                match request {
                    Request::ClearStorage(_) => Some(Response::Ok),
                    Request::RemoveWorkspace { .. } => {
                        Some(Response::WorkspaceRemoval(WorkspaceRemoval::Removed))
                    }
                    _ => None,
                }
            })
        });
        crate::machines::init_for_test(vec![client.clone()], cx);
        client
    });
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    cx.simulate_resize(gpui::size(px(1100.), px(2000.)));
    let confirms: Rc<RefCell<Vec<ConfirmRequest>>> = Rc::default();
    cx.update(|_, cx| {
        let confirms = confirms.clone();
        cx.subscribe(&page, move |_, event: &SettingsPageEvent, _| {
            if let SettingsPageEvent::Confirm(request) = event {
                confirms.borrow_mut().push(request.clone());
            }
        })
        .detach();
    });
    page.update_in(cx, |page, window, cx| {
        page.select(Section::Storage, window, cx)
    });
    cx.run_until_parked();
    // Until the server has measured, the page says so.
    assert!(cx.debug_bounds("storage-measuring").is_some());
    assert!(cx.debug_bounds("storage-summary").is_none());

    client.update(cx, |client, cx| client.set_storage_for_test(storage(), cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("storage-measuring").is_none());
    let top = |selector: &'static str, cx: &mut VisualTestContext| {
        cx.debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is shown"))
            .top()
    };
    let groups = [
        "storage-summary",
        "storage-cleanup",
        "storage-group-Chats",
        "storage-group-Threads",
        "storage-group-Worktrees and pastures",
        "storage-group-Agents",
        "storage-group-Node.js and logs",
    ];
    for pair in groups.windows(2) {
        assert!(top(pair[0], cx) < top(pair[1], cx), "{pair:?}");
    }
    assert!(cx.debug_bounds("storage-thread-3").is_some());

    // A project opens to its threads, biggest first; a working one can't be deleted.
    assert!(cx.debug_bounds("storage-thread-2").is_none());
    let project = cx
        .debug_bounds("storage-project-1")
        .expect("the project is listed");
    cx.simulate_click(project.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(top("storage-thread-2", cx) < top("storage-thread-1", cx));
    assert!(cx.debug_bounds("storage-delete-thread-2").is_some());
    assert!(cx.debug_bounds("storage-delete-thread-4").is_none());

    // So can't a checkout whose thread works or that has changes.
    assert!(cx.debug_bounds("storage-delete-checkout-old").is_some());
    assert!(cx.debug_bounds("storage-delete-checkout-fix").is_none());
    assert!(cx.debug_bounds("storage-delete-checkout-wip").is_none());

    // Deleting asks first.
    let click_on_hover = |row: &'static str, button: &'static str, cx: &mut VisualTestContext| {
        let row = cx.debug_bounds(row).expect("the row is shown");
        cx.simulate_mouse_move(row.center(), None, gpui::Modifiers::none());
        let button = cx.debug_bounds(button).expect("the button is shown");
        cx.simulate_click(button.center(), gpui::Modifiers::none());
        cx.run_until_parked();
    };
    let confirm = |confirms: &Rc<RefCell<Vec<ConfirmRequest>>>, cx: &mut VisualTestContext| {
        let request = confirms.borrow_mut().pop().expect("it asks first");
        cx.update(|window, cx| (request.on_confirm)(window, cx));
        cx.run_until_parked();
        request.title
    };
    click_on_hover("storage-thread-2", "storage-delete-thread-2", cx);
    assert_eq!(confirm(&confirms, cx), "Delete “Big thread”?");
    let sent = client.read_with(cx, |client, _| client.sent_for_test());
    assert!(sent.contains(&Request::DeleteThread(ThreadId(2))));
    assert!(cx.debug_bounds("storage-thread-2").is_none());

    click_on_hover("storage-checkout-old", "storage-delete-checkout-old", cx);
    assert_eq!(confirm(&confirms, cx), "Delete the old pasture?");
    assert!(requests.borrow().contains(&Request::RemoveWorkspace {
        path: "/data/pastures/agentz/old".into(),
        force: false,
    }));

    // Node.js and the registry's cache go too; an empty log has nothing to clear.
    let click = |selector: &'static str, cx: &mut VisualTestContext| {
        let bounds = cx.debug_bounds(selector).expect("the button is shown");
        cx.simulate_click(bounds.center(), gpui::Modifiers::none());
        cx.run_until_parked();
    };
    click("storage-delete-node", cx);
    assert_eq!(confirm(&confirms, cx), "Delete Node.js 24?");
    click("storage-registry-cache-clear", cx);
    assert_eq!(confirm(&confirms, cx), "Clear the registry cache?");
    click("storage-server-log-clear", cx);
    assert!(confirms.borrow().is_empty());
    let cleared: Vec<StorageCache> = requests
        .borrow()
        .iter()
        .filter_map(|request| match request {
            Request::ClearStorage(cache) => Some(*cache),
            _ => None,
        })
        .collect();
    assert_eq!(cleared, [StorageCache::Node, StorageCache::RegistryCache]);
    assert!(page.read_with(cx, |page, _| page.storage_page.error.is_none()));
}

/// With a thousand chats, a hover makes only the rows in view, and so does a scroll: each was
/// made and laid out again as the pointer crossed a row. All of them can be scrolled to, and
/// they're measured again at another text size.
#[gpui::test]
fn only_the_rows_in_view_are_made(cx: &mut TestAppContext) {
    let client = cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        client.read(cx).projects().clone().update(cx, |store, cx| {
            let threads = (1..=1_000)
                .map(|id| thread(id, ProjectId::CHATS, &format!("Chat {id}"), None))
                .collect();
            store.set_snapshot(
                ProjectsSnapshot {
                    threads,
                    ..Default::default()
                },
                cx,
            )
        });
        crate::machines::init_for_test(vec![client.clone()], cx);
        client
    });
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    cx.simulate_resize(gpui::size(px(1100.), px(1500.)));
    page.update_in(cx, |page, window, cx| {
        page.select(Section::Storage, window, cx)
    });
    let threads = (1..=1_000)
        .map(|id| ThreadStorage {
            thread_id: ThreadId(id),
            bytes: 2_000_000 - id,
        })
        .collect();
    client.update(cx, |client, cx| {
        client.set_storage_for_test(
            Storage {
                threads,
                ..storage()
            },
            cx,
        )
    });
    cx.run_until_parked();

    let made = |cx: &mut VisualTestContext, act: &dyn Fn(&mut VisualTestContext)| {
        let before = LAZY_ROWS_MADE.get();
        act(cx);
        cx.run_until_parked();
        LAZY_ROWS_MADE.get() - before
    };
    let first = cx
        .debug_bounds("storage-thread-1")
        .expect("the biggest is in view");
    let hovered = made(cx, &|cx| {
        cx.simulate_mouse_move(first.center(), None, gpui::Modifiers::none())
    });
    assert!((1..300).contains(&hovered), "{hovered} rows for a hover");
    let to_the_end = |cx: &mut VisualTestContext| {
        cx.simulate_event(gpui::ScrollEvent {
            position: first.center(),
            delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(-100_000.))),
            ..Default::default()
        })
    };
    let scrolled = made(cx, &to_the_end);
    assert!(scrolled < 300, "{scrolled} rows for a scroll");
    assert!(cx.debug_bounds("storage-server-log").is_some());

    let height = |cx: &mut VisualTestContext| {
        page.read_with(cx, |page, _| page.content_list.max_offset_for_scrollbar().y)
    };
    let before = height(cx);
    cx.update(|window, _| window.set_rem_size(px(24.)));
    page.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    assert!(height(cx) > before * 1.2);
}

/// The cleanup rules change at once and go to the server; Clean Up Now runs them once one
/// is on, and the last run's results fold open under it.
#[gpui::test]
fn cleanup_rules_change_at_once_and_run_when_asked(cx: &mut TestAppContext) {
    let requests: Rc<RefCell<Vec<Request>>> = Rc::default();
    let client = cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        let requests = requests.clone();
        client.update(cx, |client, _| {
            client.answer_for_test(move |request| {
                requests.borrow_mut().push(request.clone());
                matches!(request, Request::CleanUpNow).then_some(Response::Ok)
            })
        });
        crate::machines::init_for_test(vec![client.clone()], cx);
        client
    });
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    page.update_in(cx, |page, window, cx| {
        page.select(Section::Storage, window, cx)
    });
    let entry = |name: &str, outcome, reason: &str| CleanupEntry {
        path: format!("/data/worktrees/agentz/{name}").into(),
        kind: WorkspaceKind::Worktree,
        thread_title: Some(format!("The {name} thread")),
        outcome,
        reason: reason.into(),
        bytes: 300 * 1024 * 1024,
    };
    let mut storage = storage();
    storage.cleanup.last_run = Some(CleanupReport {
        finished_at: crate::clock::now(),
        entries: vec![
            entry("done", CleanupOutcome::Removed, "Archived for 9 days"),
            entry(
                "wip",
                CleanupOutcome::Kept,
                "Has uncommitted changes (3 files)",
            ),
        ],
    });
    client.update(cx, |client, cx| client.set_storage_for_test(storage, cx));
    cx.run_until_parked();

    let click = |selector: &'static str, cx: &mut VisualTestContext| {
        let bounds = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is shown"));
        cx.simulate_click(bounds.center(), gpui::Modifiers::none());
        cx.run_until_parked();
    };
    let rules = |cx: &mut VisualTestContext| {
        client.read_with(cx, |client, _| client.storage().cleanup.rules.clone())
    };

    // Every rule starts off, so there's nothing to run.
    click("cleanup-now", cx);
    assert!(!requests.borrow().contains(&Request::CleanUpNow));
    assert!(cx.debug_bounds("cleanup-inactive-days").is_none());
    // Off, the inactive rule shows its switch alone, as the other switch rows do.
    let inactive = cx
        .debug_bounds("cleanup-inactive-control")
        .expect("the inactive rule's control");
    let deleted = cx
        .debug_bounds("cleanup-deleted")
        .expect("the deleted rule's switch");
    assert_eq!(inactive.size.width, deleted.size.width);
    assert_eq!(inactive.right(), deleted.right());

    click("cleanup-deleted", cx);
    assert!(rules(cx).deleted);
    click("cleanup-inactive", cx);
    assert_eq!(
        rules(cx).inactive_days,
        Some(CleanupRules::DEFAULT_INACTIVE_DAYS)
    );
    click("cleanup-more-days", cx);
    let chosen = CleanupRules {
        deleted: true,
        inactive_days: Some(CleanupRules::DEFAULT_INACTIVE_DAYS + 1),
        ..CleanupRules::default()
    };
    assert_eq!(rules(cx), chosen);
    let sent = client.read_with(cx, |client, _| client.sent_for_test());
    assert_eq!(sent.last(), Some(&Request::SetCleanupRules(chosen)));

    click("cleanup-now", cx);
    assert!(requests.borrow().contains(&Request::CleanUpNow));

    assert!(cx.debug_bounds("cleanup-entry-done").is_none());
    click("cleanup-report", cx);
    let done = cx
        .debug_bounds("cleanup-entry-done")
        .expect("the removed one is listed");
    let kept = cx
        .debug_bounds("cleanup-entry-wip")
        .expect("the kept one is listed");
    assert!(done.top() < kept.top());
    assert!(page.read_with(cx, |page, _| page.storage_page.error.is_none()));
}

/// Clean build output cleans every pasture and says what it freed; a pasture's broom, beside
/// its trash, cleans that one, and a worktree has none. The idle rule is picked from its menu.
#[gpui::test]
fn build_output_is_cleaned_from_its_row_and_each_pasture(cx: &mut TestAppContext) {
    let requests: Rc<RefCell<Vec<Request>>> = Rc::default();
    let client = cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        let requests = requests.clone();
        client.update(cx, |client, _| {
            client.answer_for_test(move |request| {
                requests.borrow_mut().push(request.clone());
                matches!(request, Request::CleanBuildOutput(_))
                    .then_some(Response::BuildOutputCleaned(150 * 1024 * 1024))
            })
        });
        crate::machines::init_for_test(vec![client.clone()], cx);
        client
    });
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    cx.simulate_resize(gpui::size(px(1100.), px(2000.)));
    page.update_in(cx, |page, window, cx| {
        page.select(Section::Storage, window, cx)
    });
    let mut storage = storage();
    storage.checkouts[0].build_bytes = 10 * 1024 * 1024;
    storage.checkouts[1].build_bytes = 100 * 1024 * 1024;
    storage.checkouts[2].build_bytes = 50 * 1024 * 1024;
    client.update(cx, |client, cx| client.set_storage_for_test(storage, cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("storage-cleanup").is_some());

    let click = |selector: &'static str, cx: &mut VisualTestContext| {
        let bounds = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is shown"));
        cx.simulate_click(bounds.center(), gpui::Modifiers::none());
        cx.run_until_parked();
    };
    click("clean-build-output", cx);
    assert!(requests.borrow().contains(&Request::CleanBuildOutput(None)));
    assert_eq!(
        page.read_with(cx, |page, _| page
            .storage_page
            .build_output_freed
            .get(&MachineId::Local)
            .copied()),
        Some(150 * 1024 * 1024)
    );

    // A pasture with changes can still lose its build output; a worktree has none to lose.
    assert!(cx.debug_bounds("storage-clean-checkout-wip").is_some());
    assert!(cx.debug_bounds("storage-clean-checkout-fix").is_none());
    let row = cx.debug_bounds("storage-checkout-old").expect("the row");
    cx.simulate_mouse_move(row.center(), None, gpui::Modifiers::none());
    let broom = cx
        .debug_bounds("storage-clean-checkout-old")
        .expect("the broom");
    let trash = cx
        .debug_bounds("storage-delete-checkout-old")
        .expect("the trash");
    assert!(broom.right() <= trash.left());
    assert_eq!(broom.top(), trash.top());
    click("storage-clean-checkout-old", cx);
    assert!(requests.borrow().contains(&Request::CleanBuildOutput(Some(
        "/data/pastures/agentz/old".into()
    ))));

    click("cleanup-build-output", cx);
    click("MENU_ITEM-After a week", cx);
    let rules = client.read_with(cx, |client, _| client.storage().cleanup.rules.clone());
    assert_eq!(rules.idle_build_output, IdleCleanup::AfterWeek);
    assert!(page.read_with(cx, |page, _| page.storage_page.error.is_none()));
}

/// Storage in a window of `width`, answering as `answer` does and leaving the rest waiting,
/// and what the page asks to confirm.
fn open_storage(
    width: Pixels,
    answer: impl Fn(&Request) -> Option<Response> + 'static,
    cx: &mut TestAppContext,
) -> (Rc<RefCell<Vec<ConfirmRequest>>>, &mut VisualTestContext) {
    let client = cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        client.update(cx, |client, _| {
            client.answer_for_test(answer);
            client.hold_unanswered_for_test();
        });
        crate::machines::init_for_test(vec![client.clone()], cx);
        client
    });
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    cx.simulate_resize(gpui::size(width, px(4000.)));
    let confirms: Rc<RefCell<Vec<ConfirmRequest>>> = Rc::default();
    cx.update(|_, cx| {
        let confirms = confirms.clone();
        cx.subscribe(&page, move |_, event: &SettingsPageEvent, _| {
            if let SettingsPageEvent::Confirm(request) = event {
                confirms.borrow_mut().push(request.clone());
            }
        })
        .detach();
    });
    page.update_in(cx, |page, window, cx| {
        page.select(Section::Storage, window, cx)
    });
    let mut storage = storage();
    storage.checkouts[1].build_bytes = 100 * 1024 * 1024;
    client.update(cx, |client, cx| client.set_storage_for_test(storage, cx));
    cx.run_until_parked();
    (confirms, cx)
}

/// A checkout's row says it's being deleted or cleaned in place of its buttons, and why it
/// couldn't be, with the sizes staying lined up.
#[gpui::test]
fn a_checkouts_row_says_what_is_done_to_it(cx: &mut TestAppContext) {
    let refuses = Rc::new(Cell::new(true));
    let (confirms, cx) = open_storage(
        px(1100.),
        {
            let refuses = refuses.clone();
            move |request| match request {
                Request::RemoveWorkspace { .. } if refuses.get() => {
                    Some(Response::WorkspaceRemoval(
                        WorkspaceRemoval::NeedsConfirmation("It has uncommitted changes.".into()),
                    ))
                }
                _ => None,
            }
        },
        cx,
    );
    let bounds = |selector: &'static str, cx: &mut VisualTestContext| {
        cx.debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is shown"))
    };
    let click = |button: &'static str, cx: &mut VisualTestContext| {
        let row = bounds("storage-checkout-old", cx);
        cx.simulate_mouse_move(row.center(), None, gpui::Modifiers::none());
        let button = bounds(button, cx);
        cx.simulate_click(button.center(), gpui::Modifiers::none());
        cx.run_until_parked();
    };
    let confirm = |cx: &mut VisualTestContext| {
        let request = confirms.borrow_mut().pop().expect("it asks first");
        cx.update(|window, cx| (request.on_confirm)(window, cx));
        cx.run_until_parked();
    };
    let size = bounds("storage-checkout-old-size", cx);
    for other in ["storage-agent-mock-size", "storage-registry-cache-size"] {
        assert_eq!(bounds(other, cx).right(), size.right(), "{other} lines up");
    }

    click("storage-delete-checkout-old", cx);
    confirm(cx);
    let failure = bounds("storage-failed-checkout-old", cx);
    assert!(failure.top() >= bounds("storage-checkout-old", cx).bottom());
    assert!(cx.debug_bounds("storage-error").is_none());

    refuses.set(false);
    click("storage-delete-checkout-old", cx);
    confirm(cx);
    assert!(cx.debug_bounds("storage-doing-checkout-old").is_some());
    for gone in [
        "storage-failed-checkout-old",
        "storage-delete-checkout-old",
        "storage-clean-checkout-old",
    ] {
        assert!(cx.debug_bounds(gone).is_none(), "{gone} is gone");
    }
    assert_eq!(
        bounds("storage-checkout-old-size", cx).right(),
        size.right()
    );
}

/// A pasture being cleaned says so on its row until the server answers.
#[gpui::test]
fn a_pasture_being_cleaned_says_so(cx: &mut TestAppContext) {
    let (_confirms, cx) = open_storage(px(1100.), |_| None, cx);
    let row = cx.debug_bounds("storage-checkout-old").expect("the row");
    cx.simulate_mouse_move(row.center(), None, gpui::Modifiers::none());
    let broom = cx
        .debug_bounds("storage-clean-checkout-old")
        .expect("the broom");
    cx.simulate_click(broom.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("storage-doing-checkout-old").is_some());
    assert!(cx.debug_bounds("storage-clean-checkout-old").is_none());
}

/// A touch screen has no hover to bring the trash up, so there a tap presses it as it is.
#[gpui::test]
fn a_tap_deletes_where_nothing_hovers(cx: &mut TestAppContext) {
    let (confirms, cx) = open_storage(px(390.), |_| None, cx);
    let trash = cx
        .debug_bounds("storage-delete-checkout-old")
        .expect("the trash");
    cx.simulate_click(trash.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    let request = confirms.borrow_mut().pop().expect("the trash was pressed");
    assert_eq!(request.title, "Delete the old pasture?");
}

#[test]
fn sizes_read_as_people_say_them() {
    assert_eq!(format_size(0), "0 B");
    assert_eq!(format_size(900), "900 B");
    assert_eq!(format_size(12 * 1024), "12 KB");
    assert_eq!(format_size(600 * 1024), "600 KB");
    assert_eq!(format_size(8_600_000), "8.2 MB");
    assert_eq!(format_size(402 * 1024 * 1024), "402 MB");
    assert_eq!(format_size(4_939_212_390), "4.6 GB");
    assert_eq!(format_size(12 * 1024 * 1024 * 1024), "12 GB");
    assert_eq!(version_major("v24.11.0"), "24");
}
