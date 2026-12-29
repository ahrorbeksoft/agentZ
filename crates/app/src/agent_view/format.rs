//! Small text formats shared across the view: token counts and diff stats. Times are
//! [`crate::times`]'s.

use gpui::App;
use ui::prelude::*;

use crate::theme_colors;

/// Like Zed: `950`, `1.2k`, `45k`, `1.5M`.
pub(crate) fn humanize_token_count(count: u64) -> String {
    match count {
        0..=999 => count.to_string(),
        1_000..=9_999 => {
            let thousands = count / 1_000;
            let hundreds = (count % 1_000 + 50) / 100;
            match hundreds {
                0 => format!("{thousands}k"),
                10 => format!("{}k", thousands + 1),
                _ => format!("{thousands}.{hundreds}k"),
            }
        }
        10_000..=999_999 => format!("{}k", (count + 500) / 1_000),
        _ => {
            let millions = count / 1_000_000;
            let hundred_thousands = (count % 1_000_000 + 50_000) / 100_000;
            match hundred_thousands {
                0 => format!("{millions}M"),
                10 => format!("{}M", millions + 1),
                _ => format!("{millions}.{hundred_thousands}M"),
            }
        }
    }
}

pub(crate) fn diff_stat(added: usize, removed: usize) -> impl IntoElement {
    DiffStat {
        added,
        removed,
        shows_zero: true,
    }
}

/// [`diff_stat`] for a tool call's row, without a count of zero: muted, it's still brighter
/// than the row's own gray, and a created file has nothing removed to say.
pub(super) fn row_diff_stat(added: usize, removed: usize) -> impl IntoElement {
    DiffStat {
        added,
        removed,
        shows_zero: added == 0 && removed == 0,
    }
}

/// Lines added in green and removed in red, a count of zero muted, as t3code's (#25251).
#[derive(IntoElement)]
pub(crate) struct DiffStat {
    added: usize,
    removed: usize,
    shows_zero: bool,
}

impl RenderOnce for DiffStat {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = theme_colors::diff_colors(cx);
        let added = theme_colors::diff_count_color(self.added, colors.added, cx);
        let removed = theme_colors::diff_count_color(self.removed, colors.deleted, cx);
        h_flex()
            .gap_1()
            .when(self.shows_zero || self.added > 0, |this| {
                this.child(
                    Label::new(format!("+{}", self.added))
                        .size(LabelSize::Small)
                        .color(Color::Custom(added)),
                )
            })
            .when(self.shows_zero || self.removed > 0, |this| {
                this.child(
                    Label::new(format!("−{}", self.removed))
                        .size(LabelSize::Small)
                        .color(Color::Custom(removed)),
                )
            })
    }
}

/// Text for a one-line row: every run of whitespace, newlines included, as one space, as t3code's
/// `truncate`d rows show a multi-line command. GPUI starts a new line at each newline even in
/// truncated text.
pub(super) fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}
