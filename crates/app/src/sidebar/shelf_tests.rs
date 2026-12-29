//! Opening a shelf far down the list, and what a machine that's offline leaves of its rows.

use std::time::{Duration, SystemTime};

use gpui::{Modifiers, MouseButton, TestAppContext, VisualContext as _, px, size};
use projects::{ProjectsSnapshot, Thread, ThreadId};

use super::Sidebar;
use super::view_tests::{
    bounds, hover_on, new_sidebar, pinned, settle, show, show_snapshot, snoozed, thread,
};
use crate::machines::{MachineId, Machines};
use crate::server_client::MachineStatus;

/// Opened at the end of a scrolled list, Archived's rows were under the edge.
#[gpui::test]
fn a_shelf_opened_at_the_end_of_the_list_shows_its_rows(cx: &mut TestAppContext) {
    let (sidebar, store, cx) = new_sidebar(cx);
    let threads = (1..=20)
        .map(|id| {
            let mut thread = thread(id, false, None);
            thread.archived_at = (id > 14).then_some(SystemTime::UNIX_EPOCH);
            thread
        })
        .collect();
    show_snapshot(
        &store,
        ProjectsSnapshot {
            threads,
            ..Default::default()
        },
        cx,
    );
    sidebar.update(cx, |sidebar, cx| {
        sidebar.thread_list.scroll_to_end();
        cx.notify();
    });
    cx.run_until_parked();
    let list = sidebar.read_with(cx, |sidebar, _| sidebar.thread_list.viewport_bounds());
    let toggle = bounds(cx, "archived-shelf-toggle");
    assert!(toggle.bottom() > list.bottom() - px(40.), "at the end");
    cx.simulate_click(toggle.center(), Modifiers::none());
    cx.run_until_parked();
    settle(cx);
    let shown = (15..=20)
        .filter(|id| {
            cx.debug_bounds(format!("archived-row-{id}").leak())
                .is_some_and(|row| row.bottom() <= list.bottom())
        })
        .count();
    assert!(shown >= 3, "{shown} rows are in view");
}

/// The shelves stay at the bottom in the first frame after one opens: its new rows were taken
/// for cards, too tall to fit, so all the shelves were drawn right under the cards once.
#[gpui::test]
fn a_shelf_opens_at_the_bottom_at_once(cx: &mut TestAppContext) {
    let (sidebar, store, cx) = new_sidebar(cx);
    let later = crate::clock::now() + Duration::from_secs(60 * 60);
    let mut threads: Vec<Thread> = (1..=5)
        .map(|id| snoozed(thread(id, false, None), later))
        .collect();
    threads.push(thread(6, false, None));
    show(&store, threads, cx);
    let row_tops = |sidebar: &Sidebar| {
        (0..sidebar.thread_list.item_count())
            .map(|row| {
                let bounds = sidebar.thread_list.bounds_for_item(row);
                bounds.map(|bounds| f32::from(bounds.top()).round())
            })
            .collect::<Vec<_>>()
    };
    for _ in 0..2 {
        // Drawn once, before what that frame asks for can correct it.
        let first = cx.update(|window, cx| {
            sidebar.update(cx, |sidebar, cx| {
                sidebar.snoozed_expanded = !sidebar.snoozed_expanded;
                cx.notify();
            });
            window.draw(cx).clear(cx);
            row_tops(sidebar.read(cx))
        });
        cx.run_until_parked();
        assert_eq!(first, sidebar.read_with(cx, |sidebar, _| row_tops(sidebar)));
    }
}

/// An offline machine's cards and rows have no buttons, their menu's changes are off, and on
/// the phone they say it's offline.
#[gpui::test]
fn an_offline_machines_rows_offer_no_changes(cx: &mut TestAppContext) {
    let (_, store, cx) = new_sidebar(cx);
    let client = cx.update(|_, cx| {
        Machines::global(cx)
            .read(cx)
            .client(MachineId::Local, cx)
            .expect("this Mac's client")
    });
    show(&store, vec![pinned(thread(1, false, None), "m")], cx);
    hover_on("thread-card-1", cx);
    assert!(cx.debug_bounds("archive-thread-1").is_some());

    client.update(cx, |client, cx| {
        client.set_status_for_test(MachineStatus::Reconnecting("no route".into()), cx)
    });
    cx.run_until_parked();
    for button in ["archive-thread-1", "snooze-thread-1", "unpin-thread-1"] {
        assert!(cx.debug_bounds(button).is_none(), "{button}");
    }
    let card = bounds(cx, "thread-card-1");
    cx.simulate_mouse_down(card.center(), MouseButton::Right, Modifiers::none());
    cx.simulate_mouse_up(card.center(), MouseButton::Right, Modifiers::none());
    cx.run_until_parked();
    for entry in ["MENU_ITEM-Archive", "MENU_ITEM-Unpin", "MENU_ITEM-Delete…"] {
        let entry = bounds(cx, entry);
        cx.simulate_click(entry.center(), Modifiers::none());
        cx.run_until_parked();
    }
    assert!(!cx.has_pending_prompt());
    assert_eq!(super::view_tests::organizing_requests(cx), []);

    // A selection's menu keeps its entries, off too, rather than opening empty.
    cx.dispatch_action(menu::Cancel);
    let secondary = cx.update(|_, cx| Modifiers::secondary_key(cx));
    let card = bounds(cx, "thread-card-1");
    cx.simulate_click(card.center(), secondary);
    cx.simulate_mouse_down(card.center(), MouseButton::Right, Modifiers::none());
    cx.simulate_mouse_up(card.center(), MouseButton::Right, Modifiers::none());
    cx.run_until_parked();
    let delete = bounds(cx, "MENU_ITEM-Delete (1)…");
    cx.simulate_click(delete.center(), Modifiers::none());
    cx.run_until_parked();
    assert!(!cx.has_pending_prompt());

    cx.dispatch_action(menu::Cancel);
    cx.simulate_window_resize(cx.window_handle(), size(px(390.), px(844.)));
    cx.run_until_parked();
    assert!(cx.debug_bounds("phone-row-offline-1").is_some());
}

/// A refusal doesn't take the place of Undo, and Undo of a thread whose machine went away
/// stays to be tried again.
#[gpui::test]
fn a_refusal_leaves_undo_in_sight(cx: &mut TestAppContext) {
    let (sidebar, store, cx) = new_sidebar(cx);
    let client = cx.update(|_, cx| {
        Machines::global(cx)
            .read(cx)
            .client(MachineId::Local, cx)
            .expect("this Mac's client")
    });
    show(&store, vec![thread(1, false, None)], cx);
    store.update(cx, |store, cx| store.archive_thread(ThreadId(1), cx));
    client.update(cx, |client, cx| {
        client.set_status_for_test(MachineStatus::Reconnecting("no route".into()), cx)
    });
    cx.run_until_parked();
    let undo = bounds(cx, "undo-thread-actions");
    cx.simulate_click(undo.center(), Modifiers::none());
    cx.run_until_parked();
    bounds(cx, "refusal-notice");
    client.update(cx, |client, cx| client.set_online_for_test(cx));
    cx.run_until_parked();
    let undo = bounds(cx, "undo-thread-actions");
    cx.simulate_click(undo.center(), Modifiers::none());
    cx.run_until_parked();
    assert!(!sidebar.read_with(cx, |sidebar, _| sidebar.has_undo_notice()));
    store.read_with(cx, |store, _| {
        assert!(store.thread(ThreadId(1)).expect("it").archived_at.is_none());
    });
}

/// A draft is a card's height with the machine it will start on, and as short as the cards are
/// with one project selected; the line under it takes its room in the list.
#[gpui::test]
fn a_drafts_row_is_as_tall_as_a_card(cx: &mut TestAppContext) {
    let (_, store, cx) = new_sidebar(cx);
    show(
        &store,
        vec![thread(1, true, Some("Try the new")), thread(2, false, None)],
        cx,
    );
    for selected in [false, true] {
        if selected {
            cx.update(|_, cx| {
                let key = Machines::global(cx).read(cx).project_groups(cx)[0]
                    .key
                    .clone();
                Machines::set_scope(crate::machines::Scope::Group(key), cx);
            });
            settle(cx);
        }
        let draft = bounds(cx, "draft-row-1");
        let card = bounds(cx, "thread-card-2");
        assert_eq!(draft.size.height, card.size.height, "selected: {selected}");
        assert!(draft.contains(&bounds(cx, "thread-card-machine-1").center()));
        assert!(draft.contains(&bounds(cx, "draft-badge-1").center()));
        // 2 px around each row, and 13 for the line.
        assert_eq!(card.top() - draft.bottom(), px(17.));
    }
}

fn terminal(id: u64) -> projects::Thread {
    let mut terminal = thread(id, false, None);
    terminal.agent_id = None;
    terminal.terminal = Some(Default::default());
    terminal
}

/// A search result keeps what its card says of the thread: one that waits for the user has
/// its icon before the time, and one at rest none.
#[gpui::test]
fn a_search_result_has_its_threads_status(cx: &mut TestAppContext) {
    let (sidebar, store, cx) = new_sidebar(cx);
    show_snapshot(
        &store,
        ProjectsSnapshot {
            threads: vec![
                thread(1, false, None),
                thread(2, false, None),
                terminal(3),
                terminal(4),
            ],
            blocked_threads: vec![ThreadId(1)],
            // An agent CLI at rest, and a command.
            terminal_agents: vec![(ThreadId(3), "Claude Code".into())],
            terminal_commands: vec![
                (ThreadId(3), "claude".into()),
                (ThreadId(4), "npm run dev".into()),
            ],
            ..Default::default()
        },
        cx,
    );
    sidebar.update(cx, |sidebar, cx| {
        sidebar
            .search
            .update(cx, |search, cx| search.set_text("Thread", cx))
    });
    cx.run_until_parked();
    let row = bounds(cx, "search-result-1");
    assert!(row.contains(&bounds(cx, "search-status-1").center()));
    assert!(cx.debug_bounds("search-status-2").is_none());
    assert!(cx.debug_bounds("search-status-3").is_none());
    assert!(cx.debug_bounds("search-status-4").is_some());
}

/// With no project and nothing in the list, one line says so at its top left, whether or not
/// chats are on.
#[gpui::test]
fn an_empty_sidebar_looks_the_same_with_chats_on_or_off(cx: &mut TestAppContext) {
    let (sidebar, store, cx) = new_sidebar(cx);
    show_snapshot(&store, ProjectsSnapshot::default(), cx);
    let line = bounds(cx, "empty-sidebar");
    let list = sidebar.read_with(cx, |sidebar, _| sidebar.thread_list.viewport_bounds());
    assert!(line.top() < list.top() + px(20.), "{line:?} in {list:?}");

    cx.update(|_, cx| {
        crate::app_settings::AppSettingsStore::global(cx).update(cx, |store, cx| {
            store.update(|settings| settings.chats = false, cx)
        })
    });
    cx.run_until_parked();
    assert_eq!(bounds(cx, "empty-sidebar"), line);
}
