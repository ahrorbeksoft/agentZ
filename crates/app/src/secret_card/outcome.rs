//! What stays of a secret request once it's answered (design/secrets, topic 5 B): the line
//! under its tool call's row ("Asked for GitHub token"), saying how it ended and, while its
//! file is kept, until when, with Delete Now on hover. A secret kept in a setting says which;
//! it's changed there.

use std::time::SystemTime;

use agentz_protocol::thread::{SecretRequest, SecretStatus};
use gpui::{AnyElement, App, Window};
use ui::prelude::*;

use crate::answer_line::{AnswerMark, answer_line};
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
    let (mark, words, can_delete) = match &request.status {
        SecretStatus::Pending => return None,
        SecretStatus::Saved { deleted_at } => (
            AnswerMark::Yes,
            format!(
                "You saved it · kept until {}",
                format_moment(*deleted_at, now)
            ),
            true,
        ),
        SecretStatus::Set => {
            let words = match &request.setting {
                Some(setting) => format!("You saved it · kept in {}", setting.kept_in),
                None => "You saved it".to_string(),
            };
            (AnswerMark::Yes, words, false)
        }
        SecretStatus::Cancelled if request.lost_its_setting() => (
            AnswerMark::Ended,
            "Not saved · what it was for has changed".into(),
            false,
        ),
        SecretStatus::Declined => (AnswerMark::No, "You declined".into(), false),
        SecretStatus::Cancelled => (AnswerMark::Ended, "Request ended".into(), false),
        SecretStatus::Deleted => (AnswerMark::Deleted, "Deleted".into(), false),
    };
    let group = SharedString::from(format!("secret-outcome-{index}"));
    Some(
        answer_line(mark, words, None, cx)
            .id(("secret-outcome", index))
            .debug_selector(move || format!("secret-outcome-{index}"))
            .group(group.clone())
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
