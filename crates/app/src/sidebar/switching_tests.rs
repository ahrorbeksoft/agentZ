//! The cards' ⌘1–⌘9 keys: which card each opens, and when holding ⌘ shows them. The shell's
//! own tests press the keys (`shell/switching_tests.rs`).

use std::time::Duration;

use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext};
use projects::ThreadId;

use super::Sidebar;
use super::switching::{Direction, JUMP_HINT_DELAY};
use super::view_tests::{new_sidebar, open, pinned, show, thread};
use crate::machines::{MachineId, ThreadKey};

fn key(id: u64) -> ThreadKey {
    ThreadKey {
        machine: MachineId::Local,
        thread: ThreadId(id),
    }
}

fn hold(modifiers: Modifiers, sidebar: &Entity<Sidebar>, cx: &mut VisualTestContext) {
    sidebar.update(cx, |sidebar, cx| {
        sidebar.modifiers_changed(modifiers, true, 0, cx)
    });
    cx.run_until_parked();
}

fn hints(cx: &mut VisualTestContext) -> Vec<usize> {
    (1..=9)
        .filter(|place| {
            cx.debug_bounds(format!("jump-hint-{place}").leak())
                .is_some()
        })
        .collect()
}

#[gpui::test]
fn the_keys_follow_the_cards_order(cx: &mut TestAppContext) {
    let (sidebar, store, cx) = new_sidebar(cx);
    // Shown 1 (pinned), then the rest newest first: 3, 2.
    show(
        &store,
        vec![
            pinned(thread(1, false, None), "m"),
            thread(2, false, None),
            thread(3, false, None),
        ],
        cx,
    );
    sidebar.read_with(cx, |sidebar, cx| {
        assert_eq!(sidebar.card_at(1, cx), Some(key(1)));
        assert_eq!(sidebar.card_at(2, cx), Some(key(3)));
        assert_eq!(sidebar.card_at(3, cx), Some(key(2)));
        assert_eq!(sidebar.card_at(4, cx), None);
        assert_eq!(sidebar.card_at(0, cx), None);
    });
    open(&sidebar, 3, cx);
    sidebar.read_with(cx, |sidebar, cx| {
        assert_eq!(sidebar.adjacent_card(Direction::Previous, cx), Some(key(1)));
        assert_eq!(sidebar.adjacent_card(Direction::Next, cx), Some(key(2)));
    });
}

/// Held 200 ms, ⌘ shows each card's key in place of its agent's icon; let go, they go. A
/// quick shortcut, ⌘ with another modifier, or where the keys don't open cards, never shows
/// them.
#[gpui::test]
fn holding_cmd_shows_the_keys_after_a_moment(cx: &mut TestAppContext) {
    let (sidebar, store, cx) = new_sidebar(cx);
    let threads = (1..=10).map(|id| thread(id, false, None)).collect();
    show(&store, threads, cx);
    let secondary = cx.update(|_, cx| Modifiers::secondary_key(cx));

    hold(secondary, &sidebar, cx);
    cx.executor()
        .advance_clock(JUMP_HINT_DELAY - Duration::from_millis(50));
    cx.run_until_parked();
    assert!(hints(cx).is_empty());
    cx.executor().advance_clock(Duration::from_millis(50));
    cx.run_until_parked();
    // The first nine cards, newest first: 10 is ⌘1.
    assert_eq!(hints(cx), (1..=9).collect::<Vec<_>>());
    let card = cx
        .debug_bounds("thread-card-10")
        .expect("the first card is drawn");
    let hint = cx.debug_bounds("jump-hint-1").expect("its key is shown");
    assert!(card.contains(&hint.center()), "{hint:?} is on {card:?}");
    hold(Modifiers::none(), &sidebar, cx);
    assert!(hints(cx).is_empty());

    // A quick ⌘ never flashes them.
    hold(secondary, &sidebar, cx);
    cx.executor().advance_clock(Duration::from_millis(100));
    hold(Modifiers::none(), &sidebar, cx);
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    assert!(hints(cx).is_empty());

    // ⌘⇧ is a step up or down, not a number.
    let mut with_shift = secondary;
    with_shift.shift = true;
    hold(with_shift, &sidebar, cx);
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    assert!(hints(cx).is_empty());

    // In a terminal, or under a sheet, the shell says they can't show.
    sidebar.update(cx, |sidebar, cx| {
        sidebar.modifiers_changed(secondary, false, 0, cx)
    });
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    assert!(hints(cx).is_empty());
}

/// Where the first keys pick favorite models, their cards show none.
#[gpui::test]
fn cards_whose_keys_the_message_box_takes_show_none(cx: &mut TestAppContext) {
    let (sidebar, store, cx) = new_sidebar(cx);
    let threads = (1..=5).map(|id| thread(id, false, None)).collect();
    show(&store, threads, cx);
    let secondary = cx.update(|_, cx| Modifiers::secondary_key(cx));
    sidebar.update(cx, |sidebar, cx| {
        sidebar.modifiers_changed(secondary, true, 2, cx)
    });
    cx.executor().advance_clock(JUMP_HINT_DELAY);
    cx.run_until_parked();
    assert_eq!(hints(cx), [3, 4, 5]);
}
