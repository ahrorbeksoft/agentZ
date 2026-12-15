//! One tool call's row: its header, the output it opens to, and agentZ's own tools' views
//! of what they made.

use std::borrow::Cow;
use std::path::Path;
use std::time::SystemTime;

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::thread::{FileDiff, ToolAnswer, ToolCall};
use gpui::{AnyElement, App, Context, Entity, Window};
use markdown::{MarkdownFont, MarkdownStyle};
use ui::{CommonAnimationExt as _, ScrollAxes, prelude::*};

use crate::animated_height::{Motion, animated_height};
use crate::terminal_entity::Terminal;
use crate::tool_calls::{
    self, CallState, OwnPart, OwnResult, OwnTool, SpanStyle, ThreadLine, ThreadState, ToolCallKind,
};

use super::format::{diff_stat, format_duration, one_line};
use super::messages::render_mode_switch;
use super::permissions::render_answer_line;
use super::work_groups::{row_time, work_row_color};
use super::{AgentView, AgentViewEvent, with_scrollbar};

impl AgentView {
    /// A tool call's row (`design/tool-calls-2/decisions.md`): what it did, in the same words for
    /// every agent. Opened, the row becomes the header of a card holding what it read, ran or
    /// wrote, as Zed draws an opened tool call.
    pub(super) fn render_tool_call(
        &self,
        index: usize,
        tool_call: &ToolCall,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // While its card asks the agent's own questions, the card is their one title.
        if self.is_asking_questions(tool_call, cx) || self.is_requesting_secret(tool_call, cx) {
            return div().into_any_element();
        }
        let needs_confirmation = self
            .thread
            .read(cx)
            .permission_request(&tool_call.id)
            .is_some();
        if !needs_confirmation
            && let Some(batch) = self.delegation_batch(index)
            && self.knows_a_subthread(batch.clone(), cx)
        {
            if batch.start != index {
                return div().into_any_element();
            }
            return self.render_delegation_batch(batch, cx);
        }
        // A publish's row is the artifact's card, or for a page it later republished a line
        // (design/artifacts, topics 1 and 2).
        if !needs_confirmation
            && let Some((artifact, version)) = tool_calls::published_artifact(tool_call)
            && let Some(card) = self.render_published_artifact(index, artifact, version, cx)
        {
            return card;
        }
        let is_running = tool_call.is_running();
        let denied = !is_running && tool_call.answer.as_ref().is_some_and(ToolAnswer::is_denied);
        let is_plan = is_plan(tool_call);
        let names_questions = tool_call
            .answer
            .as_ref()
            .and_then(ToolAnswer::asked)
            .is_some();
        let named = named_tool_call(tool_call, needs_confirmation);
        let tool_call = named.as_ref();
        let is_stopped =
            tool_call.stopped && !matches!(tool_call.status, acp::ToolCallStatus::Completed);
        let failed = did_fail(tool_call);
        let is_execute = matches!(tool_call.kind, acp::ToolKind::Execute);
        let (kind, sentence) = self.tool_call_kind(tool_call, cx);
        let has_content = !tool_call.text.is_empty()
            || !tool_call.diffs.is_empty()
            || !tool_call.terminals.is_empty()
            || !tool_call.images.is_empty()
            || tool_call.raw_input.is_some();
        let is_openable = has_content && !needs_confirmation;
        let is_open = needs_confirmation || self.toggled_tool_calls.contains(&tool_call.id);
        let motion_key = tool_call_motion_key(&tool_call.id);
        // Closing, its details stay while they shrink away.
        let shows_details = is_open || self.is_closing(&motion_key);
        // A permission card grows as it comes.
        let motion = if needs_confirmation {
            Motion::Toggle(true)
        } else {
            self.content_motion(&motion_key, is_open)
        };
        let (added, removed) = self
            .tool_diff_stats
            .get(&tool_call.id)
            .copied()
            .unwrap_or_else(|| {
                tool_call.diffs.iter().map(FileDiff::line_counts).fold(
                    (0, 0),
                    |(added, removed), (more_added, more_removed)| {
                        (added + more_added, removed + more_removed)
                    },
                )
            });
        let terminals: Vec<Entity<Terminal>> = tool_call
            .terminals
            .iter()
            .filter_map(|terminal_id| self.tool_terminals.get(terminal_id))
            .map(|view| view.read(cx).terminal().clone())
            .collect();
        let exit_code = terminals
            .iter()
            .find_map(|terminal| terminal.read(cx).frame()?.exited.as_ref()?.code)
            .map(i64::from)
            .or_else(|| tool_calls::exit_code(tool_call).map(i64::from));
        let exited_badly = exit_code.is_some_and(|code| code != 0);

        let output = if shows_details && has_content && !is_plan {
            self.render_tool_output(index, tool_call, &kind, window, cx)
        } else {
            Vec::new()
        };
        let plan = (is_plan && shows_details)
            .then(|| self.render_plan_card(index, tool_call, window, cx))
            .flatten();
        let buttons = self.render_permission_buttons(index, &tool_call.id, !is_plan, cx);
        let is_card = !is_plan && (!output.is_empty() || buttons.is_some());
        let is_command_card = is_card && is_execute;

        let row_group = SharedString::from(format!("tool-call-row-{index}"));
        let toggle = {
            let tool_call_id = tool_call.id.clone();
            cx.listener(move |this, _: &gpui::ClickEvent, _, cx| {
                this.hold_scroll_for_toggle();
                let closing = this.toggled_tool_calls.remove(&tool_call_id);
                if !closing {
                    this.toggled_tool_calls.insert(tool_call_id.clone());
                }
                this.note_toggle(motion_key.clone(), closing, Some(index), cx);
                cx.notify();
            })
        };
        let opens = sentence.as_ref().and_then(|sentence| sentence.opens);
        let setting = sentence
            .as_ref()
            .and_then(|sentence| sentence.setting.clone());
        // What came of one of agentZ's tools, after its sentence; one that made something has
        // Open instead.
        let result = match &kind {
            ToolCallKind::Own {
                tool,
                arguments,
                output: Some(output),
            } if opens.is_none() && CallState::of_call(tool_call) == CallState::Done => {
                let duration = tool_call.duration.map(format_duration);
                tool.result(arguments, output, duration.as_deref())
            }
            _ => None,
        };
        let stat = (added + removed > 0).then(|| diff_stat(added, removed).into_any_element());
        // An opened command's header says its exit code in place of "Failed".
        let status = if is_running {
            None
        } else if denied {
            Some(("Denied", Color::Muted))
        } else if is_stopped {
            Some(("Stopped", Color::Muted))
        } else {
            None
        };
        // t3code marks a failed call with a red ✕; an opened command's header says its exit
        // code instead.
        let failed_mark =
            !is_running && !denied && !is_stopped && failed && !(is_command_card && exited_badly);
        let command_details = if is_command_card {
            self.render_command_details(index, tool_call, &terminals, exit_code, cx)
        } else {
            Vec::new()
        };
        let diff_open = is_open
            .then(|| single_diff_in_row(tool_call, &kind))
            .flatten()
            .map(|diff| diff.path.clone());
        let colors = cx.theme().colors();
        let row = h_flex()
            .id(("tool-call-row", index))
            .debug_selector(|| format!("tool-call-row-{index}"))
            .group(row_group.clone())
            .min_h(if is_card && self.is_phone() {
                px(42.)
            } else {
                self.work_row_height()
            })
            .gap_1p5()
            .px_0p5()
            .when(!is_card, |this| this.rounded_md())
            .when(is_openable, |this| {
                this.cursor_pointer()
                    .hover(|style| style.bg(colors.ghost_element_hover))
                    .on_click(toggle)
            })
            .child(
                h_flex()
                    .w(px(24.))
                    .flex_none()
                    .justify_center()
                    .child(if names_questions {
                        Icon::new(IconName::CircleHelp)
                            .size(IconSize::Small)
                            .color(Color::Custom(work_row_color(cx)))
                    } else {
                        tool_call_icon(tool_call, &kind, cx)
                    }),
            )
            .child(self.render_tool_call_label(
                Some(index),
                tool_call,
                &kind,
                sentence.as_ref(),
                cx,
            ))
            .children(stat.map(|stat| div().flex_none().child(stat)))
            .when_some(result, |this, result| {
                let element = div()
                    .flex_none()
                    .debug_selector(move || format!("tool-call-result-{index}"));
                this.child(match result {
                    OwnResult::Words(words) => element
                        .max_w(px(260.))
                        .truncate()
                        .text_size(rems_from_px(12_f32))
                        .text_color(colors.text_placeholder)
                        .child(one_line(&words)),
                    OwnResult::Changes { added, removed } => {
                        element.child(diff_stat(added as usize, removed as usize))
                    }
                })
            })
            .when_some(opens, |this, thread_id| {
                this.child(
                    div()
                        .flex_none()
                        .debug_selector(move || format!("tool-call-open-{index}"))
                        .child(
                            Button::new(("tool-call-open", index), "Open")
                                .label_size(LabelSize::Small)
                                .color(Color::Accent)
                                .end_icon(
                                    Icon::new(IconName::ArrowUpRight)
                                        .size(IconSize::XSmall)
                                        .color(Color::Accent),
                                )
                                .on_click(cx.listener(move |_, _, _, cx| {
                                    // The row behind it opens and closes on a click.
                                    cx.stop_propagation();
                                    cx.emit(AgentViewEvent::OpenThread(thread_id));
                                })),
                        ),
                )
            })
            .when_some(setting, |this, place| {
                this.child(
                    div()
                        .flex_none()
                        .debug_selector(move || format!("tool-call-setting-{index}"))
                        .child(
                            Button::new(
                                ("tool-call-setting", index),
                                format!("Open {}", place.label()),
                            )
                            .label_size(LabelSize::Small)
                            .color(Color::Accent)
                            .end_icon(
                                Icon::new(IconName::ArrowUpRight)
                                    .size(IconSize::XSmall)
                                    .color(Color::Accent),
                            )
                            .on_click(cx.listener(
                                move |_, _, _, cx| {
                                    cx.stop_propagation();
                                    cx.emit(AgentViewEvent::OpenSettingsPlace(place.clone()));
                                },
                            )),
                        ),
                )
            })
            .when_some(diff_open, |this, path| {
                this.child(
                    div()
                        .flex_none()
                        .debug_selector(move || format!("tool-diff-open-{index}-0"))
                        .child(
                            Button::new(("tool-diff-open", index), "Open")
                                .label_size(LabelSize::Small)
                                .color(Color::Accent)
                                .end_icon(
                                    Icon::new(IconName::ArrowUpRight)
                                        .size(IconSize::XSmall)
                                        .color(Color::Accent),
                                )
                                .on_click(cx.listener(move |_, _, _, cx| {
                                    // The row behind it opens and closes on a click.
                                    cx.stop_propagation();
                                    cx.emit(AgentViewEvent::OpenDiffFile(path.clone()));
                                })),
                        ),
                )
            })
            .children(command_details)
            .when(is_running, |this| {
                this.child(
                    Icon::new(IconName::LoadCircle)
                        .size(IconSize::XSmall)
                        .color(Color::Muted)
                        .with_rotate_animation(2),
                )
            })
            .when_some(status, |this, (word, color)| {
                this.child(
                    div()
                        .flex_none()
                        .debug_selector(move || format!("tool-call-status-{index}"))
                        .child(Label::new(word).size(LabelSize::Small).color(color)),
                )
            })
            .when(failed_mark, |this| {
                this.child(
                    div()
                        .flex_none()
                        .debug_selector(move || format!("tool-call-status-{index}"))
                        .child(
                            Icon::new(IconName::Close)
                                .size(IconSize::XSmall)
                                .color(Color::Error),
                        ),
                )
            })
            .children(
                (!self.is_touch())
                    .then_some(tool_call.started_at)
                    .flatten()
                    .map(|time| row_time(time, row_group.clone())),
            )
            .when(is_openable, |this| {
                // Touch can't hover: the chevron is always there.
                this.child(
                    div()
                        .flex_none()
                        .debug_selector(move || format!("tool-call-chevron-{index}"))
                        .when(!self.is_touch(), |chevron| {
                            chevron.visible_on_hover(row_group)
                        })
                        .child(
                            Icon::new(if is_open {
                                IconName::ChevronUp
                            } else {
                                IconName::ChevronDown
                            })
                            .size(IconSize::XSmall)
                            .color(Color::Muted),
                        ),
                )
            });
        let answer_line = tool_call
            .answer
            .as_ref()
            .filter(|_| !needs_confirmation)
            .map(|answer| render_answer_line(index, answer, cx))
            .or_else(|| match &kind {
                ToolCallKind::Own {
                    tool: OwnTool::RequestSecret,
                    ..
                } => self.render_secret_outcome(index, tool_call, cx),
                _ => None,
            });

        let border = Self::tool_card_border_color(cx);
        let content = if is_card {
            // Images are as tall as they may be already, so their card shows them whole.
            let has_images = !tool_call.images.is_empty();
            let body = (!output.is_empty()).then(|| {
                let terminal_background = cx.theme().colors().terminal_background;
                with_scrollbar(
                    v_flex()
                        .id(("tool-call-output", index))
                        .debug_selector(|| format!("tool-call-output-{index}"))
                        .when(!has_images, |this| this.max_h(rems(24.)))
                        .overflow_y_scroll()
                        .children(output),
                    div()
                        .border_t_1()
                        .border_color(border)
                        .when(is_execute, |this| this.bg(terminal_background)),
                    format!("tool-call-output-{}", tool_call.id),
                    ScrollAxes::Vertical,
                    window,
                    cx,
                )
            });
            let colors = cx.theme().colors();
            // A command that failed gets Zed's dashed red border.
            let is_failed_command = is_command_card && (failed || exited_badly);
            // The border sits just outside the row, so its header stays where the closed row
            // was and nothing moves as it opens.
            v_flex()
                .debug_selector(|| format!("tool-call-card-{index}"))
                .mt(-px(1.))
                .mx(-px(1.))
                .mb_1()
                .when(!self.is_phone(), |this| this.rounded_md())
                .when(self.is_phone(), |this| this.rounded(px(10.)))
                .border_1()
                .map(|this| {
                    if is_failed_command {
                        this.border_dashed()
                            .border_color(cx.theme().status().error.opacity(0.6))
                    } else {
                        this.border_color(border)
                    }
                })
                .bg(colors.editor_background)
                .overflow_hidden()
                .child(
                    v_flex()
                        .bg(Self::tool_card_header_bg(cx))
                        .child(row)
                        .children(answer_line),
                )
                .child(animated_height(
                    ("tool-call-motion", index),
                    motion,
                    v_flex().children(body).children(buttons),
                ))
                .into_any_element()
        } else {
            v_flex()
                .child(row)
                .children(answer_line)
                .child(animated_height(
                    ("tool-call-motion", index),
                    motion,
                    v_flex()
                        .children(plan)
                        .children(buttons.map(|buttons| div().ml(px(30.)).child(buttons))),
                ))
                .into_any_element()
        };
        v_flex()
            .mx_5()
            .child(content)
            .children(
                tool_call
                    .mode_switch
                    .as_ref()
                    .map(|switch| render_mode_switch(index, switch, cx)),
            )
            .into_any_element()
    }

    /// What an opened tool call shows in its card, each part reaching the card's edges: an
    /// edit's diffs, a new or deleted file's lines, a search's matches, a web search's pages, a
    /// command's terminal, or else what the tool sent back, as printed. "Input" at its end opens
    /// the JSON the agent passed, as Zed's "View Raw Input" does.
    fn render_tool_output(
        &self,
        index: usize,
        tool_call: &ToolCall,
        kind: &ToolCallKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let is_execute = matches!(tool_call.kind, acp::ToolKind::Execute);
        let is_edit = matches!(tool_call.kind, acp::ToolKind::Edit) || !tool_call.diffs.is_empty();
        let folder = self.store.read(cx).thread_folder(self.thread_id);
        // agentZ's own tools say what came back in words; one that failed says why, as printed.
        let own_view = match kind {
            ToolCallKind::Own {
                tool,
                arguments,
                output: Some(output),
            } if CallState::of_call(tool_call) == CallState::Done => {
                Some(tool.view(arguments, output))
            }
            _ => None,
        };

        let mut output = Vec::new();
        match own_view {
            Some(parts) => {
                if !parts.is_empty() {
                    output.push(self.render_own_view(index, parts, folder.as_deref(), cx));
                }
            }
            None => {
                let with_header = single_diff_in_row(tool_call, kind).is_none();
                for (diff_index, diff) in tool_call.diffs.iter().enumerate() {
                    output.push(self.render_file_diff(
                        diff,
                        (index, diff_index),
                        with_header,
                        folder.as_deref(),
                        window,
                        cx,
                    ));
                }
                for terminal_id in &tool_call.terminals {
                    if let Some(terminal) = self.tool_terminals.get(terminal_id) {
                        output.push(
                            div()
                                .w_full()
                                .py_1()
                                .child(terminal.clone())
                                .into_any_element(),
                        );
                    }
                }
                for part in 0..tool_call.text.len() {
                    let element = self
                        .markdown(
                            (index, part + 1),
                            card_output_style(is_execute, window, cx),
                            cx,
                        )
                        .map(|markdown| div().text_xs().child(markdown).into_any_element());
                    output.extend(element);
                }
            }
        }
        for image_index in 0..tool_call.images.len() {
            output.push(
                div()
                    .px(px(10.))
                    .py(px(6.))
                    .child(self.render_tool_image(index, tool_call, image_index, window, cx))
                    .into_any_element(),
            );
        }
        // As in Zed, a tool call with an image shows only the image. When there is no output at
        // all, open directly to its input JSON instead of a blank box with collapsed "Input".
        let only_input = output.is_empty();
        let shows_input =
            !is_execute && !is_edit && tool_call.images.is_empty() && tool_call.raw_input.is_some();
        if shows_input {
            output.push(
                div()
                    .px(px(10.))
                    .py_1()
                    .child(self.render_tool_input(index, &tool_call.id, only_input, window, cx))
                    .into_any_element(),
            );
        }
        output
    }

    /// What one of agentZ's tools gave back, in words (`design/agentz-tools`, topic 4): lines
    /// in the row's gray with names brighter, threads with a dot for how they're doing and
    /// when they were last active, and what a command printed in the code font.
    fn render_own_view(
        &self,
        index: usize,
        parts: Vec<OwnPart>,
        folder: Option<&Path>,
        cx: &App,
    ) -> AnyElement {
        let colors = cx.theme().colors();
        let status = cx.theme().status();
        let now = crate::clock::now();
        let span = |span: tool_calls::Span| {
            // Short words never shrink, so a line truncates in its names and paths.
            let is_short = span.text.chars().count() <= 16;
            div()
                .map(|this| {
                    if is_short {
                        this.flex_none()
                    } else {
                        this.min_w_0().truncate()
                    }
                })
                .map(|this| match span.style {
                    SpanStyle::Bright => this.text_color(colors.text_muted),
                    SpanStyle::Plain => this,
                    SpanStyle::Dim => this.text_color(colors.text_placeholder),
                    SpanStyle::Code => this.font_buffer(cx),
                    SpanStyle::Error => this.text_color(status.error),
                })
                .child(one_line(&span.text))
        };
        let thread = |line: ThreadLine| {
            let dot = div().size(px(6.)).flex_none().rounded_full();
            let dot = match line.state {
                ThreadState::Working => dot.bg(colors.text_accent),
                ThreadState::Waiting => dot.bg(status.warning),
                ThreadState::Failed => dot.bg(status.error),
                ThreadState::Idle => dot.border_1().border_color(colors.text_placeholder),
            };
            let at = line
                .at
                .as_deref()
                .and_then(|at| chrono::DateTime::parse_from_rfc3339(at).ok())
                .map(|at| crate::sidebar::format_relative_time(SystemTime::from(at), now));
            let details = line
                .details
                .iter()
                .map(|detail| format!("· {detail}"))
                .collect::<Vec<_>>()
                .join(" ");
            h_flex()
                .min_w_0()
                .gap_2()
                .child(dot)
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_color(colors.text_muted)
                        .child(one_line(&line.title)),
                )
                .when(!details.is_empty(), |this| {
                    this.child(div().min_w_0().truncate().child(details))
                })
                .child(div().flex_1())
                .children(at.map(|at| {
                    div()
                        .flex_none()
                        .text_color(colors.text_placeholder)
                        .child(at)
                }))
        };
        v_flex()
            .debug_selector(move || format!("tool-call-words-{index}"))
            .px(px(10.))
            .py(px(6.))
            .gap_0p5()
            .text_size(rems_from_px(12_f32))
            .line_height(rems_from_px(20_f32))
            .text_color(work_row_color(cx))
            .children(parts.into_iter().map(|part| {
                match part {
                    OwnPart::Line(spans) => h_flex()
                        .min_w_0()
                        .gap_1()
                        .children(spans.into_iter().map(span))
                        .into_any_element(),
                    OwnPart::Thread(line) => thread(line).into_any_element(),
                    OwnPart::Printed(text) => div()
                        .font_buffer(cx)
                        .line_height(rems_from_px(17_f32))
                        .text_color(colors.text_muted)
                        .child(text)
                        .into_any_element(),
                    OwnPart::Prose(text) => div()
                        .text_size(rems_from_px(13_f32))
                        .text_color(colors.text_muted)
                        .child(text)
                        .into_any_element(),
                    OwnPart::File {
                        path,
                        added,
                        removed,
                    } => h_flex()
                        .min_w_0()
                        .gap_1p5()
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .font_buffer(cx)
                                .text_color(colors.text_muted)
                                .child(tool_calls::display_path(&path, folder)),
                        )
                        .child(
                            div()
                                .flex_none()
                                .child(diff_stat(added as usize, removed as usize)),
                        )
                        .into_any_element(),
                }
            }))
            .into_any_element()
    }
}

/// Tool output is secondary to the conversation, so it uses the small buffer-font sizing Zed
/// uses for command cards. Its code blocks wrap long lines at their edge, as t3code's tool
/// output does, where Zed's scroll sideways.
pub(super) fn tool_output_style(
    is_terminal_tool: bool,
    window: &Window,
    cx: &App,
) -> MarkdownStyle {
    let mut style = MarkdownStyle::themed(MarkdownFont::Agent, window, cx);
    if is_terminal_tool {
        style = style.with_agent_buffer_font(cx);
    }
    style.code_block_overflow_x_scroll = false;
    style.base_text_style.font_size = rems_from_px(12_f32).into();
    style.base_text_style.line_height = rems_from_px(17_f32).into();
    style.code_block.text.font_size = Some(rems_from_px(12_f32).into());
    style.code_block.text.line_height = Some(rems_from_px(17_f32).into());
    style.code_block.margin.top = Some(gpui::Length::Definite(px(0.).into()));
    style.code_block.margin.bottom = Some(gpui::Length::Definite(px(0.).into()));
    style
}

/// The one file an edit changed, when its card shows that diff without a header of its own:
/// the row already says the path and the lines, and has the Open (`design/tool-calls-2`,
/// topic 2D, for several files each gets a header).
fn single_diff_in_row<'a>(tool_call: &'a ToolCall, kind: &ToolCallKind) -> Option<&'a FileDiff> {
    match (tool_call.diffs.as_slice(), kind) {
        ([diff], kind) if !matches!(kind, ToolCallKind::Own { .. }) => Some(diff),
        _ => None,
    }
}

/// A plan the agent asks to approve, as Claude Agent's ExitPlanMode is: a change of mode
/// showing the plan, which is markdown.
pub(super) fn is_plan(tool_call: &ToolCall) -> bool {
    matches!(tool_call.kind, acp::ToolKind::SwitchMode) && !tool_call.text.is_empty()
}

/// A tool call's icon: a read's or an edit's file's own type's icon, as Zed's edit cards show;
/// otherwise t3code's by its ACP kind (an eye for a read, a pen on a square for an edit), and
/// the agentZ mark for agentZ's tools.
pub(super) fn tool_call_icon(tool_call: &ToolCall, kind: &ToolCallKind, cx: &App) -> Icon {
    // t3code's icons by what a call did (`workEntryIconName`).
    let icon = match kind {
        ToolCallKind::Own {
            tool: OwnTool::RequestSecret,
            ..
        } => IconName::Lock,
        ToolCallKind::Own { .. } => IconName::AgentZ,
        ToolCallKind::Subagent(_) => IconName::Bot,
        ToolCallKind::Plain => match tool_call.kind {
            acp::ToolKind::Read => IconName::Eye,
            acp::ToolKind::Edit | acp::ToolKind::Delete | acp::ToolKind::Move => {
                IconName::SquarePen
            }
            acp::ToolKind::Search => IconName::MagnifyingGlass,
            acp::ToolKind::Execute => IconName::ToolTerminal,
            acp::ToolKind::Think => IconName::Brain,
            acp::ToolKind::Fetch => IconName::ToolWeb,
            _ if !tool_call.diffs.is_empty() => IconName::SquarePen,
            _ => IconName::Wrench,
        },
    };
    Icon::new(icon)
        .size(IconSize::Small)
        .color(Color::Custom(work_row_color(cx)))
}

/// Whether a tool call failed on its own: not one the user denied, or one the turn's stop
/// cut off.
pub(super) fn did_fail(tool_call: &ToolCall) -> bool {
    matches!(tool_call.status, acp::ToolCallStatus::Failed)
        && !tool_call.stopped
        && !tool_call.answer.as_ref().is_some_and(ToolAnswer::is_denied)
}

/// The command an Execute tool call ran, on one line: a backslash before a newline continues
/// it on the next line, so on one line it's a space. Prefers `raw_input.command` when the
/// agent only titled the call by a generic label or binary name (Devin's "Ran git").
pub(super) fn command_text(tool_call: &ToolCall) -> String {
    let title = tool_call.title.trim().trim_matches('`');
    let raw = if is_abbreviated_command_title(title) {
        tool_calls::command_from_input(tool_call)
    } else {
        None
    };
    let text = raw.as_deref().unwrap_or(title);
    text.replace("\\\r\n", " ").replace("\\\n", " ")
}

fn is_abbreviated_command_title(title: &str) -> bool {
    let lowered = title.to_ascii_lowercase();
    if matches!(
        lowered.as_str(),
        "" | "terminal" | "tool" | "run command" | "execute" | "shell" | "bash" | "exec"
    ) {
        return true;
    }
    // Devin titles exec calls with just the binary name ("Ran git", "Ran python3").
    ["Ran ", "Running ", "Run "]
        .iter()
        .find_map(|prefix| title.strip_prefix(prefix))
        .is_some_and(|rest| !rest.is_empty() && !rest.contains(char::is_whitespace))
}

/// The tool call as its row names it: once answered, one that asked questions names them
/// ("Asked: Approach"), and an approved plan says so.
/// Names a tool call's details opening or closing ([`AgentView::note_toggle`]).
pub(super) fn tool_call_motion_key(tool_call_id: &acp::ToolCallId) -> SharedString {
    format!("tool-call-{tool_call_id}").into()
}

pub(super) fn named_tool_call(tool_call: &ToolCall, needs_confirmation: bool) -> Cow<'_, ToolCall> {
    let denied =
        !tool_call.is_running() && tool_call.answer.as_ref().is_some_and(ToolAnswer::is_denied);
    let is_approved_plan = is_plan(tool_call)
        && !needs_confirmation
        && !denied
        && (tool_call.answer.is_some() || tool_call.mode_switch.is_some());
    match tool_call.answer.as_ref().and_then(ToolAnswer::asked) {
        Some(questions) => Cow::Owned(ToolCall {
            title: format!("Asked: {questions}"),
            ..tool_call.clone()
        }),
        None if is_approved_plan => Cow::Owned(ToolCall {
            title: "Approved the plan".to_string(),
            ..tool_call.clone()
        }),
        None => Cow::Borrowed(tool_call),
    }
}

/// What a tool printed, in its card: in the code font, each line on one line and the block
/// scrolling sideways, as Zed's code blocks do, reaching the card's edges.
fn card_output_style(is_execute: bool, window: &Window, cx: &App) -> MarkdownStyle {
    let mut style = tool_output_style(is_execute, window, cx);
    let length = |pixels: f32| {
        Some(gpui::DefiniteLength::Absolute(
            gpui::AbsoluteLength::Pixels(px(pixels)),
        ))
    };
    style.code_block_overflow_x_scroll = true;
    style.code_block.border_widths = Default::default();
    style.code_block.border_style = None;
    style.code_block.background = None;
    style.code_block.corner_radii = Default::default();
    style.code_block.padding = gpui::EdgesRefinement {
        top: length(6.),
        right: length(10.),
        bottom: length(6.),
        left: length(10.),
    };
    style
}
