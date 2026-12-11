//! Tab and Shift-Tab between a form's fields, as Zed's forms take them (its skill creator's
//! `FocusNextField` and `FocusPreviousField`). A dialog's form goes round within its own
//! fields, so the keys never leave it for what's behind it.

use gpui::{App, FocusHandle, KeyBinding, Window, actions};

actions!(
    form,
    [
        /// Moves to the form's next field.
        FocusNextField,
        /// Moves to the form's previous field.
        FocusPreviousField,
    ]
);

/// Tab and Shift-Tab, in a form's key context.
pub fn bind_keys(context: &'static str, cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("tab", FocusNextField, Some(context)),
        KeyBinding::new("shift-tab", FocusPreviousField, Some(context)),
    ]);
}

/// Focuses the field after the one with the keys, or before it, going round. False when none
/// of `fields` has them, so the keys aren't the form's and nothing moves.
pub fn focus_next_field(
    fields: &[FocusHandle],
    forward: bool,
    window: &mut Window,
    cx: &mut App,
) -> bool {
    let Some(current) = fields
        .iter()
        .position(|field| field.contains_focused(window, cx))
    else {
        return false;
    };
    let count = fields.len();
    let next = if forward {
        (current + 1) % count
    } else {
        (current + count - 1) % count
    };
    window.focus(&fields[next], cx);
    true
}
