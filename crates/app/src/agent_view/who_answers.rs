//! Who answers, on one chip at the composer's footer's left (`design/composer-subthreads`,
//! topic 1 A, from t3code's `ComposerModelEffort`): the agent's icon, its model and effort
//! ("✻ Opus 5.5 · High ⌄"). Its menu is the cascading model picker of
//! `design/model-picker`: search and the global favorites, then every agent and account.

use std::rc::Rc;

use agentz_protocol::agents::AgentId;
use gpui::{AnyElement, App, Context, Focusable, Window};
use ui::{ButtonLike, PopoverMenu, Tooltip, prelude::*};
use util::ResultExt as _;

use crate::agent_icons::agent_logo_or;
use crate::controls::AgentIcon;
use crate::model_picker::{ModelPicker, ModelPickerInput, model_and_effort};
use crate::settings_page::{account_entries, account_entry};

use super::agent_picker::PickerFor;
use super::composer::{ComposerStyle, control_label};
use super::model_settings::{ModelChipLabel, model_chip_label};
use super::{AgentView, AgentViewEvent, CycleFavoriteModels, ToggleModelSelector};

impl AgentView {
    /// Whether the composer offers another agent or account for a sent thread: any time
    /// (`design/composer-subthreads`, topic 4 A), for a thread or a subthread agentZ delegated
    /// here (topic 9 A). The agent's own subagents, and a task that runs elsewhere or hasn't
    /// started, have no composer.
    pub(super) fn offers_agent_switch(&self, cx: &App) -> bool {
        let Some(thread) = self.store.read(cx).thread(self.thread_id) else {
            return false;
        };
        thread.terminal.is_none()
            && self.agent_id.is_some()
            && self.switching_agent.is_none()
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
        let icon = agent_logo_or(&agent_id, IconName::Terminal, Color::Muted, cx);
        AgentIcon::new(icon, self.account_icon_color(&agent_id, account, cx))
    }

    /// The chip and the cascade it opens. While another agent waits for the turn to end, the
    /// chip shows it by name; the cascade still offers every target, whose accounts remember
    /// the models they last offered.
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
        let thread = self.thread.clone();
        let client = self.client.clone();
        let view = cx.weak_entity();
        div()
            .debug_selector(|| "who-answers".into())
            .min_w_0()
            .flex_shrink_1()
            .child(
                PopoverMenu::new("who-answers")
                    .shrinkable_trigger()
                    .with_handle(self.model_menu.clone())
                    .menu(move |window, cx| {
                        // Gathered as the menu opens, not on every frame. Nothing opens it
                        // while this view is being updated (⌥⌘/ waits for the update's end).
                        let targets = view.upgrade()?.read(cx).model_picker_targets(picker, cx);
                        if targets.is_empty() {
                            return None;
                        }
                        let thread = thread.clone();
                        let client = client.clone();
                        let view_for_pick = view.clone();
                        let pick_model =
                            Rc::new(move |target, choices, _: &mut Window, cx: &mut App| {
                                view_for_pick
                                    .update(cx, |view, cx| {
                                        view.pick_model_target(picker, target, choices, cx)
                                    })
                                    .log_err();
                            }) as crate::model_picker::PickModel;
                        let view_for_manage = view.clone();
                        let manage_models =
                            Rc::new(move |agent_id, _: &mut Window, cx: &mut App| {
                                view_for_manage
                                    .update(cx, |_, cx| {
                                        cx.emit(AgentViewEvent::OpenAgentModels { agent_id })
                                    })
                                    .log_err();
                            }) as crate::model_picker::ManageModels;
                        Some(cx.new(|cx| {
                            ModelPicker::new(
                                thread,
                                client,
                                ModelPickerInput {
                                    targets,
                                    pick_model,
                                    manage_models,
                                },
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

    /// The chip (`design/model-picker-3`, topic 6 B): 28 px height, agent icon, bolt while
    /// Fast mode is on, model name in crisp text + quiet muted "· High" rest, and chevron.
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
        let colors = cx.theme().colors();
        let text = match rest {
            Some(rest) => format!("{model_name} {rest}").into(),
            None => model_name,
        };
        ButtonLike::new("who-answers-trigger")
            .style(ButtonStyle::Subtle)
            .size(ButtonSize::None)
            .height(px(28.).into())
            .flex_shrink()
            .disabled(disabled)
            .child(
                h_flex()
                    .min_w_0()
                    .h_full()
                    .px_2()
                    .gap_1p5()
                    .rounded(px(8.))
                    .bg(colors.element_background.opacity(0.55))
                    .border_1()
                    .border_color(colors.border)
                    .child(
                        div()
                            .flex_none()
                            .child(self.shown_agent_icon(cx).size(IconSize::XSmall)),
                    )
                    .when(fast, |chip| {
                        chip.child(
                            div()
                                .debug_selector(|| "who-answers-fast".into())
                                .flex_none()
                                .child(
                                    Icon::new(IconName::BoltFilled)
                                        .size(IconSize::XSmall)
                                        .color(Color::Muted),
                                ),
                        )
                    })
                    .child(
                        control_label(text, !disabled, cx)
                            .debug_selector(|| "who-answers-label".into()),
                    )
                    .child(
                        div().flex_none().child(
                            Icon::new(IconName::ChevronDown)
                                .size(IconSize::XSmall)
                                .color(Color::Muted),
                        ),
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
            let accounts = self.client.read(cx).agent_accounts(&agent_id)?;
            (account_entries(accounts).len() >= 2).then(|| account_entry(accounts, account).name)
        });
        let mut title: SharedString = match account_name {
            Some(account) => format!("{agent_name} · {account}").into(),
            None => agent_name,
        };
        if next_agent.is_some() {
            title = format!("{title}, from your next message").into();
        }
        let focus = self.composer.focus_handle(cx);
        let view = cx.weak_entity();
        // The favorites are counted as the tooltip shows, not on every frame of the composer.
        move |window: &mut Window, cx: &mut App| {
            let show_cycle_row = has_model
                && view
                    .upgrade()
                    .is_some_and(|view| view.read(cx).favorite_models_count(cx) > 1);
            let title = title.clone();
            let focus = focus.clone();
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
            })(window, cx)
        }
    }
}
