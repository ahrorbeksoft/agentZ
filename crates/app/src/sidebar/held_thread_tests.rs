//! Tests of what's held while a thread is dragged: the card in the list, the label outside,
//! the list between them, and the label fading where it's let go.

use std::time::Duration;

use gpui::{Entity, Modifiers, MouseButton, Pixels, Point, TestAppContext, VisualTestContext};
use gpui::{point, px};

use super::Sidebar;
use super::drag::DRAG_LABEL_HEIGHT;
use super::view_tests::{bounds, new_sidebar, organizing_requests, pinned, settle, show, thread};
use crate::project_store::ProjectStore;

/// Picks up the card at `at`, and returns where the pointer then holds it: a drag starts once
/// the pointer has moved a little.
fn pick_up(at: Point<Pixels>, cx: &mut VisualTestContext) -> Point<Pixels> {
    cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::none());
    let start = at + point(px(0.), px(4.));
    hold(start, cx);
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

fn pass(time: u64, cx: &mut VisualTestContext) {
    cx.executor().advance_clock(Duration::from_millis(time));
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
}

/// A sidebar 290 px wide in a wider window's stead: 1 pinned, then 3 and 2.
fn three_cards(
    cx: &mut TestAppContext,
) -> (
    Entity<Sidebar>,
    Entity<ProjectStore>,
    &mut VisualTestContext,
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
    (sidebar, store, cx)
}

fn outside(cx: &mut VisualTestContext) -> Point<Pixels> {
    let right = cx.update(|window, _| window.viewport_size().width);
    point(right + px(60.), px(300.))
}

/// Out of the sidebar the card becomes the label over a moment, never both gone, and coming
/// back it's the card again, where the pointer holds it.
#[gpui::test]
fn the_card_shrinks_into_a_label_and_grows_back(cx: &mut TestAppContext) {
    let (_, _, cx) = three_cards(cx);
    let card = bounds(cx, "thread-card-3");
    let start = pick_up(card.center(), cx);
    assert_eq!(bounds(cx, "held-thread"), card);
    assert!(cx.debug_bounds("held-thread-label").is_none());

    let away = outside(cx);
    hold(away, cx);
    assert_eq!(bounds(cx, "held-thread").size, card.size);
    pass(40, cx);
    let between = bounds(cx, "held-thread").size;
    assert!(between.height < card.size.height && between.height > px(34.));
    settle(cx);
    let label = bounds(cx, "held-thread-label");
    assert_eq!(label.size.height, px(34.));
    assert_eq!(bounds(cx, "held-thread"), label);

    hold(start, cx);
    assert_eq!(bounds(cx, "held-thread").size, label.size);
    settle(cx);
    assert_eq!(bounds(cx, "held-thread"), card);
    assert!(cx.debug_bounds("held-thread-label").is_none());
    let_go(start, cx);
    assert_eq!(organizing_requests(cx), []);
}

/// Let go where nothing takes it, the label fades where it is, and the list is as it was.
#[gpui::test]
fn the_label_fades_where_it_is_let_go(cx: &mut TestAppContext) {
    let (_, _, cx) = three_cards(cx);
    let cards = ["thread-card-1", "thread-card-2", "thread-card-3"];
    let before = cards.map(|card| bounds(cx, card));
    pick_up(before[2].center(), cx);
    let away = outside(cx);
    hold(away, cx);
    settle(cx);
    let label = bounds(cx, "held-thread-label");
    let_go(away, cx);
    assert_eq!(bounds(cx, "held-thread-label"), label);
    assert_eq!(cards.map(|card| bounds(cx, card)), before);
    pass(75, cx);
    assert_eq!(bounds(cx, "held-thread-label"), label);
    settle(cx);
    assert!(cx.debug_bounds("held-thread").is_none());
    assert_eq!(cards.map(|card| bounds(cx, card)), before);
    assert_eq!(organizing_requests(cx), []);
}

/// With reduced motion it's the card or the label at once, and gone at once.
#[gpui::test]
fn reduced_motion_changes_what_is_held_at_once(cx: &mut TestAppContext) {
    let (_, _, cx) = three_cards(cx);
    cx.update(|_, cx| cx.set_reduce_motion(true));
    let card = bounds(cx, "thread-card-3");
    pick_up(card.center(), cx);
    let away = outside(cx);
    hold(away, cx);
    assert_eq!(bounds(cx, "held-thread").size.height, px(34.));
    let_go(away, cx);
    assert!(cx.debug_bounds("held-thread").is_none());
}

/// Picking a card up moves nothing, nor does Archived's header at the foot. The labels come up
/// once it's in the other group, and close as it comes back to its own.
#[gpui::test]
fn the_list_is_still_until_the_card_reaches_the_other_group(cx: &mut TestAppContext) {
    let (_, _, cx) = three_cards(cx);
    // The cards slide by the real clock.
    cx.update(|_, cx| cx.set_reduce_motion(true));
    let first = bounds(cx, "thread-card-1");
    let card = bounds(cx, "thread-card-3");
    let last = bounds(cx, "thread-card-2");
    let start = pick_up(card.center(), cx);
    // Wavering where it was, and a little up.
    for by in [0., 3., -3., -10., 0.] {
        hold(start + point(px(0.), px(by)), cx);
        assert!(cx.debug_bounds("drag-label-Pinned").is_none(), "{by}");
        assert_eq!(bounds(cx, "thread-card-1"), first, "{by}");
        assert_eq!(bounds(cx, "thread-card-2"), last, "{by}");
    }
    // Among the pinned: both labels, the cards under them down by as much.
    hold(start - point(px(0.), px(20.)), cx);
    settle(cx);
    assert!(cx.debug_bounds("drag-label-Pinned").is_some());
    assert!(cx.debug_bounds("drag-label-Active").is_some());
    assert!(cx.debug_bounds("drop-badge-Pin").is_some());
    // Resting there, they stay as they are.
    for by in [12., 8., 6., 10.] {
        hold(start - point(px(0.), px(by)), cx);
        assert!(cx.debug_bounds("drag-label-Pinned").is_some(), "{by}");
    }
    hold(start, cx);
    settle(cx);
    assert!(cx.debug_bounds("drag-label-Pinned").is_none());
    assert_eq!(bounds(cx, "thread-card-1"), first);
    let_go(start, cx);
    assert_eq!(organizing_requests(cx), []);
}

/// A pinned card reaches the rest once it's halfway past the next, and its place opens under
/// it, below the Active label.
#[gpui::test]
fn a_pinned_card_reaches_the_rest_halfway_past_the_next(cx: &mut TestAppContext) {
    let (_, _, cx) = three_cards(cx);
    cx.update(|_, cx| cx.set_reduce_motion(true));
    let card = bounds(cx, "thread-card-1");
    let start = pick_up(card.center(), cx);
    hold(start + point(px(0.), px(36.)), cx);
    assert!(cx.debug_bounds("drag-label-Active").is_none());
    hold(start + point(px(0.), px(46.)), cx);
    let active = bounds(cx, "drag-label-Active");
    assert_eq!(bounds(cx, "dragged-thread-place").top(), active.bottom());
    assert_eq!(
        bounds(cx, "dragged-thread-place").top(),
        card.top() - px(2.) + DRAG_LABEL_HEIGHT * 2.
    );
    assert!(cx.debug_bounds("drop-badge-Unpin").is_some());
    hold(start, cx);
    assert!(cx.debug_bounds("drag-label-Active").is_none());
    let_go(start, cx);
    assert_eq!(organizing_requests(cx), []);
}

/// Let go in the list, the cards slide from where they were as the labels close, the let go
/// card too, rather than jump.
#[gpui::test]
fn the_cards_slide_into_place_as_a_card_is_let_go(cx: &mut TestAppContext) {
    let (_, _, cx) = three_cards(cx);
    let first = bounds(cx, "thread-card-1");
    let card = bounds(cx, "thread-card-2");
    let start = pick_up(card.center(), cx);
    let held = start - point(px(0.), card.top() - first.top());
    hold(held, cx);
    settle(cx);
    let raised = bounds(cx, "thread-card-2").top();
    assert_eq!(raised, first.top() + DRAG_LABEL_HEIGHT);
    let_go(held, cx);
    assert_eq!(bounds(cx, "thread-card-2").top(), raised);
    pass(40, cx);
    let sliding = bounds(cx, "thread-card-2").top();
    assert!(first.top() < sliding && sliding < raised);
    settle(cx);
    assert_eq!(bounds(cx, "thread-card-2").top(), first.top());
}
