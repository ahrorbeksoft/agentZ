//! Text an owner keeps replacing, as dictation's guesses: the cursor and the text being typed
//! around it, and what undo takes back.

use gpui::EntityInputHandler as _;

use super::*;

/// Puts a longer guess in place of "hello" in "say hello now", with `selection` selected.
fn guess_with_selection(
    input: &Entity<TextInput>,
    selection: Range<usize>,
    cx: &mut VisualTestContext,
) -> Range<usize> {
    input.update(cx, |input, cx| {
        input.set_text("say hello now", cx);
        input.select_between(selection.start, selection.end, cx);
        input.replace_guess(4..9, "hello there", false, cx);
        assert_eq!(input.text().as_ref(), "say hello there now");
        input.selection()
    })
}

#[gpui::test]
fn a_guess_leaves_a_cursor_elsewhere_with_its_text(cx: &mut TestAppContext) {
    let (input, cx) = input(true, cx);
    // After the words, before them, and right before them.
    assert_eq!(guess_with_selection(&input, 13..13, cx), 19..19);
    assert_eq!(guess_with_selection(&input, 2..2, cx), 2..2);
    assert_eq!(guess_with_selection(&input, 4..4, cx), 4..4);
    // What's selected elsewhere, or around them, stays selected.
    assert_eq!(guess_with_selection(&input, 10..13, cx), 16..19);
    assert_eq!(guess_with_selection(&input, 0..13, cx), 0..19);
    // At their end, inside them or with them selected, it goes after them.
    assert_eq!(guess_with_selection(&input, 9..9, cx), 15..15);
    assert_eq!(guess_with_selection(&input, 6..6, cx), 15..15);
    assert_eq!(guess_with_selection(&input, 4..9, cx), 15..15);

    // The first words come at the cursor.
    input.update(cx, |input, cx| {
        input.set_text("say now", cx);
        input.move_to(4, cx);
        input.replace_guess(4..4, "hello ", false, cx);
        assert_eq!(input.selection(), 10..10);
    });
}

#[gpui::test]
fn a_guess_leaves_text_being_composed_to_be_committed_once(cx: &mut TestAppContext) {
    let (input, cx) = input(true, cx);
    input.update_in(cx, |input, window, cx| {
        input.set_text("say hello", cx);
        input.replace_and_mark_text_in_range(None, " に", None, window, cx);
        input.replace_guess(4..9, "hello there", false, cx);
        input.replace_text_in_range(None, " 二", window, cx);
        assert_eq!(input.text().as_ref(), "say hello there 二");
    });
}

fn guess(
    input: &Entity<TextInput>,
    range: Range<usize>,
    text: &str,
    continues: bool,
    cx: &mut VisualTestContext,
) {
    cx.executor().advance_clock(UNDO_GROUP_INTERVAL * 2);
    input.update(cx, |input, cx| {
        input.replace_guess(range, text, continues, cx);
    });
}

#[gpui::test]
fn undo_takes_back_a_dictation_whole(cx: &mut TestAppContext) {
    let (input, cx) = input(true, cx);
    cx.simulate_input("Fix ");
    guess(&input, 4..4, "hel", false, cx);
    guess(&input, 4..7, "hello", true, cx);
    guess(&input, 4..9, "hello you", true, cx);
    cx.dispatch_action(Undo);
    assert_eq!(text(&input, cx), "Fix ");
    cx.dispatch_action(Redo);
    assert_eq!(text(&input, cx), "Fix hello you");

    // Its clean-up is a step of its own, back to the words as heard.
    input.update(cx, |input, cx| {
        input.replace_text_as_own_edit(4..13, "Hello, you.", cx);
    });
    cx.dispatch_action(Undo);
    assert_eq!(text(&input, cx), "Fix hello you");
    cx.dispatch_action(Undo);
    assert_eq!(text(&input, cx), "Fix ");

    // The next dictation is another step, though nothing was typed between them.
    guess(&input, 4..4, "one", false, cx);
    guess(&input, 7..7, " two", false, cx);
    cx.dispatch_action(Undo);
    assert_eq!(text(&input, cx), "Fix one");
}

#[gpui::test]
fn undo_keeps_a_guess_apart_from_what_was_typed_since_the_last(cx: &mut TestAppContext) {
    let (input, cx) = input(true, cx);
    guess(&input, 0..0, "hello", false, cx);
    cx.simulate_input("!");
    guess(&input, 0..5, "hello you", true, cx);
    assert_eq!(text(&input, cx), "hello you!");
    cx.dispatch_action(Undo);
    assert_eq!(text(&input, cx), "hello!");
    cx.dispatch_action(Undo);
    assert_eq!(text(&input, cx), "hello");
}
