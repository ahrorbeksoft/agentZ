//! The notice after restarting into an update (topic 6 C, Zed's "Updated to Zed …"): the
//! first launch of a version an update installed says so in the corner, with Release Notes
//! opening the release on GitHub, and goes away by itself.

use gpui::App;
use ui::{Tooltip, prelude::*};

use super::Updates;
use crate::controls::{ActionButton, ActionStyle};

pub(crate) fn render_updated_notice(cx: &App) -> Option<AnyElement> {
    let version = Updates::global(cx).read(cx).updated_notice()?.to_string();
    let notes_url = releases::release_notes_url(&version);
    Some(
        div()
            .absolute()
            .right_4()
            .bottom_4()
            .child(
                v_flex()
                    .id("updated-notice")
                    .debug_selector(|| "updated-notice".into())
                    .occlude()
                    .w(px(300.))
                    .px_3()
                    .py_2p5()
                    .gap_2()
                    .elevation_3(cx)
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                Icon::new(IconName::Sparkle)
                                    .size(IconSize::Small)
                                    .color(Color::Accent),
                            )
                            .child(
                                div().flex_1().child(
                                    Label::new(format!("Updated to agentZ {version}"))
                                        .size(LabelSize::Small),
                                ),
                            )
                            .child(
                                IconButton::new("updated-notice-dismiss", IconName::Close)
                                    .tooltip(Tooltip::text("Dismiss"))
                                    .icon_size(IconSize::XSmall)
                                    .icon_color(Color::Muted)
                                    .on_click(|_, _, cx| {
                                        Updates::global(cx).update(cx, |updates, cx| {
                                            updates.dismiss_updated_notice(cx)
                                        })
                                    }),
                            ),
                    )
                    .child(
                        h_flex().justify_end().child(
                            ActionButton::new("updated-notice-notes", "Release Notes")
                                .style(ActionStyle::Outline)
                                .end_icon(Icon::new(IconName::ArrowUpRight).size(IconSize::XSmall))
                                .on_click(move |_, _, cx| cx.open_url(&notes_url)),
                        ),
                    ),
            )
            .into_any_element(),
    )
}
