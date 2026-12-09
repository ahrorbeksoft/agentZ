//! Where the thread shows what its agent left running ([`crate::background_tasks`]): a section
//! of the bar above the composer once the turn is over, and "· 1 shell" on the Working row,
//! which opens them in a popover, while it runs. While the agent waits on a shell after its
//! turn, it still works: the conversation ends with "Working for 2m 5s · 1 shell" in place
//! of the section.

use std::time::SystemTime;

use gpui::{AnyElement, App, Context, Window};
use ui::{Disclosure, PopoverMenu, ScrollAxes, prelude::*};

use super::{AgentView, with_scrollbar};
use crate::background_tasks::{
    BackgroundTasksPopover, background_tasks_count, listed_background_tasks,
    render_background_task_rows,
};

/// How many rows show before the list scrolls.
const ROWS_SHOWN: usize = 5;

impl AgentView {
    /// What the agent left running after its turn, such as commands it sent to the
    /// background: each with how long it has run, and Stop. While the Working row shows,
    /// they're in the popover of its count instead.
    pub(super) fn render_background_tasks_section(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let tasks = listed_background_tasks(&self.thread.read(cx).state.background_tasks);
        if tasks.is_empty() || self.thread.read(cx).is_working() || self.waits_since(cx).is_some() {
            return None;
        }
        let colors = cx.theme().colors();
        let count = tasks.len();
        let expanded = self.background_tasks_expanded;
        let title = if count == 1 {
            "1 Background Task".to_string()
        } else {
            format!("{count} Background Tasks")
        };
        let summary = h_flex()
            .id("background-tasks-summary")
            .debug_selector(|| "background-tasks-summary".into())
            .p_1()
            .w_full()
            .gap_1()
            .cursor_pointer()
            .when(expanded, |this| {
                this.border_b_1().border_color(colors.border)
            })
            .child(Disclosure::new("background-tasks-disclosure", expanded))
            .child(Label::new(title).size(LabelSize::Small).color(Color::Muted))
            .on_click(cx.listener(|this, _, _, cx| {
                this.background_tasks_expanded = !this.background_tasks_expanded;
                cx.notify();
            }));

        let rows = render_background_task_rows(&self.thread, &tasks, cx);
        Some(
            v_flex()
                .child(summary)
                .when(expanded, |this| {
                    this.child(with_scrollbar(
                        v_flex()
                            .id("background-task-rows")
                            .max_h(rems_from_px(31. * ROWS_SHOWN as f32))
                            .overflow_y_scroll()
                            .children(rows),
                        div(),
                        "background-task-rows".to_string(),
                        ScrollAxes::Vertical,
                        window,
                        cx,
                    ))
                })
                .into_any_element(),
        )
    }

    /// Since when the agent, its turn over, waits on a shell it goes on with once it ends
    /// ([`agentz_protocol::thread::BackgroundTask::holds_turn`]): its oldest.
    fn waits_since(&self, cx: &App) -> Option<SystemTime> {
        let thread = self.thread.read(cx);
        if thread.is_working() {
            return None;
        }
        listed_background_tasks(&thread.state.background_tasks)
            .iter()
            .filter(|task| task.holds_turn() && !task.stopping)
            .map(|task| task.started_at)
            .min()
    }

    /// The line ending the conversation while the agent waits on a shell, as a turn's
    /// Working row: "Working for 2m 5s · 1 shell", the count opening the shells.
    pub(super) fn render_background_wait_row(&self, cx: &App) -> Option<AnyElement> {
        let since = self.waits_since(cx)?;
        let colors = cx.theme().colors();
        Some(
            h_flex()
                .debug_selector(|| "background-wait-row".into())
                .mx_5()
                .mt_1()
                .min_h(px(24.))
                .gap_1()
                .px_1()
                .text_size(rems_from_px(13_f32))
                .text_color(colors.text_muted)
                .child(div().min_w_0().truncate().child(format!(
                    "Working for {}",
                    super::work_groups::format_work_duration(since.elapsed().unwrap_or_default())
                )))
                .children(self.render_working_shells(cx))
                .into_any_element(),
        )
    }

    /// "· 1 shell" on the Working row, which opens the shells, each with Stop.
    pub(super) fn render_working_shells(&self, cx: &App) -> Option<AnyElement> {
        let tasks = listed_background_tasks(&self.thread.read(cx).state.background_tasks);
        if tasks.is_empty() {
            return None;
        }
        let label = format!("· {}", background_tasks_count(&tasks));
        let thread = self.thread.clone();
        Some(
            div()
                .flex_none()
                .debug_selector(|| "working-shells".into())
                .child(
                    PopoverMenu::new("working-shells-menu")
                        .trigger(
                            Button::new("working-shells", label)
                                .style(ButtonStyle::Transparent)
                                .size(ButtonSize::None)
                                .label_size(LabelSize::Small)
                                .color(Color::Accent),
                        )
                        .menu(move |_, cx| {
                            let thread = thread.clone();
                            Some(cx.new(|cx| BackgroundTasksPopover::new(thread, cx)))
                        })
                        .anchor(gpui::Anchor::BottomLeft)
                        .offset(gpui::point(px(0.), px(-4.))),
                )
                .into_any_element(),
        )
    }
}
