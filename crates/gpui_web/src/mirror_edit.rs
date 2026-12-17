//! The shape of an edit the browser made to the IME mirror: what it removed around the
//! mirror's selection and what it inserted, recovered by comparing the mirror's text before
//! and after the edit.

use std::ops::Range;

/// An edit relative to the mirror's pre-edit selection, in UTF-16 units. The selection
/// itself is always replaced, as GPUI replaces a selection.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct MirrorEdit<'a> {
    pub(crate) removed_before_selection: usize,
    pub(crate) removed_after_selection: usize,
    pub(crate) inserted_text: &'a str,
}

/// Recovers the edit that turned `old_value` into `new_value`, given the mirror's selection
/// before it (`selection`, in UTF-16 units) and the caret after it.
///
/// Text the two values share is matched only outside the selection, whole characters at a
/// time: text inside it is replaced even where the new text repeats it (replacing "cat" with
/// "car" inserts "car", not "r"), and matching single UTF-16 units could split an emoji.
///
/// Matching the end is ambiguous when the inserted text shares characters with what follows
/// it (inserting "pactor " before "pact" also reads as inserting "or pact" four units later).
/// The browser leaves the caret at the end of an IME edit, so the match stops there.
pub(crate) fn mirror_edit<'a>(
    old_value: &str,
    new_value: &'a str,
    selection: Range<usize>,
    post_edit_caret: Option<usize>,
) -> MirrorEdit<'a> {
    let mut removed_after_selection = old_value
        .encode_utf16()
        .count()
        .saturating_sub(selection.end);
    let mut new_end = new_value.encode_utf16().count();
    let mut inserted_text = new_value;
    for character in old_value.chars().rev() {
        if Some(new_end) == post_edit_caret || character.len_utf16() > removed_after_selection {
            break;
        }
        let Some(rest) = inserted_text.strip_suffix(character) else {
            break;
        };
        inserted_text = rest;
        removed_after_selection -= character.len_utf16();
        new_end -= character.len_utf16();
    }

    let mut removed_before_selection = selection.start;
    for character in old_value.chars() {
        if character.len_utf16() > removed_before_selection {
            break;
        }
        let Some(rest) = inserted_text.strip_prefix(character) else {
            break;
        };
        inserted_text = rest;
        removed_before_selection -= character.len_utf16();
    }

    MirrorEdit {
        removed_before_selection,
        removed_after_selection,
        inserted_text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edit(removed_before: usize, removed_after: usize, inserted: &str) -> MirrorEdit<'_> {
        MirrorEdit {
            removed_before_selection: removed_before,
            removed_after_selection: removed_after,
            inserted_text: inserted,
        }
    }

    #[test]
    fn replacing_a_selection_keeps_the_text_it_shares() {
        assert_eq!(mirror_edit("cat", "car", 0..3, Some(3)), edit(0, 0, "car"));
        assert_eq!(
            mirror_edit("Hello!", "Hello!", 0..6, Some(6)),
            edit(0, 0, "Hello!")
        );
        // Each emoji is two UTF-16 units, and the shared surrogate half isn't split off.
        assert_eq!(
            mirror_edit("😀😀😀", "🕸🕸🕸", 0..6, Some(6)),
            edit(0, 0, "🕸🕸🕸")
        );
    }

    #[test]
    fn text_around_a_partial_selection_is_kept() {
        assert_eq!(
            mirror_edit("a cat b", "a car b", 2..5, Some(5)),
            edit(0, 0, "car")
        );
        assert_eq!(
            mirror_edit("😀cat😀", "😀dog😀", 2..5, Some(5)),
            edit(0, 0, "dog")
        );
    }

    #[test]
    fn insertions_stop_matching_at_the_caret() {
        assert_eq!(
            mirror_edit("pact", "pactor pact", 0..0, Some(7)),
            edit(0, 0, "pactor ")
        );
        assert_eq!(mirror_edit("ab", "abc", 2..2, Some(3)), edit(0, 0, "c"));
    }

    #[test]
    fn deletions_around_a_caret_are_recovered() {
        assert_eq!(mirror_edit("abc", "ab", 3..3, Some(2)), edit(1, 0, ""));
        assert_eq!(mirror_edit("abc", "bc", 0..0, Some(0)), edit(0, 1, ""));
        assert_eq!(mirror_edit("a😀", "a", 3..3, Some(1)), edit(2, 0, ""));
    }
}
