//! The line an answer leaves in the thread, under the row that asked (`design/consistency`,
//! topic 8): an agent's permission request or question, agentZ's own cards, a secret and an
//! MCP server's sign-in all leave this one.

use gpui::{App, px};
use ui::prelude::*;

/// How a request ended, which its line's mark shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AnswerMark {
    /// A yes, or an answer.
    Yes,
    /// A yes to the same from now on too.
    FromNowOn,
    No,
    /// It ended without the user.
    Ended,
    /// What the answer brought is gone since: a secret's file.
    Deleted,
}

impl AnswerMark {
    fn icon(self) -> IconName {
        match self {
            Self::Yes => IconName::Check,
            Self::FromNowOn => IconName::CheckDouble,
            Self::No => IconName::Close,
            Self::Ended => IconName::Dash,
            Self::Deleted => IconName::Trash,
        }
    }
}

/// The line: 30 px in, at the row's words, its mark gray and its words faint. `detail`, what
/// the user answered, stands out a little after them.
pub(crate) fn answer_line(
    mark: AnswerMark,
    words: impl Into<SharedString>,
    detail: Option<String>,
    cx: &App,
) -> Div {
    let colors = cx.theme().colors();
    h_flex()
        .ml(px(30.))
        .pb_1()
        .gap_1p5()
        .min_w_0()
        .text_size(rems_from_px(12_f32))
        .text_color(colors.text_placeholder)
        .child(
            Icon::new(mark.icon())
                .size(IconSize::XSmall)
                .color(Color::Muted),
        )
        .child(
            div()
                // The detail is what's cut when both don't fit.
                .map(|this| match detail {
                    Some(_) => this.flex_none(),
                    None => this.min_w_0().truncate(),
                })
                .child(words.into()),
        )
        .children(detail.map(|detail| {
            div()
                .min_w_0()
                .truncate()
                .text_color(colors.text_muted)
                .child(detail)
        }))
}
