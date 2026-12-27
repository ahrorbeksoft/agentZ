//! Rows the conversation keeps for what happened between messages: how a turn ended when the
//! agent refused or stopped at its output limit (`design/planned-ui`, topic 11 B; a failure's
//! box is in `failed_turns.rs`), and where its agent was updated (topic 12 D).

use agentz_protocol::agents::AgentId;
use agentz_protocol::thread::TurnOutcome;
use gpui::{AnyElement, Context};
use ui::{Tooltip, prelude::*};

use crate::agent_icons::agent_logo_or;

use super::AgentView;

impl AgentView {
    /// A line at the end of a turn the agent refused, with Zed's description on hover, or
    /// one it stopped at its output limit; the box of one that failed.
    pub(super) fn render_turn_end(&self, record: usize, cx: &mut Context<Self>) -> AnyElement {
        let thread = self.thread.read(cx);
        let Some(turn) = thread.state.finished_turns.get(record) else {
            return div().into_any_element();
        };
        if let Some(failure) = turn.failure.clone() {
            return self.render_failed_turn(record, &failure, cx);
        }
        let (icon, color, label, description) = match turn.outcome {
            TurnOutcome::Refused => {
                let agent = turn
                    .agent
                    .as_ref()
                    .map(|agent| SharedString::from(agent.name.clone()))
                    .unwrap_or_else(|| self.agent_name(cx));
                (
                    IconName::StatusFailed,
                    Color::Error,
                    format!("{agent} refused to respond"),
                    Some(format!(
                        "{agent} refused to respond to this prompt. This can happen when a \
                         model believes the prompt violates its content policy or safety \
                         guidelines, so rephrasing it can sometimes address the issue."
                    )),
                )
            }
            _ => (
                IconName::Warning,
                Color::Warning,
                "Stopped at the output limit".to_string(),
                None,
            ),
        };
        h_flex()
            .debug_selector(move || format!("turn-end-{record}"))
            .w_full()
            .px_5()
            .pb_3()
            .child(
                h_flex()
                    .id(("turn-end", record))
                    .debug_selector(move || format!("turn-end-line-{record}"))
                    .gap_1p5()
                    .child(Icon::new(icon).size(IconSize::Small).color(color))
                    .child(Label::new(label).size(LabelSize::Small).color(color))
                    .when_some(description, |line, description| {
                        let description = SharedString::from(description);
                        line.tooltip(Tooltip::element(move |_, _| {
                            div()
                                .debug_selector(move || format!("turn-end-description-{record}"))
                                .max_w(rems(24.))
                                .child(description.clone())
                                .into_any_element()
                        }))
                    }),
            )
            .into_any_element()
    }

    /// A divider where the agent started again on a new version: "Claude Agent updated to
    /// 0.34.0", with its icon.
    pub(super) fn render_agent_update(&self, mark: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(update) = self.thread.read(cx).state.agent_updates.get(mark).cloned() else {
            return div().into_any_element();
        };
        let border = cx.theme().colors().border;
        let line = || div().flex_1().min_w_4().h_px().bg(border);
        h_flex()
            .debug_selector(move || format!("agent-update-{mark}"))
            .w_full()
            .px_5()
            .py_2()
            .gap_2()
            .child(line())
            .child(
                h_flex()
                    .flex_none()
                    .gap_1p5()
                    .child(
                        agent_logo_or(
                            &AgentId::new(update.agent_id.clone()),
                            IconName::Sparkle,
                            Color::Muted,
                            cx,
                        )
                        .size(IconSize::XSmall),
                    )
                    .child(
                        Label::new(format!("{} updated to {}", update.name, update.version))
                            .size(LabelSize::Small)
                            .color(Color::Muted),
                    ),
            )
            .child(line())
            .into_any_element()
    }
}
