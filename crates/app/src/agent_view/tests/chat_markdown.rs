//! The user's bubble on dark and light themes.

use theme::{GlobalTheme, ThemeRegistry};

use super::super::messages::user_message_background;
use super::*;

fn use_theme(name: &str, cx: &mut App) {
    let theme = ThemeRegistry::global(cx)
        .get(name)
        .expect("a bundled theme");
    GlobalTheme::update_theme(cx, theme);
}

/// On a dark theme the bubble is the sidebar's selected row made solid over the thread, as
/// t3code's #25323; on a light one it's a gray button's.
#[gpui::test]
fn the_users_bubble_is_the_selected_rows_tone_on_dark_themes(cx: &mut TestAppContext) {
    cx.update(crate::init_for_test);
    cx.update(|cx| {
        use_theme("Neutral Dark", cx);
        let colors = cx.theme().colors();
        let bubble = user_message_background(cx);
        assert_eq!(bubble.a, 1.);
        assert_eq!(
            bubble,
            colors
                .editor_background
                .blend(colors.ghost_element_selected)
        );
        assert!(
            bubble.l > colors.editor_background.l,
            "lighter than the thread"
        );

        use_theme("Warm Paper", cx);
        let colors = cx.theme().colors();
        assert_eq!(user_message_background(cx), colors.element_background);
    });
}
