//! t3code's chat text hierarchy in the messages' markdown, and the user's bubble on dark and
//! light themes.

use gpui::{AbsoluteLength, FontWeight, Hsla};
use theme::{GlobalTheme, ThemeRegistry};

use super::super::messages::user_message_background;
use super::super::rendered_markdown::{chat_style, reply_style};
use super::*;

fn use_theme(name: &str, cx: &mut App) {
    let theme = ThemeRegistry::global(cx)
        .get(name)
        .expect("a bundled theme");
    let theme = crate::theme_colors::quiet_fills(theme, cx);
    GlobalTheme::update_theme(cx, theme);
}

/// A reply's body is at 90% so its bold text and headings, at the full text color and
/// semibold, lead it; inline code is a size down on a soft fill; code blocks have 8 px
/// corners; tables keep the body's size with t3code's padding.
#[gpui::test]
fn a_replys_bold_text_and_headings_lead_its_body(cx: &mut TestAppContext) {
    let (_view, cx) = open(2, false, cx);
    cx.update(|window, cx| {
        let text = cx.theme().colors().text;
        let reply = reply_style(window, cx);
        assert_eq!(reply.base_text_style.color, text.opacity(0.9));
        assert_eq!(reply.strong.color, Some(text));
        assert_eq!(reply.strong.font_weight, Some(FontWeight::SEMIBOLD));
        assert_eq!(reply.heading.text.color, Some(text));
        assert_eq!(reply.heading.text.font_weight, Some(FontWeight::SEMIBOLD));

        // Tables have no size of their own, so they're at the body's 14 px.
        let body = reply.base_text_style.font_size.to_pixels(window.rem_size());
        assert_eq!(body, px(14.));
        assert_eq!(reply.table_cell_padding, point(px(12.), px(7.)));

        let code_size = reply
            .inline_code
            .font_size
            .expect("inline code has a size")
            .to_pixels(window.rem_size());
        assert_eq!(code_size, body * 0.85);
        assert_eq!(reply.inline_code.color, Some(text));
        assert_eq!(reply.inline_code.background_color, Some(text.opacity(0.08)));

        let corner = Some(AbsoluteLength::Pixels(px(8.)));
        let corners = &reply.code_block.corner_radii;
        for radius in [
            corners.top_left,
            corners.top_right,
            corners.bottom_left,
            corners.bottom_right,
        ] {
            assert_eq!(radius, corner);
        }

        // The user's own message stays at the full text color.
        assert_eq!(chat_style(window, cx).base_text_style.color, text);
    });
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
