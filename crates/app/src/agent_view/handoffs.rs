//! Where the thread changed hands: dividers for handoffs and agent, account and model
//! switches, and the chips of what a handoff brought.

use agentz_protocol::accounts::AccountId;
use agentz_protocol::agents::AgentId;
use agentz_protocol::thread::{HandoffSource, ModelSwitch, PendingHandoff, ThreadAgent};
use gpui::{AnyElement, App, Context, Hsla, Window};
use ui::{ScrollAxes, Tooltip, prelude::*};

use crate::agent_icons::agent_icon;
use crate::controls::account_fill_color;
use crate::settings_page::account_entry;

use super::{AgentView, with_scrollbar};

impl AgentView {
    /// The dividers over a message that brought handoffs: where the thread went on with
    /// another agent or account, and where a fork was merged back.
    pub(super) fn render_handoff_dividers(
        &self,
        index: usize,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let sources: Vec<HandoffSource> = self
            .thread
            .read(cx)
            .handoff_marks(index)
            .map(|mark| mark.source.clone())
            .collect();
        sources
            .iter()
            .filter_map(|source| match source {
                HandoffSource::Agent { from, to, .. } => {
                    Some(self.render_switch_divider(index, from, to, cx))
                }
                HandoffSource::Merge { fork, title } => {
                    Some(self.render_merge_divider(index, *fork, title, cx))
                }
                HandoffSource::Fork { .. }
                | HandoffSource::NewSession
                | HandoffSource::Edit
                | HandoffSource::Subchat { .. } => None,
            })
            .collect()
    }

    /// t3code's divider where the thread went on with another agent or account: Context
    /// handoff, from → to, before the first message the new one got with what it hadn't seen.
    /// t3code's model switch divider, over the message whose turn went on with another model
    /// or effort of the same agent: only what changed, "Sonnet 5.5 → Opus 5.5" or
    /// "High → Low".
    pub(super) fn render_model_switch_divider(&self, index: usize, cx: &App) -> Option<AnyElement> {
        let ModelSwitch { from, to } = self.thread.read(cx).model_switch(index)?;
        let label = model_switch_label(&from, &to)?;
        let border = cx.theme().colors().border;
        let line = || div().flex_1().min_w_4().h_px().bg(border);
        Some(
            h_flex()
                .debug_selector(move || format!("model-switch-divider-{index}"))
                .w_full()
                .px_5()
                .pt_3()
                .gap_3()
                .child(line())
                .child(
                    div()
                        .flex_none()
                        .child(Label::new(label).size(LabelSize::Small).color(Color::Muted)),
                )
                .child(line())
                .into_any_element(),
        )
    }

    /// t3code's model switch divider inside a running (or opened) turn where the user changed
    /// the model or effort while it ran (`design/composer-subthreads`, topic 5 A).
    pub(super) fn render_turn_model_change(&self, entry: usize, cx: &App) -> AnyElement {
        let Some(change) = self.thread.read(cx).model_change_at(entry) else {
            return div().into_any_element();
        };
        let Some(label) = model_switch_label(&change.from, &change.to) else {
            return div().into_any_element();
        };
        let border = cx.theme().colors().border;
        let line = || div().flex_1().min_w_4().h_px().bg(border);
        h_flex()
            .debug_selector(move || format!("turn-model-change-{entry}"))
            .w_full()
            .px_5()
            .py_1p5()
            .gap_3()
            .child(line())
            .child(
                div()
                    .flex_none()
                    .child(Label::new(label).size(LabelSize::Small).color(Color::Muted)),
            )
            .child(line())
            .into_any_element()
    }

    fn render_switch_divider(
        &self,
        index: usize,
        from: &ThreadAgent,
        to: &ThreadAgent,
        cx: &App,
    ) -> AnyElement {
        // The same agent on another account goes by the accounts.
        let same_agent = from.agent_id == to.agent_id;
        let side = |agent: &ThreadAgent| {
            let agent_id = AgentId::new(agent.agent_id.clone());
            let name = if same_agent {
                let accounts = self.client.read(cx).accounts(&agent_id);
                format!(
                    "{} · {}",
                    agent.name,
                    account_entry(&accounts, agent.account).name
                )
            } else {
                agent.name.clone()
            };
            h_flex()
                .gap_1()
                .child(
                    agent_icon(&agent_id, cx)
                        .map(Icon::from_svg_markup)
                        .unwrap_or_else(|| Icon::new(IconName::Sparkle))
                        .size(IconSize::XSmall)
                        .color(Color::Muted),
                )
                .child(Label::new(name).size(LabelSize::Small).color(Color::Muted))
        };
        let border = cx.theme().colors().border;
        let line = || div().flex_1().min_w_4().h_px().bg(border);
        h_flex()
            .debug_selector(move || format!("handoff-divider-{index}"))
            .w_full()
            .px_5()
            .pt_3()
            .gap_3()
            .child(line())
            .child(
                h_flex()
                    .flex_none()
                    .gap_1p5()
                    .child(
                        Icon::new(IconName::ArrowRightLeft)
                            .size(IconSize::XSmall)
                            .color(Color::Muted),
                    )
                    .child(
                        Label::new("Context handoff")
                            .size(LabelSize::Small)
                            .color(Color::Muted),
                    )
                    .child(side(from))
                    .child(
                        Icon::new(IconName::ArrowRight)
                            .size(IconSize::XSmall)
                            .color(Color::Muted),
                    )
                    .child(side(to)),
            )
            .child(line())
            .into_any_element()
    }

    /// The color behind the agent's icon on the account's threads
    /// ([`agentz_protocol::accounts::AgentAccounts::thread_color`]).
    pub(super) fn account_icon_color(
        &self,
        agent_id: &AgentId,
        account: Option<AccountId>,
        cx: &App,
    ) -> Option<Hsla> {
        let hex = self.client.read(cx).thread_color(agent_id, account)?;
        account_fill_color(hex)
    }

    /// Forks merged back, and the conversation a fork starts with, which wait to go with the
    /// next message, as attachments in the composer. A click shows exactly what goes to the
    /// agent, × goes on without it.
    pub(super) fn render_handoff_chips(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        // The other handoffs go along without a word; a switch's shows in the conversation once
        // sent.
        let handoffs: Vec<PendingHandoff> = self
            .thread
            .read(cx)
            .pending_handoffs()
            .iter()
            .filter(|handoff| {
                matches!(
                    handoff.source,
                    HandoffSource::Merge { .. } | HandoffSource::Fork { .. }
                )
            })
            .cloned()
            .collect();
        if handoffs.is_empty() {
            return None;
        }
        let colors = cx.theme().colors().clone();
        let chips: Vec<AnyElement> = handoffs
            .iter()
            .enumerate()
            .map(|(index, handoff)| self.render_handoff_chip(index, handoff, cx))
            .collect();
        let preview = handoffs
            .iter()
            .find(|handoff| self.expanded_handoff == Some(handoff.made_at))
            .map(|handoff| {
                with_scrollbar(
                    div()
                        .id("handoff-preview")
                        .debug_selector(|| "handoff-preview".into())
                        .max_h(px(200.))
                        .overflow_y_scroll()
                        .p_2()
                        .rounded_md()
                        .border_1()
                        .border_color(colors.border)
                        .bg(colors.editor_background)
                        .font_buffer(cx)
                        .text_xs()
                        .text_color(colors.text_muted)
                        .child(handoff.text.clone()),
                    div(),
                    "handoff-preview".into(),
                    ScrollAxes::Vertical,
                    window,
                    cx,
                )
            });
        Some(
            v_flex()
                .w_full()
                .pt_1()
                .gap_1()
                .child(h_flex().w_full().flex_wrap().gap_1().children(chips))
                .children(preview)
                .into_any_element(),
        )
    }

    fn render_handoff_chip(
        &self,
        index: usize,
        handoff: &PendingHandoff,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let messages = match handoff.messages {
            1 => "1 message".to_string(),
            count => format!("{count} messages"),
        };
        // The thread as it's called now.
        let (icon, title, selector, drop_tooltip): (_, SharedString, _, _) = match &handoff.source {
            HandoffSource::Merge { fork, title } => (
                IconName::GitMerge,
                self.store
                    .read(cx)
                    .thread(*fork)
                    .map_or_else(|| title.clone(), |fork| fork.title.clone())
                    .into(),
                format!("merge-chip-{}", fork.0),
                "Don’t Merge It Back",
            ),
            HandoffSource::Fork { source } => (
                IconName::GitFork,
                self.store
                    .read(cx)
                    .thread(*source)
                    .map_or_else(
                        || "Forked conversation".into(),
                        |source| source.title.clone(),
                    )
                    .into(),
                format!("fork-chip-{}", source.0),
                "Don’t Carry It Over",
            ),
            _ => return div().into_any_element(),
        };
        let made_at = handoff.made_at;
        let is_expanded = self.expanded_handoff == Some(made_at);
        let colors = cx.theme().colors();
        h_flex()
            .id(("handoff-chip", index))
            .debug_selector(move || selector)
            .max_w_full()
            .min_w_0()
            .gap_1p5()
            .pl_2()
            .pr_1()
            .py_0p5()
            .rounded_md()
            .border_1()
            .border_color(colors.border)
            .bg(colors.element_background)
            .cursor_pointer()
            .hover(|style| style.bg(colors.element_hover))
            .when(is_expanded, |chip| chip.bg(colors.element_selected))
            .child(Icon::new(icon).size(IconSize::XSmall).color(Color::Muted))
            .child(
                div()
                    .min_w_0()
                    .child(Label::new(title).size(LabelSize::Small).truncate()),
            )
            .child(
                Label::new(format!("· {messages}"))
                    .size(LabelSize::Small)
                    .color(Color::Muted)
                    .single_line(),
            )
            .child(
                div()
                    .debug_selector(move || format!("drop-handoff-{index}"))
                    .child(
                        IconButton::new(("drop-handoff", index), IconName::Close)
                            .icon_size(IconSize::XSmall)
                            .icon_color(Color::Muted)
                            .tooltip(Tooltip::text(drop_tooltip))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.expanded_handoff = None;
                                this.thread
                                    .update(cx, |thread, cx| thread.drop_handoff(made_at, cx));
                            })),
                    ),
            )
            .tooltip(Tooltip::text("Show What Goes with Your Message"))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.expanded_handoff = (this.expanded_handoff != Some(made_at)).then_some(made_at);
                cx.notify();
            }))
            .into_any_element()
    }
}

/// What a model switch changed, as t3code's divider says it: each side names the model only
/// when it changed, and the effort only when it changed. `None` when nothing did.
pub(super) fn model_switch_label(
    from: &agentz_protocol::thread::ModelChoice,
    to: &agentz_protocol::thread::ModelChoice,
) -> Option<String> {
    let model_changed = from.model != to.model;
    let effort_changed = from.effort != to.effort;
    if !model_changed && !effort_changed {
        return None;
    }
    let describe = |choice: &agentz_protocol::thread::ModelChoice| {
        [
            model_changed.then(|| choice.model.clone()).flatten(),
            effort_changed.then(|| choice.effort.clone()).flatten(),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ")
    };
    Some(format!("{} → {}", describe(from), describe(to)))
}

/// A turn's model and effort, as the working row and tooltip name it ("Sonnet 5.5 · High").
pub(super) fn format_model_choice(choice: &agentz_protocol::thread::ModelChoice) -> Option<String> {
    let parts: Vec<&str> = [choice.model.as_deref(), choice.effort.as_deref()]
        .into_iter()
        .flatten()
        .collect();
    (!parts.is_empty()).then(|| parts.join(" · "))
}

/// What a finished reply's footer shows for its turn's model (`design/composer-subthreads`,
/// topic 5 A): the model and effort it started on, or both sides ("Sonnet 5.5 → Opus 5.5")
/// when the user changed it mid-turn.
pub(super) fn turn_model_label(
    started: &agentz_protocol::thread::ModelChoice,
    ended: &agentz_protocol::thread::ModelChoice,
) -> Option<String> {
    if started == ended {
        return format_model_choice(started);
    }
    let switch = model_switch_label(started, ended)?;
    if started.model == ended.model
        && let Some(model) = &started.model
    {
        return Some(format!("{model} · {switch}"));
    }
    Some(switch)
}

/// What a turn's model tooltip says: what it started on, and what it switched to when it
/// changed mid-turn.
pub(super) fn turn_model_tooltip(
    started: &agentz_protocol::thread::ModelChoice,
    ended: &agentz_protocol::thread::ModelChoice,
) -> Option<String> {
    let start = format_model_choice(started)?;
    if started == ended {
        return Some(start);
    }
    match format_model_choice(ended) {
        Some(end) => Some(format!("Started on {start} · switched to {end}")),
        None => Some(start),
    }
}
