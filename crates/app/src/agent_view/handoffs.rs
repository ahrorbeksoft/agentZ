//! Where the thread changed hands: dividers for handoffs and agent, account and model
//! switches, and the chips of what a handoff brought.

use agentz_protocol::accounts::AccountId;
use agentz_protocol::agents::AgentId;
use agentz_protocol::thread::{
    Entry, HANDOFF_BUDGET, HandoffSource, ModelSwitch, PendingHandoff, ThreadAgent, ThreadView,
    without_handoff,
};
use gpui::{AnyElement, App, Context, Div, Hsla, Stateful, Window};
use projects::{ForkPoint, ThreadId};
use ui::{ScrollAxes, Tooltip, prelude::*};

use crate::agent_icons::agent_logo_or;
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
                    agent_logo_or(&agent_id, IconName::Sparkle, Color::Muted, cx)
                        .size(IconSize::XSmall),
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
    /// agent, × goes on without it. A fresh fork whose agent forked the session has nothing
    /// waiting, and its chip says what the agent knows.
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
        let forked_session = self.forked_session(cx);
        if handoffs.is_empty() && forked_session.is_none() {
            return None;
        }
        let mut chips: Vec<AnyElement> = Vec::new();
        chips.extend(
            forked_session.map(|fork_point| self.render_forked_session_chip(fork_point, cx)),
        );
        chips.extend(
            handoffs
                .iter()
                .enumerate()
                .map(|(index, handoff)| self.render_handoff_chip(index, handoff, cx)),
        );
        let preview: Option<SharedString> =
            if forked_session.is_some() && self.shows_forked_conversation {
                Some(carried_conversation(self.thread.read(cx)).into())
            } else {
                handoffs
                    .iter()
                    .find(|handoff| self.expanded_handoff == Some(handoff.made_at))
                    .map(|handoff| handoff.text.clone().into())
            };
        let colors = cx.theme().colors().clone();
        let preview = preview.map(|text| {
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
                    .child(text),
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

    /// Where a fresh fork came from when its agent knows the conversation, having forked its
    /// source's session (`SessionRestore::Forked`). Told by the session the thread keeps, not
    /// by how it opened: one opened again after a restart is `Loaded`, while a new session is
    /// kept only from its first prompt, so a fork gone on without its conversation has none.
    fn forked_session(&self, cx: &App) -> Option<ForkPoint> {
        let thread = self.store.read(cx).thread(self.thread_id)?;
        let fork_point = thread.forked_from?;
        let is_known = thread.session_id.is_some() && {
            let thread = self.thread.read(cx);
            thread.lost_history().is_none()
                && !thread
                    .pending_handoffs()
                    .iter()
                    .any(|handoff| matches!(handoff.source, HandoffSource::Fork { .. }))
        };
        (is_known && self.is_fresh_fork(cx)).then_some(fork_point)
    }

    /// The fork's source as it's called now.
    fn fork_source_title(&self, source: ThreadId, cx: &App) -> SharedString {
        self.store
            .read(cx)
            .thread(source)
            .map_or_else(
                || "Forked conversation".into(),
                |source| source.title.clone(),
            )
            .into()
    }

    /// The conversation the agent's own fork of the session holds: nothing goes with the
    /// message, so there's nothing to drop.
    fn render_forked_session_chip(
        &self,
        fork_point: ForkPoint,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let is_expanded = self.shows_forked_conversation;
        render_chip(
            "forked-session-chip".into(),
            format!("fork-chip-{}", fork_point.thread.0),
            IconName::GitFork,
            self.fork_source_title(fork_point.thread, cx),
            fork_point.messages,
            is_expanded,
            cx,
        )
        .pr_2()
        .tooltip(Tooltip::text("Show the Conversation the Agent Knows"))
        .on_click(cx.listener(move |this, _, _, cx| {
            this.shows_forked_conversation = !is_expanded;
            if this.shows_forked_conversation {
                // Only a long conversation's newest entries are here until they're asked for.
                this.thread.update(cx, |thread, cx| thread.load_from(0, cx));
            }
            cx.notify();
        }))
        .into_any_element()
    }

    fn render_handoff_chip(
        &self,
        index: usize,
        handoff: &PendingHandoff,
        cx: &mut Context<Self>,
    ) -> AnyElement {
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
                "Don't Merge It Back",
            ),
            HandoffSource::Fork { source } => (
                IconName::GitFork,
                self.fork_source_title(*source, cx),
                format!("fork-chip-{}", source.0),
                "Don't Carry It Over",
            ),
            _ => return div().into_any_element(),
        };
        let made_at = handoff.made_at;
        let is_expanded = self.expanded_handoff == Some(made_at);
        render_chip(
            ("handoff-chip", index).into(),
            selector,
            icon,
            title,
            handoff.messages,
            is_expanded,
            cx,
        )
        .pr_1()
        .child(
            div()
                .debug_selector(move || format!("drop-handoff-{index}"))
                .child(
                    IconButton::new(("drop-handoff", index), IconName::Close)
                        .icon_size(IconSize::XSmall)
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

/// A composer chip for a conversation: its thread's title and how many messages it has, which
/// a fork from before they were counted (0) doesn't say.
fn render_chip(
    id: ElementId,
    selector: String,
    icon: IconName,
    title: SharedString,
    messages: usize,
    is_expanded: bool,
    cx: &App,
) -> Stateful<Div> {
    let messages = match messages {
        0 => None,
        1 => Some("· 1 message".to_string()),
        count => Some(format!("· {count} messages")),
    };
    let colors = cx.theme().colors();
    let hover = colors.element_hover;
    h_flex()
        .id(id)
        .debug_selector(move || selector)
        .max_w_full()
        .min_w_0()
        .gap_1p5()
        .pl_2()
        .py_0p5()
        .rounded_md()
        .border_1()
        .border_color(colors.border)
        .bg(colors.element_background)
        .cursor_pointer()
        .hover(move |style| style.bg(hover))
        .when(is_expanded, |chip| chip.bg(colors.element_selected))
        .child(Icon::new(icon).size(IconSize::XSmall).color(Color::Muted))
        .child(
            div()
                .min_w_0()
                .child(Label::new(title).size(LabelSize::Small).truncate()),
        )
        .children(messages.map(|messages| {
            Label::new(messages)
                .size(LabelSize::Small)
                .color(Color::Muted)
                .single_line()
        }))
}

/// The thread's messages, oldest first, each under who wrote it: the newest that fit in what a
/// handoff may bring, as a chip's preview is drawn whole.
pub(super) fn carried_conversation(thread: &ThreadView) -> String {
    let agent_name: &str = thread.agent_name();
    let mut messages: Vec<String> = Vec::new();
    let mut size = 0;
    for (index, entry) in thread.entries().iter().enumerate().rev() {
        let (author, text) = match entry {
            Entry::UserMessage(text) => ("You", without_handoff(text)),
            Entry::AgentMessage(text) => (
                thread
                    .turn_record(index)
                    .and_then(|turn| turn.agent.as_ref())
                    .map_or(agent_name, |agent| agent.name.as_str()),
                text.as_str(),
            ),
            // Still on its way here, with everything before it.
            Entry::Unloaded => {
                messages.push("…".into());
                break;
            }
            Entry::AgentThought(_) | Entry::ToolCall(_) | Entry::Plan | Entry::Compaction(_) => {
                continue;
            }
        };
        let text = text.trim();
        if text.is_empty() {
            continue;
        }
        size += text.len();
        if size > HANDOFF_BUDGET && !messages.is_empty() {
            messages.push("…".into());
            break;
        }
        messages.push(format!("{author}:\n{text}"));
    }
    messages.reverse();
    messages.join("\n\n")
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

/// A turn's model and effort, as the timestamp tooltip names it ("Sonnet 5.5 · High").
pub(super) fn format_model_choice(choice: &agentz_protocol::thread::ModelChoice) -> Option<String> {
    let parts: Vec<&str> = [choice.model.as_deref(), choice.effort.as_deref()]
        .into_iter()
        .flatten()
        .collect();
    (!parts.is_empty()).then(|| parts.join(" · "))
}

/// What a turn's timestamp tooltip says: what model and effort it started on, and what it
/// switched to when changed mid-turn (`design/model-picker-2`, topic 6 A).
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
