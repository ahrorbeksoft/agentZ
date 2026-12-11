//! Cards that move by themselves, drawn headlessly at points along the way: where a card is
//! as it slides up, as a new one fades in, and as one archived fades out and the gap closes.

use std::time::Duration;

use gpui::{Bounds, Pixels, TestAppContext, VisualTestContext, px};
use projects::{ProjectsSnapshot, Thread};

use super::card_motion::ENTER_TRAVEL;
use super::view_tests::{bounds, new_sidebar, pinned, show_snapshot, thread};

fn threads(
    snapshot: Vec<Thread>,
    store: &gpui::Entity<crate::project_store::ProjectStore>,
    cx: &mut VisualTestContext,
) {
    show_snapshot(
        store,
        ProjectsSnapshot {
            threads: snapshot,
            ..Default::default()
        },
        cx,
    );
}

/// Draws the frame `ms` milliseconds on.
fn after(ms: u64, cx: &mut VisualTestContext) {
    cx.executor().advance_clock(Duration::from_millis(ms));
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
}

fn top(id: u64, cx: &mut VisualTestContext) -> Pixels {
    bounds(cx, format!("thread-card-{id}").leak()).top()
}

fn between(value: Pixels, (from, to): (Pixels, Pixels)) -> bool {
    let (low, high) = if from < to { (from, to) } else { (to, from) };
    low < value && value < high
}

/// Pinned, the bottom card goes to the top: it slides up from where it was, quickly at first,
/// and the cards it passes slide down, all landing in 150 ms.
#[gpui::test]
fn a_card_that_moves_slides_to_its_new_place(cx: &mut TestAppContext) {
    let (_, store, cx) = new_sidebar(cx);
    // Newest first: 3, 2, 1.
    let unpinned: Vec<_> = (1..=3).map(|id| thread(id, false, None)).collect();
    threads(unpinned.clone(), &store, cx);
    let (first, last) = (top(3, cx), top(1, cx));
    let step = top(2, cx) - first;

    let mut moved = unpinned;
    moved[0] = pinned(moved[0].clone(), "m");
    threads(moved, &store, cx);
    // Drawn where it was at first.
    assert_eq!(top(1, cx), last);
    assert_eq!(top(3, cx), first);

    after(40, cx);
    let rising = top(1, cx);
    assert!(between(rising, (first, last)), "{rising:?}");
    // Easing out: more than half the way in less than half the time.
    assert!(last - rising > (last - first) / 2., "{rising:?}");
    assert!(between(top(3, cx), (first, first + step)));

    after(110, cx);
    assert_eq!(top(1, cx), first);
    assert_eq!(top(3, cx), first + step);
}

/// A new card fades in from 40 px above its place.
#[gpui::test]
fn a_new_card_fades_in_from_above(cx: &mut TestAppContext) {
    let (_, store, cx) = new_sidebar(cx);
    threads(
        vec![thread(1, false, None), thread(2, false, None)],
        &store,
        cx,
    );
    let first = top(2, cx);
    threads(
        (1..=3).map(|id| thread(id, false, None)).collect(),
        &store,
        cx,
    );
    assert_eq!(top(3, cx), first - ENTER_TRAVEL);
    after(75, cx);
    assert!(between(top(3, cx), (first - ENTER_TRAVEL, first)));
    after(75, cx);
    assert_eq!(top(3, cx), first);
}

/// Archived, a card fades out where it was, and the one under it rises into its place.
#[gpui::test]
fn an_archived_card_fades_out_and_the_gap_closes(cx: &mut TestAppContext) {
    let (_, store, cx) = new_sidebar(cx);
    let shown: Vec<_> = (1..=3).map(|id| thread(id, false, None)).collect();
    threads(shown.clone(), &store, cx);
    let (place, below): (Bounds<Pixels>, Pixels) = (bounds(cx, "thread-card-2"), top(1, cx));

    let mut archived = shown;
    archived[1].archived_at = Some(std::time::SystemTime::UNIX_EPOCH);
    threads(archived, &store, cx);
    let leaving = bounds(cx, "leaving-card-2");
    assert_eq!(leaving.top(), place.top() - px(2.));
    assert_eq!(top(1, cx), below);

    after(75, cx);
    assert!(cx.debug_bounds("leaving-card-2").is_some());
    assert!(between(top(1, cx), (place.top(), below)));

    after(75, cx);
    assert!(cx.debug_bounds("leaving-card-2").is_none());
    assert_eq!(top(1, cx), place.top());
}

/// With Reduce Motion, the list is redrawn in its new order at once.
#[gpui::test]
fn nothing_moves_with_reduced_motion(cx: &mut TestAppContext) {
    let (_, store, cx) = new_sidebar(cx);
    cx.update(|_, cx| cx.set_reduce_motion(true));
    let unpinned: Vec<_> = (1..=3).map(|id| thread(id, false, None)).collect();
    threads(unpinned.clone(), &store, cx);
    let first = top(3, cx);
    let mut moved = unpinned;
    moved[0] = pinned(moved[0].clone(), "m");
    moved[1].archived_at = Some(std::time::SystemTime::UNIX_EPOCH);
    threads(moved, &store, cx);
    assert_eq!(top(1, cx), first);
    assert!(cx.debug_bounds("leaving-card-2").is_none());
}
