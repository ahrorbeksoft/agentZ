//! The sidebar's tests of pinning, ordering and dragging cards and archived rows, apart from
//! its other view tests for size. They share `view_tests`' helpers.

use std::time::{Duration, SystemTime};

use agentz_protocol::Request;
use gpui::{
    Entity, Modifiers, MouseButton, Pixels, Point, TestAppContext, VisualTestContext, point, px,
};
use projects::{ProjectsSnapshot, ThreadId, ThreadOrder, ThreadSection};

use super::Sidebar;
use super::drag::{DRAG_LABEL_HEIGHT, DragSection, ThreadDrag};
use super::view_tests::{
    bounds, new_sidebar, organizing_requests, pinned, settle, show, show_snapshot, thread,
};
use crate::machines::{MachineId, ThreadKey};

/// Presses on `at` and moves a little, which picks up what's there. Returns where the
/// pointer is then.
fn pick_up(at: Point<Pixels>, cx: &mut VisualTestContext) -> Point<Pixels> {
    cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::none());
    let start = at + point(px(0.), px(4.));
    cx.simulate_mouse_move(start, MouseButton::Left, Modifiers::none());
    start
}

fn hold(at: Point<Pixels>, cx: &mut VisualTestContext) {
    cx.simulate_mouse_move(at, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(at, MouseButton::Left, Modifiers::none());
}

fn let_go(at: Point<Pixels>, cx: &mut VisualTestContext) {
    cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
}

fn drag_target(sidebar: &Entity<Sidebar>, cx: &mut VisualTestContext) -> Option<DragSection> {
    sidebar.read_with(cx, |sidebar, _| {
        sidebar.thread_drag.as_ref().and_then(ThreadDrag::target)
    })
}

/// The threads given order keys in `section`, in the order of their keys.
fn reordered(request: &Request, section: ThreadSection) -> Vec<u64> {
    let Request::ReorderThreads {
        section: written,
        keys,
    } = request
    else {
        panic!("a reorder, not {request:?}");
    };
    assert_eq!(*written, section);
    let mut keys = keys.clone();
    keys.sort_by(|(_, a), (_, b)| a.cmp(b));
    keys.into_iter().map(|(thread, _)| thread.0).collect()
}

#[gpui::test]
fn a_pinned_card_leads_and_its_pin_unpins_it(cx: &mut TestAppContext) {
    let (_, store, cx) = new_sidebar(cx);
    show(
        &store,
        vec![pinned(thread(1, false, None), "m"), thread(2, false, None)],
        cx,
    );
    let first = bounds(cx, "thread-card-1");
    assert!(first.top() < bounds(cx, "thread-card-2").top());
    assert!(cx.debug_bounds("pin-mark-1").is_some());
    assert!(cx.debug_bounds("pin-mark-2").is_none());
    assert!(cx.debug_bounds("unpin-thread-2").is_none());

    cx.simulate_mouse_move(first.center(), None, Modifiers::none());
    let unpin = bounds(cx, "unpin-thread-1");
    cx.simulate_click(unpin.center(), Modifiers::none());
    cx.run_until_parked();
    assert_eq!(organizing_requests(cx), [Request::UnpinThread(ThreadId(1))]);
    settle(cx);
    assert!(cx.debug_bounds("pin-mark-1").is_none());
    assert!(bounds(cx, "thread-card-2").top() < bounds(cx, "thread-card-1").top());
}

#[gpui::test]
fn a_card_dragged_up_among_the_pinned_ones_is_pinned_where_it_is_let_go(cx: &mut TestAppContext) {
    let (sidebar, store, cx) = new_sidebar(cx);
    // Shown 1, then the rest newest first: 3, 2.
    show(
        &store,
        vec![
            pinned(thread(1, false, None), "m"),
            thread(2, false, None),
            thread(3, false, None),
        ],
        cx,
    );
    let first = bounds(cx, "thread-card-1");
    let last = bounds(cx, "thread-card-2");
    assert!(cx.debug_bounds("drag-label-Pinned").is_none());

    let start = pick_up(last.center(), cx);
    // The card is raised where it was, and nothing else moves.
    assert!(cx.debug_bounds("drag-label-Pinned").is_none());
    assert_eq!(bounds(cx, "thread-card-1"), first);
    let raised = bounds(cx, "thread-card-2");
    assert_eq!(raised.top(), last.top());
    assert_eq!(
        (raised.left(), raised.size.width),
        (last.left(), last.size.width)
    );
    assert_eq!(drag_target(&sidebar, cx), Some(DragSection::Active));
    assert!(cx.debug_bounds("drop-badge-Pin").is_none());

    // Up to the top, past the pinned card.
    let held = point(start.x, start.y - (last.top() - first.top()));
    hold(held, cx);
    assert_eq!(drag_target(&sidebar, cx), Some(DragSection::Pinned));
    assert!(cx.debug_bounds("drop-badge-Pin").is_some());
    // The labels are up where the cards started, with the card under the first.
    settle(cx);
    let label = bounds(cx, "drag-label-Pinned");
    assert_eq!(label.top(), first.top() - px(2.));
    assert_eq!(label.size.height, DRAG_LABEL_HEIGHT);
    assert!(cx.debug_bounds("drag-label-Active").is_some());
    assert_eq!(
        bounds(cx, "thread-card-2").top(),
        first.top() + DRAG_LABEL_HEIGHT
    );

    let_go(held, cx);
    let requests = organizing_requests(cx);
    let [
        Request::PinThread {
            thread_id,
            order_key: Some(order_key),
        },
    ] = requests.as_slice()
    else {
        panic!("one pin: {requests:?}");
    };
    assert_eq!(*thread_id, ThreadId(2));
    assert!(order_key.as_str() < "m", "{order_key} goes before m");
    // It shows there at once, and the labels close, the cards sliding over their places.
    assert!(cx.debug_bounds("drag-label-Pinned").is_none());
    settle(cx);
    assert_eq!(bounds(cx, "thread-card-2").top(), first.top());
    assert!(cx.debug_bounds("pin-mark-2").is_some());
    assert!(bounds(cx, "thread-card-1").top() < bounds(cx, "thread-card-3").top());
}

#[gpui::test]
fn a_pinned_card_dragged_among_the_rest_is_unpinned_and_stays_where_it_is_let_go(
    cx: &mut TestAppContext,
) {
    let (sidebar, store, cx) = new_sidebar(cx);
    show(
        &store,
        vec![
            pinned(thread(1, false, None), "m"),
            thread(2, false, None),
            thread(3, false, None),
        ],
        cx,
    );
    let first = bounds(cx, "thread-card-1");
    let second = bounds(cx, "thread-card-3");
    let step = second.top() - first.top();

    // Down between 3 and 2, past the Active label.
    let start = pick_up(first.center(), cx);
    hold(point(start.x, start.y + step + DRAG_LABEL_HEIGHT), cx);
    assert_eq!(drag_target(&sidebar, cx), Some(DragSection::Active));
    assert!(cx.debug_bounds("drop-badge-Unpin").is_some());

    let_go(point(start.x, start.y + step + DRAG_LABEL_HEIGHT), cx);
    let requests = organizing_requests(cx);
    assert_eq!(requests.len(), 2, "{requests:?}");
    assert_eq!(requests[0], Request::UnpinThread(ThreadId(1)));
    // The rest had no keys of their own, so they all get one.
    assert_eq!(reordered(&requests[1], ThreadSection::Active), [3, 1, 2]);
    settle(cx);
    assert_eq!(bounds(cx, "thread-card-3").top(), first.top());
    assert_eq!(bounds(cx, "thread-card-1").top(), second.top());
    assert!(cx.debug_bounds("pin-mark-1").is_none());
}

#[gpui::test]
fn a_card_dragged_onto_archived_is_archived(cx: &mut TestAppContext) {
    let (sidebar, store, cx) = new_sidebar(cx);
    show(
        &store,
        vec![thread(1, false, None), thread(2, false, None)],
        cx,
    );
    // With nothing archived, Archived shows only while a card is held.
    assert!(cx.debug_bounds("archived-shelf-toggle").is_none());
    let card = bounds(cx, "thread-card-1");
    let start = pick_up(card.center(), cx);
    let header = bounds(cx, "archived-shelf-toggle");
    assert_eq!(drag_target(&sidebar, cx), Some(DragSection::Active));

    let held = point(start.x, header.center().y);
    hold(held, cx);
    assert_eq!(drag_target(&sidebar, cx), Some(DragSection::Archived));
    assert!(cx.debug_bounds("drop-badge-Archive").is_some());

    let_go(held, cx);
    assert_eq!(
        organizing_requests(cx),
        [Request::ArchiveThread(ThreadId(1))]
    );
    settle(cx);
    assert!(cx.debug_bounds("thread-card-1").is_none());
    // Folded, it stays folded.
    assert!(cx.debug_bounds("archived-shelf-toggle").is_some());
    assert!(cx.debug_bounds("archived-row-1").is_none());
}

#[gpui::test]
fn an_archived_row_dragged_among_the_cards_is_unarchived_there(cx: &mut TestAppContext) {
    let (sidebar, store, cx) = new_sidebar(cx);
    let mut archived = thread(3, false, None);
    archived.archived_at = Some(SystemTime::UNIX_EPOCH);
    show_snapshot(
        &store,
        ProjectsSnapshot {
            threads: vec![thread(1, false, None), thread(2, false, None), archived],
            archived_expanded: true,
            ..Default::default()
        },
        cx,
    );
    // Shown 2, 1.
    let first = bounds(cx, "thread-card-2");
    let second = bounds(cx, "thread-card-1");
    let row = bounds(cx, "archived-row-3");

    let start = pick_up(row.center(), cx);
    assert_eq!(drag_target(&sidebar, cx), Some(DragSection::Archived));
    assert!(cx.debug_bounds("drop-badge-Unarchive").is_none());
    // Its top where the second card's place is, under the labels.
    let held = point(
        start.x,
        start.y - (row.top() - second.top()) + DRAG_LABEL_HEIGHT * 2.,
    );
    hold(held, cx);
    assert_eq!(drag_target(&sidebar, cx), Some(DragSection::Active));
    assert!(cx.debug_bounds("drop-badge-Unarchive").is_some());

    let_go(held, cx);
    let requests = organizing_requests(cx);
    assert_eq!(requests.len(), 2, "{requests:?}");
    assert_eq!(requests[0], Request::UnarchiveThread(ThreadId(3)));
    assert_eq!(reordered(&requests[1], ThreadSection::Active), [2, 3, 1]);
    settle(cx);
    assert!(cx.debug_bounds("archived-row-3").is_none());
    assert_eq!(bounds(cx, "thread-card-2").top(), first.top());
    assert_eq!(bounds(cx, "thread-card-3").top(), second.top());
}

#[gpui::test]
fn latest_active_first_the_rest_keep_their_order(cx: &mut TestAppContext) {
    let (sidebar, store, cx) = new_sidebar(cx);
    let active = |id: u64, seconds: u64| {
        let mut thread = thread(id, false, None);
        thread.last_activity_at = Some(SystemTime::UNIX_EPOCH + Duration::from_secs(seconds));
        thread
    };
    show_snapshot(
        &store,
        ProjectsSnapshot {
            threads: vec![active(1, 30), active(2, 20), active(3, 10)],
            thread_order: ThreadOrder::LastActivity,
            ..Default::default()
        },
        cx,
    );
    let first = bounds(cx, "thread-card-1");
    let last = bounds(cx, "thread-card-3");

    // Held above the others it stays last among them, so letting go there does nothing.
    let start = pick_up(last.center(), cx);
    let held = point(start.x, start.y - (last.top() - first.top()) + px(8.));
    hold(held, cx);
    assert_eq!(drag_target(&sidebar, cx), Some(DragSection::Active));
    let shown = sidebar.read_with(cx, |sidebar, _| {
        sidebar
            .thread_drag
            .as_ref()
            .map(|drag| drag.shown(DragSection::Active))
    });
    let key = |thread| ThreadKey {
        machine: MachineId::Local,
        thread: ThreadId(thread),
    };
    assert_eq!(shown, Some(vec![key(1), key(2), key(3)]));
    let_go(held, cx);
    assert_eq!(organizing_requests(cx), []);

    // Up past the first, it's pinned.
    settle(cx);
    let start = pick_up(last.center(), cx);
    let held = point(start.x, start.y - (last.top() - first.top()) - px(20.));
    hold(held, cx);
    assert_eq!(drag_target(&sidebar, cx), Some(DragSection::Pinned));
    let_go(held, cx);
    assert!(matches!(
        organizing_requests(cx).as_slice(),
        [Request::PinThread {
            thread_id: ThreadId(3),
            ..
        }]
    ));
}

#[gpui::test]
fn an_agent_cli_card_moves_only_among_the_unpinned_cards(cx: &mut TestAppContext) {
    let (sidebar, store, cx) = new_sidebar(cx);
    let mut terminal = thread(4, false, None);
    terminal.agent_id = None;
    terminal.terminal = Some(projects::TerminalCommand {
        command: Some("claude".to_string()),
    });
    show_snapshot(
        &store,
        ProjectsSnapshot {
            threads: vec![
                pinned(thread(1, false, None), "m"),
                thread(2, false, None),
                terminal,
            ],
            terminal_agents: vec![(ThreadId(4), "Claude Code".to_string())],
            ..Default::default()
        },
        cx,
    );
    let first = bounds(cx, "thread-card-1");
    let card = bounds(cx, "thread-card-4");
    let start = pick_up(card.center(), cx);
    // Terminals aren't archived.
    assert!(cx.debug_bounds("archived-shelf-toggle").is_none());
    let held = point(start.x, start.y - (card.top() - first.top()) - px(40.));
    hold(held, cx);
    assert_eq!(drag_target(&sidebar, cx), Some(DragSection::Active));
    assert!(cx.debug_bounds("drop-badge-Pin").is_none());
    let_go(held, cx);
    assert_eq!(organizing_requests(cx), []);
}

/// With working threads folded into the Working shelf, a drag moves among the cards above
/// it, and the shelf keeps its threads while a card is held, however often their agents start
/// and stop meanwhile: nothing comes or goes under the held card.
#[gpui::test]
fn a_drag_keeps_the_working_shelf_while_other_threads_work(cx: &mut TestAppContext) {
    let (sidebar, store, cx) = new_sidebar(cx);
    cx.update(|_, cx| {
        crate::app_settings::AppSettingsStore::global(cx).update(cx, |store, cx| {
            store.update(|settings| settings.working_group = true, cx)
        })
    });
    let snapshot = |working: Vec<u64>| ProjectsSnapshot {
        threads: vec![
            pinned(thread(1, false, None), "m"),
            thread(2, false, None),
            thread(3, false, None),
            thread(4, false, None),
        ],
        working_threads: working.into_iter().map(ThreadId).collect(),
        ..Default::default()
    };
    // Shown 1, then 4 and 3; 2 works, in the shelf.
    show_snapshot(&store, snapshot(vec![2]), cx);
    let header = bounds(cx, "working-group-toggle");
    assert!(bounds(cx, "thread-card-2").top() > header.top());
    let first = bounds(cx, "thread-card-1");
    let last = bounds(cx, "thread-card-3");
    assert!(last.top() < header.top());

    let start = pick_up(last.center(), cx);
    // Raised where it was, with the shelf as it was.
    assert_eq!(bounds(cx, "thread-card-3").top(), last.top());
    assert!(cx.debug_bounds("working-group-toggle").is_some());
    assert!(
        bounds(cx, "thread-card-2").top() > bounds(cx, "working-group-toggle").top(),
        "the working thread stays in its shelf"
    );
    assert_eq!(drag_target(&sidebar, cx), Some(DragSection::Active));

    // Other threads' agents start and stop while it's held.
    let held = point(start.x, start.y - (last.top() - first.top()));
    for working in [vec![], vec![2, 4], vec![4], vec![2]] {
        show_snapshot(&store, snapshot(working), cx);
        hold(held, cx);
        assert!(cx.debug_bounds("working-group-toggle").is_some());
        assert!(bounds(cx, "thread-card-2").top() > bounds(cx, "working-group-toggle").top());
        assert!(bounds(cx, "thread-card-4").top() < bounds(cx, "working-group-toggle").top());
        assert_eq!(drag_target(&sidebar, cx), Some(DragSection::Pinned));
        assert!(cx.debug_bounds("drop-badge-Pin").is_some());
    }

    let_go(held, cx);
    let requests = organizing_requests(cx);
    let [
        Request::PinThread {
            thread_id,
            order_key: Some(order_key),
        },
    ] = requests.as_slice()
    else {
        panic!("one pin: {requests:?}");
    };
    assert_eq!(*thread_id, ThreadId(3));
    assert!(order_key.as_str() < "m", "{order_key} goes before m");
}

/// A working thread dragged from the Working shelf up among the cards is pinned there.
#[gpui::test]
fn a_card_dragged_from_the_working_shelf_is_pinned_where_it_is_let_go(cx: &mut TestAppContext) {
    let (sidebar, store, cx) = new_sidebar(cx);
    cx.update(|_, cx| {
        crate::app_settings::AppSettingsStore::global(cx).update(cx, |store, cx| {
            store.update(|settings| settings.working_group = true, cx)
        })
    });
    show_snapshot(
        &store,
        ProjectsSnapshot {
            threads: vec![
                pinned(thread(1, false, None), "m"),
                thread(2, false, None),
                thread(3, false, None),
            ],
            working_threads: vec![ThreadId(2)],
            ..Default::default()
        },
        cx,
    );
    let first = bounds(cx, "thread-card-1");
    let working = bounds(cx, "thread-card-2");

    let start = pick_up(working.center(), cx);
    assert_eq!(bounds(cx, "thread-card-2").top(), working.top());
    let held = point(start.x, start.y - (working.top() - first.top()));
    hold(held, cx);
    assert_eq!(drag_target(&sidebar, cx), Some(DragSection::Pinned));

    let_go(held, cx);
    let requests = organizing_requests(cx);
    assert!(
        matches!(
            requests.as_slice(),
            [Request::PinThread { thread_id: ThreadId(2), order_key: Some(key) }]
                if key.as_str() < "m"
        ),
        "{requests:?}"
    );
}

/// Past the sidebar's right edge by `by`, at `y`. The sidebar fills the test's window, so
/// that's past the window's too.
fn past_edge(by: f32, y: Pixels, cx: &mut VisualTestContext) -> Point<Pixels> {
    let right = cx.update(|window, _| window.viewport_size().width);
    point(right + px(by), y)
}

fn is_held(sidebar: &Entity<Sidebar>, cx: &mut VisualTestContext) -> bool {
    sidebar.read_with(cx, |sidebar, _| sidebar.thread_drag.is_some())
        || cx.update(|_, cx| cx.has_active_drag())
}

/// Out of the sidebar, a held card is nobody's there: it goes back with the others to where
/// they were, says nothing, and letting go changes nothing. Back inside, it goes on.
#[gpui::test]
fn a_card_held_out_of_the_sidebar_is_left_where_it_was(cx: &mut TestAppContext) {
    let (sidebar, store, cx) = new_sidebar(cx);
    cx.update(|_, cx| cx.set_reduce_motion(true));
    show(
        &store,
        vec![
            pinned(thread(1, false, None), "m"),
            thread(2, false, None),
            thread(3, false, None),
        ],
        cx,
    );
    let card = bounds(cx, "thread-card-3");
    let start = pick_up(card.center(), cx);
    let place = bounds(cx, "dragged-thread-place");
    let first = bounds(cx, "thread-card-1");
    assert_eq!(place.top(), card.top() - px(2.));
    let archived = bounds(cx, "archived-shelf-toggle").center().y;

    // Over the pinned card, where it would be pinned, and out from there.
    let pinned_y = start.y - (card.top() - first.top()) - px(40.);
    hold(point(start.x, pinned_y), cx);
    assert_eq!(drag_target(&sidebar, cx), Some(DragSection::Pinned));
    for y in [pinned_y, archived] {
        let outside = past_edge(60., y, cx);
        hold(outside, cx);
        settle(cx);
        assert_eq!(drag_target(&sidebar, cx), None);
        assert!(cx.debug_bounds("drop-badge-Pin").is_none());
        assert!(cx.debug_bounds("drop-badge-Archive").is_none());
        assert_eq!(bounds(cx, "dragged-thread-place"), place);
        assert_eq!(bounds(cx, "thread-card-1"), first);
        assert_eq!(bounds(cx, "thread-card-3").top(), card.top());
    }

    // Archived, with nothing in it, was only there for the drag, and comes back with it.
    assert!(cx.debug_bounds("archived-shelf-toggle").is_none());
    hold(start, cx);
    hold(point(start.x, archived), cx);
    assert_eq!(drag_target(&sidebar, cx), Some(DragSection::Archived));
    assert!(cx.debug_bounds("drop-badge-Archive").is_some());

    // And let go outside, at Archived's height.
    let outside = past_edge(60., archived, cx);
    hold(outside, cx);
    let_go(outside, cx);
    assert_eq!(organizing_requests(cx), []);
    assert!(!is_held(&sidebar, cx));
    assert_eq!(bounds(cx, "thread-card-3").top(), card.top());
}

/// A hand moving a card down drifts sideways: a little past the edge it's still in the list.
#[gpui::test]
fn a_card_let_go_of_just_past_the_edge_lands_where_it_is_shown(cx: &mut TestAppContext) {
    let (sidebar, store, cx) = new_sidebar(cx);
    show(
        &store,
        vec![thread(1, false, None), thread(2, false, None)],
        cx,
    );
    let card = bounds(cx, "thread-card-1");
    pick_up(card.center(), cx);
    let archived = bounds(cx, "archived-shelf-toggle").center().y;
    let drifted = past_edge(16., archived, cx);
    hold(drifted, cx);
    assert_eq!(drag_target(&sidebar, cx), Some(DragSection::Archived));
    assert!(cx.debug_bounds("drop-badge-Archive").is_some());
    let_go(drifted, cx);
    assert_eq!(
        organizing_requests(cx),
        [Request::ArchiveThread(ThreadId(1))]
    );
}

/// Held near the list's end it scrolls, and only there: out of the sidebar it stays put.
#[gpui::test]
fn the_list_does_not_scroll_for_a_card_held_outside(cx: &mut TestAppContext) {
    let (sidebar, store, cx) = new_sidebar(cx);
    show(
        &store,
        (1..=30).map(|id| thread(id, false, None)).collect(),
        cx,
    );
    let offset = |sidebar: &Entity<Sidebar>, cx: &mut VisualTestContext| {
        sidebar.read_with(cx, |sidebar, _| {
            sidebar.thread_list.scroll_px_offset_for_scrollbar().y
        })
    };
    let scroll_for_a_while = |cx: &mut VisualTestContext| {
        for _ in 0..5 {
            cx.executor().advance_clock(Duration::from_millis(16));
            cx.run_until_parked();
        }
    };
    let start = pick_up(bounds(cx, "thread-card-30").center(), cx);
    let list = sidebar.read_with(cx, |sidebar, _| sidebar.thread_list.viewport_bounds());
    let low = list.bottom() - px(10.);
    let outside = past_edge(60., low, cx);
    hold(outside, cx);
    scroll_for_a_while(cx);
    assert_eq!(offset(&sidebar, cx), px(0.));

    hold(point(start.x, low), cx);
    scroll_for_a_while(cx);
    let scrolled = offset(&sidebar, cx);
    assert!(scrolled < px(0.));

    hold(outside, cx);
    scroll_for_a_while(cx);
    assert_eq!(offset(&sidebar, cx), scrolled);
    let_go(outside, cx);
    assert_eq!(organizing_requests(cx), []);
}

fn group_working_threads(cx: &mut VisualTestContext) {
    cx.update(|_, cx| {
        crate::app_settings::AppSettingsStore::global(cx).update(cx, |store, cx| {
            store.update(|settings| settings.working_group = true, cx)
        })
    });
}

/// A working card picked up and let go where it was stays as it was, with its group's header
/// and place there meanwhile, and Active in the accent only once it's among the cards.
#[gpui::test]
fn a_working_card_let_go_in_its_shelf_changes_nothing(cx: &mut TestAppContext) {
    let (sidebar, store, cx) = new_sidebar(cx);
    group_working_threads(cx);
    // One working thread, two, and a list longer than the view.
    for (count, working) in [(3, vec![2]), (3, vec![2, 3]), (12, vec![2])] {
        show_snapshot(
            &store,
            ProjectsSnapshot {
                threads: (1..=count).map(|id| thread(id, false, None)).collect(),
                working_threads: working.iter().copied().map(ThreadId).collect(),
                ..Default::default()
            },
            cx,
        );
        settle(cx);
        sidebar.update(cx, |sidebar, cx| {
            sidebar.thread_list.scroll_to_end();
            cx.notify();
        });
        cx.run_until_parked();
        let card = bounds(cx, "thread-card-2");
        // By its top, the nearest to the cards above.
        let start = pick_up(card.origin + point(px(40.), px(3.)), cx);
        assert_eq!(drag_target(&sidebar, cx), None, "{count} threads");
        assert!(cx.debug_bounds("working-group-toggle").is_some());
        let place = bounds(cx, "working-card-place");
        assert!(place.top() >= bounds(cx, "working-group-toggle").bottom());
        assert_eq!(place.size.height, card.size.height + px(4.));
        assert_eq!(bounds(cx, "dragged-thread-place").size.height, px(0.));
        assert_eq!(bounds(cx, "thread-card-2").top(), card.top());

        hold(start + point(px(3.), px(6.)), cx);
        assert_eq!(drag_target(&sidebar, cx), None);
        let_go(start + point(px(3.), px(6.)), cx);
        assert_eq!(organizing_requests(cx), [], "{count} threads");
        assert!(!is_held(&sidebar, cx));
        assert!(cx.debug_bounds("working-card-place").is_none());
        assert!(bounds(cx, "thread-card-2").top() > bounds(cx, "working-group-toggle").top());
    }
}

/// Out of its group, a working card's place moves among the cards; over Archived it's
/// archived, as any other.
#[gpui::test]
fn a_working_card_leaves_its_shelf_for_the_cards_or_archived(cx: &mut TestAppContext) {
    let (sidebar, store, cx) = new_sidebar(cx);
    group_working_threads(cx);
    show_snapshot(
        &store,
        ProjectsSnapshot {
            threads: (1..=3).map(|id| thread(id, false, None)).collect(),
            working_threads: vec![ThreadId(2)],
            ..Default::default()
        },
        cx,
    );
    let card = bounds(cx, "thread-card-2");
    let last = bounds(cx, "thread-card-1");
    let start = pick_up(card.center(), cx);
    hold(point(start.x, last.bottom() + DRAG_LABEL_HEIGHT * 2.), cx);
    assert_eq!(drag_target(&sidebar, cx), Some(DragSection::Active));
    assert!(cx.debug_bounds("working-group-toggle").is_some());
    assert!(cx.debug_bounds("working-card-place").is_none());
    assert!(bounds(cx, "dragged-thread-place").size.height > px(0.));

    // Its place goes back to its group over Archived, which stays where it is meanwhile.
    let header = bounds(cx, "archived-shelf-toggle");
    let archived = point(start.x, header.center().y);
    hold(archived, cx);
    assert_eq!(drag_target(&sidebar, cx), Some(DragSection::Archived));
    assert!(cx.debug_bounds("working-card-place").is_some());
    assert_eq!(bounds(cx, "archived-shelf-toggle"), header);
    let_go(archived, cx);
    assert_eq!(
        organizing_requests(cx),
        [Request::ArchiveThread(ThreadId(2))]
    );
}

/// In a list longer than the view, an archived row just picked up is still over Archived:
/// letting go there changes nothing.
#[gpui::test]
fn an_archived_row_let_go_where_it_was_stays_archived(cx: &mut TestAppContext) {
    let (sidebar, store, cx) = new_sidebar(cx);
    let mut threads: Vec<_> = (1..=12).map(|id| thread(id, false, None)).collect();
    for id in 13..=16 {
        let mut archived = thread(id, false, None);
        archived.archived_at = Some(SystemTime::UNIX_EPOCH + Duration::from_secs(id));
        threads.push(archived);
    }
    show_snapshot(
        &store,
        ProjectsSnapshot {
            threads,
            archived_expanded: true,
            ..Default::default()
        },
        cx,
    );
    sidebar.update(cx, |sidebar, cx| {
        sidebar.thread_list.scroll_to_end();
        cx.notify();
    });
    cx.run_until_parked();
    let row = bounds(cx, "archived-row-16");
    let start = pick_up(row.origin + point(px(40.), px(2.)), cx);
    hold(start, cx);
    assert_eq!(drag_target(&sidebar, cx), Some(DragSection::Archived));
    assert!(cx.debug_bounds("drop-badge-Unarchive").is_none());
    let_go(start, cx);
    assert_eq!(organizing_requests(cx), []);
}

/// The thread archived, pinned or deleted meanwhile, on another machine or by its agent, isn't
/// where it was picked up: the drag ends, and letting go changes nothing.
#[gpui::test]
fn a_drag_ends_as_its_thread_leaves_the_list(cx: &mut TestAppContext) {
    let (sidebar, store, cx) = new_sidebar(cx);
    let mut archived = thread(1, false, None);
    archived.archived_at = Some(SystemTime::UNIX_EPOCH);
    for left in [
        vec![thread(2, false, None)],
        vec![archived, thread(2, false, None)],
        vec![pinned(thread(1, false, None), "m"), thread(2, false, None)],
    ] {
        show(
            &store,
            vec![thread(1, false, None), thread(2, false, None)],
            cx,
        );
        settle(cx);
        let start = pick_up(bounds(cx, "thread-card-1").center(), cx);
        assert!(is_held(&sidebar, cx));
        show(&store, left, cx);
        assert!(!is_held(&sidebar, cx));
        assert!(cx.debug_bounds("drag-label-Pinned").is_none());
        assert!(cx.debug_bounds("held-thread").is_none());
        let archived = point(start.x, start.y + px(400.));
        hold(archived, cx);
        let_go(archived, cx);
        assert_eq!(organizing_requests(cx), []);
    }
}

/// The button coming up unheard, while another app had the mouse, ends the drag at the next
/// move. The window losing focus alone doesn't: the thread is still held.
#[gpui::test]
fn a_drag_whose_release_was_missed_ends(cx: &mut TestAppContext) {
    let (sidebar, store, cx) = new_sidebar(cx);
    show(
        &store,
        vec![thread(1, false, None), thread(2, false, None)],
        cx,
    );
    let start = pick_up(bounds(cx, "thread-card-1").center(), cx);
    let header = bounds(cx, "archived-shelf-toggle").center().y;
    hold(point(start.x, header), cx);
    cx.deactivate_window();
    assert_eq!(drag_target(&sidebar, cx), Some(DragSection::Archived));

    cx.simulate_mouse_move(point(start.x, header), None, Modifiers::none());
    assert!(!is_held(&sidebar, cx));
    let_go(point(start.x, header), cx);
    assert_eq!(organizing_requests(cx), []);
    assert!(cx.debug_bounds("drag-label-Pinned").is_none());
}

/// A search shows its results in the list's place, so a card held then has nowhere to go.
#[gpui::test]
fn a_drag_ends_as_a_search_replaces_the_list(cx: &mut TestAppContext) {
    let (sidebar, store, cx) = new_sidebar(cx);
    show(
        &store,
        vec![thread(1, false, None), thread(2, false, None)],
        cx,
    );
    let start = pick_up(bounds(cx, "thread-card-1").center(), cx);
    let header = point(start.x, bounds(cx, "archived-shelf-toggle").center().y);
    hold(header, cx);
    let search = sidebar.read_with(cx, |sidebar, _| sidebar.search.clone());
    search.update(cx, |search, cx| search.set_text("Thread", cx));
    cx.run_until_parked();
    assert!(!is_held(&sidebar, cx));
    let_go(header, cx);
    assert_eq!(organizing_requests(cx), []);
}

/// With the list scrolled, picking a card up moves nothing either, and let go where it was
/// picked up it isn't moved.
#[gpui::test]
fn a_card_let_go_in_place_in_a_scrolled_list_is_not_moved(cx: &mut TestAppContext) {
    let (sidebar, store, cx) = new_sidebar(cx);
    cx.update(|_, cx| cx.set_reduce_motion(true));
    show(
        &store,
        (1..=30).map(|id| thread(id, false, None)).collect(),
        cx,
    );
    for (scroll, card, next) in [
        (30., "thread-card-24", "thread-card-23"),
        (300., "thread-card-21", "thread-card-20"),
        (1100., "thread-card-11", "thread-card-10"),
    ] {
        sidebar.update(cx, |sidebar, cx| {
            sidebar.thread_list.scroll_to(gpui::ListOffset::default());
            sidebar.thread_list.scroll_by(px(scroll));
            cx.notify();
        });
        cx.run_until_parked();
        let at = bounds(cx, card);
        let below = bounds(cx, next);
        let start = pick_up(at.center(), cx);
        hold(start, cx);
        assert_eq!(bounds(cx, card).top(), at.top());
        assert_eq!(bounds(cx, next), below, "scrolled {scroll}");
        let_go(start, cx);
        assert_eq!(organizing_requests(cx), [], "scrolled {scroll}");
        assert_eq!(bounds(cx, card).top(), at.top());
    }
}

/// Drags what's at `row` up to the top of the list and lets it go among the cards.
fn drag_to_the_top(
    sidebar: &Entity<Sidebar>,
    row: Point<Pixels>,
    cx: &mut VisualTestContext,
) -> Option<DragSection> {
    let start = pick_up(row, cx);
    assert!(is_held(sidebar, cx), "it's picked up");
    let top = sidebar.read_with(cx, |sidebar, _| sidebar.thread_list.viewport_bounds().top());
    let at = point(start.x, top + px(50.));
    hold(at, cx);
    let target = drag_target(sidebar, cx);
    let_go(at, cx);
    target
}

/// With no other card to measure, a working card and an archived row are picked up all the
/// same: nothing was, and nothing said why.
#[gpui::test]
fn a_row_is_picked_up_with_no_card_in_view(cx: &mut TestAppContext) {
    let (sidebar, store, cx) = new_sidebar(cx);
    group_working_threads(cx);
    show_snapshot(
        &store,
        ProjectsSnapshot {
            threads: vec![thread(1, false, None)],
            working_threads: vec![ThreadId(1)],
            ..Default::default()
        },
        cx,
    );
    let card = bounds(cx, "thread-card-1");
    assert_eq!(
        drag_to_the_top(&sidebar, card.center(), cx),
        Some(DragSection::Active)
    );

    let mut archived = thread(2, false, None);
    archived.archived_at = Some(SystemTime::UNIX_EPOCH);
    show_snapshot(
        &store,
        ProjectsSnapshot {
            threads: vec![archived],
            archived_expanded: true,
            ..Default::default()
        },
        cx,
    );
    settle(cx);
    let row = bounds(cx, "archived-row-2");
    assert_eq!(
        drag_to_the_top(&sidebar, row.center(), cx),
        Some(DragSection::Active)
    );
    assert!(organizing_requests(cx).contains(&Request::UnarchiveThread(ThreadId(2))));
}
