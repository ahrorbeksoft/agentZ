//! What an agent left running, its background tasks (ACP v2's `background`): a row each with
//! its time and Stop, in the popover that Details opens on the line ending the conversation
//! (`agent_view::background_tasks_section`). Subagents aren't listed: they have their cards.

use agentz_protocol::thread::{BackgroundTask, BackgroundTaskKind};
use gpui::{
    AnyElement, App, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable, KeyDownEvent,
    Subscription,
};
use ui::{CommonAnimationExt as _, Tooltip, prelude::*};

use crate::agent_view::format_elapsed;
use crate::thread_entity::AgentThread;

/// The tasks the panel lists: all but subagents.
pub(crate) fn listed_background_tasks(tasks: &[BackgroundTask]) -> Vec<BackgroundTask> {
    tasks
        .iter()
        .filter(|task| task.kind != BackgroundTaskKind::Subagent)
        .cloned()
        .collect()
}

/// A row each: a spinner, the name, "Shell · 13s" ("Shell · Waiting · 13s" for what the
/// agent waits for), and Stop where the agent lets it be stopped.
pub(crate) fn render_background_task_rows(
    thread: &Entity<AgentThread>,
    tasks: &[BackgroundTask],
    cx: &App,
) -> Vec<AnyElement> {
    let colors = cx.theme().colors();
    let count = tasks.len();
    tasks
        .iter()
        .enumerate()
        .map(|(index, task)| {
            let icon = Icon::new(IconName::LoadCircle)
                .size(IconSize::Small)
                .color(if task.stopping {
                    Color::Muted
                } else {
                    Color::Accent
                })
                .with_rotate_animation(2);
            let state = if task.stopping {
                "Stopping…".to_string()
            } else {
                format_elapsed(crate::clock::elapsed(task.started_at))
            };
            let details = if task.holds_turn() && !task.stopping {
                format!("{} · Waiting · {state}", background_task_kind(task.kind))
            } else {
                format!("{} · {state}", background_task_kind(task.kind))
            };
            let name = task.name.clone();
            let about = task
                .holds_turn()
                .then_some("The agent goes on once this ends, so the thread waits for it.");
            let tool_call_id = task.tool_call_id.clone();
            let thread = thread.clone();
            h_flex()
                .w_full()
                .p_1p5()
                .gap_1p5()
                .bg(colors.editor_background)
                .when(index + 1 < count, |this| {
                    this.border_b_1().border_color(colors.border)
                })
                .child(icon)
                .child(
                    div()
                        .id(("background-task-name", index))
                        .debug_selector(move || format!("background-task-name-{index}"))
                        .flex_1()
                        .min_w_0()
                        .child(
                            Label::new(one_line(&name))
                                .size(LabelSize::Small)
                                .truncate(),
                        )
                        .tooltip(move |_, cx| match about {
                            Some(about) => Tooltip::with_meta(name.clone(), None, about, cx),
                            None => Tooltip::simple(name.clone(), cx),
                        }),
                )
                .child(
                    Label::new(details)
                        .size(LabelSize::Small)
                        .color(Color::Muted),
                )
                .when_some(
                    tool_call_id.filter(|_| task.can_stop),
                    |this, tool_call_id| {
                        this.child(
                            div()
                                .debug_selector(move || format!("stop-background-task-{index}"))
                                .child(
                                    IconButton::new(
                                        ("stop-background-task", index),
                                        IconName::Stop,
                                    )
                                    .icon_size(IconSize::Small)
                                    .icon_color(Color::Muted)
                                    .disabled(task.stopping)
                                    .tooltip(Tooltip::text("Stop Task"))
                                    .on_click(
                                        move |_, _, cx| {
                                            thread.update(cx, |thread, cx| {
                                                thread.cancel_tool_call(tool_call_id.clone(), cx)
                                            });
                                        },
                                    ),
                                ),
                        )
                    },
                )
                .into_any_element()
        })
        .collect()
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

/// What Details on the background work line opens: the tasks' rows, each with Stop.
pub(crate) struct BackgroundTasksPopover {
    thread: Entity<AgentThread>,
    focus_handle: FocusHandle,
    _subscription: Subscription,
}

impl EventEmitter<DismissEvent> for BackgroundTasksPopover {}

impl Focusable for BackgroundTasksPopover {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl BackgroundTasksPopover {
    pub(crate) fn new(thread: Entity<AgentThread>, cx: &mut Context<Self>) -> Self {
        // A task that ends leaves it, and the popover closes with the last one.
        let subscription = cx.observe(&thread, |_, thread, cx| {
            if listed_background_tasks(&thread.read(cx).state.background_tasks).is_empty() {
                cx.emit(DismissEvent);
            } else {
                cx.notify();
            }
        });
        Self {
            thread,
            focus_handle: cx.focus_handle(),
            _subscription: subscription,
        }
    }
}

impl Render for BackgroundTasksPopover {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tasks = listed_background_tasks(&self.thread.read(cx).state.background_tasks);
        v_flex()
            .debug_selector(|| "background-tasks-popover".into())
            .track_focus(&self.focus_handle)
            .on_mouse_down_out(cx.listener(|_, _, _, cx| cx.emit(DismissEvent)))
            // The composer binds Escape to Cancel, which would stop the turn.
            .on_action(cx.listener(|_, _: &menu::Cancel, _, cx| cx.emit(DismissEvent)))
            .on_key_down(cx.listener(|_, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    cx.emit(DismissEvent)
                }
            }))
            .elevation_2(cx)
            .w(crate::dialog_layout::dialog_width(px(440.), window))
            .overflow_hidden()
            .child(
                v_flex()
                    .id("background-tasks-popover-rows")
                    .max_h(px(320.))
                    .overflow_y_scroll()
                    .children(render_background_task_rows(&self.thread, &tasks, cx)),
            )
    }
}
