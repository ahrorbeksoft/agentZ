//! A subagent's row in its parent's conversation: its preview, its work and steps, and the
//! strip of a subagent's thread opened full screen.

use std::ops::Range;

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::thread::{Entry, ToolCall};
use gpui::{AnyElement, App, Context, Window};
use markdown::{MarkdownFont, MarkdownStyle};
use projects::{TaskEnd, ThreadId};
use ui::{CommonAnimationExt as _, Tooltip, prelude::*};

use crate::tool_calls::ToolCallKind;

use super::delegation::SubthreadCard;
use super::format::{format_duration, one_line};
use super::tool_call_label::LabelLook;
use super::work_groups::work_row_color;
use super::{AgentView, AgentViewEvent};

impl AgentView {
    /// One of the agent's own subagents (`design/agent-subagents/decisions.md`), which works in
    /// a subthread: a row with the bot, what it's doing in the brighter gray, Open, and a
    /// spinner, or how long it ran and a check. It shows the step the subagent is on while it
    /// runs, and opens to its last steps and its report, as Zed's subagent cards do.
    pub(super) fn render_subagent(
        &self,
        index: usize,
        tool_call: &ToolCall,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ToolCallKind::Subagent(subagent) = ToolCallKind::of(tool_call) else {
            return self.render_tool_call(index, tool_call, window, cx);
        };
        let colors = cx.theme().colors();
        let is_running = tool_call.is_running();
        let subthread = subagent.subthread;
        let end = self
            .store
            .read(cx)
            .thread(subthread)
            .and_then(|thread| Some(thread.task.as_ref()?.outcome.as_ref()?.end));
        let is_stopped = matches!(end, Some(TaskEnd::Cancelled | TaskEnd::Interrupted));
        let failed = !is_stopped && matches!(tool_call.status, acp::ToolCallStatus::Failed);
        // A native subagent's step asks at the end of the thread, and its row says it waits.
        let is_waiting = self
            .thread
            .read(cx)
            .subagent_permission_request(&tool_call.id)
            .is_some();
        let request = self
            .thread
            .read(cx)
            .permission_request(&tool_call.id)
            .map(|request| (request.tool_call_id.clone(), request.title.clone()));
        // It opens to its steps, which are only known once it's followed.
        let is_openable = request.is_none();
        let is_open = is_openable && self.toggled_tool_calls.contains(&tool_call.id);
        let steps = self.subagent_steps(subthread, cx);
        // At work, it's Zed's card; once it ends, the row again.
        if is_running {
            let question = request.and_then(|(tool_call_id, title)| {
                let card = self.render_permission_card(index, &tool_call_id, &title, None, cx)?;
                Some(card.my_1().into_any_element())
            });
            let card = SubthreadCard {
                subthread,
                title: one_line(&subagent.description),
                meta: None,
                can_stop: self
                    .store
                    .read(cx)
                    .thread(subthread)
                    .and_then(|thread| thread.task.as_ref())
                    .is_some_and(projects::Task::can_stop),
                is_waiting,
                question,
            };
            let style = MarkdownStyle::themed(MarkdownFont::Agent, window, cx);
            let report = (0..tool_call.text.len())
                .filter_map(|part| self.markdown((index, part + 1), style.clone(), cx))
                .map(IntoElement::into_any_element)
                .collect();
            return self.render_subthread_card(index, tool_call, card, report, cx);
        }
        let row_group = SharedString::from(format!("tool-call-row-{index}"));
        let toggle = {
            let tool_call_id = tool_call.id.clone();
            cx.listener(move |this, _: &gpui::ClickEvent, _, cx| {
                this.hold_scroll_for_toggle();
                if !this.toggled_tool_calls.remove(&tool_call_id) {
                    this.toggled_tool_calls.insert(tool_call_id.clone());
                }
                this.sync_subagent_threads(cx);
                cx.notify();
            })
        };
        let duration = tool_call.duration.map(format_duration);
        let row = h_flex()
            .id(("tool-call-row", index))
            .debug_selector(|| format!("tool-call-row-{index}"))
            .group(row_group.clone())
            .min_h(px(24.))
            .gap_1p5()
            .px_0p5()
            .rounded_md()
            .when(is_openable, |this| {
                this.cursor_pointer()
                    .hover(|style| style.bg(colors.ghost_element_hover))
                    .on_click(toggle)
            })
            .child(
                h_flex().w(px(24.)).flex_none().justify_center().child(
                    Icon::new(IconName::Bot)
                        .size(IconSize::Small)
                        .color(Color::Custom(work_row_color(cx))),
                ),
            )
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_1p5()
                    .text_size(rems_from_px(13_f32))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_color(colors.text_muted)
                            .child(one_line(&subagent.description)),
                    )
                    .when(is_waiting, |this| {
                        let warning = cx.theme().status().warning;
                        this.child(
                            div()
                                .debug_selector(move || format!("subagent-waiting-{index}"))
                                .flex_none()
                                .px(px(6.))
                                .rounded(px(4.))
                                .bg(warning.opacity(0.12))
                                .text_size(rems_from_px(11_f32))
                                .text_color(warning)
                                .child("Waiting for you"),
                        )
                    }),
            )
            .map(|this| {
                let thread_id = subthread;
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
                                .on_click(cx.listener(
                                    move |this, event: &gpui::ClickEvent, _, cx| {
                                        // The row behind it opens and closes on a click.
                                        cx.stop_propagation();
                                        let other_place =
                                            crate::subthread_rows::wants_other_place(event, cx);
                                        this.open_subthread(thread_id, other_place, cx);
                                    },
                                )),
                        ),
                )
            })
            .when(is_running, |this| {
                this.child(
                    Icon::new(IconName::LoadCircle)
                        .size(IconSize::XSmall)
                        .color(Color::Muted)
                        .with_rotate_animation(2),
                )
            })
            .when(!is_running, |this| {
                this.children(duration.map(|duration| {
                    div()
                        .flex_none()
                        .debug_selector(move || format!("subagent-time-{index}"))
                        .text_size(rems_from_px(12_f32))
                        .text_color(colors.text_placeholder)
                        .child(duration)
                }))
                .child(if is_stopped {
                    Label::new("Stopped")
                        .size(LabelSize::Small)
                        .color(Color::Muted)
                        .into_any_element()
                } else if failed {
                    Label::new("Failed")
                        .size(LabelSize::Small)
                        .color(Color::Error)
                        .into_any_element()
                } else {
                    Icon::new(IconName::Check)
                        .size(IconSize::XSmall)
                        .color(Color::Success)
                        .into_any_element()
                })
            })
            .when(is_openable, |this| {
                this.child(
                    div().flex_none().visible_on_hover(row_group).child(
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

        let permission = request.and_then(|(tool_call_id, title)| {
            let card = self.render_permission_card(index, &tool_call_id, &title, None, cx)?;
            Some(card.ml(px(30.)).my_1().into_any_element())
        });
        let details = if permission.is_some() {
            permission
        } else if is_open {
            Some(self.render_subagent_preview(index, tool_call, subthread, &steps, window, cx))
        } else {
            None
        };
        v_flex()
            .mx_5()
            .child(row)
            .children(details)
            .into_any_element()
    }

    /// Zed's preview of a subagent's work under its row: its last steps, fading at the top
    /// when there are more, its report once it's done, and a strip that opens its subthread.
    fn render_subagent_preview(
        &self,
        index: usize,
        tool_call: &ToolCall,
        subthread: ThreadId,
        steps: &[ToolCall],
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors();
        let border = Self::tool_card_border_color(cx);
        let style = MarkdownStyle::themed(MarkdownFont::Agent, window, cx);
        let report: Vec<AnyElement> = (0..tool_call.text.len())
            .filter_map(|part| self.markdown((index, part + 1), style.clone(), cx))
            .map(IntoElement::into_any_element)
            .collect();
        v_flex()
            .debug_selector(move || format!("subagent-preview-{index}"))
            .ml(px(30.))
            .my_1()
            .rounded_md()
            .border_1()
            .border_color(border)
            .bg(colors.editor_background)
            .overflow_hidden()
            .children(self.render_subagent_work(index, subthread, steps, report, false, cx))
            .into_any_element()
    }

    /// What Zed's subagent card shows of the work once it's opened: the last 8 steps, fading
    /// at the top when there are more, the report once it's done, and the strip that opens
    /// the subthread. Below a card's header, each part is set off by a line.
    pub(super) fn render_subagent_work(
        &self,
        index: usize,
        subthread: ThreadId,
        steps: &[ToolCall],
        report: Vec<AnyElement>,
        below_header: bool,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        const MAX_PREVIEW_STEPS: usize = 8;
        let colors = cx.theme().colors();
        let border = Self::tool_card_border_color(cx);
        let shown = &steps[steps.len().saturating_sub(MAX_PREVIEW_STEPS)..];
        let is_cut = shown.len() < steps.len();
        let has_steps = !shown.is_empty();
        let has_report = !report.is_empty();
        let mut parts = Vec::new();
        if has_steps {
            parts.push(
                div()
                    .debug_selector(move || format!("subagent-steps-{index}"))
                    .relative()
                    .p_1()
                    .when(below_header, |this| this.border_t_1().border_color(border))
                    .children(shown.iter().map(|step| self.render_subagent_step(step, cx)))
                    .when(is_cut, |this| {
                        this.child(div().absolute().inset_0().size_full().bg(
                            gpui::linear_gradient(
                                180.,
                                gpui::linear_color_stop(colors.editor_background, 0.),
                                gpui::linear_color_stop(colors.editor_background.opacity(0.), 0.3),
                            ),
                        ))
                    })
                    .into_any_element(),
            );
        }
        if has_report {
            parts.push(
                div()
                    .debug_selector(move || format!("subagent-report-{index}"))
                    .px_3()
                    .py_2()
                    .when(has_steps || below_header, |this| {
                        this.border_t_1().border_color(border)
                    })
                    .text_ui(cx)
                    .children(report)
                    .into_any_element(),
            );
        }
        parts.push(self.render_full_screen_strip(
            index,
            subthread,
            has_steps || has_report || below_header,
            cx,
        ));
        parts
    }

    /// Zed's strip at the bottom of a subagent's card, which opens its subthread.
    pub(super) fn render_full_screen_strip(
        &self,
        index: usize,
        subthread: ThreadId,
        has_border: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors();
        let border = Self::tool_card_border_color(cx);
        h_flex()
            .id(("subagent-full-screen", index))
            .debug_selector(move || format!("subagent-full-screen-{index}"))
            .py_1()
            .w_full()
            .justify_center()
            .when(has_border, |this| this.border_t_1().border_color(border))
            .cursor_pointer()
            .hover(|style| style.bg(colors.element_hover))
            .child(
                Icon::new(IconName::Maximize)
                    .size(IconSize::Small)
                    .color(Color::Muted),
            )
            .tooltip(Tooltip::text("Make Subagent Full Screen"))
            .on_click(
                cx.listener(move |_, _, _, cx| cx.emit(AgentViewEvent::OpenThread(subthread))),
            )
            .into_any_element()
    }

    /// The steps of a subthread whose card shows them, once it's followed
    /// ([`Self::sync_subagent_threads`]).
    pub(super) fn subagent_steps(&self, subthread: ThreadId, cx: &App) -> Vec<ToolCall> {
        self.subagent_threads
            .get(&subthread)
            .map(|(thread, _)| {
                thread
                    .read(cx)
                    .entries()
                    .iter()
                    .filter_map(|entry| match entry {
                        Entry::ToolCall(step) => Some(step.clone()),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Whether this machine knows any of the subthreads the calls in `batch` started: one it
    /// doesn't has no card, so its call shows as its row.
    pub(super) fn knows_a_subthread(&self, batch: Range<usize>, cx: &App) -> bool {
        let store = self.store.read(cx);
        batch
            .filter_map(|index| self.delegated_subthreads.get(&index))
            .flatten()
            .any(|thread_id| store.thread(*thread_id).is_some())
    }

    /// A subagent's step in its card: the step's own row, as the subthread shows it.
    pub(super) fn render_subagent_step(&self, step: &ToolCall, cx: &App) -> AnyElement {
        let (kind, sentence) = self.tool_call_kind(step, cx);
        let is_running = step.is_running();
        h_flex()
            .min_h(px(24.))
            .gap_1p5()
            .px_0p5()
            .child(
                h_flex()
                    .w(px(24.))
                    .flex_none()
                    .justify_center()
                    .child(self.row_icon(step, &kind, cx)),
            )
            .child(div().flex_1().min_w_0().child(self.render_tool_call_label(
                None,
                step,
                &kind,
                sentence.as_ref(),
                LabelLook::Plain,
                cx,
            )))
            .when(is_running, |this| {
                this.child(
                    Icon::new(IconName::LoadCircle)
                        .size(IconSize::XSmall)
                        .color(Color::Muted)
                        .with_rotate_animation(2),
                )
            })
            .into_any_element()
    }
}
