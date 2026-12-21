//! Tests that text an input method commits or composes hides the pointer as typing does.

use super::*;

#[crate::test]
fn text_input_hides_cursor_until_mouse_motion(cx: &mut TestAppContext) {
    use crate::{CursorHideMode, point, px};

    let (test, cx) = cx.add_window_view(|_, cx| PendingTextInputTestView::new(cx));
    test.update_in(cx, |test, window, cx| {
        window.focus(&test.focus_handle, cx);
        window.activate_window();
    });
    let mut platform = cx.test_window(cx.window_handle());
    let Some(mut handler) = platform.take_input_handler() else {
        std::panic!("the focused view takes text input");
    };
    // An emptied or cancelled composition isn't typing.
    handler.replace_and_mark_text_in_range(None, "", None);
    handler.replace_text_in_range(None, "");
    assert!(cx.update(|_, cx| cx.is_cursor_visible()));

    handler.replace_and_mark_text_in_range(None, "ni", Some(2..2));
    platform.set_input_handler(handler);
    assert!(!cx.update(|_, cx| cx.is_cursor_visible()));
    test.update(cx, |test, _| assert_eq!(test.text.take(), "ni"));
    cx.simulate_mouse_move(point(px(10.), px(10.)), None, Modifiers::default());
    assert!(cx.update(|_, cx| cx.is_cursor_visible()));

    let Some(mut handler) = platform.take_input_handler() else {
        std::panic!("the focused view takes text input");
    };
    handler.commit_text_on_pointer_press("ni");
    test.update(cx, |test, _| assert_eq!(test.text.take(), "ni"));
    assert!(cx.update(|_, cx| cx.is_cursor_visible()));
    cx.update(|_, cx| cx.set_cursor_hide_mode(CursorHideMode::OnTyping));
    handler.replace_text_in_range(None, "你");
    platform.set_input_handler(handler);
    assert!(!cx.update(|_, cx| cx.is_cursor_visible()));
    cx.update(|window, cx| {
        window.simulate_mouse_move(point(px(20.), px(20.)), cx);
        assert!(cx.is_cursor_visible());
        cx.set_cursor_hide_mode(CursorHideMode::Never);
    });
    let Some(mut handler) = platform.take_input_handler() else {
        std::panic!("the focused view takes text input");
    };
    handler.replace_and_mark_text_in_range(None, "a", None);
    handler.replace_text_in_range(None, "b");
    platform.set_input_handler(handler);
    assert!(cx.update(|_, cx| cx.is_cursor_visible()));
    test.update(cx, |test, _| assert_eq!(test.text.take(), "你ab"));
}
