//! The sidebar's view tests: search, renaming, the cards and drafts listed, the shelves,
//! snoozing and lineage, driven headlessly. Dragging has its own, in `drag_tests`.

use std::time::{Duration, SystemTime};

use agentz_protocol::Request;
use gpui::{Bounds, Entity, Modifiers, Pixels, TestAppContext, VisualTestContext};
use projects::{Project, ProjectId, ProjectsSnapshot, Thread, ThreadId};
use serde_json::json;

use super::Sidebar;
use crate::machines::{MachineId, Machines, Scope, ThreadKey};
use crate::project_store::ProjectStore;
use crate::server_client::ServerClient;

pub(super) fn thread(id: u64, is_draft: bool, unsent_text: Option<&str>) -> Thread {
    serde_json::from_value(json!({
        "id": id,
        "project_id": 1,
        "title": format!("Thread {id}"),
        "agent_id": "mock",
        "is_draft": is_draft,
        "unsent_text": unsent_text,
    }))
    .expect("a thread")
}

pub(super) fn show(store: &Entity<ProjectStore>, threads: Vec<Thread>, cx: &mut VisualTestContext) {
    show_snapshot(
        store,
        ProjectsSnapshot {
            threads,
            ..Default::default()
        },
        cx,
    )
}

/// Shows `snapshot`, with the demo project its threads are in.
pub(super) fn show_snapshot(
    store: &Entity<ProjectStore>,
    snapshot: ProjectsSnapshot,
    cx: &mut VisualTestContext,
) {
    cx.update(|_, cx| {
        store.update(cx, |store, cx| {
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
                    ..snapshot
                },
                cx,
            )
        })
    });
    cx.run_until_parked();
}

pub(super) fn pinned(mut thread: Thread, order_key: &str) -> Thread {
    thread.pinned_at = Some(SystemTime::UNIX_EPOCH);
    thread.pin_order_key = Some(order_key.to_string());
    thread
}

/// Lets the cards that moved land (`card_motion.rs`), for a test that looks at where they end.
pub(super) fn settle(cx: &mut VisualTestContext) {
    cx.executor()
        .advance_clock(crate::slide_drag::SLIDE_DURATION);
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
}

pub(super) fn bounds(cx: &mut VisualTestContext, name: &'static str) -> Bounds<Pixels> {
    cx.debug_bounds(name)
        .unwrap_or_else(|| panic!("{name} is drawn"))
}

/// The requests that pin, unpin, arrange, archive, unarchive, snooze or wake threads.
pub(super) fn organizing_requests(cx: &mut VisualTestContext) -> Vec<Request> {
    cx.update(|_, cx| {
        let Some(client) = Machines::global(cx).read(cx).client(MachineId::Local, cx) else {
            return Vec::new();
        };
        client
            .read(cx)
            .sent_for_test()
            .into_iter()
            .filter(|request| {
                matches!(
                    request,
                    Request::PinThread { .. }
                        | Request::UnpinThread(_)
                        | Request::ReorderThreads { .. }
                        | Request::ArchiveThread(_)
                        | Request::UnarchiveThread(_)
                        | Request::SnoozeThread { .. }
                        | Request::WakeThread(_)
                )
            })
            .collect()
    })
}

pub(super) fn new_sidebar(
    cx: &mut TestAppContext,
) -> (
    Entity<Sidebar>,
    Entity<ProjectStore>,
    &mut VisualTestContext,
) {
    let store = cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        client.update(cx, |client, cx| client.set_online_for_test(cx));
        let store = client.read(cx).projects().clone();
        crate::machines::init_for_test(vec![client], cx);
        crate::sidebar::init(cx);
        store
    });
    let (sidebar, cx) = cx.add_window_view(|_, cx| Sidebar::new(cx));
    (sidebar, store, cx)
}

pub(super) fn open(sidebar: &Entity<Sidebar>, thread: u64, cx: &mut VisualTestContext) {
    sidebar.update(cx, |sidebar, cx| {
        sidebar.set_active_thread(
            Some(ThreadKey {
                machine: MachineId::Local,
                thread: ThreadId(thread),
            }),
            cx,
        )
    });
    cx.run_until_parked();
}

/// Asserts that `input` draws its cursor, at the end of its text, inside `selector`'s box.
fn assert_cursor_in_view(
    input: &Entity<text_input::TextInput>,
    selector: &'static str,
    cx: &mut VisualTestContext,
) {
    use gpui::EntityInputHandler as _;
    cx.run_until_parked();
    let cursor = input
        .update_in(cx, |input, window, cx| {
            let end = input.text().len();
            input.bounds_for_range(end..end, Bounds::default(), window, cx)
        })
        .expect("the input is laid out");
    let frame = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is shown"));
    assert!(
        frame.left() <= cursor.left() && cursor.left() < frame.right(),
        "the cursor {cursor:?} is outside {selector} {frame:?}"
    );
}

/// The search and a thread's rename follow the cursor past their end, as a browser's
/// field does, on one line.
#[gpui::test]
fn the_search_and_a_rename_follow_the_cursor(cx: &mut TestAppContext) {
    let (sidebar, store, cx) = new_sidebar(cx);
    show(&store, vec![thread(1, false, None)], cx);
    let long = "a title far longer than the sidebar has room for ".repeat(10);

    let search = sidebar.read_with(cx, |sidebar, _| sidebar.search.clone());
    let focus = search.read_with(cx, |search, cx| gpui::Focusable::focus_handle(search, cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    cx.simulate_input(&long);
    assert_cursor_in_view(&search, "sidebar-search", cx);
    search.update(cx, |search, cx| search.set_text("", cx));
    cx.run_until_parked();

    sidebar.update_in(cx, |sidebar, window, cx| {
        let key = ThreadKey {
            machine: MachineId::Local,
            thread: ThreadId(1),
        };
        sidebar.start_renaming(key, window, cx)
    });
    cx.run_until_parked();
    let one_line = cx
        .debug_bounds("sidebar-rename")
        .expect("the rename is shown")
        .size
        .height;
    cx.simulate_input(&long);
    let rename = sidebar.read_with(cx, |sidebar, _| sidebar.rename_input.clone());
    assert_cursor_in_view(&rename, "sidebar-rename", cx);
    let height = cx
        .debug_bounds("sidebar-rename")
        .expect("the rename is shown")
        .size
        .height;
    assert_eq!(height, one_line);
}

/// Long lists don't paint rows outside the view: scrolling to the middle leaves the first
/// card out of the element tree, and the same is true of the results replacing the list.
#[gpui::test]
fn long_thread_and_search_lists_draw_only_rows_in_view(cx: &mut TestAppContext) {
    let (sidebar, store, cx) = new_sidebar(cx);
    show(
        &store,
        (1..=30).map(|id| thread(id, false, None)).collect(),
        cx,
    );
    // With no activity times the cards are newest first: 30 at the top, 6 at row 24.
    assert!(cx.debug_bounds("thread-card-30").is_some());
    sidebar.update(cx, |sidebar, cx| {
        sidebar.thread_list.scroll_to_reveal_item(24);
        cx.notify();
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("thread-card-30").is_none());
    assert!(cx.debug_bounds("thread-card-6").is_some());

    sidebar.update(cx, |sidebar, cx| {
        sidebar
            .search
            .update(cx, |search, cx| search.set_text("Thread", cx));
        cx.notify();
    });
    cx.run_until_parked();
    sidebar.update(cx, |sidebar, cx| {
        sidebar
            .search_scroll
            .scroll_to_item_strict(24, gpui::ScrollStrategy::Top);
        cx.notify();
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("search-result-30").is_none());
    assert!(cx.debug_bounds("search-result-6").is_some());
}

/// Cards grow with the text size (Settings › Appearance › Text size): at a larger size, in
/// pixels, each card's last line ran into the next card.
#[gpui::test]
fn cards_grow_with_the_text_size(cx: &mut TestAppContext) {
    let (_sidebar, store, cx) = new_sidebar(cx);
    show(
        &store,
        vec![thread(1, false, None), thread(2, false, None)],
        cx,
    );
    let card_height = |cx: &mut VisualTestContext| {
        cx.debug_bounds("thread-card-2")
            .expect("the first card")
            .size
            .height
    };
    let default_height = card_height(cx);
    // 24 px text, the largest: the window's rem follows it (`text_size::apply`).
    cx.update(|window, _| {
        window.set_rem_size(gpui::px(24. * 16. / 14.));
        window.refresh();
    });
    cx.run_until_parked();
    let larger_height = card_height(cx);
    assert!(
        larger_height > default_height * 1.5,
        "{larger_height:?} after {default_height:?}"
    );
    let first = cx.debug_bounds("thread-card-2").expect("the first card");
    let second = cx.debug_bounds("thread-card-1").expect("the second card");
    assert!(second.top() >= first.bottom(), "{second:?} under {first:?}");
}

/// The search ignores accents, as t3code's `foldSearchText`: "tim" finds "Tìm kiếm".
#[gpui::test]
fn the_search_ignores_accents(cx: &mut TestAppContext) {
    let (sidebar, store, cx) = new_sidebar(cx);
    let mut accented = thread(1, false, None);
    accented.title = "Tìm kiếm".into();
    show(&store, vec![accented, thread(2, false, None)], cx);

    let search = sidebar.read_with(cx, |sidebar, _| sidebar.search.clone());
    let focus = search.read_with(cx, |search, cx| gpui::Focusable::focus_handle(search, cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    cx.simulate_input("tim KIEM");
    cx.run_until_parked();
    assert!(cx.debug_bounds("search-result-1").is_some());
    assert!(cx.debug_bounds("search-result-2").is_none());
}

/// A thread's agent icon sits on its account's color while the agent has another account,
/// and only once that account has a color. The details name the account meanwhile.
#[gpui::test]
fn colors_a_threads_agent_icon_by_its_account(cx: &mut TestAppContext) {
    use agentz_protocol::accounts::{AccountChange, AgentAccounts};
    use agentz_protocol::agents::AgentId;

    use super::parts::thread_account_color;
    use crate::controls::account_fill_color;

    let (sidebar, _, cx) = new_sidebar(cx);
    let account_in_details = |thread: &Thread, cx: &mut VisualTestContext| {
        sidebar.read_with(cx, |sidebar, cx| {
            sidebar
                .thread_details(MachineId::Local, thread, None, cx)
                .account
                .map(|account| account.name)
        })
    };
    let set_accounts = |accounts: &AgentAccounts, cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let client = Machines::global(cx)
                .read(cx)
                .client(MachineId::Local, cx)
                .expect("this Mac's client");
            client.update(cx, |client, cx| {
                client.set_accounts_for_test([(AgentId::new("mock"), accounts.clone())].into(), cx)
            });
        });
    };
    let color_of = |thread: &Thread, cx: &mut VisualTestContext| {
        cx.update(|_, cx| thread_account_color(MachineId::Local, thread, cx))
    };
    let green = "#16a34a";

    let mut accounts = AgentAccounts::default();
    // From when agents ran on their own login: it's on no account.
    let outside = thread(1, false, None);
    set_accounts(&accounts, cx);
    assert_eq!(color_of(&outside, cx), None);
    assert_eq!(account_in_details(&outside, cx), None);

    let work = accounts.add();
    let side = accounts.add();
    accounts
        .change(Some(work), AccountChange::SetColor(Some(green.into())))
        .expect("color");
    accounts
        .change(Some(side), AccountChange::SetColor(None))
        .expect("no color");
    accounts
        .change(Some(work), AccountChange::Rename(Some("Work".into())))
        .expect("name");
    set_accounts(&accounts, cx);
    let mut on_work = thread(2, false, None);
    on_work.account = Some(work);
    let mut on_side = thread(3, false, None);
    on_side.account = Some(side);
    assert!(account_fill_color(green).is_some());
    assert_eq!(color_of(&outside, cx), None);
    assert_eq!(color_of(&on_work, cx), account_fill_color(green));
    assert_eq!(color_of(&on_side, cx), None);
    assert_eq!(
        account_in_details(&outside, cx).as_deref(),
        Some("External")
    );
    assert_eq!(account_in_details(&on_work, cx).as_deref(), Some("Work"));
    // Named even without a color.
    assert_eq!(
        account_in_details(&on_side, cx).as_deref(),
        Some("New account")
    );

    // A terminal thread has no agent, so no account.
    let mut terminal = thread(4, false, None);
    terminal.agent_id = None;
    assert_eq!(color_of(&terminal, cx), None);
    assert_eq!(account_in_details(&terminal, cx), None);
}

/// A chat, last active `minutes_ago` minutes ago.
fn chat(id: u64, minutes_ago: u64) -> Thread {
    let mut thread = thread(id, false, None);
    thread.project_id = ProjectId::CHATS;
    thread.last_activity_at = Some(crate::clock::now() - Duration::from_secs(minutes_ago * 60));
    thread
}

/// With the setting on, threads whose agents work and need nothing from the user fold into
/// a Working group, as t3code's Working shelf does. Pinned ones, and one that's blocked on
/// a permission, stay among the cards.
#[gpui::test]
fn working_threads_group_under_working_when_asked(cx: &mut TestAppContext) {
    let (_, store, cx) = new_sidebar(cx);
    let shown = |name: &'static str, cx: &mut VisualTestContext| cx.debug_bounds(name).is_some();
    let set_grouping = |on: bool, cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            crate::app_settings::AppSettingsStore::global(cx).update(cx, |store, cx| {
                store.update(|settings| settings.working_group = on, cx)
            })
        });
        cx.run_until_parked();
    };
    let mut archived = thread(5, false, None);
    archived.archived_at = Some(crate::clock::now());
    show_snapshot(
        &store,
        ProjectsSnapshot {
            threads: vec![
                thread(1, false, None),
                thread(2, false, None),
                pinned(thread(3, false, None), "a"),
                thread(4, false, None),
                archived,
            ],
            working_threads: vec![ThreadId(2), ThreadId(3), ThreadId(4)],
            blocked_threads: vec![ThreadId(4)],
            ..Default::default()
        },
        cx,
    );
    // Off by default: every card is where it was.
    for card in [
        "thread-card-1",
        "thread-card-2",
        "thread-card-3",
        "thread-card-4",
    ] {
        assert!(shown(card, cx));
    }
    assert!(!shown("working-group-toggle", cx));

    set_grouping(true, cx);
    assert!(shown("working-group-toggle", cx));
    let header = bounds(cx, "working-group-toggle");
    let archived = bounds(cx, "archived-shelf-toggle");
    // Every shelf header fills the sidebar width so its count and chevron align at the right.
    assert_eq!(header.size.width, archived.size.width);
    assert_eq!(header.right(), archived.right());
    // Thread 2 works freely, so it's in the bottom Working shelf above Archived; the others
    // stay in the top list.
    assert!(bounds(cx, "thread-card-2").top() > header.top());
    assert!(bounds(cx, "thread-card-2").bottom() <= archived.top());
    assert!(bounds(cx, "thread-card-1").top() < header.top());
    assert!(bounds(cx, "thread-card-3").top() < header.top());
    assert!(bounds(cx, "thread-card-4").top() < header.top());

    // Collapsing shifts the bottom-anchored Working header down toward Archived.
    cx.simulate_click(header.center(), Modifiers::none());
    assert!(!shown("thread-card-2", cx));
    let collapsed_header = bounds(cx, "working-group-toggle");
    assert!(collapsed_header.top() > header.top());
    cx.simulate_click(collapsed_header.center(), Modifiers::none());
    assert!(shown("thread-card-2", cx));
    show_snapshot(
        &store,
        ProjectsSnapshot {
            threads: vec![thread(1, false, None), thread(2, false, None)],
            ..Default::default()
        },
        cx,
    );
    assert!(!shown("working-group-toggle", cx));
    assert!(shown("thread-card-2", cx));
}

/// What the browser tab's red number counts and a phone's banner names: every thread waiting on
/// the user, one whose turn stopped at a block too, though the sidebar shows another project's.
#[gpui::test]
fn threads_waiting_on_the_user_count_whatever_the_sidebar_shows(cx: &mut TestAppContext) {
    let (_sidebar, store, cx) = new_sidebar(cx);
    let mut archived = thread(4, false, None);
    archived.archived_at = Some(crate::clock::now());
    let mut stopped = thread(2, false, None);
    let snapshot = |stopped: &Thread| ProjectsSnapshot {
        threads: vec![
            thread(1, false, None),
            stopped.clone(),
            chat(3, 5),
            archived.clone(),
            thread(5, false, None),
        ],
        blocked_threads: vec![ThreadId(1), ThreadId(4)],
        awaiting_input_threads: vec![ThreadId(3)],
        ..ProjectsSnapshot::default()
    };
    show_snapshot(&store, snapshot(&stopped), cx);
    stopped.completed_at = Some(crate::clock::now());
    stopped.stopped_at_block = true;
    show_snapshot(&store, snapshot(&stopped), cx);
    let waiting = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let machines = Machines::global(cx).read(cx);
            let mut waiting: Vec<u64> = machines
                .waiting_threads(cx)
                .map(|(_, _, thread)| thread.id.0)
                .collect();
            waiting.sort();
            waiting
        })
    };
    assert_eq!(waiting(cx), [1, 2, 3]);
    cx.update(|_, cx| Machines::set_scope(Scope::Chats, cx));
    cx.run_until_parked();
    assert_eq!(waiting(cx), [1, 2, 3]);

    // The tab counts the rest as the sidebar shows them: work waited for is work, and a turn
    // that ended counts until it's seen.
    stopped.stopped_at_block = false;
    let mut standing = snapshot(&stopped);
    standing.working_threads = vec![ThreadId(4), ThreadId(5)];
    standing.waiting_threads = vec![ThreadId(3)];
    standing.awaiting_input_threads = Vec::new();
    show_snapshot(&store, standing, cx);
    let counts = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let counts = Machines::global(cx).read(cx).thread_counts(cx);
            (counts.waiting, counts.working, counts.finished)
        })
    };
    assert_eq!(counts(cx), (1, 2, 1));
    store.update(cx, |store, cx| store.mark_viewed(ThreadId(2), cx));
    assert_eq!(counts(cx), (1, 2, 0));
}

/// Chats are cards among the threads, by when they were last active, archived and snoozed
/// as threads are. Picking Chats shows only them; turned off, they're hidden everywhere and
/// kept.
#[gpui::test]
fn chats_are_cards_among_the_threads(cx: &mut TestAppContext) {
    let (sidebar, store, cx) = new_sidebar(cx);
    let shown = |name: &'static str, cx: &mut VisualTestContext| cx.debug_bounds(name).is_some();
    let mut project_thread = thread(1, false, None);
    project_thread.last_activity_at = Some(crate::clock::now() - Duration::from_secs(150));
    let mut archived = chat(4, 10);
    archived.archived_at = Some(crate::clock::now());
    show(
        &store,
        vec![project_thread, chat(2, 1), chat(3, 5), archived],
        cx,
    );
    let listed = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let machines = Machines::global(cx).read(cx);
            let ids = |threads: Vec<(MachineId, Thread)>| {
                threads
                    .into_iter()
                    .map(|(_, thread)| thread.id.0)
                    .collect::<Vec<_>>()
            };
            (
                ids(machines.active_threads(cx)),
                ids(machines.archived_threads(cx)),
            )
        })
    };
    let set_scope = |scope: Scope, cx: &mut VisualTestContext| {
        cx.update(|_, cx| Machines::set_scope(scope, cx));
        cx.run_until_parked();
    };

    assert_eq!(listed(cx), (vec![2, 1, 3], vec![4]));
    assert!(shown("thread-card-1", cx));
    assert!(shown("thread-card-2", cx));
    hover_on("thread-card-2", cx);
    assert!(shown("snooze-thread-2", cx));

    set_scope(Scope::Chats, cx);
    assert_eq!(listed(cx), (vec![2, 3], vec![4]));
    assert!(!shown("thread-card-1", cx));
    assert!(shown("thread-card-2", cx));
    let key = cx.update(|_, cx| {
        Machines::global(cx).read(cx).project_groups(cx)[0]
            .key
            .clone()
    });
    set_scope(Scope::Group(key), cx);
    assert_eq!(listed(cx), (vec![1], vec![]));

    // Off, Chats shows every project, without them.
    set_scope(Scope::Chats, cx);
    let set_chats = |chats: bool, cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            crate::app_settings::AppSettingsStore::global(cx).update(cx, |store, cx| {
                store.update(|settings| settings.chats = chats, cx)
            })
        });
        cx.run_until_parked();
    };
    set_chats(false, cx);
    assert_eq!(listed(cx), (vec![1], vec![]));
    sidebar.update(cx, |sidebar, cx| {
        sidebar
            .search
            .update(cx, |search, cx| search.set_text("Thread", cx))
    });
    cx.run_until_parked();
    assert!(!shown("search-result-2", cx));
    assert!(shown("search-result-1", cx));
    set_chats(true, cx);
    assert!(shown("search-result-2", cx));
    assert_eq!(listed(cx), (vec![2, 3], vec![4]));
}

#[gpui::test]
fn drafts_list_above_threads_once_something_is_typed(cx: &mut TestAppContext) {
    let (sidebar, store, cx) = new_sidebar(cx);
    let shown = |name: &'static str, cx: &mut VisualTestContext| cx.debug_bounds(name).is_some();
    show(
        &store,
        vec![
            thread(1, true, Some("Fix the login\nand the logout")),
            thread(2, true, None),
            thread(3, false, Some("Half typed")),
            thread(4, false, None),
        ],
        cx,
    );
    // A draft is a row once something is typed, and never a card.
    assert!(shown("draft-row-1", cx));
    assert!(shown("draft-badge-1", cx));
    assert!(!shown("thread-card-1", cx));
    assert!(!shown("draft-row-2", cx));
    assert!(!shown("thread-card-2", cx));
    // A thread with unsent text is marked Draft, unless it's open.
    assert!(shown("draft-badge-3", cx));
    assert!(!shown("draft-badge-4", cx));
    open(&sidebar, 3, cx);
    assert!(!shown("draft-badge-3", cx));

    // The open draft keeps its row.
    open(&sidebar, 1, cx);
    assert!(shown("draft-row-1", cx));

    // A draft typed in without leaving it has no row until it's left.
    open(&sidebar, 2, cx);
    show(
        &store,
        vec![
            thread(1, true, Some("Fix the login")),
            thread(2, true, Some("New idea")),
            thread(3, false, Some("Half typed")),
            thread(4, false, None),
        ],
        cx,
    );
    assert!(!shown("draft-row-2", cx));
    open(&sidebar, 4, cx);
    assert!(shown("draft-row-2", cx));

    // Its first message makes it a thread.
    show(
        &store,
        vec![
            thread(1, true, Some("Fix the login")),
            thread(2, false, None),
            thread(3, false, Some("Half typed")),
            thread(4, false, None),
        ],
        cx,
    );
    assert!(!shown("draft-row-2", cx));
    assert!(shown("thread-card-2", cx));
}

/// Picking another account or agent for a draft makes it again: the new draft opens in its
/// place with its text, and the old one is deleted. The old one isn't listed meanwhile,
/// while the server deletes it, or its row would flash above the cards.
#[gpui::test]
fn a_draft_made_again_isnt_listed_while_its_deleted(cx: &mut TestAppContext) {
    let (sidebar, store, cx) = new_sidebar(cx);
    let shown = |name: &'static str, cx: &mut VisualTestContext| cx.debug_bounds(name).is_some();
    show(
        &store,
        vec![thread(1, true, None), thread(3, false, None)],
        cx,
    );
    open(&sidebar, 1, cx);
    show(
        &store,
        vec![
            thread(1, true, Some("Fix the login")),
            thread(2, true, None),
            thread(3, false, None),
        ],
        cx,
    );
    cx.update(|_, cx| {
        sidebar.update(cx, |sidebar, cx| {
            sidebar.set_active_thread(
                Some(ThreadKey {
                    machine: MachineId::Local,
                    thread: ThreadId(2),
                }),
                cx,
            )
        });
        store.update(cx, |store, cx| store.delete_thread(ThreadId(1), cx));
    });
    cx.run_until_parked();
    assert!(!shown("draft-row-1", cx));
    assert!(shown("thread-card-3", cx));
    let sent = cx.update(|_, cx| {
        Machines::global(cx)
            .read(cx)
            .client(MachineId::Local, cx)
            .map(|client| client.read(cx).sent_for_test())
            .unwrap_or_default()
    });
    assert!(sent.contains(&Request::DeleteThread(ThreadId(1))));
}

/// The list draws a page of the archived threads, newest archived first, and none while
/// Archived is folded; the count is of all of them.
#[gpui::test]
fn archived_threads_come_a_page_at_a_time(cx: &mut TestAppContext) {
    let (_sidebar, store, cx) = new_sidebar(cx);
    let archived = |id: u64, seconds: u64| {
        let mut thread = thread(id, false, None);
        thread.archived_at = Some(SystemTime::UNIX_EPOCH + Duration::from_secs(seconds));
        thread
    };
    show_snapshot(
        &store,
        ProjectsSnapshot {
            threads: vec![
                thread(1, false, None),
                archived(2, 10),
                archived(3, 30),
                archived(4, 20),
            ],
            ..Default::default()
        },
        cx,
    );
    let ids = |page: Vec<(MachineId, Thread)>| -> Vec<u64> {
        page.into_iter().map(|(_, thread)| thread.id.0).collect()
    };
    cx.update(|_, cx| {
        let machines = Machines::global(cx).read(cx);
        let (count, page) = machines.archived_page(0, cx);
        assert_eq!((count, ids(page)), (3, vec![]));
        let (count, page) = machines.archived_page(2, cx);
        assert_eq!((count, ids(page)), (3, vec![3, 4]));
        assert_eq!(ids(machines.archived_threads(cx)), [3, 4, 2]);
    });
}

fn click_on(name: &'static str, cx: &mut VisualTestContext) {
    let target = bounds(cx, name);
    cx.simulate_click(target.center(), Modifiers::none());
    cx.run_until_parked();
}

pub(super) fn hover_on(name: &'static str, cx: &mut VisualTestContext) {
    let target = bounds(cx, name);
    cx.simulate_mouse_move(target.center(), None, Modifiers::none());
}

pub(super) fn archived(mut thread: Thread) -> Thread {
    thread.archived_at = Some(crate::clock::now());
    thread
}

pub(super) fn snoozed(mut thread: Thread, until: SystemTime) -> Thread {
    thread.snoozed_until = Some(until);
    thread.snoozed_at = Some(crate::clock::now());
    thread
}

/// t3code's clock on a card opens the snooze menu. A preset sends the card to the folded
/// Snoozed shelf, and the notice's Undo brings it back; the notice goes on its own a while
/// after.
#[gpui::test]
fn a_cards_clock_snoozes_it_and_undo_brings_it_back(cx: &mut TestAppContext) {
    let (_, store, cx) = new_sidebar(cx);
    show(
        &store,
        vec![thread(1, false, None), thread(2, false, None)],
        cx,
    );
    assert!(cx.debug_bounds("snoozed-shelf-toggle").is_none());

    let before = crate::clock::now();
    hover_on("thread-card-1", cx);
    click_on("snooze-thread-1", cx);
    click_on("snooze-after-60", cx);
    let after = crate::clock::now();
    let requests = organizing_requests(cx);
    let [Request::SnoozeThread { thread_id, until }] = requests.as_slice() else {
        panic!("one snooze: {requests:?}");
    };
    assert_eq!(*thread_id, ThreadId(1));
    let hour = Duration::from_secs(60 * 60);
    assert!(before + hour <= *until && *until <= after + hour);
    settle(cx);
    assert!(cx.debug_bounds("thread-card-1").is_none());
    assert!(cx.debug_bounds("snoozed-shelf-toggle").is_some());
    assert!(cx.debug_bounds("snoozed-row-1").is_none());
    assert!(cx.debug_bounds("undo-notice").is_some());

    click_on("undo-thread-actions", cx);
    assert_eq!(
        &organizing_requests(cx)[1..],
        [Request::WakeThread(ThreadId(1))]
    );
    assert!(cx.debug_bounds("thread-card-1").is_some());
    assert!(cx.debug_bounds("snoozed-shelf-toggle").is_none());
    assert!(cx.debug_bounds("undo-notice").is_none());
    // Woken by hand, it isn't marked Woke.
    assert!(cx.debug_bounds("woke-mark-1").is_none());

    hover_on("thread-card-2", cx);
    click_on("snooze-thread-2", cx);
    click_on("snooze-tomorrow-09:00", cx);
    settle(cx);
    assert!(cx.debug_bounds("thread-card-2").is_none());
    assert!(cx.debug_bounds("undo-notice").is_some());
    cx.executor().advance_clock(super::undo::UNDO_DURATION);
    cx.run_until_parked();
    assert!(cx.debug_bounds("undo-notice").is_none());
    assert!(cx.debug_bounds("thread-card-2").is_none());
}

/// The menu lists the options in Settings and always Indefinitely, over Custom….
#[gpui::test]
fn the_snooze_menu_has_the_users_options_and_indefinitely(cx: &mut TestAppContext) {
    use crate::app_settings::{AppSettingsStore, SnoozeOption};

    let (_, store, cx) = new_sidebar(cx);
    show(&store, vec![thread(1, false, None)], cx);
    cx.update(|_, cx| {
        AppSettingsStore::global(cx).update(cx, |store, cx| {
            store.update(
                |settings| settings.snooze_options = vec![SnoozeOption::After { minutes: 90 }],
                cx,
            )
        })
    });
    hover_on("thread-card-1", cx);
    click_on("snooze-thread-1", cx);
    assert!(cx.debug_bounds("snooze-after-60").is_none());
    let option = bounds(cx, "snooze-after-90");
    let indefinitely = bounds(cx, "snooze-indefinitely");
    assert!(option.bottom() <= indefinitely.top());
    assert!(indefinitely.bottom() <= bounds(cx, "snooze-custom").top());
    click_on("snooze-indefinitely", cx);
    assert_eq!(
        organizing_requests(cx),
        [Request::SnoozeThread {
            thread_id: ThreadId(1),
            until: projects::indefinitely(),
        }]
    );
}

/// t3code's undo for archiving and unpinning: the notice counts the latest run of one kind,
/// and Undo puts the threads back where they were, pinned again at their place and snoozed
/// again until they'd have woken.
#[gpui::test]
fn undo_puts_archived_and_unpinned_threads_back(cx: &mut TestAppContext) {
    let (_, store, cx) = new_sidebar(cx);
    let hour_from_now = crate::clock::now() + Duration::from_secs(60 * 60);
    let mut arranged = thread(2, false, None);
    arranged.active_order_key = Some("m".into());
    show(
        &store,
        vec![
            snoozed(pinned(thread(1, false, None), "g"), hour_from_now),
            arranged,
            pinned(thread(3, false, None), "t"),
        ],
        cx,
    );
    let undo_notice_text = |cx: &mut VisualTestContext| cx.debug_bounds("undo-notice").is_some();

    hover_on("thread-card-2", cx);
    click_on("archive-thread-2", cx);
    assert!(undo_notice_text(cx));
    hover_on("thread-card-3", cx);
    click_on("unpin-thread-3", cx);
    let sent = organizing_requests(cx).len();

    // The latest run, the unpin, goes first; the archive's notice stays until it's undone.
    click_on("undo-thread-actions", cx);
    assert_eq!(
        organizing_requests(cx)[sent..],
        [Request::PinThread {
            thread_id: ThreadId(3),
            order_key: Some("t".into()),
        }]
    );
    assert!(undo_notice_text(cx));
    click_on("undo-thread-actions", cx);
    assert_eq!(
        organizing_requests(cx)[sent + 1..],
        [
            Request::UnarchiveThread(ThreadId(2)),
            Request::ReorderThreads {
                section: projects::ThreadSection::Active,
                keys: vec![(ThreadId(2), "m".into())],
            },
        ]
    );
    assert!(!undo_notice_text(cx));
    assert!(cx.debug_bounds("thread-card-2").is_some());

    // A pinned, snoozed thread archived comes back pinned and snoozed.
    store.update(cx, |store, cx| store.archive_thread(ThreadId(1), cx));
    cx.run_until_parked();
    let sent = organizing_requests(cx).len();
    click_on("undo-thread-actions", cx);
    assert_eq!(
        organizing_requests(cx)[sent..],
        [
            Request::UnarchiveThread(ThreadId(1)),
            Request::PinThread {
                thread_id: ThreadId(1),
                order_key: Some("g".into()),
            },
            Request::SnoozeThread {
                thread_id: ThreadId(1),
                until: hour_from_now,
            },
        ]
    );
    assert!(!undo_notice_text(cx));
}

/// The shelves rest at the bottom while the sidebar is dragged wider or narrower: its spacer
/// keeps its height then, rather than starting from none each frame and drawing the shelves
/// up under the cards first; a shorter list takes back what it lost.
#[test]
fn the_shelf_spacer_keeps_its_height_as_the_sidebar_resizes() {
    use super::thread_list_rows::spacing_after_resize;
    use gpui::{point, px, size};
    let frame =
        |width: f32, height: f32| Bounds::new(point(px(0.), px(0.)), size(px(width), px(height)));
    let before = Some(frame(320., 700.));
    assert_eq!(
        spacing_after_resize(px(200.), before, frame(280., 700.)),
        None
    );
    assert_eq!(
        spacing_after_resize(px(200.), before, frame(360., 760.)),
        None
    );
    assert_eq!(
        spacing_after_resize(px(200.), before, frame(320., 650.)),
        Some(px(150.))
    );
    assert_eq!(
        spacing_after_resize(px(30.), before, frame(320., 650.)),
        Some(px(0.))
    );
    assert_eq!(
        spacing_after_resize(px(0.), before, frame(320., 650.)),
        None
    );
    assert_eq!(
        spacing_after_resize(px(200.), None, frame(320., 650.)),
        None
    );
}

/// t3code's Snoozed shelf: folded at first, keeping the open thread's row; open, the
/// soonest to wake first, and a row's Wake Now brings its thread back to the cards.
#[gpui::test]
fn snoozed_threads_wait_on_their_shelf_until_woken(cx: &mut TestAppContext) {
    let (sidebar, store, cx) = new_sidebar(cx);
    let now = crate::clock::now();
    let hour = Duration::from_secs(60 * 60);
    show(
        &store,
        vec![
            snoozed(thread(1, false, None), now + 3 * hour),
            snoozed(thread(2, false, None), now + hour),
            thread(3, false, None),
            snoozed(thread(4, false, None), projects::indefinitely()),
        ],
        cx,
    );
    assert!(cx.debug_bounds("thread-card-1").is_none());
    assert!(cx.debug_bounds("thread-card-2").is_none());
    let card = bounds(cx, "thread-card-3");
    let header = bounds(cx, "snoozed-shelf-toggle");
    assert!(card.bottom() <= header.top());
    assert!(cx.debug_bounds("snoozed-row-1").is_none());

    open(&sidebar, 1, cx);
    assert!(cx.debug_bounds("snoozed-row-1").is_some());
    assert!(cx.debug_bounds("snoozed-row-2").is_none());

    // The shelf rests at the bottom, so the row moved its header up.
    click_on("snoozed-shelf-toggle", cx);
    let row = bounds(cx, "snoozed-row-2");
    assert!(row.top() < bounds(cx, "snoozed-row-1").top());
    // With no time to come back at, last.
    assert!(bounds(cx, "snoozed-row-1").top() < bounds(cx, "snoozed-row-4").top());

    cx.simulate_mouse_move(row.center(), None, Modifiers::none());
    click_on("wake-thread-2", cx);
    assert_eq!(organizing_requests(cx), [Request::WakeThread(ThreadId(2))]);
    assert!(cx.debug_bounds("thread-card-2").is_some());
    assert!(cx.debug_bounds("snoozed-row-2").is_none());
    assert!(cx.debug_bounds("woke-mark-2").is_none());
}

/// A thread back from its snooze, on time or early because a turn finished, is on the
/// cards marked Woke until the mark is clicked, which stays among the buttons under the
/// mouse.
#[gpui::test]
fn a_woken_thread_is_marked_until_its_mark_is_clicked(cx: &mut TestAppContext) {
    let (_, store, cx) = new_sidebar(cx);
    let now = crate::clock::now();
    let hour = Duration::from_secs(60 * 60);
    let mut on_time = snoozed(thread(1, false, None), now - Duration::from_secs(60));
    on_time.snoozed_at = Some(now - hour);
    let mut finished = snoozed(thread(2, false, None), now + hour);
    finished.snoozed_at = Some(now - Duration::from_secs(60));
    finished.completed_at = Some(now);
    show(&store, vec![on_time, finished, thread(3, false, None)], cx);
    assert!(cx.debug_bounds("snoozed-shelf-toggle").is_none());
    assert!(cx.debug_bounds("woke-mark-1").is_some());
    assert!(cx.debug_bounds("woke-mark-2").is_some());
    assert!(cx.debug_bounds("woke-mark-3").is_none());

    hover_on("thread-card-1", cx);
    click_on("woke-button-1", cx);
    assert_eq!(organizing_requests(cx), [Request::WakeThread(ThreadId(1))]);
    assert!(cx.debug_bounds("woke-mark-1").is_none());
    assert!(cx.debug_bounds("woke-mark-2").is_some());
}

/// A subthread of thread 1, running until it's given an end.
pub(super) fn subthread(id: u64, end: Option<projects::TaskEnd>) -> Thread {
    let mut thread = thread(id, false, None);
    let mut task: projects::Task =
        serde_json::from_value(json!({"parent": 1, "prompt": "Look around"})).expect("a task");
    task.outcome = end.map(|end| projects::TaskOutcome {
        summary_cut: false,
        end,
        summary: None,
        ended_at: crate::clock::now(),
    });
    thread.task = Some(task);
    thread
}

/// A subchat of thread 1.
fn subchat(id: u64) -> Thread {
    let mut thread = thread(id, false, None);
    thread.subchat = Some(projects::Subchat {
        parent: ThreadId(1),
        entries: 0,
    });
    thread
}

/// Delete's question names what goes with the thread: the threads under it, archived ones
/// too, and a chat's folder.
#[gpui::test]
fn deleting_a_thread_names_what_goes_with_it(cx: &mut TestAppContext) {
    let (_, store, cx) = new_sidebar(cx);
    let mut archived = subchat(5);
    archived.archived_at = Some(SystemTime::UNIX_EPOCH);
    let mut chat = thread(6, false, None);
    chat.project_id = projects::ProjectId::CHATS;
    chat.workspace = Some("/tmp/chats/hello".into());
    show(
        &store,
        vec![
            thread(1, false, None),
            subthread(2, None),
            subthread(3, None),
            archived,
            chat,
            thread(7, false, None),
        ],
        cx,
    );
    let detail = |id: u64, cx: &mut VisualTestContext| {
        store.read_with(cx, |store, cx| {
            super::delete_thread_detail(store, ThreadId(id), cx)
        })
    };
    assert_eq!(
        detail(1, cx),
        "The thread, its 2 subthreads, 1 subchat and their conversations will be removed. This \
         can't be undone."
    );
    assert_eq!(
        detail(7, cx),
        "The thread and its conversation will be removed. This can't be undone."
    );
    assert!(detail(6, cx).contains("Its folder goes too, with the files in it"));
}

/// t3code's `delegatedUnderParent`: subthreads, the agent's own subagents and subchats
/// open from their parent's lineage in the inspector, so the sidebar lists none of them,
/// neither as cards nor as rows under their parent's.
#[gpui::test]
fn subthreads_and_subchats_arent_listed(cx: &mut TestAppContext) {
    let (_, store, cx) = new_sidebar(cx);
    let mut own = subthread(3, None);
    if let Some(task) = own.task.as_mut() {
        task.agent_session = Some("subagent-session".into());
    }
    let mut subchat_draft = subchat(5);
    subchat_draft.is_draft = true;
    subchat_draft.unsent_text = Some("Typed".into());
    show(
        &store,
        vec![
            thread(1, false, None),
            subthread(2, None),
            own,
            subchat(4),
            subchat_draft,
        ],
        cx,
    );
    assert!(cx.debug_bounds("thread-card-1").is_some());
    for name in [
        "thread-card-2",
        "thread-card-3",
        "thread-card-4",
        "draft-row-5",
        "thread-card-5",
    ] {
        assert!(cx.debug_bounds(name).is_none(), "{name} isn't listed");
    }
}

/// Archived subthreads and subchats stay off the Archived shelf and out of its count, as
/// they're off the list unarchived; search still finds an archived subchat.
#[gpui::test]
fn archived_subthreads_and_subchats_arent_on_the_archived_shelf(cx: &mut TestAppContext) {
    let (sidebar, store, cx) = new_sidebar(cx);
    let archive = |mut thread: Thread, seconds: u64| {
        thread.archived_at = Some(SystemTime::UNIX_EPOCH + Duration::from_secs(seconds));
        thread
    };
    show(
        &store,
        vec![
            archive(thread(1, false, None), 10),
            archive(subthread(2, Some(projects::TaskEnd::Completed)), 20),
            archive(subchat(3), 30),
            archive(thread(4, false, None), 40),
        ],
        cx,
    );
    cx.update(|_, cx| {
        let machines = Machines::global(cx).read(cx);
        let ids = |page: Vec<(MachineId, Thread)>| -> Vec<u64> {
            page.into_iter().map(|(_, thread)| thread.id.0).collect()
        };
        let (count, page) = machines.archived_page(usize::MAX, cx);
        assert_eq!((count, ids(page)), (2, vec![4, 1]));
    });
    sidebar.update(cx, |sidebar, cx| {
        sidebar
            .search
            .update(cx, |search, cx| search.set_text("Thread 3", cx))
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("search-result-3").is_some());
}

/// With a subthread or a subchat open, its parent's card is the one marked, and the open
/// card keeps its count of subthreads once they're done.
#[gpui::test]
fn an_open_subthread_or_subchat_marks_its_parents_card(cx: &mut TestAppContext) {
    let (sidebar, store, cx) = new_sidebar(cx);
    show(
        &store,
        vec![
            thread(1, false, None),
            thread(9, false, None),
            subthread(2, Some(projects::TaskEnd::Completed)),
            subchat(3),
        ],
        cx,
    );
    let parent = ThreadKey {
        machine: MachineId::Local,
        thread: ThreadId(1),
    };
    assert!(cx.debug_bounds("subagents-badge-1").is_none());

    open(&sidebar, 2, cx);
    assert_eq!(
        sidebar.read_with(cx, |sidebar, _| sidebar.active_thread),
        Some(parent)
    );
    assert!(cx.debug_bounds("subagents-badge-1").is_some());

    open(&sidebar, 3, cx);
    assert_eq!(
        sidebar.read_with(cx, |sidebar, _| sidebar.active_thread),
        Some(parent)
    );

    open(&sidebar, 9, cx);
    assert!(cx.debug_bounds("subagents-badge-1").is_none());
}

/// t3code's subagents badge: a parent's card counts its running subthreads, the agent's
/// own subagents among them, and the badge goes once they're done.
#[gpui::test]
fn a_parents_card_counts_its_running_subagents(cx: &mut TestAppContext) {
    let (_, store, cx) = new_sidebar(cx);
    let mut own = subthread(3, None);
    if let Some(task) = own.task.as_mut() {
        task.agent_session = Some("subagent-session".into());
    }
    show(
        &store,
        vec![
            thread(1, false, None),
            subthread(2, None),
            own,
            subthread(4, Some(projects::TaskEnd::Completed)),
            subchat(5),
        ],
        cx,
    );
    let badge = bounds(cx, "subagents-badge-1");
    assert!(bounds(cx, "thread-card-1").contains(&badge.center()));
    let tooltip = cx.update(|_, cx| {
        let states = super::parts::subthread_states(store.read(cx), ThreadId(1));
        super::parts::subthreads_tooltip(&states)
    });
    assert_eq!(tooltip.as_deref(), Some("3 subthreads: 2 working"));

    show(
        &store,
        vec![
            thread(1, false, None),
            subthread(2, Some(projects::TaskEnd::Completed)),
            subthread(4, Some(projects::TaskEnd::Completed)),
        ],
        cx,
    );
    assert!(cx.debug_bounds("subagents-badge-1").is_none());
}

/// A long title in a search result is cut to the sidebar's width with its time still shown,
/// as a card's is: the row never runs past the sidebar.
#[gpui::test]
fn a_long_search_result_fits_the_sidebar(cx: &mut TestAppContext) {
    let (sidebar, store, cx) = new_sidebar(cx);
    let mut long = thread(1, false, None);
    long.title = "Semashka room 8 NVIDIA drivers and a very long title ".repeat(20);
    long.last_activity_at = Some(SystemTime::now() - Duration::from_secs(3 * 24 * 3600));
    show(&store, vec![long], cx);

    let search = sidebar.read_with(cx, |sidebar, _| sidebar.search.clone());
    let focus = search.read_with(cx, |search, cx| gpui::Focusable::focus_handle(search, cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    cx.simulate_input("s");
    cx.run_until_parked();
    let width = cx.update(|window, _| window.viewport_size().width);
    let row = cx.debug_bounds("search-result-1").expect("the result");
    assert!(row.right() <= width, "{row:?} in a window {width:?} wide");
}
