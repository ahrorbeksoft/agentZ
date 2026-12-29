//! What a tool call opens to beyond its output: a file edit's diff and a plan's card.

use std::path::Path;

use agentz_protocol::thread::{FileDiff, ToolCall};
use gpui::{AnyElement, Context, Pixels, Window};
use markdown::MarkdownElement;
use ui::{ScrollAxes, prelude::*};

use crate::tool_calls;

use super::diff_lines::{DiffLines, render_diff_lines};
use super::format::diff_stat;
use super::rendered_markdown::prose_style;
use super::work_groups::work_row_color;
use super::{AgentView, with_scrollbar};

impl AgentView {
    /// One file's change in an edit: a header with its icon, its path, the lines it added and
    /// removed; then the diff, with the new file's line numbers in a gutter, as Zed's editor
    /// shows a diff. Long lines scroll sideways. An edit of one file has no header: its row
    /// says the same.
    pub(super) fn render_file_diff(
        &self,
        diff: &FileDiff,
        (entry, part): (usize, usize),
        with_header: bool,
        folder: Option<&Path>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let border = Self::tool_card_border_color(cx);
        let lines = DiffLines::kept(format!("tool-diff-lines-{entry}-{part}"), diff, window, cx);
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
                    .text_color(cx.theme().colors().text)
                    .child(tool_calls::display_path(
                        &diff.path.to_string_lossy(),
                        folder,
                    )),
            )
            .child(
                div()
                    .flex_none()
                    .child(diff_stat(lines.added, lines.removed)),
            );
        let line_height = rems_from_px(if self.is_phone() { 19_f32 } else { 18_f32 });
        let row_height = line_height.to_pixels(window.rem_size());
        let scroller = div()
            .id(ElementId::Name(format!("tool-diff-{entry}-{part}").into()))
            .debug_selector(move || format!("tool-diff-{entry}-{part}"))
            .flex()
            .w_full()
            .overflow_x_scroll()
            .restrict_scroll_to_axis()
            .py_1()
            .font_buffer(cx)
            .text_size(rems_from_px(12_f32))
            .line_height(line_height)
            .child(render_diff_lines(&lines, (entry, part), row_height, cx));
        v_flex()
            .when(with_header, |this| this.child(header))
            .child(with_scrollbar(
                scroller,
                div().w_full(),
                format!("tool-diff-{entry}-{part}"),
                ScrollAxes::Horizontal,
                window,
                cx,
            ))
            .into_any_element()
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
