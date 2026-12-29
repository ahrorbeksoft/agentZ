//! Composing text with an input method, or a Mac's dead keys.

use gpui::EntityInputHandler as _;

use super::*;

/// Composes `composed` after `before` with the selection the input method gives, in the
/// composed text's UTF-16, and returns the input's.
fn compose(
    input: &Entity<TextInput>,
    before: &str,
    composed: &str,
    selected: Range<usize>,
    cx: &mut VisualTestContext,
) -> Range<usize> {
    input.update_in(cx, |input, window, cx| {
        input.set_text(before.to_string(), cx);
        input.replace_and_mark_text_in_range(None, composed, Some(selected), window, cx);
        input.selection()
    })
}

#[gpui::test]
fn the_selection_in_composed_text_counts_from_its_start(cx: &mut TestAppContext) {
    let (input, cx) = input(true, cx);
    // Wider than the text before it, narrower, and partly selected.
    assert_eq!(compose(&input, "hello ", "こ", 1..1, cx), 9..9);
    assert_eq!(compose(&input, "漢字", "ni", 2..2, cx), 8..8);
    assert_eq!(compose(&input, "a", "漢🙂字", 1..3, cx), 4..8);
    // Past its end is its end.
    assert_eq!(compose(&input, "caf", "´", 5..5, cx), 5..5);
}

/// A click on something else ends the composition, and the focus may stay in the input.
#[gpui::test]
fn typing_goes_on_after_a_composition_ended_in_place(cx: &mut TestAppContext) {
    let (input, cx) = input(true, cx);
    for (before, composed) in [("hello ", "こ"), ("漢字", "ni")] {
        let len = composed.encode_utf16().count();
        compose(&input, before, composed, len..len, cx);
        input.update_in(cx, |input, window, cx| input.unmark_text(window, cx));
        cx.simulate_input("x");
        assert_eq!(text(&input, cx), format!("{before}{composed}x"));
    }
}
