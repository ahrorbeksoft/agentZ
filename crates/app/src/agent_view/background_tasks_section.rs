//! What the thread's agent left running ([`crate::background_tasks`]), as t3code shows it
//! (`ThreadActivityBanners.tsx`, `backgroundWorkNowItem`): one line at the end of the
//! conversation, "Waiting · ./watch.sh" for work the agent goes on with once it ends, or
//! "Running · npm run dev" for work it left running, with its time, Details and Stop for all
//! of them. Details, once there's more than one or the line is cut off, unfolds a row for
//! each under the line and becomes Hide, as t3code's `BackgroundWorkDetailsPanel` does
//! (`design/upstream-features`, topic 7 A).

use std::cell::Cell;
use std::rc::Rc;

use agentz_protocol::thread::{BackgroundTask, BackgroundTaskKind};
use gpui::{AnyElement, Context, SharedString, TextRun, canvas};
use ui::{Tooltip, prelude::*};

use super::AgentView;
use super::work_groups::format_work_duration;
use crate::background_tasks::{
    background_tasks_label, listed_background_tasks, one_line, render_background_task_rows,
};

/// Whether Details has unfolded the rows, and whether the line fits.
#[derive(Default)]
pub(super) struct BackgroundWorkDetails {
    open: bool,
    /// The line's words didn't fit at its last layout, so Details shows for one task too.
    line_cut_off: Rc<Cell<bool>>,
}

/// The line's words, as t3code's `presentPendingBackgroundWork` puts them.
#[derive(Debug, PartialEq)]
pub(super) struct BackgroundWorkLine {
    pub title: String,
    /// The tasks' names, once there's more than one.
    pub description: Option<String>,
}

impl BackgroundWorkLine {
    pub(super) fn new(tasks: &[BackgroundTask]) -> Option<Self> {
        // The agent goes on once any of it ends: the thread waits for it.
        let waiting = tasks.iter().any(BackgroundTask::holds_turn);
        let (title, description) = match tasks {
            [] => return None,
            [only] => {
                let name = one_line(&only.name);
                let name = name.as_str();
                let title = match (name.is_empty(), waiting) {
                    (true, true) => format!("Waiting on a {}", kind_noun(only.kind)),
                    (true, false) => format!("Running a {}", kind_noun(only.kind)),
                    (false, true) => format!("Waiting · {name}"),
                    (false, false) => format!("Running · {name}"),
                };
                (title, None)
            }
            _ => {
                let mut groups: Vec<(BackgroundTaskKind, usize)> = Vec::new();
                for task in tasks {
                    match groups.iter_mut().find(|(kind, _)| *kind == task.kind) {
                        Some((_, count)) => *count += 1,
                        None => groups.push((task.kind, 1)),
                    }
                }
                let groups = groups
                    .into_iter()
                    .map(|(kind, count)| match count {
                        1 => format!("1 {}", kind_noun(kind)),
                        count => format!("{count} {}s", kind_noun(kind)),
                    })
                    .collect::<Vec<_>>()
                    .join(" and ");
                let title = if waiting {
                    format!("Waiting on {groups}")
                } else {
                    format!("Running {groups}")
                };
                let names = tasks
                    .iter()
                    .map(|task| one_line(&task.name))
                    .filter(|name| !name.is_empty())
                    .collect::<Vec<_>>()
                    .join(", ");
                (title, Some(names).filter(|names| !names.is_empty()))
            }
        };
        Some(Self { title, description })
    }
}

fn kind_noun(kind: BackgroundTaskKind) -> &'static str {
    match kind {
        BackgroundTaskKind::Shell => "command",
        BackgroundTaskKind::Subagent => "subagent",
        BackgroundTaskKind::Task => "background task",
    }
}

impl AgentView {
    /// The line at the end of the conversation while the agent's background work runs, with
    /// the rows Details unfolds under it.
    pub(super) fn render_background_work_line(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let thread = self.thread.read(cx);
        let tasks = listed_background_tasks(&thread.state.background_tasks);
        let Some(line) = BackgroundWorkLine::new(&tasks) else {
            // The next work starts folded, as t3code's line does when it comes back.
            self.background_work_details.open = false;
            return None;
        };
        let colors = cx.theme().colors();
        let elapsed = match tasks.as_slice() {
            [only] => Some(format_work_duration(crate::clock::elapsed(only.started_at))),
            _ => None,
        };
        let stoppable: Vec<_> = tasks
            .iter()
            .filter(|task| task.can_stop && !task.stopping)
            .filter_map(|task| task.tool_call_id.clone())
            .collect();
        let stopping = tasks.iter().all(|task| task.stopping);
        // The turn's own Stop, in the composer, comes first; this one is for what it left.
        let can_stop = !thread.is_working() && !stoppable.is_empty();
        let is_open = self.background_work_details.open;
        let line_cut_off = self.background_work_details.line_cut_off.clone();
        // One task's rows only repeat the line, unless its name is cut off there.
        let name_cut_off = match tasks.as_slice() {
            [only] => one_line(&only.name) != only.name.trim() || line_cut_off.get(),
            _ => true,
        };
        let shows_details = is_open || name_cut_off;
        let icon = if tasks
            .iter()
            .all(|task| task.kind == BackgroundTaskKind::Shell)
        {
            IconName::Terminal
        } else {
            IconName::LoadCircle
        };

        let title = SharedString::from(line.title);
        let measured_title = title.clone();
        let view = cx.entity_id();
        // Only layout knows whether the words fit, as t3code measures its line.
        let measure = canvas(
            move |bounds, window, cx| {
                let style = window.text_style();
                let font_size = style.font_size.to_pixels(window.rem_size());
                let shaped = window.text_system().shape_line(
                    measured_title.clone(),
                    font_size,
                    &[TextRun {
                        len: measured_title.len(),
                        font: style.font(),
                        color: style.color,
                        ..TextRun::default()
                    }],
                    None,
                );
                let cut_off = shaped.width > bounds.size.width + px(0.5);
                if line_cut_off.replace(cut_off) != cut_off {
                    cx.notify(view);
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full();
        let text = h_flex()
            .min_w_0()
            .gap_1p5()
            .child(
                div()
                    .relative()
                    .min_w_0()
                    .truncate()
                    .child(title)
                    .child(measure),
            )
            .when_some(line.description, |this, description| {
                this.child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .truncate()
                        .text_color(colors.text_muted.opacity(0.6))
                        .child(description),
                )
            });
        let details = shows_details.then(|| {
            div()
                .debug_selector(|| "background-work-details".into())
                .child(
                    Button::new(
                        "background-work-details-button",
                        if is_open { "Hide" } else { "Details" },
                    )
                    .style(ButtonStyle::Transparent)
                    .size(ButtonSize::None)
                    .label_size(LabelSize::Small)
                    .color(if is_open {
                        Color::Default
                    } else {
                        Color::Muted
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.background_work_details.open = !this.background_work_details.open;
                        cx.notify();
                    })),
                )
        });
        let thread = self.thread.clone();
        let stop = div()
            .debug_selector(|| "background-work-stop".into())
            .child(
                Button::new(
                    "background-work-stop-button",
                    if stopping { "Stopping…" } else { "Stop" },
                )
                .style(ButtonStyle::Transparent)
                .size(ButtonSize::None)
                .label_size(LabelSize::Small)
                .color(Color::Muted)
                .disabled(!can_stop)
                .when(thread.read(cx).is_working(), |this| {
                    this.tooltip(Tooltip::text("Stop the turn first"))
                })
                .on_click(move |_, _, cx| {
                    thread.update(cx, |thread, cx| {
                        for tool_call_id in &stoppable {
                            thread.cancel_tool_call(tool_call_id.clone(), cx);
                        }
                    });
                }),
            );

        let line = h_flex()
            .debug_selector(|| "background-work-line".into())
            .px_1()
            .gap_1p5()
            .min_h(px(24.))
            .child(Icon::new(icon).size(IconSize::Small).color(Color::Muted))
            .child(text)
            .child(
                h_flex()
                    .flex_none()
                    .ml_1p5()
                    .gap_2p5()
                    .children(elapsed)
                    .children(details)
                    .child(stop),
            );
        let rows = is_open.then(|| {
            v_flex()
                .debug_selector(|| "background-work-rows".into())
                .pb_1p5()
                .child(
                    div().pl(px(30.)).py_0p5().child(
                        Label::new(background_tasks_label(&tasks))
                            .size(LabelSize::XSmall)
                            .color(Color::Placeholder),
                    ),
                )
                .children(render_background_task_rows(&self.thread, &tasks, cx))
        });
        Some(
            v_flex()
                .mx_5()
                .mt_1()
                .mb_2()
                .text_size(rems_from_px(12_f32))
                .text_color(colors.text_muted)
                .child(line)
                .children(rows)
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {

    use super::*;

    fn task(name: &str, kind: BackgroundTaskKind, awaited: bool) -> BackgroundTask {
        BackgroundTask {
            id: name.to_string().into(),
            name: name.to_string().into(),
            kind,
            tool_call_id: None,
            awaited,
            can_stop: true,
            stopping: false,
            started_at: crate::clock::now(),
        }
    }

    #[test]
    fn words_the_line_as_t3code_does() {
        let line = |tasks: &[BackgroundTask]| BackgroundWorkLine::new(tasks).map(|line| line.title);
        assert_eq!(line(&[]), None);
        assert_eq!(
            line(&[task("./watch.sh", BackgroundTaskKind::Shell, true)]).as_deref(),
            Some("Waiting · ./watch.sh")
        );
        assert_eq!(
            line(&[task("npm run dev", BackgroundTaskKind::Shell, false)]).as_deref(),
            Some("Running · npm run dev")
        );
        assert_eq!(
            line(&[task("", BackgroundTaskKind::Task, false)]).as_deref(),
            Some("Waiting on a background task")
        );
        let two = BackgroundWorkLine::new(&[
            task("npm run dev", BackgroundTaskKind::Shell, false),
            task("cargo test", BackgroundTaskKind::Shell, true),
        ]);
        assert_eq!(
            two,
            Some(BackgroundWorkLine {
                title: "Waiting on 2 commands".into(),
                description: Some("npm run dev, cargo test".into()),
            })
        );
        // A command written over several lines (a heredoc) keeps the row one line high.
        assert_eq!(
            line(&[task(
                "python3 - <<'EOF'\nimport re\nEOF",
                BackgroundTaskKind::Shell,
                true
            )])
            .as_deref(),
            Some("Waiting · python3 - <<'EOF' …")
        );
    }
}
