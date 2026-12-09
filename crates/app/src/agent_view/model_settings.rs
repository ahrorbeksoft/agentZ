//! The agent's session settings in the composer: the model chip and picker, effort
//! levels and favorites, and the other settings the agent offers.

use std::rc::Rc;

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::agents::AgentId;
use agentz_protocol::models::ModelPreferences;
use gpui::{AnyElement, App, Context, Entity, Focusable, Window};
use projects::ThreadId;
use ui::{
    ButtonLike, ContextMenu, IconPosition, PopoverMenu, Switch, ToggleState, Tooltip, prelude::*,
};
use util::ResultExt as _;

use crate::model_picker::{
    ModelPicker, current_choice_name, followed_preferences, is_fast_mode, is_hidden_option,
    is_model_setting, model_and_effort, picker_models, select_choices,
};
use crate::project_store::ProjectStore;
use crate::server_client::ServerClient;

use super::composer::control_label;
use super::{
    AgentView, AgentViewEvent, CycleFavoriteModels, CycleModeSelector, ToggleModelSelector,
};

impl AgentView {
    /// t3code's Increase and Decrease Effort: the agent's reasoning effort one of the levels it
    /// offers up or down, wrapping around, set as its picker sets it. An on/off thinking setting
    /// flips, as Zed's `CycleThinkingEffort` flips it.
    pub(super) fn step_effort(&mut self, up: bool, cx: &mut Context<Self>) {
        let change = self
            .thread
            .read(cx)
            .config_options()
            .iter()
            .find_map(|option| {
                if option.category != Some(acp::SessionConfigOptionCategory::ThoughtLevel) {
                    return None;
                }
                let value = match &option.kind {
                    acp::SessionConfigKind::Select(select) => {
                        let choices = select_choices(&select.options);
                        if choices.len() < 2 {
                            return None;
                        }
                        let current = choices
                            .iter()
                            .position(|(_, value, _)| *value == select.current_value);
                        let index = match (current, up) {
                            (Some(index), true) => (index + 1) % choices.len(),
                            (Some(index), false) => {
                                index.checked_sub(1).unwrap_or(choices.len() - 1)
                            }
                            (None, true) => 0,
                            (None, false) => choices.len() - 1,
                        };
                        acp::SessionConfigOptionValue::value_id(choices[index].1.clone())
                    }
                    acp::SessionConfigKind::Boolean(boolean) => {
                        acp::SessionConfigOptionValue::boolean(!boolean.current_value)
                    }
                    _ => return None,
                };
                Some((option.id.clone(), value))
            });
        let Some((config_id, value)) = change else {
            cx.propagate();
            return;
        };
        self.thread.update(cx, |thread, cx| {
            thread.set_config_option(config_id, value, cx)
        });
    }

    fn model_preferences(&self, cx: &App) -> ModelPreferences {
        thread_model_preferences(
            &self.client,
            &self.store,
            self.thread_id,
            self.agent_id.as_ref(),
            cx,
        )
    }

    /// Zed's ToggleModelSelector: the model chip's picker opens, or closes.
    pub(super) fn toggle_model_selector(
        &mut self,
        _: &ToggleModelSelector,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (model, _) = model_and_effort(self.thread.read(cx).config_options());
        if model.is_none() {
            cx.propagate();
            return;
        }
        self.model_menu.toggle(window, cx);
    }

    /// The agent's favorite models the picker lists, in their order.
    fn favorite_models(&self, cx: &App) -> Vec<acp::SessionConfigValueId> {
        let (model, _) = model_and_effort(self.thread.read(cx).config_options());
        let Some(acp::SessionConfigKind::Select(select)) = model.map(|model| &model.kind) else {
            return Vec::new();
        };
        picker_models(&select.options, &self.model_preferences(cx), None)
            .into_iter()
            .filter(|model| model.is_favorite)
            .map(|model| model.value)
            .collect()
    }

    /// Zed's CycleFavoriteModels: the next favorite after the thread's model, wrapping around,
    /// or the first when it's on none.
    pub(super) fn cycle_favorite_models(
        &mut self,
        _: &CycleFavoriteModels,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let favorites = self.favorite_models(cx);
        let (model, _) = model_and_effort(self.thread.read(cx).config_options());
        let Some((model, acp::SessionConfigKind::Select(select))) =
            model.map(|model| (model, &model.kind))
        else {
            cx.propagate();
            return;
        };
        if favorites.is_empty() {
            cx.propagate();
            return;
        }
        let next = favorites
            .iter()
            .position(|favorite| *favorite == select.current_value)
            .map_or(0, |index| (index + 1) % favorites.len());
        let config_id = model.id.clone();
        let value = favorites[next].clone();
        self.thread.update(cx, |thread, cx| {
            thread.set_config_option(
                config_id,
                acp::SessionConfigOptionValue::value_id(value),
                cx,
            )
        });
    }

    /// Zed's CycleModeSelector: the agent's next mode, wrapping around, from its mode setting
    /// (`ConfigOptionsView::cycle_category_option`) or, for an agent that reports its modes
    /// separately, from those (`ModeSelector::cycle_mode`).
    pub(super) fn cycle_mode(
        &mut self,
        _: &CycleModeSelector,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let thread = self.thread.read(cx);
        let mode_option = thread.config_options().iter().find(|option| {
            option.category == Some(acp::SessionConfigOptionCategory::Mode)
                && match &option.kind {
                    acp::SessionConfigKind::Select(select) => {
                        !select_choices(&select.options).is_empty()
                    }
                    acp::SessionConfigKind::Boolean(_) => true,
                    _ => false,
                }
        });
        if let Some(option) = mode_option {
            let value = match &option.kind {
                acp::SessionConfigKind::Select(select) => {
                    let choices = select_choices(&select.options);
                    let next = choices
                        .iter()
                        .position(|(_, value, _)| *value == select.current_value)
                        .map_or(0, |index| (index + 1) % choices.len());
                    acp::SessionConfigOptionValue::value_id(choices[next].1.clone())
                }
                acp::SessionConfigKind::Boolean(boolean) => {
                    acp::SessionConfigOptionValue::boolean(!boolean.current_value)
                }
                _ => return,
            };
            let config_id = option.id.clone();
            self.thread.update(cx, |thread, cx| {
                thread.set_config_option(config_id, value, cx)
            });
            return;
        }
        let Some(next_mode) = thread.modes().and_then(|modes| {
            let current = modes
                .available_modes
                .iter()
                .position(|mode| mode.id == modes.current_mode_id)
                .unwrap_or(0);
            modes
                .available_modes
                .get((current + 1) % modes.available_modes.len().max(1))
                .map(|mode| mode.id.clone())
        }) else {
            cx.propagate();
            return;
        };
        self.thread
            .update(cx, |thread, cx| thread.set_mode(next_mode, cx));
    }

    /// The agent's session settings (model, effort, mode, …) as Zed shows them: a muted
    /// dropdown button per choice and a switch per on/off setting.
    pub(super) fn render_session_settings(&self, cx: &Context<Self>) -> Vec<AnyElement> {
        let thread = self.thread.read(cx);
        let mut controls = Vec::new();
        let (model_option, effort_option) = model_and_effort(thread.config_options());
        for option in thread.config_options() {
            if model_option.is_some_and(|model| model.id == option.id) {
                controls.push(self.render_model_chip(
                    option,
                    effort_option,
                    thread.config_options(),
                    cx,
                ));
                continue;
            }
            // The model's chip has the effort and the model's other settings.
            if model_option.is_some()
                && (effort_option.is_some_and(|effort| effort.id == option.id)
                    || is_model_setting(option))
            {
                continue;
            }
            if is_hidden_option(self.agent_id.as_ref(), option) {
                continue;
            }
            let config_id = option.id.clone();
            let element_id = SharedString::from(format!("config-option-{}", option.id.0));
            let tooltip_title: SharedString = option.name.clone().into();
            let tooltip_description = option.description.clone().map(SharedString::from);
            match &option.kind {
                acp::SessionConfigKind::Select(select) => {
                    let current_name = select_choice_name(&select.options, &select.current_value)
                        .unwrap_or_else(|| select.current_value.0.to_string().into());
                    let thread = self.thread.clone();
                    controls.push(
                        PopoverMenu::new(element_id.clone())
                            .menu(move |window, cx| {
                                // Read as the menu opens, not on every frame.
                                let (choices, current_value) = thread
                                    .read(cx)
                                    .config_options()
                                    .iter()
                                    .find(|option| option.id == config_id)
                                    .and_then(|option| match &option.kind {
                                        acp::SessionConfigKind::Select(select) => Some((
                                            select_choices(&select.options),
                                            select.current_value.clone(),
                                        )),
                                        _ => None,
                                    })?;
                                let thread = thread.clone();
                                let config_id = config_id.clone();
                                Some(ContextMenu::build(window, cx, move |mut menu, _, _| {
                                    let mut current_group: Option<SharedString> = None;
                                    for (group, value, name) in choices {
                                        if group.is_some() && group != current_group {
                                            if current_group.is_some() {
                                                menu = menu.separator();
                                            }
                                            menu = menu.header(group.clone().unwrap_or_default());
                                            current_group = group;
                                        }
                                        let thread = thread.clone();
                                        let config_id = config_id.clone();
                                        let is_current = value == current_value;
                                        menu = menu.toggleable_entry(
                                            name,
                                            is_current,
                                            IconPosition::End,
                                            None,
                                            move |_, cx| {
                                                let value = value.clone();
                                                thread.update(cx, |thread, cx| {
                                                    thread.set_config_option(
                                                        config_id.clone(),
                                                        acp::SessionConfigOptionValue::value_id(
                                                            value,
                                                        ),
                                                        cx,
                                                    )
                                                });
                                            },
                                        );
                                    }
                                    menu
                                }))
                            })
                            .trigger_with_tooltip(
                                setting_control(
                                    SharedString::from(format!("{element_id}-trigger")),
                                    current_name,
                                    cx,
                                ),
                                setting_tooltip(tooltip_title, tooltip_description),
                            )
                            .anchor(gpui::Anchor::BottomRight)
                            .into_any_element(),
                    );
                }
                acp::SessionConfigKind::Boolean(boolean) => {
                    let thread = self.thread.clone();
                    controls.push(
                        h_flex()
                            .id(element_id.clone())
                            .pr_1()
                            .tooltip(setting_tooltip(tooltip_title.clone(), tooltip_description))
                            .child(
                                Switch::new(
                                    SharedString::from(format!("{element_id}-switch")),
                                    if boolean.current_value {
                                        ToggleState::Selected
                                    } else {
                                        ToggleState::Unselected
                                    },
                                )
                                .label(tooltip_title)
                                .label_position(ui::SwitchLabelPosition::Start)
                                .label_size(LabelSize::Small)
                                .label_color(Color::Muted)
                                .on_click(move |state, _, cx| {
                                    let enabled = matches!(state, ToggleState::Selected);
                                    thread.update(cx, |thread, cx| {
                                        thread.set_config_option(
                                            config_id.clone(),
                                            acp::SessionConfigOptionValue::boolean(enabled),
                                            cx,
                                        )
                                    });
                                }),
                            )
                            .into_any_element(),
                    );
                }
                _ => {}
            }
        }

        // Agents that predate config options report modes separately.
        let has_mode_option = thread.config_options().iter().any(|option| {
            matches!(
                option.category,
                Some(acp::SessionConfigOptionCategory::Mode)
            )
        });
        if let Some(modes) = thread
            .modes()
            .filter(|modes| !has_mode_option && modes.available_modes.len() > 1)
        {
            let current_name: SharedString = modes
                .available_modes
                .iter()
                .find(|mode| mode.id == modes.current_mode_id)
                .map_or_else(
                    || modes.current_mode_id.0.to_string(),
                    |mode| mode.name.clone(),
                )
                .into();
            let thread = self.thread.clone();
            controls.insert(
                0,
                PopoverMenu::new("session-mode")
                    .menu(move |window, cx| {
                        // Read as the menu opens, not on every frame.
                        let modes = thread.read(cx).modes()?;
                        let current_mode = modes.current_mode_id.clone();
                        let available: Vec<(acp::SessionModeId, SharedString)> = modes
                            .available_modes
                            .iter()
                            .map(|mode| (mode.id.clone(), mode.name.clone().into()))
                            .collect();
                        let thread = thread.clone();
                        Some(ContextMenu::build(window, cx, move |mut menu, _, _| {
                            for (mode_id, name) in available {
                                let thread = thread.clone();
                                let is_current = mode_id == current_mode;
                                menu = menu.toggleable_entry(
                                    name,
                                    is_current,
                                    IconPosition::End,
                                    None,
                                    move |_, cx| {
                                        let mode_id = mode_id.clone();
                                        thread
                                            .update(cx, |thread, cx| thread.set_mode(mode_id, cx));
                                    },
                                );
                            }
                            menu
                        }))
                    })
                    .trigger_with_tooltip(
                        setting_control("session-mode-trigger".into(), current_name, cx),
                        Tooltip::text("Mode"),
                    )
                    .anchor(gpui::Anchor::BottomRight)
                    .into_any_element(),
            );
        }
        controls
    }

    /// The model and its effort as one chip, "Opus 5.5 · High" (`design/composer-2`, topic
    /// 2 A), opening a search over the models with the effort's row under them. Its tooltip
    /// names the keys, as Zed's model selector's does (`design/model-visibility`, topic 12 A).
    fn render_model_chip(
        &self,
        model: &acp::SessionConfigOption,
        effort: Option<&acp::SessionConfigOption>,
        options: &[acp::SessionConfigOption],
        cx: &Context<Self>,
    ) -> AnyElement {
        let ModelChipLabel {
            model_name,
            fast,
            rest,
        } = model_chip_label(model, effort, options);
        let show_cycle_row = self.favorite_models(cx).len() > 1;
        let focus = self.composer.focus_handle(cx);
        let tooltip = Tooltip::element(move |_, cx| {
            v_flex()
                .gap_1()
                .child(
                    h_flex()
                        .gap_2()
                        .justify_between()
                        .child(Label::new("Change Model"))
                        .child(ui::KeyBinding::for_action_in(
                            &ToggleModelSelector,
                            &focus,
                            cx,
                        )),
                )
                .when(show_cycle_row, |this| {
                    this.child(
                        h_flex()
                            .pt_1()
                            .gap_2()
                            .border_t_1()
                            .border_color(cx.theme().colors().border)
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
        });
        let thread = self.thread.clone();
        let model_option = model.id.clone();
        let view = cx.weak_entity();
        let (client, store, thread_id, agent_id) = (
            self.client.clone(),
            self.store.clone(),
            self.thread_id,
            self.agent_id.clone(),
        );
        div()
            .debug_selector(|| "session-model".into())
            .child(
                PopoverMenu::new("session-model")
                    .with_handle(self.model_menu.clone())
                    // ⌥⌘/ opens it while the view is being updated, so the menu reads none of it.
                    .menu(move |window, cx| {
                        let thread = thread.clone();
                        let model_option = model_option.clone();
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
                        Some(cx.new(|cx| {
                            ModelPicker::new(
                                thread,
                                model_option,
                                preferences,
                                manage_models,
                                window,
                                cx,
                            )
                        }))
                    })
                    .trigger_with_tooltip(
                        ButtonLike::new("session-model-trigger").child(
                            h_flex()
                                .gap_1()
                                .when(fast, |chip| {
                                    chip.child(
                                        div().debug_selector(|| "session-model-fast".into()).child(
                                            Icon::new(IconName::BoltFilled)
                                                .size(IconSize::XSmall)
                                                .color(Color::Muted),
                                        ),
                                    )
                                })
                                .child(control_label(model_name, true, cx))
                                .when_some(rest, |chip, rest| {
                                    chip.child(control_label(rest, true, cx))
                                })
                                .child(
                                    Icon::new(IconName::ChevronDown)
                                        .size(IconSize::XSmall)
                                        .color(Color::Muted),
                                ),
                        ),
                        tooltip,
                    )
                    .anchor(gpui::Anchor::BottomRight),
            )
            .into_any_element()
    }
}

/// The model chip's label: a bolt while Fast mode is on (the user's pick over its name), the
/// model, then "· High" and any other of the model's settings that are on, which show nowhere
/// else once they're in its menu.
pub(super) struct ModelChipLabel {
    pub(super) model_name: SharedString,
    pub(super) fast: bool,
    pub(super) rest: Option<SharedString>,
}

pub(super) fn model_chip_label(
    model: &acp::SessionConfigOption,
    effort: Option<&acp::SessionConfigOption>,
    options: &[acp::SessionConfigOption],
) -> ModelChipLabel {
    let switched_on: Vec<&acp::SessionConfigOption> = options
        .iter()
        .filter(|option| {
            is_model_setting(option)
                && matches!(&option.kind, acp::SessionConfigKind::Boolean(boolean) if boolean.current_value)
        })
        .collect();
    let rest: Vec<SharedString> = effort
        .and_then(current_choice_name)
        .into_iter()
        .chain(
            switched_on
                .iter()
                .filter(|option| !is_fast_mode(option))
                .map(|option| option.name.clone().into()),
        )
        .collect();
    ModelChipLabel {
        model_name: current_choice_name(model).unwrap_or_default(),
        fast: switched_on.iter().any(|option| is_fast_mode(option)),
        rest: (!rest.is_empty()).then(|| format!("· {}", rest.join(" · ")).into()),
    }
}

/// The model choices the thread's account follows (`design/model-visibility`).
fn thread_model_preferences(
    client: &Entity<ServerClient>,
    store: &Entity<ProjectStore>,
    thread_id: ThreadId,
    agent_id: Option<&AgentId>,
    cx: &App,
) -> ModelPreferences {
    let Some(agent_id) = agent_id else {
        return ModelPreferences::default();
    };
    let account = store
        .read(cx)
        .thread(thread_id)
        .and_then(|thread| thread.account);
    followed_preferences(client.read(cx), agent_id, account, cx)
}

/// A setting's dropdown in the composer's footer, in the style of its other controls
/// ([`control_label`]).
fn setting_control(id: SharedString, current_name: SharedString, cx: &App) -> ButtonLike {
    ButtonLike::new(id).child(
        h_flex()
            .gap_1()
            .child(control_label(current_name, true, cx))
            .child(
                Icon::new(IconName::ChevronDown)
                    .size(IconSize::XSmall)
                    .color(Color::Muted),
            ),
    )
}

fn setting_tooltip(
    title: SharedString,
    description: Option<SharedString>,
) -> impl Fn(&mut Window, &mut App) -> gpui::AnyView + 'static {
    Tooltip::element(move |_, _| {
        v_flex()
            .gap_1()
            .child(Label::new(title.clone()))
            .when_some(description.clone(), |content, description| {
                content.child(
                    Label::new(description)
                        .size(LabelSize::Small)
                        .color(Color::Muted),
                )
            })
            .into_any_element()
    })
}

/// The name of the choice with the value, found without listing them all.
pub(super) fn select_choice_name(
    options: &acp::SessionConfigSelectOptions,
    value: &acp::SessionConfigValueId,
) -> Option<SharedString> {
    let name = match options {
        acp::SessionConfigSelectOptions::Ungrouped(options) => options
            .iter()
            .find(|choice| choice.value == *value)
            .map(|choice| &choice.name),
        acp::SessionConfigSelectOptions::Grouped(groups) => groups
            .iter()
            .flat_map(|group| &group.options)
            .find(|choice| choice.value == *value)
            .map(|choice| &choice.name),
        _ => None,
    };
    name.map(|name| name.clone().into())
}
