//! Who answers, on one chip at the composer's footer's left (`design/composer-subthreads`,
//! topic 1 A, from t3code's `ComposerModelEffort`): the agent's icon, its model and effort
//! ("✻ Opus 5.5 · High ⌄"). Its menu is the model picker with the agents and their accounts
//! at its top, until the model picker round (`design/model-picker/`) redoes it.

use std::rc::Rc;

use agentz_protocol::agents::AgentId;
use gpui::{AnyElement, App, Context, Focusable, Window};
use ui::{ButtonLike, PopoverMenu, Tooltip, prelude::*};
use util::ResultExt as _;

use crate::agent_icons::agent_icon;
use crate::controls::AgentIcon;
use crate::model_picker::{ModelPicker, model_and_effort};
use crate::settings_page::{account_entries, account_entry};

use super::agent_picker::PickerFor;
use super::composer::{ComposerStyle, control_label};
use super::model_settings::{ModelChipLabel, model_chip_label, thread_model_preferences};
use super::{AgentView, AgentViewEvent, CycleFavoriteModels, ToggleModelSelector};

impl AgentView {
    /// Whether the composer offers another agent or account for a sent thread: any time
    /// (`design/composer-subthreads`, topic 4 A), for a thread or a subthread agentZ delegated
    /// here (topic 9 A). The agent's own subagents, and a task that runs elsewhere or hasn't
    /// started, have no composer.
    fn offers_agent_switch(&self, cx: &App) -> bool {
        let Some(thread) = self.store.read(cx).thread(self.thread_id) else {
            return false;
        };
        thread.terminal.is_none()
            && self.agent_id.is_some()
            && thread.task.as_ref().is_none_or(|task| {
                !task.is_agents_own() && task.runs_on.is_none() && !task.is_queued()
            })
    }

    /// The agent the composer shows, picked while a turn runs, whose session hasn't started:
    /// its id and name.
    fn next_agent(&self, cx: &App) -> Option<(AgentId, SharedString)> {
        let next = self
            .store
            .read(cx)
            .thread(self.thread_id)?
            .next_agent
            .clone()?;
        let agent_id = AgentId::new(next.agent_id);
        let name = self
            .registry
            .read(cx)
            .agent(&agent_id)
            .map(|agent| agent.name().clone())
            .unwrap_or_else(|| agent_id.0.clone());
        Some((agent_id, name))
    }

    /// The icon of the agent the composer shows, on its account's color.
    fn shown_agent_icon(&self, cx: &App) -> AgentIcon {
        let Some((agent_id, account)) = self.shown_agent(cx) else {
            return self.thread_agent_icon(cx);
        };
        let icon = agent_icon(&agent_id, cx)
            .map(Icon::from_svg_markup)
            .unwrap_or_else(|| Icon::new(IconName::Terminal))
            .color(Color::Muted);
        AgentIcon::new(icon, self.account_icon_color(&agent_id, account, cx))
    }

    /// The chip, and its menu: the agents (for a thread that can go on with another), then the
    /// model, Manage Models…, the effort and the model's other settings. While another agent
    /// waits for the turn to end, the chip shows it by name, and its menu has the agents
    /// alone: its models come with its session.
    pub(super) fn render_who_answers(
        &self,
        style: ComposerStyle,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let picker = if style == ComposerStyle::Thread || self.is_fresh_fork(cx) {
            PickerFor::SentThread
        } else {
            PickerFor::NewThread
        };
        let offers_agents = picker == PickerFor::NewThread || self.offers_agent_switch(cx);
        let next_agent = self.next_agent(cx);
        let thread = self.thread.read(cx);
        let options = thread.config_options();
        let (model, effort) = model_and_effort(options);
        let model = model.filter(|_| next_agent.is_none());
        let label = match (&next_agent, model) {
            (Some((_, name)), _) => ModelChipLabel {
                model_name: name.clone(),
                fast: false,
                rest: None,
            },
            (None, Some(model)) => model_chip_label(model, effort, options),
            (None, None) => ModelChipLabel {
                model_name: self.agent_name(cx),
                fast: false,
                rest: None,
            },
        };
        let has_model = model.is_some();
        let disabled = picker == PickerFor::NewThread && self.replacing.is_some();
        let tooltip = self.who_answers_tooltip(next_agent.as_ref(), has_model, cx);
        let chip = self.render_who_answers_chip(label, disabled, cx);
        let (thread, store, client, thread_id) = (
            self.thread.clone(),
            self.store.clone(),
            self.client.clone(),
            self.thread_id,
        );
        let agent_id = self.agent_id.clone();
        let switches_agent = next_agent.is_some();
        let agents = offers_agents.then(|| self.agent_choices_source(picker, cx));
        let view = cx.weak_entity();
        div()
            .debug_selector(|| "who-answers".into())
            .child(
                PopoverMenu::new("who-answers")
                    .with_handle(self.model_menu.clone())
                    // ⌥⌘/ opens it while the view is being updated, so the menu reads none of
                    // the view.
                    .menu(move |window, cx| {
                        let model_option = (!switches_agent)
                            .then(|| {
                                model_and_effort(thread.read(cx).config_options())
                                    .0
                                    .map(|model| model.id.clone())
                            })
                            .flatten();
                        let agents = agents.as_ref().map(|source| source.build(cx));
                        if model_option.is_none() && agents.is_none() {
                            return None;
                        }
                        let preferences = thread_model_preferences(
                            &client,
                            &store,
                            thread_id,
                            agent_id.as_ref(),
                            cx,
                        );
                        let manage_models = agent_id.clone().map(|agent_id| {
                            let view = view.clone();
                            Rc::new(move |_: &mut Window, cx: &mut App| {
                                let agent_id = agent_id.clone();
                                view.update(cx, |_, cx| {
                                    cx.emit(AgentViewEvent::OpenAgentModels { agent_id })
                                })
                                .log_err();
                            }) as Rc<dyn Fn(&mut Window, &mut App)>
                        });
                        let thread = thread.clone();
                        Some(cx.new(|cx| {
                            ModelPicker::new(
                                thread,
                                model_option,
                                preferences,
                                manage_models,
                                agents,
                                window,
                                cx,
                            )
                        }))
                    })
                    .trigger_with_tooltip(chip, tooltip)
                    .anchor(picker.menu_anchor())
                    .offset(picker.menu_offset()),
            )
            .into_any_element()
    }

    /// The chip: the agent's icon, then a bolt while Fast mode is on, the model and "· High",
    /// or the agent's name where there's no model to name. Narrow, the icon alone.
    fn render_who_answers_chip(
        &self,
        label: ModelChipLabel,
        disabled: bool,
        cx: &App,
    ) -> ButtonLike {
        let ModelChipLabel {
            model_name,
            fast,
            rest,
        } = label;
        let is_compact = self.is_composer_compact();
        ButtonLike::new("who-answers-trigger")
            .style(ButtonStyle::Subtle)
            .size(ButtonSize::Compact)
            .disabled(disabled)
            .child(
                h_flex()
                    .min_w_0()
                    .gap_1()
                    .child(self.shown_agent_icon(cx).size(IconSize::XSmall))
                    .when(!is_compact, |chip| {
                        chip.when(fast, |chip| {
                            chip.child(
                                div().debug_selector(|| "who-answers-fast".into()).child(
                                    Icon::new(IconName::BoltFilled)
                                        .size(IconSize::XSmall)
                                        .color(Color::Muted),
                                ),
                            )
                        })
                        .child(control_label(model_name, !disabled, cx))
                        .when_some(rest, |chip, rest| {
                            chip.child(control_label(rest, !disabled, cx))
                        })
                    })
                    .child(
                        Icon::new(IconName::ChevronDown)
                            .size(IconSize::XSmall)
                            .color(Color::Muted),
                    ),
            )
    }

    /// Who answers, by name ("Claude Agent · Personal" while it has two accounts or more, and
    /// "from your next message" for one picked while a turn runs), then the keys, as Zed's
    /// model selector names them (`design/model-visibility`, topic 12 A).
    fn who_answers_tooltip(
        &self,
        next_agent: Option<&(AgentId, SharedString)>,
        has_model: bool,
        cx: &Context<Self>,
    ) -> impl Fn(&mut Window, &mut App) -> gpui::AnyView + 'static {
        let (agent_name, agent_id, account) = match next_agent {
            Some((agent_id, name)) => (
                name.clone(),
                Some(agent_id.clone()),
                self.shown_agent(cx).and_then(|(_, account)| account),
            ),
            None => (
                self.agent_name(cx),
                self.agent_id.clone(),
                self.store
                    .read(cx)
                    .thread(self.thread_id)
                    .and_then(|thread| thread.account),
            ),
        };
        let account_name = agent_id.and_then(|agent_id| {
            let accounts = self.client.read(cx).accounts(&agent_id);
            (account_entries(&accounts).len() >= 2).then(|| account_entry(&accounts, account).name)
        });
        let mut title: SharedString = match account_name {
            Some(account) => format!("{agent_name} · {account}").into(),
            None => agent_name,
        };
        if next_agent.is_some() {
            title = format!("{title}, from your next message").into();
        }
        let show_cycle_row = has_model && self.favorite_models(cx).len() > 1;
        let focus = self.composer.focus_handle(cx);
        Tooltip::element(move |_, cx| {
            v_flex()
                .gap_1()
                .child(Label::new(title.clone()))
                .when(has_model, |this| {
                    this.child(
                        h_flex()
                            .pt_1()
                            .gap_2()
                            .border_t_1()
                            .border_color(cx.theme().colors().border)
                            .justify_between()
                            .child(Label::new("Change Model"))
                            .child(ui::KeyBinding::for_action_in(
                                &ToggleModelSelector,
                                &focus,
                                cx,
                            )),
                    )
                })
                .when(show_cycle_row, |this| {
                    this.child(
                        h_flex()
                            .gap_2()
                            .justify_between()
                            .child(Label::new("Cycle Favorite Models"))
                            .child(ui::KeyBinding::for_action_in(
                                &CycleFavoriteModels,
                                &focus,
                                cx,
                            )),
                    )
                })
                .into_any_element()
        })
    }
}
