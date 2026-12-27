//! What stays of a secret request once it's answered (design/secrets, topic 5 B): the line
//! under its tool call's row ("Asked for GitHub token"), saying how it ended and, while its
//! file is kept, until when, with Delete Now on hover.

use std::time::SystemTime;

use agentz_protocol::thread::{SecretRequest, SecretStatus};
use gpui::{AnyElement, App, Window};
use ui::prelude::*;

use crate::times::format_moment;

/// The line under the row of the tool call that asked, once the request has ended; `None`
/// while its card waits. Delete Now (`delete`) shows on hover while the file is kept.
pub fn render_secret_outcome(
    index: usize,
    request: &SecretRequest,
    now: SystemTime,
    delete: impl Fn(&mut Window, &mut App) + 'static,
    cx: &App,
) -> Option<AnyElement> {
    let (icon, color, words, can_delete) = match &request.status {
        SecretStatus::Pending => return None,
        SecretStatus::Saved { deleted_at } => (
            IconName::Check,
            Color::Success,
            format!("Saved · kept until {}", format_moment(*deleted_at, now)),
            true,
        ),
        SecretStatus::Declined => (IconName::Close, Color::Muted, "Declined".into(), false),
        SecretStatus::Cancelled => (IconName::Dash, Color::Muted, "Request ended".into(), false),
        SecretStatus::Deleted => (IconName::Trash, Color::Muted, "Deleted".into(), false),
    };
    let colors = cx.theme().colors();
    let group = SharedString::from(format!("secret-outcome-{index}"));
    Some(
        h_flex()
            .id(("secret-outcome", index))
            .debug_selector(move || format!("secret-outcome-{index}"))
            .group(group.clone())
            .ml(px(30.))
            .pb_1()
            .gap_1p5()
            .min_w_0()
            .text_size(rems_from_px(12_f32))
            .text_color(colors.text_placeholder)
            .child(Icon::new(icon).size(IconSize::XSmall).color(color))
            .child(div().flex_none().child(words))
            .when(can_delete, |this| {
                this.child(
                    div()
                        .flex_none()
                        .visible_on_hover(group)
                        .debug_selector(move || format!("secret-delete-{index}"))
                        .child(
                            Button::new(("secret-delete", index), "Delete Now")
                                .label_size(LabelSize::Small)
                                .color(Color::Muted)
                                .on_click(move |_, window, cx| delete(window, cx)),
                        ),
                )
            })
            .into_any_element(),
    )
}
