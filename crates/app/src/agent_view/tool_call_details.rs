//! What a tool call opens to beyond its output: a file edit's diff, a command's details,
//! and a plan's card.

use std::path::{Path, PathBuf};

use agentz_protocol::thread::{DiffLineKind, FileDiff, ToolCall};
use gpui::{AnyElement, Context, Entity, Pixels, Window};
use markdown::MarkdownElement;
use ui::{CopyButton, ScrollAxes, prelude::*};

use crate::project_switcher::compact_path;
use crate::terminal_entity::Terminal;
use crate::tool_calls;

use super::format::{diff_stat, format_duration, format_elapsed};
use super::rendered_markdown::prose_style;
use super::tool_call::command_text;
use super::work_groups::work_row_color;
use super::{AgentView, AgentViewEvent, with_scrollbar};

/// Unchanged lines shown around an edit, like a diff editor's context.
const DIFF_CONTEXT_LINES: usize = 3;

impl AgentView {
    /// One file's change in an edit: a header with its icon, its path, the lines it added and
    /// removed, and Open, which shows the file in the diff panel; then the diff, with the new
    /// file's line numbers in a gutter, as Zed's editor shows a diff. Long lines scroll sideways.
    /// An edit of one file has no header: its row says the same and has the Open.
    pub(super) fn render_file_diff(
        &self,
        diff: &FileDiff,
        (entry, part): (usize, usize),
        with_header: bool,
        folder: Option<&Path>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors();
        let border = Self::tool_card_border_color(cx);
        let hunk = diff.numbered_hunk(DIFF_CONTEXT_LINES);
        let (added, removed) =
            hunk.iter()
                .fold((0, 0), |(added, removed), (kind, _, _)| match kind {
                    DiffLineKind::Added => (added + 1, removed),
                    DiffLineKind::Removed => (added, removed + 1),
                    DiffLineKind::Context => (added, removed),
                });
        let icon = match tool_calls::file_icon(&diff.path, cx) {
            Some(icon_path) => Icon::from_path(icon_path),
            None => Icon::new(IconName::File),
        };
        let path = diff.path.clone();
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
            .child(div().flex_none().child(diff_stat(added, removed)))
            .child(div().flex_1())
            .child(
                div()
                    .flex_none()
                    .debug_selector(move || format!("tool-diff-open-{entry}-{part}"))
                    .child(
                        Button::new(
                            SharedString::from(format!("tool-diff-open-{entry}-{part}")),
                            "Open",
                        )
                        .label_size(LabelSize::Small)
                        .color(Color::Accent)
                        .end_icon(
                            Icon::new(IconName::ArrowUpRight)
                                .size(IconSize::XSmall)
                                .color(Color::Accent),
                        )
                        .on_click(cx.listener(move |_, _, _, cx| {
                            cx.stop_propagation();
                            cx.emit(AgentViewEvent::OpenDiffFile(path.clone()));
                        })),
                    ),
            );
        let widest = hunk
            .iter()
            .filter_map(|(_, number, _)| *number)
            .max()
            .map(|number| number.to_string().len());
        let lines =
            v_flex()
                .debug_selector(move || format!("tool-diff-lines-{entry}-{part}"))
                .flex_none()
                .min_w_full()
                .children(hunk.into_iter().enumerate().map(
                    |(line_index, (kind, number, line))| {
                        let (marker, background) = match kind {
                            DiffLineKind::Context => ("", None),
                            DiffLineKind::Removed => {
                                ("−", Some(colors.editor_diff_hunk_deleted_background))
                            }
                            DiffLineKind::Added => {
                                ("+", Some(colors.editor_diff_hunk_added_background))
                            }
                        };
                        h_flex()
                            .min_w_full()
                            .pl_1()
                            .whitespace_nowrap()
                            .when_some(background, |this, background| this.bg(background))
                            .when(kind == DiffLineKind::Context, |this| {
                                this.text_color(colors.text_muted)
                            })
                            .when_some(widest, |this, widest| {
                                this.child(
                                    div()
                                        .w(gutter_width(widest))
                                        .flex_none()
                                        .pr(px(6.))
                                        .text_right()
                                        .text_color(colors.editor_line_number)
                                        .child(
                                            number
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
                                    .when(line_index == 0, |this| {
                                        this.debug_selector(move || {
                                            format!("tool-diff-line-{entry}-{part}")
                                        })
                                    })
                                    .pr(px(10.))
                                    .child(line.to_string()),
                            )
                    },
                ));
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
            .line_height(rems_from_px(if self.is_phone() { 19_f32 } else { 18_f32 }))
            .child(lines);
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

    /// An opened command's header, after the command: the folder it ran in, how long it took,
    /// its exit code if it failed, Stop while it runs in agentZ's terminal, and Copy, as Zed's
    /// terminal card has.
    pub(super) fn render_command_details(
        &self,
        index: usize,
        tool_call: &ToolCall,
        terminals: &[Entity<Terminal>],
        exit_code: Option<i64>,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let colors = cx.theme().colors();
        let dim = |text: String, name: &'static str| {
            div()
                .flex_none()
                .debug_selector(move || format!("tool-call-{name}-{index}"))
                .text_size(rems_from_px(12_f32))
                .text_color(colors.text_placeholder)
                .child(text)
                .into_any_element()
        };
        let mut details = Vec::new();
        let folder = tool_calls::command_folder(tool_call)
            .map(PathBuf::from)
            .or_else(|| self.store.read(cx).thread_folder(self.thread_id));
        details.extend(folder.map(|folder| dim(compact_path(&folder), "folder")));
        let is_running = tool_call.is_running();
        let time = if is_running {
            tool_call
                .started_at
                .and_then(|started_at| crate::clock::now().duration_since(started_at).ok())
                .map(format_elapsed)
        } else {
            tool_call.duration.map(format_duration)
        };
        details.extend(time.map(|time| dim(time, "time")));
        if let Some(code) = exit_code.filter(|code| *code != 0) {
            details.push(
                div()
                    .flex_none()
                    .debug_selector(move || format!("tool-call-exit-{index}"))
                    .child(
                        Label::new(format!("Exit code {code}"))
                            .size(LabelSize::Small)
                            .color(Color::Error),
                    )
                    .into_any_element(),
            );
        }
        if is_running
            && terminals
                .iter()
                .any(|terminal| !terminal.read(cx).has_exited())
        {
            let terminals = terminals.to_vec();
            details.push(
                Button::new(("tool-call-stop", index), "Stop")
                    .label_size(LabelSize::Small)
                    .start_icon(Icon::new(IconName::Stop).size(IconSize::XSmall))
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        // Ctrl-C, as a terminal stops what runs in it.
                        for terminal in &terminals {
                            terminal.update(cx, |terminal, cx| terminal.write(vec![0x03], cx));
                        }
                    })
                    .into_any_element(),
            );
        }
        let command = command_text(tool_call);
        details.push(
            CopyButton::new(("tool-call-copy", index), command)
                .icon_size(IconSize::XSmall)
                .tooltip_label("Copy Command")
                .into_any_element(),
        );
        details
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

/// The width of a gutter for line numbers of `digits` digits in the 12 px code font.
fn gutter_width(digits: usize) -> Pixels {
    px(digits as f32 * 7.5 + 6.)
}
