//! What a tool call opens to beyond its output: a file edit's diff and a plan's card.

use std::path::Path;

use agentz_protocol::thread::{DiffLineKind, HunkLine, ToolCall};
use gpui::{AnyElement, Context, Pixels, Window};
use markdown::MarkdownElement;
use ui::{ScrollAxes, prelude::*};

use crate::tool_calls;

use super::format::diff_stat;
use super::rendered_markdown::prose_style;
use super::work_groups::work_row_color;
use super::{AgentView, kept_scroll_handle, with_scrollbar};

impl AgentView {
    /// One file's change in an edit: a header with its icon, its path, the lines it added and
    /// removed; then the diff, with the new file's line numbers in a gutter, as Zed's editor
    /// shows a diff, and a "…" for the lines left out between two changes. Long lines scroll
    /// sideways. An edit of one file has no header: its row says the same.
    pub(super) fn render_file_diff(
        &self,
        tool_call: &ToolCall,
        (entry, part): (usize, usize),
        with_header: bool,
        folder: Option<&Path>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let diff = tool_call.diffs.get(part)?;
        let shown = self.shown_diff(&tool_call.id, part, diff);
        let scroll_key = format!("tool-diff-{entry}-{part}");
        // Its block, drawn a moment ago, says whether the lines fit.
        let scroll_handle = kept_scroll_handle(&scroll_key, window, cx);
        if scroll_handle.bounds().size.width > px(0.) {
            shown.scrolls.set(scroll_handle.max_offset().x > px(0.));
        }
        let colors = cx.theme().colors();
        let border = Self::tool_card_border_color(cx);
        let lines = || shown.hunks.iter().flatten();
        let (added, removed) = lines().fold((0, 0), |(added, removed), line| match line.kind {
            DiffLineKind::Added => (added + 1, removed),
            DiffLineKind::Removed => (added, removed + 1),
            DiffLineKind::Context => (added, removed),
        });
        let icon = match tool_calls::file_icon(&diff.path, cx) {
            Some(icon_path) => Icon::from_path(icon_path),
            None => Icon::new(IconName::File),
        };
        let header = h_flex()
            .debug_selector(move || format!("tool-diff-header-{entry}-{part}"))
            .h(px(28.))
            .gap_1p5()
            .pl(px(10.))
            .pr_1()
            .when(part > 0, |this| this.border_t_1())
            .border_b_1()
            .border_color(border)
            .bg(Self::tool_card_header_bg(cx))
            .child(
                icon.size(IconSize::XSmall)
                    .color(Color::Custom(work_row_color(cx))),
            )
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .font_buffer(cx)
                    .text_size(rems_from_px(12_f32))
                    .text_color(colors.text)
                    .child(tool_calls::display_path(
                        &diff.path.to_string_lossy(),
                        folder,
                    )),
            )
            .child(div().flex_none().child(diff_stat(added, removed)));
        let widest = lines()
            .filter_map(|line| line.number)
            .max()
            .map(|number| number.to_string().len());
        let render_line = |line: &HunkLine, is_first: bool| {
            let (marker, background) = match line.kind {
                DiffLineKind::Context => ("", None),
                DiffLineKind::Removed => ("−", Some(colors.editor_diff_hunk_deleted_background)),
                DiffLineKind::Added => ("+", Some(colors.editor_diff_hunk_added_background)),
            };
            h_flex()
                .min_w_full()
                .pl_1()
                .whitespace_nowrap()
                .when_some(background, |this, background| this.bg(background))
                .when(line.kind == DiffLineKind::Context, |this| {
                    this.text_color(colors.text_muted)
                })
                .when_some(widest, |this, widest| {
                    this.child(
                        div()
                            .w(gutter_width(widest))
                            .flex_none()
                            .pr(GUTTER_PADDING)
                            .text_right()
                            .text_color(colors.editor_line_number)
                            .child(
                                line.number
                                    .map(|number| number.to_string())
                                    .unwrap_or_default(),
                            ),
                    )
                })
                .child(
                    div()
                        .w(px(14.))
                        .flex_none()
                        .text_center()
                        .text_color(colors.text_muted)
                        .child(marker),
                )
                .child(
                    div()
                        .when(is_first, |this| {
                            this.debug_selector(move || format!("tool-diff-line-{entry}-{part}"))
                        })
                        .pr(px(10.))
                        .child(line.text.clone()),
                )
                .into_any_element()
        };
        // On the Changes panel's hunk headers' background.
        let render_gap = |gap: usize| {
            div()
                .debug_selector(move || format!("tool-diff-gap-{entry}-{part}-{gap}"))
                .min_w_full()
                .pl(px(6.))
                .bg(colors.element_background)
                .text_color(colors.text_muted)
                .child("…")
                .into_any_element()
        };
        let mut rows = Vec::new();
        for (hunk_index, hunk) in shown.hunks.iter().enumerate() {
            if hunk_index > 0 {
                rows.push(render_gap(hunk_index - 1));
            }
            rows.extend(
                hunk.iter()
                    .enumerate()
                    .map(|(index, line)| render_line(line, hunk_index == 0 && index == 0)),
            );
        }
        let lines = v_flex()
            .debug_selector(move || format!("tool-diff-lines-{entry}-{part}"))
            .flex_none()
            .min_w_full()
            .children(rows);
        let scroller = div()
            .id(ElementId::Name(format!("tool-diff-{entry}-{part}").into()))
            .debug_selector(move || format!("tool-diff-{entry}-{part}"))
            .flex()
            .w_full()
            .overflow_x_scroll()
            .restrict_scroll_to_axis()
            .pt_1()
            // The scrollbar lies under the last line, not over it.
            .pb(if shown.scrolls.get() { px(10.) } else { px(4.) })
            .font_buffer(cx)
            .text_size(rems_from_px(12_f32))
            .line_height(rems_from_px(if self.is_phone() { 19_f32 } else { 18_f32 }))
            .child(lines);
        Some(
            v_flex()
                .when(with_header, |this| this.child(header))
                .child(with_scrollbar(
                    scroller,
                    div().w_full(),
                    scroll_key,
                    ScrollAxes::Horizontal,
                    window,
                    cx,
                ))
                .into_any_element(),
        )
    }

    /// A plan the agent asks to approve, as a card with "Plan" at its top and the plan drawn
    /// as markdown, as Zed's permission card shows a plan.
    pub(super) fn render_plan_card(
        &self,
        index: usize,
        tool_call: &ToolCall,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let colors = cx.theme().colors();
        let border = Self::tool_card_border_color(cx);
        let style = prose_style(window, cx);
        let parts: Vec<MarkdownElement> = (0..tool_call.text.len())
            .filter_map(|part| self.markdown((index, part + 1), style.clone(), cx))
            .collect();
        if parts.is_empty() {
            return None;
        }
        Some(
            v_flex()
                .debug_selector(move || format!("tool-call-plan-{index}"))
                .ml(px(30.))
                .my_1()
                .rounded_md()
                .border_1()
                .border_color(border)
                .bg(colors.editor_background)
                .overflow_hidden()
                .child(
                    h_flex()
                        .h(px(26.))
                        .px(px(10.))
                        .border_b_1()
                        .border_color(border)
                        .text_size(rems_from_px(12_f32))
                        .text_color(colors.text_placeholder)
                        .child("Plan"),
                )
                .child(div().px(px(12.)).py(px(10.)).children(parts))
                .into_any_element(),
        )
    }
}

/// The space between a gutter's line numbers and the lines.
pub(super) const GUTTER_PADDING: Pixels = px(6.);

/// The width of a gutter for line numbers of `digits` digits in the 12 px code font, with
/// [`GUTTER_PADDING`] after them.
pub(super) fn gutter_width(digits: usize) -> Pixels {
    px(digits as f32 * 7.5 + 6.)
}
