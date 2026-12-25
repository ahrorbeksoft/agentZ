//! The user's bubble on dark and light themes.

use gpui::Hsla;
use theme::{GlobalTheme, ThemeRegistry};

use super::super::messages::user_message_background;
use super::*;

fn use_theme(name: &str, cx: &mut App) {
    let theme = ThemeRegistry::global(cx)
        .get(name)
        .expect("a bundled theme");
    let theme = crate::theme_colors::quiet_fills(theme, cx);
    GlobalTheme::update_theme(cx, theme);
}

/// On a dark theme the bubble is the sidebar's selected row made solid over the thread, as
/// t3code's #25323; on a light one it's as it was.
#[gpui::test]
fn the_users_bubble_is_the_selected_rows_tone_on_dark_themes(cx: &mut TestAppContext) {
    cx.update(crate::init_for_test);
    cx.update(|cx| {
        // A t3code palette: its `sidebarRowActive`.
        use_theme("T3 Code Dark", cx);
        let colors = cx.theme().colors();
        assert_eq!(user_message_background(cx), colors.ghost_element_selected);
        assert_ne!(user_message_background(cx), colors.editor_background);

        // A Zed theme: its text at 11% over the thread, solid.
        use_theme("One Dark", cx);
        let colors = cx.theme().colors();
        let bubble = user_message_background(cx);
        assert_eq!(bubble.a, 1.);
        let expected: Hsla = colors.editor_background.blend(Hsla {
            a: colors.text.a * 0.11,
            ..colors.text
        });
        assert_eq!(bubble, expected);
        assert!(
            bubble.l > colors.editor_background.l,
            "lighter than the thread"
        );

        use_theme("T3 Code Light", cx);
        let colors = cx.theme().colors();
        assert_eq!(user_message_background(cx), colors.element_background);
    });
}
