//! Tests of the composer's keys for the thread: the command palette lists them where the
//! composer has focus.

use super::*;

/// The command palette lists what's handled where it was opened (`Window::available_actions`),
/// so the composer's keys are there once it has focus.
#[gpui::test]
fn the_composers_keys_are_in_the_command_palette(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let focus = view.read_with(cx, |view, cx| view.composer.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    cx.run_until_parked();
    let available: Vec<&'static str> = cx.update(|window, cx| {
        window
            .available_actions(cx)
            .iter()
            .map(|action| action.name())
            .collect()
    });
    for name in ["agent::CycleModeSelector"] {
        assert!(available.contains(&name), "{name} is available");
    }
}
