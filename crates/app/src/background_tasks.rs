//! What an agent left running, its background tasks (ACP v2's `background`): a row each with
//! its time and Stop, which Details on the line ending the conversation unfolds under it
//! (`agent_view::background_tasks_section`), as t3code's `BackgroundWorkDetails` does.
//! Subagents aren't listed: they have their cards.

use agentz_protocol::thread::{BackgroundTask, BackgroundTaskKind};
use gpui::{AnyElement, App, Entity, relative};
use ui::{Tooltip, prelude::*};

use crate::controls::stop_button;
use crate::project_store::{ProjectStore, ThreadStatus};
use crate::status_marks::render_status_icon;
use crate::thread_entity::AgentThread;
use crate::times::format_elapsed;

/// The tasks the line and its rows list: all but subagents.
pub(crate) fn listed_background_tasks(tasks: &[BackgroundTask]) -> Vec<BackgroundTask> {
    tasks
        .iter()
        .filter(|task| task.kind != BackgroundTaskKind::Subagent)
        .cloned()
        .collect()
}

/// The rows' label, as t3code names its section: Commands while they're all shell commands.
pub(crate) fn background_tasks_label(tasks: &[BackgroundTask]) -> &'static str {
    if tasks
        .iter()
        .all(|task| task.kind == BackgroundTaskKind::Shell)
    {
        "Commands"
    } else {
        "Tasks"
    }
}

/// A row each, hanging off the line as t3code's `BackgroundWorkBranchRow` does: the icon of
/// Working, or of Waiting for what the agent waits for, the name, "Shell · 13s" under it
/// ("Shell · Waiting · 13s"), and Stop where the agent lets it be stopped, which says while it
/// is.
pub(crate) fn render_background_task_rows(
    thread: &Entity<AgentThread>,
    tasks: &[BackgroundTask],
    store: &ProjectStore,
    cx: &App,
) -> Vec<AnyElement> {
    let count = tasks.len();
    tasks
        .iter()
        .enumerate()
        .map(|(index, task)| {
            let ran = format_elapsed(store.running_for(task.started_at));
            let waits = task.holds_turn();
            let details = if waits {
                format!("{} · Waiting · {ran}", background_task_kind(task.kind))
            } else {
                format!("{} · {ran}", background_task_kind(task.kind))
            };
            let name = task.name.clone();
            let about =
                waits.then_some("The agent goes on once this ends, so the thread waits for it.");
            let stop =
                task.tool_call_id
                    .clone()
                    .filter(|_| task.can_stop)
                    .map(|tool_call_id| {
                        let thread = thread.clone();
                        div()
                            .debug_selector(move || format!("stop-background-task-{index}"))
                            .child(
                                stop_button(("stop-background-task", index), task.stopping)
                                    .on_click(move |_, _, cx| {
                                        thread.update(cx, |thread, cx| {
                                            thread.cancel_tool_call(tool_call_id.clone(), cx)
                                        });
                                    }),
                            )
                    });
            let row = h_flex()
                .items_start()
                .gap_2()
                .px_1p5()
                .py_1()
                .child(div().pt_0p5().child(render_status_icon(if waits {
                    ThreadStatus::Waiting
                } else {
                    ThreadStatus::Working
                })))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .id(("background-task-name", index))
                                .debug_selector(move || format!("background-task-name-{index}"))
                                .min_w_0()
                                .child(
                                    Label::new(one_line(&name))
                                        .size(LabelSize::Small)
                                        .buffer_font(cx)
                                        .truncate(),
                                )
                                .tooltip(move |_, cx| match about {
                                    Some(about) => {
                                        Tooltip::with_meta(name.clone(), None, about, cx)
                                    }
                                    None => Tooltip::simple(name.clone(), cx),
                                }),
                        )
                        .child(
                            Label::new(details)
                                .size(LabelSize::XSmall)
                                .color(Color::Placeholder),
                        ),
                )
                .children(stop);
            branch_row(index + 1 == count, row.into_any_element(), cx)
        })
        .collect()
}

/// A row on t3code's spine: a line down from the one above, and a rounded branch into the
/// row; the last row's spine ends at its branch.
fn branch_row(is_last: bool, row: AnyElement, cx: &App) -> AnyElement {
    let color = cx.theme().colors().border;
    div()
        .relative()
        .pl_6()
        .child(
            div()
                .absolute()
                .left(px(10.))
                .top_0()
                .bottom_0()
                .w(px(12.))
                .when(!is_last, |spine| {
                    spine.child(
                        div()
                            .absolute()
                            .left_0()
                            .top_0()
                            .bottom_0()
                            .w(px(1.))
                            .bg(color),
                    )
                })
                .child(
                    div()
                        .absolute()
                        .left_0()
                        .top_0()
                        .w_full()
                        .h(relative(0.5))
                        .border_l_1()
                        .border_b_1()
                        .border_color(color)
                        .rounded_bl(px(6.)),
                ),
        )
        .child(row)
        .into_any_element()
}

/// A task's name on one line: the first line of a command written over several (a heredoc, a
/// script), marked as cut, so a row stays one line high. Its tooltip keeps the whole of it.
pub(crate) fn one_line(name: &str) -> String {
    let mut lines = name.lines().map(str::trim).filter(|line| !line.is_empty());
    match (lines.next(), lines.next()) {
        (Some(first), Some(_)) => format!("{first} …"),
        (Some(first), None) => first.to_string(),
        (None, _) => String::new(),
    }
}

fn background_task_kind(kind: BackgroundTaskKind) -> &'static str {
    match kind {
        BackgroundTaskKind::Shell => "Shell",
        BackgroundTaskKind::Subagent => "Subagent",
        BackgroundTaskKind::Task => "Task",
    }
}
