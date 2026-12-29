//! Selecting several cards with ⌘-click and ⇧-click, the menu for all of them with its counts,
//! and Mark Unread. The shell's Escape is tested with the shell (`shell/switching_tests.rs`).

use std::time::SystemTime;

use agentz_protocol::Request;
use gpui::{Modifiers, MouseButton, TestAppContext, VisualTestContext};
use projects::{ProjectsSnapshot, Thread, ThreadId};

use super::view_tests::{
    bounds, new_sidebar, open, organizing_requests, pinned, show_snapshot, thread,
};
use crate::machines::{MachineId, ThreadKey};
use crate::project_store::ThreadStatus;

fn key(id: u64) -> ThreadKey {
    ThreadKey {
        machine: MachineId::Local,
        thread: ThreadId(id),
    }
}

fn finished(id: u64) -> Thread {
    let mut thread = thread(id, false, None);
    thread.completed_at = Some(SystemTime::UNIX_EPOCH);
    thread
}

fn click_card(id: u64, modifiers: Modifiers, cx: &mut VisualTestContext) {
    let card = bounds(cx, format!("thread-card-{id}").leak());
    cx.simulate_click(card.center(), modifiers);
    cx.run_until_parked();
}

fn right_click_card(id: u64, cx: &mut VisualTestContext) {
    let card = bounds(cx, format!("thread-card-{id}").leak());
    cx.simulate_mouse_down(card.center(), MouseButton::Right, Modifiers::none());
    cx.simulate_mouse_up(card.center(), MouseButton::Right, Modifiers::none());
    cx.run_until_parked();
}

fn selected(cx: &mut VisualTestContext) -> Vec<u64> {
    (1..=6)
        .filter(|id| {
            cx.debug_bounds(format!("card-selected-{id}").leak())
                .is_some()
        })
        .collect()
}

fn has_entry(label: &str, cx: &mut VisualTestContext) -> bool {
    cx.debug_bounds(format!("MENU_ITEM-{label}").leak())
        .is_some()
}

/// ⌘-click starts from the open card and toggles; ⇧-click selects the cards between; a plain
/// click opens one and clears the rest.
#[gpui::test]
fn cmd_and_shift_click_select_cards(cx: &mut TestAppContext) {
    let (sidebar, store, cx) = new_sidebar(cx);
    // Shown newest first: 5, 4, 3, 2, 1.
    show_snapshot(
        &store,
        ProjectsSnapshot {
            threads: (1..=5).map(|id| thread(id, false, None)).collect(),
            ..Default::default()
        },
        cx,
    );
    open(&sidebar, 5, cx);
    let secondary = cx.update(|_, cx| Modifiers::secondary_key(cx));

    click_card(3, secondary, cx);
    assert_eq!(selected(cx), [3, 5]);
    click_card(5, secondary, cx);
    assert_eq!(selected(cx), [3]);
    click_card(1, Modifiers::shift(), cx);
    assert_eq!(selected(cx), [1, 2, 3]);
    // Selecting opens nothing.
    assert_eq!(
        sidebar.read_with(cx, |sidebar, _| sidebar.active_thread),
        Some(key(5))
    );

    let opened = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    cx.update(|_, cx| {
        let opened = opened.clone();
        cx.subscribe(&sidebar, move |_, event, _| {
            if let super::SidebarEvent::OpenThread(key) = event {
                opened.borrow_mut().push(*key);
            }
        })
        .detach();
    });
    click_card(4, Modifiers::none(), cx);
    assert_eq!(*opened.borrow(), [key(4)]);
    assert!(selected(cx).is_empty());

    // Opening a thread from elsewhere clears it too.
    click_card(2, secondary, cx);
    assert!(!selected(cx).is_empty());
    open(&sidebar, 1, cx);
    assert!(selected(cx).is_empty());
}

/// Right-clicking a selected card opens the menu for all of them, each entry counting what
/// it acts on: the pinned one isn't pinned again, the busy one isn't marked unread.
#[gpui::test]
fn the_selections_menu_counts_what_each_entry_acts_on(cx: &mut TestAppContext) {
    let (sidebar, store, cx) = new_sidebar(cx);
    show_snapshot(
        &store,
        ProjectsSnapshot {
            threads: vec![
                pinned(finished(1), "m"),
                finished(2),
                thread(3, false, None),
                finished(4),
            ],
            working_threads: vec![ThreadId(3)],
            ..Default::default()
        },
        cx,
    );
    for id in [1, 2] {
        store.update(cx, |store, cx| store.mark_viewed(ThreadId(id), cx));
    }
    cx.run_until_parked();
    let secondary = cx.update(|_, cx| Modifiers::secondary_key(cx));
    for id in [1, 2, 3] {
        click_card(id, secondary, cx);
    }
    assert_eq!(selected(cx), [1, 2, 3]);

    // A card outside the selection has its own menu.
    right_click_card(4, cx);
    assert!(has_entry("Pin", cx));
    assert!(!has_entry("Pin (2)", cx));
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();

    right_click_card(2, cx);
    let labels = sidebar.read_with(cx, |sidebar, cx| {
        let threads = sidebar
            .selection_for_menu(key(2), cx)
            .expect("2 is selected");
        sidebar.selection_actions(&threads, cx).labels()
    });
    assert_eq!(
        labels,
        [
            "Pin (2)",
            "Snooze (3)",
            "Archive (3)",
            "Mark Unread (2)",
            "Delete (3)…"
        ]
    );
    // The menu drawn has them (Snooze's submenu trigger has no selector of its own).
    for label in ["Pin (2)", "Archive (3)", "Mark Unread (2)", "Delete (3)…"] {
        assert!(has_entry(label, cx), "{label}");
    }
    assert!(!has_entry("Rename", cx));

    // Finishing one acts on each, in the list's order, and clears the selection.
    let archive = bounds(cx, "MENU_ITEM-Archive (3)");
    cx.simulate_click(archive.center(), Modifiers::none());
    cx.run_until_parked();
    let archived: Vec<_> = organizing_requests(cx)
        .into_iter()
        .filter(|request| matches!(request, Request::ArchiveThread(_)))
        .collect();
    assert_eq!(
        archived,
        [1, 3, 2].map(|id| Request::ArchiveThread(ThreadId(id)))
    );
    assert!(sidebar.read_with(cx, |sidebar, _| !sidebar.has_card_selection()));
}

/// Pin (2) pins them in the list's order, above the pinned ones.
#[gpui::test]
fn pinning_the_selection_keeps_its_order(cx: &mut TestAppContext) {
    let (sidebar, store, cx) = new_sidebar(cx);
    show_snapshot(
        &store,
        ProjectsSnapshot {
            threads: (1..=3).map(|id| thread(id, false, None)).collect(),
            ..Default::default()
        },
        cx,
    );
    let secondary = cx.update(|_, cx| Modifiers::secondary_key(cx));
    click_card(3, secondary, cx);
    click_card(1, secondary, cx);
    right_click_card(1, cx);
    let pin = bounds(cx, "MENU_ITEM-Pin (2)");
    cx.simulate_click(pin.center(), Modifiers::none());
    cx.run_until_parked();
    let pinned: Vec<_> = organizing_requests(cx)
        .into_iter()
        .filter_map(|request| match request {
            Request::PinThread { thread_id, .. } => Some(thread_id.0),
            _ => None,
        })
        .collect();
    // The last is pinned first, so the first ends on top.
    assert_eq!(pinned, [1, 3]);
    sidebar.read_with(cx, |sidebar, cx| {
        assert_eq!(sidebar.card_at(1, cx), Some(key(3)));
        assert_eq!(sidebar.card_at(2, cx), Some(key(1)));
    });
    assert!(selected(cx).is_empty());
}

/// Mark Unread, for a finished turn already seen, makes it Completed again; the open thread's
/// menu doesn't offer it, as it's read at once.
#[gpui::test]
fn mark_unread_puts_a_finished_turn_back(cx: &mut TestAppContext) {
    let (sidebar, store, cx) = new_sidebar(cx);
    show_snapshot(
        &store,
        ProjectsSnapshot {
            threads: vec![finished(1), finished(2)],
            ..Default::default()
        },
        cx,
    );
    let status = |cx: &mut VisualTestContext| {
        store.read_with(cx, |store, _| store.thread_status(ThreadId(1)))
    };
    // Not seen yet: nothing to mark.
    assert_eq!(status(cx), Some(ThreadStatus::Completed));
    right_click_card(1, cx);
    assert!(!has_entry("Mark Unread", cx));
    cx.simulate_keystrokes("escape");

    store.update(cx, |store, cx| store.mark_viewed(ThreadId(1), cx));
    cx.run_until_parked();
    assert_eq!(status(cx), None);
    open(&sidebar, 1, cx);
    right_click_card(1, cx);
    assert!(!has_entry("Mark Unread", cx));
    cx.simulate_keystrokes("escape");

    open(&sidebar, 2, cx);
    right_click_card(1, cx);
    let mark_unread = bounds(cx, "MENU_ITEM-Mark Unread");
    cx.simulate_click(mark_unread.center(), Modifiers::none());
    cx.run_until_parked();
    assert_eq!(status(cx), Some(ThreadStatus::Completed));
}

/// Only cards are selected: with ⌘ or ⇧, a shelf's row opens as without them, rather than
/// selecting the open thread's card.
#[gpui::test]
fn a_shelfs_row_is_never_selected(cx: &mut TestAppContext) {
    let (sidebar, store, cx) = new_sidebar(cx);
    let mut archived = thread(2, false, None);
    archived.archived_at = Some(SystemTime::UNIX_EPOCH);
    show_snapshot(
        &store,
        ProjectsSnapshot {
            threads: vec![thread(1, false, None), archived],
            archived_expanded: true,
            ..Default::default()
        },
        cx,
    );
    open(&sidebar, 1, cx);
    let opened = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    cx.update(|_, cx| {
        let opened = opened.clone();
        cx.subscribe(&sidebar, move |_, event, _| {
            if let super::SidebarEvent::OpenThread(key) = event {
                opened.borrow_mut().push(*key);
            }
        })
        .detach();
    });
    let secondary = cx.update(|_, cx| Modifiers::secondary_key(cx));
    for modifiers in [secondary, Modifiers::shift()] {
        let row = bounds(cx, "archived-row-2");
        cx.simulate_click(row.center(), modifiers);
        cx.run_until_parked();
        assert_eq!(selected(cx), Vec::<u64>::new());
    }
    assert_eq!(*opened.borrow(), [key(2), key(2)]);
}
