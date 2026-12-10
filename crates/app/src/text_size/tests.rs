//! Tests of the app's text size: its keys in the shell, the window's rem, the pill and the
//! bounds.

use std::time::Duration;

use agentz_protocol::spaces::SpacesSnapshot;
use gpui::{Focusable as _, TestAppContext, VisualTestContext};

use super::*;
use crate::machines::MachineId;
use crate::server_client::ServerClient;
use crate::shell::Shell;

fn open_shell(cx: &mut TestAppContext) -> &mut VisualTestContext {
    cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(
            MachineId::Local,
            "This Mac".into(),
            SpacesSnapshot::default(),
            cx,
        );
        crate::machines::init_for_test(vec![client], cx);
        crate::sidebar::init(cx);
    });
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    shell.update_in(cx, |shell, window, cx| {
        window.focus(&shell.focus_handle(cx), cx)
    });
    cx.run_until_parked();
    cx
}

fn shown_size(cx: &mut VisualTestContext) -> (f32, f32) {
    cx.run_until_parked();
    cx.update(|window, cx| (text_size(cx), f32::from(window.rem_size())))
}

/// Cmd-+ (or Cmd-=) and Cmd-- step every text by a pixel, which the window's rem and the code
/// font follow; Cmd-0 puts it back. The size is kept in the app's settings.
#[gpui::test]
fn the_keys_step_the_whole_app_and_cmd_0_resets_it(cx: &mut TestAppContext) {
    let cx = open_shell(cx);
    assert_eq!(shown_size(cx), (14., 16.));

    cx.simulate_keystrokes(crate::platform_keys("cmd-=", "ctrl-="));
    assert_eq!(shown_size(cx), (15., 16. * 15. / 14.));
    cx.simulate_keystrokes(crate::platform_keys("cmd-+", "ctrl-+"));
    assert_eq!(shown_size(cx).0, 16.);
    cx.update(|_, cx| {
        assert_eq!(
            AppSettingsStore::global(cx).read(cx).settings().text_size,
            16.
        );
        assert_eq!(theme::theme_settings(cx).ui_font_size(cx), px(16.));
        assert_eq!(theme::theme_settings(cx).buffer_font_size(cx), px(15.5));
    });

    cx.simulate_keystrokes(crate::platform_keys(
        "cmd-- cmd-- cmd--",
        "ctrl-- ctrl-- ctrl--",
    ));
    assert_eq!(shown_size(cx).0, 13.);
    cx.simulate_keystrokes(crate::platform_keys("cmd-0", "ctrl-0"));
    assert_eq!(shown_size(cx), (14., 16.));
}

/// The size stays within 10 and 24 px.
#[gpui::test]
fn the_size_stays_between_10_and_24(cx: &mut TestAppContext) {
    let cx = open_shell(cx);
    for _ in 0..20 {
        cx.simulate_keystrokes(crate::platform_keys("cmd-=", "ctrl-="));
    }
    assert_eq!(shown_size(cx).0, MAX_TEXT_SIZE);
    for _ in 0..20 {
        cx.simulate_keystrokes(crate::platform_keys("cmd--", "ctrl--"));
    }
    assert_eq!(shown_size(cx).0, MIN_TEXT_SIZE);
}

/// A pill says the new size for a moment after the last change.
#[gpui::test]
fn a_pill_shows_the_size_for_a_moment(cx: &mut TestAppContext) {
    let cx = open_shell(cx);
    assert!(cx.debug_bounds("text-size-pill").is_none());
    cx.simulate_keystrokes(crate::platform_keys("cmd-=", "ctrl-="));
    cx.run_until_parked();
    assert!(cx.debug_bounds("text-size-pill").is_some());

    // Another change keeps it up from then on.
    cx.executor().advance_clock(Duration::from_millis(1000));
    cx.simulate_keystrokes(crate::platform_keys("cmd-=", "ctrl-="));
    cx.executor().advance_clock(Duration::from_millis(1000));
    cx.run_until_parked();
    assert!(cx.debug_bounds("text-size-pill").is_some());
    cx.executor().advance_clock(PILL_DURATION);
    cx.run_until_parked();
    assert!(cx.debug_bounds("text-size-pill").is_none());
}
