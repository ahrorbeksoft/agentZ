//! t3code's sidebar emphasis (pingdotgg/t3code#25251): which rows recede, the shelves'
//! headers, snoozed wake times and the search field's focus ring, driven headlessly.

use std::time::Duration;

use gpui::{Modifiers, TestAppContext};
use projects::{ProjectsSnapshot, ThreadId};

use super::emphasis::should_recede;
use super::view_tests::{new_sidebar, open, show, show_snapshot, thread};
use crate::machines::{MachineId, Machines};
use crate::project_store::ThreadStatus;
use crate::server_client::MachineStatus;

fn set_status(status: MachineStatus, cx: &mut gpui::VisualTestContext) {
    cx.update(|_, cx| {
        let client = Machines::global(cx)
            .read(cx)
            .client(MachineId::Local, cx)
            .expect("this Mac's client");
        client.update(cx, |client, cx| client.set_status_for_test(status, cx));
    });
    cx.run_until_parked();
}

/// `shouldRecedeThreadListRow`, as the user read it: the open thread and one waiting on
/// the user never recede, busy ones always do, and finished ones once read and not woken.
#[test]
fn rows_recede_when_nothing_needs_the_user() {
    use ThreadStatus::*;
    for status in [PendingApproval, AwaitingInput, Working, Waiting, Completed] {
        assert!(
            !should_recede(Some(status), false, true, false),
            "{status:?}"
        );
    }
    assert!(!should_recede(Some(PendingApproval), false, false, false));
    assert!(!should_recede(Some(AwaitingInput), false, false, false));
    let failed = Failed(projects::TurnFailure::ConnectionLost);
    assert!(!should_recede(Some(failed), false, false, false));
    assert!(should_recede(Some(Working), false, false, false));
    assert!(should_recede(Some(Waiting), false, false, false));
    // Working recedes even once it's woken from a snooze, as in t3code.
    assert!(should_recede(Some(Working), true, false, false));
    // Completed is a turn not seen yet.
    assert!(!should_recede(Some(Completed), false, false, false));
    assert!(should_recede(None, false, false, false));
    assert!(!should_recede(None, true, false, false));
    // A machine that can't be reached is t3code's Offline, which doesn't recede.
    assert!(!should_recede(None, false, false, true));
}

#[gpui::test]
fn cards_recede_until_they_need_the_user(cx: &mut TestAppContext) {
    let (sidebar, store, cx) = new_sidebar(cx);
    let mut unread = thread(3, false, None);
    unread.completed_at = Some(crate::clock::now());
    show_snapshot(
        &store,
        ProjectsSnapshot {
            threads: vec![
                thread(1, false, None),
                thread(2, false, None),
                unread,
                thread(4, false, None),
                thread(5, false, None),
            ],
            working_threads: vec![ThreadId(2)],
            blocked_threads: vec![ThreadId(4)],
            awaiting_input_threads: vec![ThreadId(5)],
            ..Default::default()
        },
        cx,
    );
    let tone = |id: u64, cx: &mut gpui::VisualTestContext| {
        let receding = format!("thread-title-receding-{id}");
        let emphasized = format!("thread-title-emphasized-{id}");
        match (
            cx.debug_bounds(receding.leak()).is_some(),
            cx.debug_bounds(emphasized.leak()).is_some(),
        ) {
            (true, false) => "receding",
            (false, true) => "emphasized",
            shown => panic!("thread {id}'s title: {shown:?}"),
        }
    };
    // While its machine can't be reached, nothing recedes, as t3code's Offline.
    set_status(MachineStatus::Reconnecting("no route".into()), cx);
    assert_eq!(tone(1, cx), "emphasized");
    set_status(MachineStatus::Online, cx);
    assert_eq!(tone(1, cx), "receding");
    assert_eq!(tone(2, cx), "receding");
    assert_eq!(tone(3, cx), "emphasized");
    assert_eq!(tone(4, cx), "emphasized");
    assert_eq!(tone(5, cx), "emphasized");

    open(&sidebar, 1, cx);
    assert_eq!(tone(1, cx), "emphasized");
    // Opening the unread one reads its turn: it recedes once it's no longer open.
    open(&sidebar, 3, cx);
    store.update(cx, |store, cx| store.mark_viewed(ThreadId(3), cx));
    open(&sidebar, 1, cx);
    assert_eq!(tone(3, cx), "receding");
}

/// A shelf's header reads as its label, its count and a chevron, open or closed; a snoozed
/// row's wake time has t3code's alarm clock.
#[gpui::test]
fn shelf_headers_count_open_or_closed(cx: &mut TestAppContext) {
    let (_, store, cx) = new_sidebar(cx);
    let mut snoozed = thread(1, false, None);
    snoozed.snoozed_until = Some(crate::clock::now() + Duration::from_secs(60 * 60));
    snoozed.snoozed_at = Some(crate::clock::now());
    show(&store, vec![snoozed, thread(2, false, None)], cx);
    assert!(cx.debug_bounds("snoozed-shelf-toggle-count-1").is_some());
    assert!(cx.debug_bounds("wake-time-1").is_none());

    let header = cx
        .debug_bounds("snoozed-shelf-toggle")
        .expect("the Snoozed shelf");
    cx.simulate_click(header.center(), Modifiers::none());
    // Off the row, whose Wake Now takes the time's place under the mouse.
    cx.simulate_mouse_move(
        gpui::point(gpui::px(0.), gpui::px(0.)),
        None,
        Modifiers::none(),
    );
    cx.run_until_parked();
    assert!(cx.debug_bounds("snoozed-shelf-toggle-count-1").is_some());
    assert!(cx.debug_bounds("wake-time-1").is_some());
}

/// t3code's search field shows its focus ring while it has the keyboard.
#[gpui::test]
fn the_search_shows_a_focus_ring_while_focused(cx: &mut TestAppContext) {
    let (sidebar, store, cx) = new_sidebar(cx);
    show(&store, vec![thread(1, false, None)], cx);
    assert!(cx.debug_bounds("sidebar-search-field").is_some());
    assert!(cx.debug_bounds("sidebar-search-ring").is_none());

    let search = sidebar.read_with(cx, |sidebar, _| sidebar.search.clone());
    let focus = search.read_with(cx, |search, cx| gpui::Focusable::focus_handle(search, cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("sidebar-search-ring").is_some());
    assert!(cx.debug_bounds("sidebar-search-field").is_none());

    cx.update(|window, cx| window.blur(cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("sidebar-search-ring").is_none());
}

/// A working card says how long its turn has run, and one only its subthread works for how
/// long that has; a thread that waits on the user says neither.
#[gpui::test]
fn working_cards_say_for_how_long(cx: &mut TestAppContext) {
    let (_sidebar, store, cx) = new_sidebar(cx);
    let ago = |seconds| crate::clock::now() - Duration::from_secs(seconds);
    let mut subthread = thread(5, false, None);
    subthread.task = Some(
        serde_json::from_value(serde_json::json!({ "parent": 2, "task": "Look into it" }))
            .expect("a task"),
    );
    show_snapshot(
        &store,
        ProjectsSnapshot {
            threads: vec![
                thread(1, false, None),
                thread(2, false, None),
                thread(3, false, None),
                subthread,
            ],
            working_threads: vec![ThreadId(1), ThreadId(3), ThreadId(5)],
            blocked_threads: vec![ThreadId(3)],
            // Busy for hours with what the turns before it left running.
            busy_since: vec![(ThreadId(1), ago(9_000))],
            working_since: vec![
                (ThreadId(1), ago(330)),
                (ThreadId(3), ago(630)),
                (ThreadId(5), ago(4_350)),
            ],
            ..Default::default()
        },
        cx,
    );
    let mut time_in = |card: &'static str, time: &'static str| {
        let card = cx.debug_bounds(card).expect("the card");
        let time = cx.debug_bounds(time).expect("its time");
        assert!(card.contains(&time.center()), "{time:?} in {card:?}");
    };
    time_in("thread-card-1", "working-time-5m");
    time_in("thread-card-2", "working-time-1h 12m");
    assert!(cx.debug_bounds("working-time-10m").is_none());
}
