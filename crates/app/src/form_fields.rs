//! The keyboard in dialogs, prompts, Settings and the other sheets, one place for all of them:
//! [`keyboard_scope`] makes everything in one that can be clicked, and every text field, a stop
//! of Tab and Shift-Tab, ringed in the app's focus color while the keyboard is on it. Enter and
//! Space press the button they're on; Enter in a field is the dialog's own, which submits.
//! Tab goes round within the dialog, so the keys never leave it for what's behind it.
//!
//! And the same two keys through a card in a thread's conversation, a question's or a secret's
//! ([`tabs_within`]), whose fields and buttons are tab stops themselves.

use gpui::{
    App, FocusHandle, InteractiveElement, IntoElement, KeyBinding, NoAction, StyleRefinement,
    Styled as _, TAB_SCOPE_STOP_CONTEXT, TabScope, Window, actions, tab_scope,
};

const KEY_CONTEXT: &str = "KeyboardScope";

actions!(
    form,
    [
        /// Moves to the form's next field.
        FocusNextField,
        /// Moves to the form's previous field.
        FocusPreviousField,
    ]
);

pub fn init(cx: &mut App) {
    bind_keys(KEY_CONTEXT, cx);
    cx.bind_keys([
        // Unbound where a control has the focus, these click it instead of submitting.
        KeyBinding::new("enter", NoAction, Some(TAB_SCOPE_STOP_CONTEXT)),
        KeyBinding::new("space", NoAction, Some(TAB_SCOPE_STOP_CONTEXT)),
        // A login's terminal takes its own Tab.
        KeyBinding::new("tab", NoAction, Some(crate::terminal_view::KEY_CONTEXT)),
        KeyBinding::new(
            "shift-tab",
            NoAction,
            Some(crate::terminal_view::KEY_CONTEXT),
        ),
    ]);
}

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

/// `container` with everything in it reached by the keyboard. Its key context is the scope's
/// own, so what it holds sets its own on an element inside it.
pub fn keyboard_scope<E: InteractiveElement + IntoElement>(container: E, cx: &App) -> TabScope {
    tab_scope(
        StyleRefinement::default().shadow(ui::utils::focus_ring(cx)),
        container
            .key_context(KEY_CONTEXT)
            .on_action(|_: &FocusNextField, window, cx| window.focus_next_in_scope(true, cx))
            .on_action(|_: &FocusPreviousField, window, cx| window.focus_next_in_scope(false, cx)),
    )
}

/// The arrows between a question's answers, the way they sit: `root`, which has the focus as
/// the question opens, stands for the main answer at the right end, which Enter gives there.
pub fn focus_next_answer(root: &FocusHandle, forward: bool, window: &mut Window, cx: &mut App) {
    if !forward && root.is_focused(window) {
        window.focus_next_in_scope(false, cx);
    }
    window.focus_next_in_scope(forward, cx);
}

/// Tab and Shift-Tab, bound with [`bind_keys`], go through the tab stops in `element`, a card in
/// the conversation, whose focus `within` tracks.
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

/// A dialog alone in a test's window, as the shell's modal layer holds it.
#[cfg(test)]
pub(crate) struct ScopeForTest(pub(crate) gpui::AnyView);

#[cfg(test)]
impl gpui::Render for ScopeForTest {
    fn render(&mut self, _: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
        use gpui::ParentElement as _;
        keyboard_scope(gpui::div().size_full().child(self.0.clone()), cx)
    }
}

/// Presses and releases Enter on what has the focus, which clicks a button as it's released.
#[cfg(test)]
pub(crate) fn press_focused(cx: &mut gpui::VisualTestContext) {
    let keystroke = gpui::Keystroke::parse("enter").expect("a key");
    cx.simulate_event(gpui::KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    cx.simulate_event(gpui::KeyUpEvent { keystroke });
    cx.run_until_parked();
}
