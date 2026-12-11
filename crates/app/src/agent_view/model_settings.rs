//! The agent's session settings in the composer: its mode and other choices, the effort
//! keys and favorites, and the who-answers chip's model label.

use agent_client_protocol::v1::schema as acp;
use gpui::{AnyElement, App, Context, Window};
use ui::{
    ButtonLike, ContextMenu, IconPosition, PopoverMenu, Switch, ToggleState, Tooltip, prelude::*,
};

use crate::model_picker::{
    current_choice_name, is_fast_mode, is_hidden_option, is_model_setting, model_and_effort,
    select_choices,
};

use super::composer::control_label;
use super::{AgentView, CycleFavoriteModels, CycleModeSelector, ToggleModelSelector};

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

    /// Zed's ToggleModelSelector: the who-answers chip's menu opens, or closes.
    pub(super) fn toggle_model_selector(
        &mut self,
        _: &ToggleModelSelector,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.model_menu.toggle(window, cx);
    }

    /// How many global favorites resolve in this composer, for the chip's keys tooltip.
    pub(super) fn favorite_models_count(&self, cx: &App) -> usize {
        self.favorite_entries(super::agent_picker::PickerFor::SentThread, cx)
            .len()
    }

    /// Zed's CycleFavoriteModels, across agents: the next global favorite after the thread's
    /// model, wrapping around, or the first when it's on none.
    pub(super) fn cycle_favorite_models(
        &mut self,
        _: &CycleFavoriteModels,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let picker = if self.thread.read(cx).entries().is_empty() && !self.is_fresh_fork(cx) {
            super::agent_picker::PickerFor::NewThread
        } else {
            super::agent_picker::PickerFor::SentThread
        };
        self.pick_favorite(picker, None, cx);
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

    /// The agent's session settings but its model (mode, …) as Zed shows them, after the
    /// who-answers chip: a muted dropdown button per choice and a switch per on/off setting.
    pub(super) fn render_session_settings(&self, cx: &Context<Self>) -> Vec<AnyElement> {
        let thread = self.thread.read(cx);
        let mut controls = Vec::new();
        let (model_option, effort_option) = model_and_effort(thread.config_options());
        for option in thread.config_options() {
            // The who-answers chip has the model, its effort and its other settings.
            if model_option.is_some_and(|model| model.id == option.id) {
                continue;
            }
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
                    let is_mode = matches!(
                        option.category,
                        Some(acp::SessionConfigOptionCategory::Mode)
                    );
                    let mode_style =
                        is_mode.then(|| mode_chip_style(&select.current_value.0, &current_name));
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
                                    mode_style,
                                    cx,
                                ),
                                setting_tooltip(tooltip_title, tooltip_description),
                            )
                            .anchor(gpui::Anchor::BottomLeft)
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
            let mode_style = Some(mode_chip_style(&modes.current_mode_id.0, &current_name));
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
                        setting_control(
                            "session-mode-trigger".into(),
                            current_name,
                            mode_style,
                            cx,
                        ),
                        Tooltip::text("Mode"),
                    )
                    .anchor(gpui::Anchor::BottomLeft)
                    .into_any_element(),
            );
        }
        controls
    }
}

/// The who-answers chip's model label: a bolt while Fast mode is on (the user's pick over
/// its name), the model, then "· High" and any other of the model's settings that are on,
/// which show nowhere else once they're in its menu.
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

/// Status icon and Plan-mode tint for the composer's Mode chip (`design/model-picker-3`,
/// topic 9 A).
#[derive(Clone, Copy)]
struct ModeChipStyle {
    icon: IconName,
    is_plan: bool,
}

fn mode_chip_style(id: &str, name: &str) -> ModeChipStyle {
    let id = id.to_ascii_lowercase();
    let name = name.to_ascii_lowercase();
    if id.contains("plan") || name.contains("plan") {
        ModeChipStyle {
            icon: IconName::ListTodo,
            is_plan: true,
        }
    } else if id.contains("yolo")
        || id.contains("bypass")
        || id.contains("danger")
        || name.contains("yolo")
        || name.contains("bypass")
        || name.contains("full")
    {
        ModeChipStyle {
            icon: IconName::LockOff,
            is_plan: false,
        }
    } else if id.contains("edit") || name.contains("edit") || id == "auto" {
        ModeChipStyle {
            icon: IconName::Pencil,
            is_plan: false,
        }
    } else {
        ModeChipStyle {
            icon: IconName::Lock,
            is_plan: false,
        }
    }
}

/// A setting's dropdown in the composer's footer (`design/model-picker-3`, topics 6 B & 9 A):
/// 28 px height, mode status icon, and accent tint in Plan mode so Plan stands out immediately.
fn setting_control(
    id: SharedString,
    current_name: SharedString,
    mode_style: Option<ModeChipStyle>,
    cx: &App,
) -> ButtonLike {
    let colors = cx.theme().colors();
    let is_plan = mode_style.is_some_and(|style| style.is_plan);
    ButtonLike::new(id)
        .style(ButtonStyle::Subtle)
        .size(ButtonSize::None)
        .height(px(28.).into())
        .child(
            h_flex()
                .when(mode_style.is_some(), |chip| {
                    chip.debug_selector(move || {
                        if is_plan {
                            "composer-mode-plan".into()
                        } else {
                            "composer-mode-chip".into()
                        }
                    })
                })
                .h_full()
                .px_2()
                .gap_1()
                .rounded(px(7.))
                .when(is_plan, |chip| chip.bg(colors.text_accent.opacity(0.14)))
                .when_some(mode_style, |chip, style| {
                    chip.child(Icon::new(style.icon).size(IconSize::XSmall).color(
                        if style.is_plan {
                            Color::Accent
                        } else {
                            Color::Muted
                        },
                    ))
                })
                .child(if is_plan {
                    div()
                        .min_w_0()
                        .truncate()
                        .text_ui_sm(cx)
                        .text_color(colors.text_accent)
                        .child(current_name)
                } else {
                    control_label(current_name, true, cx)
                })
                .child(
                    Icon::new(IconName::ChevronDown)
                        .size(IconSize::XSmall)
                        .color(if is_plan { Color::Accent } else { Color::Muted }),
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
