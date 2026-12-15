//! What stays of a secret request once it's answered (design/secrets, topic 5 B): the line
//! under its tool call's row ("Asked for GitHub token"), saying how it ended and, while its
//! file is kept, until when, with Delete now on hover.

use std::time::SystemTime;

use agentz_protocol::thread::{SecretRequest, SecretStatus};
use chrono::{DateTime, Local, TimeZone};
use gpui::{AnyElement, App, Window};
use ui::prelude::*;

/// agentZ's 24-hour clock, unpadded, as the snooze menu writes it.
const TIME_FORMAT: &str = "%-H:%M";

/// When a saved value's file goes: "15:42" today, "15:42 tomorrow", else as the snooze menu
/// writes a later time.
pub(crate) fn kept_until(at: SystemTime, now: SystemTime) -> String {
    kept_until_in(DateTime::<Local>::from(at), DateTime::<Local>::from(now))
}

fn kept_until_in<Tz: TimeZone>(at: DateTime<Tz>, now: DateTime<Tz>) -> String
where
    Tz::Offset: std::fmt::Display,
{
    let time = at.format(TIME_FORMAT).to_string();
    match (at.date_naive() - now.date_naive()).num_days() {
        ..=0 => time,
        1 => format!("{time} tomorrow"),
        _ => crate::snooze::wake_time(at.into(), now.into()),
    }
}

/// The line under the row of the tool call that asked, once the request has ended; `None`
/// while its card waits. Delete now (`delete`) shows on hover while the file is kept.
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
            format!("Saved · kept until {}", kept_until(*deleted_at, now)),
            true,
        ),
        SecretStatus::Declined => (IconName::Close, Color::Muted, "Declined".into(), false),
        SecretStatus::Cancelled => (IconName::Dash, Color::Muted, "Request ended".into(), false),
        SecretStatus::TimedOut => (
            IconName::Dash,
            Color::Muted,
            "No answer in time".into(),
            false,
        ),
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
                            Button::new(("secret-delete", index), "Delete now")
                                .label_size(LabelSize::Small)
                                .color(Color::Muted)
                                .on_click(move |_, window, cx| delete(window, cx)),
                        ),
                )
            })
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use chrono::{FixedOffset, TimeZone as _};

    use super::kept_until_in;

    #[test]
    fn kept_until_names_tomorrow() {
        let zone = FixedOffset::east_opt(0).expect("an offset");
        let at = |day, hour, minute| {
            zone.with_ymd_and_hms(2026, 12, day, hour, minute, 0)
                .single()
                .expect("a time")
        };
        assert_eq!(kept_until_in(at(14, 15, 42), at(14, 9, 0)), "15:42");
        assert_eq!(kept_until_in(at(15, 9, 5), at(14, 15, 42)), "9:05 tomorrow");
    }
}
