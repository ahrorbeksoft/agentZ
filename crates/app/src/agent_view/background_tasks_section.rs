//! What the thread's agent left running ([`crate::background_tasks`]), as t3code shows it
//! (`ThreadActivityBanners.tsx`, `backgroundWorkNowItem`): one line at the end of the
//! conversation, "Waiting · ./watch.sh" for work the agent goes on with once it ends, or
//! "Running · npm run dev" for work it left running, with its time, Details (each task, with
//! Stop) once there's more than one, and Stop for all of them.

use agentz_protocol::thread::{BackgroundTask, BackgroundTaskKind};
use gpui::{AnyElement, Context};
use ui::{PopoverMenu, Tooltip, prelude::*};

use super::AgentView;
use super::work_groups::format_work_duration;
use crate::background_tasks::{BackgroundTasksPopover, listed_background_tasks, one_line};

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
    /// The line at the end of the conversation while the agent's background work runs.
    pub(super) fn render_background_work_line(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let thread = self.thread.read(cx);
        let tasks = listed_background_tasks(&thread.state.background_tasks);
        let line = BackgroundWorkLine::new(&tasks)?;
        let colors = cx.theme().colors();
        let elapsed = match tasks.as_slice() {
            [only] => Some(format_work_duration(
                only.started_at.elapsed().unwrap_or_default(),
            )),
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
        let shows_details = tasks.len() > 1;
        let icon = if tasks
            .iter()
            .all(|task| task.kind == BackgroundTaskKind::Shell)
        {
            IconName::Terminal
        } else {
            IconName::LoadCircle
        };

        let text = h_flex()
            .min_w_0()
            .gap_1p5()
            .child(div().min_w_0().truncate().child(line.title))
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
            let thread = self.thread.clone();
            div()
                .debug_selector(|| "background-work-details".into())
                .child(
                    PopoverMenu::new("background-work-details")
                        .trigger(
                            Button::new("background-work-details-button", "Details")
                                .style(ButtonStyle::Transparent)
                                .size(ButtonSize::None)
                                .label_size(LabelSize::Small)
                                .color(Color::Muted),
                        )
                        .menu(move |_, cx| {
                            let thread = thread.clone();
                            Some(cx.new(|cx| BackgroundTasksPopover::new(thread, cx)))
                        })
                        .anchor(gpui::Anchor::BottomRight)
                        .offset(gpui::point(px(0.), px(-4.))),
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

        Some(
            h_flex()
                .debug_selector(|| "background-work-line".into())
                .mx_5()
                .mt_1()
                .mb_2()
                .px_1()
                .gap_1p5()
                .min_h(px(24.))
                .text_size(rems_from_px(12_f32))
                .text_color(colors.text_muted)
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
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use std::time::SystemTime;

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
            started_at: SystemTime::now(),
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
