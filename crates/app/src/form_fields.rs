//! Tab and Shift-Tab between a form's fields, as Zed's forms take them (its skill creator's
//! `FocusNextField` and `FocusPreviousField`), or through everything in a dialog that takes
//! the keys, its buttons too ([`tabs_within`]). Either goes round within it, so the keys never
//! leave it for what's behind it.

use gpui::{App, FocusHandle, InteractiveElement, KeyBinding, Window, actions};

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

/// The arrows too, in a dialog with a list to pick from.
pub fn bind_arrows(context: &'static str, cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("down", FocusNextField, Some(context)),
        KeyBinding::new("up", FocusPreviousField, Some(context)),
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

/// Tab and Shift-Tab, bound with [`bind_keys`], go through the tab stops in `element`, whose
/// focus `within` tracks.
pub fn tabs_within<E: InteractiveElement>(element: E, within: &FocusHandle) -> E {
    let (next, previous) = (within.clone(), within.clone());
    element
        .on_action(move |_: &FocusNextField, window, cx| focus_next_within(&next, true, window, cx))
        .on_action(move |_: &FocusPreviousField, window, cx| {
            focus_next_within(&previous, false, window, cx)
        })
}

/// Focuses the tab stop after the one with the keys, or before it, passing over those outside
/// `within`: the window's order has what's behind a dialog too.
pub fn focus_next_within(within: &FocusHandle, forward: bool, window: &mut Window, cx: &mut App) {
    let started_at = window.focused(cx);
    let mut first = None;
    loop {
        if forward {
            window.focus_next(cx);
        } else {
            window.focus_prev(cx);
        }
        let focused = window.focused(cx);
        if focused != started_at && within.contains_focused(window, cx) {
            return;
        }
        if focused.is_none() || focused == first {
            // Nothing in it takes the keys.
            if let Some(started_at) = started_at {
                window.focus(&started_at, cx);
            }
            return;
        }
        first = first.or(focused);
    }
}
