//! Delegated tasks in the parent's conversation: the card of subthreads started together,
//! their results as they come back, and the card of subthreads at work.

use std::ops::Range;
use std::time::SystemTime;

use agentz_protocol::thread::{Entry, ToolCall};
use gpui::{AnyElement, App, Context, Window};
use markdown::{MarkdownFont, MarkdownStyle};
use projects::{TaskEnd, ThreadId};
use ui::{SpinnerLabel, Tooltip, prelude::*};

use crate::project_info::workspace_icon;
use crate::sidebar::{SUBTHREADS_INITIAL_COUNT, SUBTHREADS_PAGE_COUNT};

use crate::subthread_rows::{
    is_running, latest_line, render_agent_avatar, result_line, subthread_ran, thread_agent_icon,
    wants_other_place,
};

use super::format::{diff_stat, format_duration};
use super::thread_panel::ChangeStat;
use super::work_groups::work_row_color;
use super::{AgentView, summary_part};

impl AgentView {
    /// The subthreads started together, in one card (`design/subthreads-machines/decisions.md`,
    /// topic 4): "Started 8 subthreads · 4 running · 2 queued", then a row each, in the order
    /// the agent started them for good, each changing in place (`design/planned-ui`, topic 4
    /// A). They're those of the calls in `batch`, one `delegate_tasks` or several
    /// `delegate_task` one after another.
    pub(super) fn render_delegation_batch(
        &self,
        batch: Range<usize>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let start = batch.start;
        let subthreads: Vec<(usize, usize, ThreadId)> = batch
            .flat_map(|index| {
                self.delegated_subthreads
                    .get(&index)
                    .into_iter()
                    .flatten()
                    .enumerate()
                    .map(move |(position, thread_id)| (index, position, *thread_id))
            })
            .collect();
        let (running, queued) = {
            let store = self.store.read(cx);
            let tasks: Vec<&projects::Task> = subthreads
                .iter()
                .filter_map(|(_, _, thread_id)| store.thread(*thread_id)?.task.as_ref())
                .filter(|task| task.outcome.is_none())
                .collect();
            let queued = tasks.iter().filter(|task| task.is_queued()).count();
            (tasks.len() - queued, queued)
        };
        let title_size = LabelSize::Custom(rems_from_px(13_f32));
        let title = match subthreads.len() {
            1 => "Started a subthread".to_string(),
            count => format!("Started {count} subthreads"),
        };
        let header = h_flex()
            .h_8()
            .px_2()
            .gap_1p5()
            .bg(Self::tool_card_header_bg(cx))
            .child(
                div()
                    .debug_selector(move || format!("subthread-batch-{start}-title"))
                    .child(Label::new(title).size(title_size)),
            )
            .children(
                [(running, "running"), (queued, "queued")]
                    .into_iter()
                    .filter(|(count, _)| *count > 0)
                    .map(|(count, state)| {
                        div()
                            .debug_selector(move || {
                                format!("subthread-batch-{start}-{count}-{state}")
                            })
                            .child(
                                // The title's size, so the two sit on one baseline.
                                Label::new(format!("· {count} {state}"))
                                    .size(title_size)
                                    .color(Color::Muted),
                            )
                    }),
            );
        let shown = self
            .shown_subthreads
            .get(&start)
            .copied()
            .unwrap_or(SUBTHREADS_INITIAL_COUNT);
        let hidden_count = subthreads.len().saturating_sub(shown);
        let rows: Vec<AnyElement> = subthreads
            .into_iter()
            .take(shown)
            .filter_map(|(_, _, thread_id)| self.render_started_subthread(thread_id, cx))
            .collect();
        let border = Self::tool_card_border_color(cx);
        let hover_background = cx.theme().colors().ghost_element_hover;
        let show_more = (hidden_count > 0).then(|| {
            h_flex()
                .id(("subthread-batch-show-more", start))
                .debug_selector(move || format!("subthread-batch-show-more-{start}"))
                .h(px(28.))
                .px_3()
                .gap_2()
                .border_t_1()
                .border_color(border)
                .cursor_pointer()
                .hover(|style| style.bg(hover_background))
                .child(
                    Icon::new(IconName::Plus)
                        .size(IconSize::XSmall)
                        .color(Color::Muted),
                )
                .child(
                    Label::new(format!(
                        "Show {} more",
                        hidden_count.min(SUBTHREADS_PAGE_COUNT)
                    ))
                    .size(LabelSize::Small)
                    .color(Color::Muted),
                )
                .on_click(cx.listener(move |this, _: &gpui::ClickEvent, _, cx| {
                    this.show_more_subthreads(start, cx)
                }))
        });
        v_flex()
            .mx_5()
            .child(
                v_flex()
                    .debug_selector(move || format!("subthread-batch-{start}"))
                    .my_1()
                    .rounded_md()
                    .border_1()
                    .border_color(border)
                    .bg(cx.theme().colors().editor_background)
                    .overflow_hidden()
                    .child(header)
                    .children(rows)
                    .children(show_more),
            )
            .into_any_element()
    }

    /// 12 more of the rows in the card or results row whose entry is `entry`.
    fn show_more_subthreads(&mut self, entry: usize, cx: &mut Context<Self>) {
        *self
            .shown_subthreads
            .entry(entry)
            .or_insert(SUBTHREADS_INITIAL_COUNT) += SUBTHREADS_PAGE_COUNT;
        self.remeasure_entry(entry);
        cx.notify();
    }

    /// A subthread's row in the card of those started together (`design/composer-subthreads`,
    /// topic 8 A, t3code's subagent cards): its state, the agent's logo with a dot while it
    /// runs, the title, "· model", the worktree or pasture it works in, and under them its
    /// latest line, or its result once it ended; at the right the lines it changed, how long it
    /// has run or ran, Stop while it runs, and Open. A click opens it where Settings ›
    /// Subthreads › Where they open says, ⌘-click or a middle click in the other place.
    fn render_started_subthread(
        &self,
        thread_id: ThreadId,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let store = self.store.read(cx);
        let thread = store.thread(thread_id)?;
        let task = thread.task.as_ref()?;
        let end = task.outcome.as_ref().map(|outcome| outcome.end);
        let is_queued = task.is_queued();
        let can_stop = task.can_stop();
        let is_waiting = self.blocked_subthreads.contains_key(&thread_id);
        let title = thread.title.clone();
        let model = thread.model.clone();
        let failure = thread.failure_words();
        let avatar = render_agent_avatar(
            thread_agent_icon(thread, cx),
            is_running(task),
            IconSize::Small,
            cx,
        );
        let line = if is_running(task) {
            self.subagent_threads
                .get(&thread_id)
                .and_then(|(thread, _)| latest_line(thread.read(cx).entries()))
        } else {
            result_line(task)
        };
        let workspace = store
            .thread_workspace(thread_id)
            .map(|workspace| (workspace.kind, workspace.branch.clone()));
        let changes = self
            .subthread_changes
            .get(&thread_id)
            .copied()
            .or_else(|| task.changes.map(ChangeStat::of_task))
            .filter(|changes| changes.files > 0);
        let ran = subthread_ran(thread, crate::clock::now());
        let id = thread_id.0 as usize;
        let colors = cx.theme().colors();
        let (element_hover, icon_disabled, text_placeholder) = (
            colors.element_hover,
            colors.icon_disabled,
            colors.text_placeholder,
        );
        let border = Self::tool_card_border_color(cx);
        let title_size = LabelSize::Custom(rems_from_px(13_f32));
        let status = if is_queued {
            Icon::new(IconName::Clock)
                .size(IconSize::Small)
                .color(Color::Muted)
                .into_any_element()
        } else if is_waiting && end.is_none() {
            div()
                .id(("subthread-batch-status", id))
                .child(
                    Icon::new(IconName::Warning)
                        .size(IconSize::Small)
                        .color(Color::Warning),
                )
                .tooltip(Tooltip::text("Waiting for You"))
                .into_any_element()
        } else {
            match end {
                None => SpinnerLabel::new()
                    .size(LabelSize::Small)
                    .into_any_element(),
                Some(TaskEnd::Completed) => Icon::new(IconName::Check)
                    .size(IconSize::Small)
                    .color(Color::Success)
                    .into_any_element(),
                Some(TaskEnd::Failed) => div()
                    .id(("subthread-batch-status", id))
                    .child(
                        Icon::new(IconName::Close)
                            .size(IconSize::Small)
                            .color(Color::Error),
                    )
                    .tooltip(Tooltip::text("Subthread Failed"))
                    .into_any_element(),
                Some(TaskEnd::Cancelled | TaskEnd::Interrupted) => div()
                    .id(("subthread-batch-status", id))
                    .child(
                        Icon::new(IconName::Circle)
                            .size(IconSize::Small)
                            .color(Color::Custom(icon_disabled.opacity(0.5))),
                    )
                    .tooltip(Tooltip::text("Subthread Stopped"))
                    .into_any_element(),
            }
        };
        // "6m 12s" while it runs, "Done · 4m 20s", "Connection lost · 1m 35s"; a stopped one,
        // how long it ran; a queued one, that it waits.
        let ran = ran.map(format_duration);
        let (time, time_color) = match end {
            _ if is_queued => (Some("Queued".to_string()), Color::Muted),
            Some(TaskEnd::Completed) => (
                Some(ran.map_or("Done".into(), |ran| format!("Done · {ran}"))),
                Color::Muted,
            ),
            Some(TaskEnd::Failed) => (
                Some(ran.map_or(failure.into(), |ran| format!("{failure} · {ran}"))),
                Color::Error,
            ),
            _ => (ran, Color::Muted),
        };
        // A queued one waits; it has nothing to stop yet.
        let stop = (can_stop && !is_queued).then(|| {
            div()
                .debug_selector(move || format!("subthread-batch-stop-{id}"))
                .child(
                    IconButton::new(("subthread-batch-stop", id), IconName::Stop)
                        .icon_size(IconSize::Small)
                        .icon_color(Color::Error)
                        .tooltip(Tooltip::text("Stop Subthread"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            // The row behind it opens it on a click.
                            cx.stop_propagation();
                            this.stop_subthread(thread_id, cx);
                        })),
                )
        });
        let first_line = h_flex()
            .min_w_0()
            .gap_1p5()
            .child(
                div()
                    .debug_selector(move || format!("subthread-batch-title-{id}"))
                    .min_w_0()
                    .child(Label::new(title).size(title_size).truncate()),
            )
            // The title's size, as the subthread card's header has it: a smaller label
            // centered beside it sat above its baseline.
            .children(model.map(|model| {
                div()
                    .debug_selector(move || format!("subthread-batch-model-{id}"))
                    .flex_none()
                    .child(
                        Label::new(format!("· {model}"))
                            .size(title_size)
                            .color(Color::Muted),
                    )
            }))
            .children(workspace.map(|(kind, branch)| {
                h_flex()
                    .min_w_0()
                    .max_w(px(160.))
                    .gap_0p5()
                    .child(
                        Icon::new(workspace_icon(kind))
                            .size(IconSize::XSmall)
                            .color(Color::Custom(text_placeholder)),
                    )
                    .children(branch.map(|branch| {
                        Label::new(branch)
                            .size(LabelSize::XSmall)
                            .color(Color::Placeholder)
                            .truncate()
                    }))
            }));
        let failed = end == Some(TaskEnd::Failed);
        let row = h_flex()
            .id(("subthread-batch-row", id))
            .debug_selector(move || format!("subthread-batch-row-{id}"))
            .min_h(px(30.))
            .py_1()
            .pl_3()
            .pr_1()
            .gap_1p5()
            .border_t_1()
            .border_color(border)
            .cursor_pointer()
            .hover(|style| style.bg(element_hover))
            .on_click(cx.listener(move |this, event: &gpui::ClickEvent, _, cx| {
                let other_place = wants_other_place(event, cx);
                this.open_subthread(thread_id, other_place, cx);
            }))
            .on_aux_click(cx.listener(move |this, event: &gpui::ClickEvent, _, cx| {
                if event.is_middle_click() {
                    this.open_subthread(thread_id, true, cx);
                }
            }))
            .child(h_flex().w_4().flex_none().justify_center().child(status))
            .child(avatar)
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(first_line)
                    .children(line.map(|line| {
                        div()
                            .debug_selector(move || format!("subthread-batch-line-{id}"))
                            .min_w_0()
                            .child(
                                Label::new(line)
                                    .size(LabelSize::XSmall)
                                    .color(if failed {
                                        Color::Error
                                    } else {
                                        Color::Placeholder
                                    })
                                    .truncate(),
                            )
                    })),
            )
            .children(changes.map(|changes| {
                let files = if changes.files == 1 {
                    "1 file".to_string()
                } else {
                    format!("{} files", changes.files)
                };
                h_flex()
                    .debug_selector(move || format!("subthread-batch-changes-{id}"))
                    .flex_none()
                    .gap_1p5()
                    .child(Label::new(files).size(LabelSize::Small).color(Color::Muted))
                    .child(diff_stat(changes.additions, changes.deletions))
            }))
            .children(time.map(|time| {
                div()
                    .debug_selector(move || format!("subthread-batch-ran-{id}"))
                    .flex_none()
                    .child(Label::new(time).size(LabelSize::Small).color(time_color))
            }))
            .children(stop)
            .child(
                div()
                    .flex_none()
                    .debug_selector(move || format!("subthread-batch-open-{id}"))
                    .child(
                        Button::new(("subthread-batch-open", id), "Open")
                            .label_size(LabelSize::Small)
                            .color(Color::Accent)
                            .end_icon(
                                Icon::new(IconName::ArrowUpRight)
                                    .size(IconSize::XSmall)
                                    .color(Color::Accent),
                            )
                            .on_click(cx.listener(move |this, event: &gpui::ClickEvent, _, cx| {
                                cx.stop_propagation();
                                let other_place = wants_other_place(event, cx);
                                this.open_subthread(thread_id, other_place, cx);
                            })),
                    ),
            );
        Some(row.into_any_element())
    }

    /// Where this thread heard its subthreads ended (`design/subthreads-machines/decisions.md`,
    /// topic 5), in place of the notice its agent got: a row for one result, and for several
    /// that came together one row, "4 subthreads finished", which opens to theirs. A notice
    /// that names none shows nothing, as before.
    pub(super) fn render_task_results(
        &self,
        notice: usize,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tasks = self.thread.read(cx).announced_tasks(notice).to_vec();
        let style = MarkdownStyle::themed(MarkdownFont::Agent, window, cx);
        let rows: Vec<AnyElement> = match tasks.as_slice() {
            [] => Vec::new(),
            [task] => self
                .render_task_result(notice, 0, *task, &style, cx)
                .into_iter()
                .collect(),
            tasks => {
                let is_open = self.opened_results.contains(&(notice, None));
                let mut rows = vec![self.render_task_results_row(notice, tasks, is_open, cx)];
                if is_open {
                    let shown = self
                        .shown_subthreads
                        .get(&notice)
                        .copied()
                        .unwrap_or(SUBTHREADS_INITIAL_COUNT);
                    rows.extend(tasks.iter().take(shown).enumerate().filter_map(
                        |(position, task)| {
                            self.render_task_result(notice, position, *task, &style, cx)
                        },
                    ));
                    let hidden_count = tasks.len().saturating_sub(shown);
                    if hidden_count > 0 {
                        rows.push(self.render_show_more_results(notice, hidden_count, cx));
                    }
                }
                rows
            }
        };
        v_flex().mx_5().children(rows).into_any_element()
    }

    /// "+ Show 12 more" under the first 6 of several results.
    fn render_show_more_results(
        &self,
        notice: usize,
        hidden_count: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let hover_background = cx.theme().colors().ghost_element_hover;
        h_flex()
            .id(("task-results-show-more", notice))
            .debug_selector(move || format!("task-results-show-more-{notice}"))
            .min_h(px(24.))
            .gap_1p5()
            .px_0p5()
            .rounded_md()
            .cursor_pointer()
            .hover(|style| style.bg(hover_background))
            .child(
                h_flex().w(px(24.)).flex_none().justify_center().child(
                    Icon::new(IconName::Plus)
                        .size(IconSize::XSmall)
                        .color(Color::Muted),
                ),
            )
            .child(
                Label::new(format!(
                    "Show {} more",
                    hidden_count.min(SUBTHREADS_PAGE_COUNT)
                ))
                .size(LabelSize::Small)
                .color(Color::Muted),
            )
            .on_click(cx.listener(move |this, _: &gpui::ClickEvent, _, cx| {
                this.show_more_subthreads(notice, cx)
            }))
            .into_any_element()
    }

    /// The row of several results that came together: "4 subthreads finished", and how many
    /// failed, in red.
    fn render_task_results_row(
        &self,
        notice: usize,
        tasks: &[ThreadId],
        is_open: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let failed = tasks
            .iter()
            .filter(|task| self.notice_end(notice, **task, cx) == Some(TaskEnd::Failed))
            .count();
        let hover_background = cx.theme().colors().ghost_element_hover;
        h_flex()
            .id(("task-results", notice))
            .debug_selector(move || format!("task-results-{notice}"))
            .min_h(px(24.))
            .gap_1p5()
            .px_0p5()
            .rounded_md()
            .cursor_pointer()
            .hover(|style| style.bg(hover_background))
            .on_click(cx.listener(move |this, _: &gpui::ClickEvent, _, cx| {
                this.toggle_result(notice, None, cx);
            }))
            .child(
                h_flex().w(px(24.)).flex_none().justify_center().child(
                    Icon::new(IconName::Check)
                        .size(IconSize::Small)
                        .color(Color::Success),
                ),
            )
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .text_size(rems_from_px(13_f32))
                    .text_color(work_row_color(cx))
                    .child(format!("{} subthreads finished", tasks.len()))
                    .when(failed > 0, |this| {
                        this.child(
                            div()
                                .text_color(cx.theme().status().error)
                                .child(format!("· {failed} failed")),
                        )
                    }),
            )
            .child(
                div().flex_none().child(
                    Icon::new(if is_open {
                        IconName::ChevronUp
                    } else {
                        IconName::ChevronDown
                    })
                    .size(IconSize::XSmall)
                    .color(Color::Muted),
                ),
            )
            .into_any_element()
    }

    /// A result's row, as a tool call's: "Subthread finished: <title>" (or failed, or
    /// stopped), the lines it changed, how long it ran, and Open. A click opens it to the
    /// subthread's summary.
    fn render_task_result(
        &self,
        notice: usize,
        position: usize,
        thread_id: ThreadId,
        style: &MarkdownStyle,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let end = self.notice_end(notice, thread_id, cx);
        let store = self.store.read(cx);
        let thread = store.thread(thread_id)?;
        let task = thread.task.as_ref()?;
        let title = thread.title.clone();
        let changes = self
            .subthread_changes
            .get(&thread_id)
            .copied()
            .or_else(|| task.changes.map(ChangeStat::of_task))
            .filter(|changes| changes.files > 0);
        let ran = task
            .outcome
            .as_ref()
            .and_then(|outcome| outcome.ended_at.duration_since(thread.created_at?).ok());
        let (icon, verb, end_name) = match end {
            Some(TaskEnd::Failed) => (
                Icon::new(IconName::XCircle).color(Color::Error),
                "Subthread failed:",
                "failed",
            ),
            Some(TaskEnd::Cancelled | TaskEnd::Interrupted) => (
                Icon::new(IconName::Circle).color(Color::Muted),
                "Subthread stopped:",
                "stopped",
            ),
            Some(TaskEnd::Completed) | None => (
                Icon::new(IconName::Check).color(Color::Success),
                "Subthread finished:",
                "finished",
            ),
        };
        let is_open = self.opened_results.contains(&(notice, Some(thread_id)));
        let colors = cx.theme().colors();
        let (hover_background, text, text_placeholder, divider) = (
            colors.ghost_element_hover,
            colors.text,
            colors.text_placeholder,
            colors.border,
        );
        let selector = format!("task-result-{notice}-{}", thread_id.0);
        let group = SharedString::from(selector.clone());
        let row = h_flex()
            .id(gpui::ElementId::Name(selector.clone().into()))
            .debug_selector({
                let selector = selector.clone();
                move || selector
            })
            .group(group.clone())
            .min_h(px(24.))
            .gap_1p5()
            .px_0p5()
            .rounded_md()
            .cursor_pointer()
            .hover(|style| style.bg(hover_background))
            .on_click(cx.listener(move |this, _: &gpui::ClickEvent, _, cx| {
                this.toggle_result(notice, Some(thread_id), cx);
            }))
            .child(
                h_flex()
                    .debug_selector({
                        let selector = selector.clone();
                        move || format!("{selector}-{end_name}")
                    })
                    .w(px(24.))
                    .flex_none()
                    .justify_center()
                    .child(icon.size(IconSize::Small)),
            )
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .text_size(rems_from_px(13_f32))
                    .text_color(work_row_color(cx))
                    .child(div().flex_none().child(verb))
                    .child(div().min_w_0().truncate().text_color(text).child(title)),
            )
            .children(changes.map(|changes| {
                div()
                    .flex_none()
                    .child(diff_stat(changes.additions, changes.deletions))
            }))
            .children(ran.map(|ran| {
                div()
                    .flex_none()
                    .text_size(rems_from_px(12_f32))
                    .text_color(text_placeholder)
                    .child(format_duration(ran))
            }))
            .child(
                div()
                    .flex_none()
                    .debug_selector({
                        let selector = selector.clone();
                        move || format!("{selector}-open")
                    })
                    .child(
                        Button::new(
                            gpui::ElementId::Name(format!("{selector}-open").into()),
                            "Open",
                        )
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
            .child(
                div().flex_none().visible_on_hover(group).child(
                    Icon::new(if is_open {
                        IconName::ChevronUp
                    } else {
                        IconName::ChevronDown
                    })
                    .size(IconSize::XSmall)
                    .color(Color::Muted),
                ),
            );
        if !is_open {
            return Some(row.into_any_element());
        }
        let summary = self.markdown((notice, summary_part(position)), style.clone(), cx);
        Some(
            v_flex()
                .child(row)
                .children(summary.map(|summary| {
                    div().ml(px(30.)).pt_1().pb_2().child(
                        div()
                            .debug_selector(move || format!("{selector}-summary"))
                            .border_l_2()
                            .border_color(divider)
                            .pl_2p5()
                            .text_ui(cx)
                            .child(summary),
                    )
                }))
                .into_any_element(),
        )
    }

    /// How `task` had ended when the notice at `notice` told this thread, as the notice says:
    /// one sent more work since runs again, or ended otherwise, and its row there still says
    /// how it ended then. A notice that doesn't say goes by how it ended last.
    fn notice_end(&self, notice: usize, task: ThreadId, cx: &App) -> Option<TaskEnd> {
        let announced = match self.thread.read(cx).entries().get(notice) {
            Some(Entry::UserMessage(text)) => projects::announced_end(text, task),
            _ => None,
        };
        announced.or_else(|| {
            let outcome = self
                .store
                .read(cx)
                .thread(task)?
                .task
                .as_ref()?
                .outcome
                .as_ref()?;
            Some(outcome.end)
        })
    }

    fn toggle_result(&mut self, notice: usize, task: Option<ThreadId>, cx: &mut Context<Self>) {
        self.hold_scroll_for_toggle();
        if !self.opened_results.remove(&(notice, task)) {
            self.opened_results.insert((notice, task));
        }
        self.remeasure_entry(notice);
        cx.notify();
    }

    /// The parent's work that its subthreads keep going (`design/subthreads-3/decisions.md`,
    /// topic 1 B): since when it's been at it, from the start of the turn that started them
    /// until the turn that takes the last result ends, and how many are still at work, queued
    /// ones too. `None` when it has started none since it was last idle.
    pub(super) fn subthreads_at_work(&self, cx: &App) -> Option<(SystemTime, usize)> {
        let store = self.store.read(cx);
        let subthreads: Vec<&projects::Thread> = store
            .subthreads(self.thread_id)
            .into_iter()
            .filter(|thread| {
                thread
                    .task
                    .as_ref()
                    .is_some_and(|task| !task.is_agents_own())
            })
            .collect();
        let running: Vec<&projects::Thread> = subthreads
            .iter()
            .copied()
            .filter(|thread| {
                thread
                    .task
                    .as_ref()
                    .is_some_and(|task| task.outcome.is_none())
            })
            .collect();
        let since = store
            .busy_since(self.thread_id)
            .or_else(|| running.iter().filter_map(|thread| thread.created_at).min())?;
        let started_any = subthreads
            .iter()
            .any(|thread| thread.created_at.is_some_and(|created| created >= since));
        // Once the turn that took the last result has ended, its subthreads' work is over,
        // though the thread may stay busy, waiting on a command it left running.
        let in_turn = self.thread.read(cx).is_working();
        (!running.is_empty() || (started_any && in_turn)).then_some((since, running.len()))
    }
    /// Zed's subagent card for a subthread at work: a bordered card whose header has a
    /// spinner, the title, "· model", and Stop. The step it's on shows inside, and a strip at
    /// the bottom opens it full screen; opened, it shows Zed's preview of its work.
    pub(super) fn render_subthread_card(
        &self,
        index: usize,
        tool_call: &ToolCall,
        card: SubthreadCard,
        report: Vec<AnyElement>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors();
        let (editor_background, element_hover) = (colors.editor_background, colors.element_hover);
        let border = Self::tool_card_border_color(cx);
        let SubthreadCard {
            subthread,
            title,
            meta,
            can_stop,
            is_waiting,
            question,
        } = card;
        let is_open = self.toggled_tool_calls.contains(&tool_call.id);
        let steps = self.subagent_steps(subthread, cx);
        let header_group = SharedString::from(format!("subthread-card-header-{index}"));
        let title_size = LabelSize::Custom(rems_from_px(13_f32));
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
        let header = h_flex()
            .group(header_group.clone())
            .h_8()
            .p_1()
            .w_full()
            .gap_1()
            .bg(Self::tool_card_header_bg(cx))
            .child(
                h_flex()
                    .id(("subthread-card-title", index))
                    .debug_selector(move || format!("subthread-card-title-{index}"))
                    .px_1()
                    .min_w_0()
                    .flex_1()
                    .h_full()
                    .gap_1p5()
                    .rounded_sm()
                    .overflow_hidden()
                    .cursor_pointer()
                    .hover(|style| style.bg(element_hover))
                    .on_click(toggle)
                    .child(
                        h_flex()
                            .w_4()
                            .flex_none()
                            .justify_center()
                            .child(SpinnerLabel::new().size(LabelSize::Small)),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .child(Label::new(title).size(title_size).truncate()),
                    )
                    .children(meta.map(|meta| {
                        div().flex_none().child(
                            Label::new(format!("· {meta}"))
                                .size(title_size)
                                .color(Color::Muted),
                        )
                    }))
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
                    })
                    .child(div().flex_1())
                    .child(
                        div().flex_none().visible_on_hover(header_group).child(
                            Icon::new(if is_open {
                                IconName::ChevronUp
                            } else {
                                IconName::ChevronDown
                            })
                            .size(IconSize::Small)
                            .color(Color::Muted),
                        ),
                    ),
            )
            .when(can_stop, |this| {
                this.child(
                    div()
                        .debug_selector(move || format!("subthread-card-stop-{index}"))
                        .child(
                            IconButton::new(("subthread-card-stop", index), IconName::Stop)
                                .icon_size(IconSize::Small)
                                .icon_color(Color::Error)
                                .tooltip(Tooltip::text("Stop Subthread"))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.stop_subthread(subthread, cx);
                                })),
                        ),
                )
            });
        let question = question.map(|question| {
            div()
                .px_1()
                .border_t_1()
                .border_color(border)
                .child(question)
                .into_any_element()
        });
        let body: Vec<AnyElement> = if is_open {
            question
                .into_iter()
                .chain(self.render_subagent_work(index, subthread, &steps, report, true, cx))
                .collect()
        } else {
            // The step it's on; "Waiting for you" stands in for it.
            let step = steps
                .iter()
                .rev()
                .find(|step| step.is_running())
                .or(steps.last())
                .filter(|_| !is_waiting)
                .map(|step| {
                    div()
                        .debug_selector(move || format!("subagent-step-{index}"))
                        .px_1()
                        .border_t_1()
                        .border_color(border)
                        .child(self.render_subagent_step(step, cx))
                        .into_any_element()
                });
            step.into_iter()
                .chain(question)
                .chain([self.render_full_screen_strip(index, subthread, true, cx)])
                .collect()
        };
        v_flex()
            .mx_5()
            .child(
                v_flex()
                    .debug_selector(move || format!("subthread-card-{index}"))
                    .my_1()
                    .rounded_md()
                    .border_1()
                    .border_color(border)
                    .bg(editor_background)
                    .overflow_hidden()
                    .child(header)
                    .children(body),
            )
            .into_any_element()
    }
}

/// What a subthread's card shows in its header, and a question its call asks.
pub(super) struct SubthreadCard {
    pub(super) subthread: ThreadId,
    pub(super) title: String,
    /// The type of the agent's own subagent.
    pub(super) meta: Option<String>,
    /// The agent runs its own subagents, so only the subthreads agentZ runs have Stop.
    pub(super) can_stop: bool,
    pub(super) is_waiting: bool,
    pub(super) question: Option<AnyElement>,
}
