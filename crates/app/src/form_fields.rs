//! The keyboard in dialogs, prompts, Settings and the other sheets, one place for all of them:
//! [`keyboard_scope`] makes everything in one that can be clicked, and every text field, a stop
//! of Tab and Shift-Tab, ringed in the app's focus color while the keyboard is on it. Enter and
//! Space press the button they're on; Enter in a field is the dialog's own, which submits.
//! Tab goes round within the dialog, so the keys never leave it for what's behind it.
//!
//! And the same two keys between the fields of a form in a thread's card
//! ([`FocusNextField`]), as Zed's forms take them.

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

/// `container` with everything in it reached by the keyboard. Its key context is the scope's
/// own, so what it holds sets its own on an element inside it.
pub fn keyboard_scope<E: InteractiveElement + IntoElement>(container: E, cx: &App) -> TabScope {
    tab_scope(
        StyleRefinement::default().shadow(crate::theme_colors::focus_ring(cx)),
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
