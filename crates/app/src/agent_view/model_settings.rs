//! The agent's session settings in the composer: effort keys, mode cycling (`⇧Tab`), the quiet
//! `Plan ×` pill shown only in Plan mode (`design/model-picker-5`, topic 4 A), any other
//! non-mode session settings, and the who-answers chip's model label.

use agent_client_protocol::v1::schema as acp;
use gpui::{AnyElement, App, Context, FontWeight, Hsla, Window};
use theme::Appearance;
use ui::{ButtonLike, ContextMenu, IconPosition, PopoverMenu, Tooltip, prelude::*};

use crate::model_picker::{
    current_choice_name, is_fast_mode, is_hidden_option, is_model_setting, model_and_effort,
    select_choices,
};
use crate::theme_colors::parse_hex;

use super::composer::control_label;
use super::{AgentView, CycleFavoriteModels, CycleModeSelector, ToggleModelSelector};

impl AgentView {
    /// Remembers the current mode whenever it isn't Plan, so clicking `Plan ×` returns there.
    pub(super) fn remember_non_plan_mode(&mut self, cx: &App) {
        // The mode a session opens in is the agent's, not one the thread was in.
        if self.thread.read(cx).opening_choices().is_some() {
            return;
        }
        let Some((id, name)) = self.current_mode_id_and_name(cx) else {
            return;
        };
        if !is_plan_mode(&id, &name) {
            self.last_non_plan_mode = Some(id);
        }
    }

    pub(super) fn current_mode_id_and_name(&self, cx: &App) -> Option<(String, SharedString)> {
        let thread = self.thread.read(cx);
        // A session opens in the agent's own mode, then is set to the thread's: that one
        // shows meanwhile, when the agent offers it.
        let opening = thread.opening_choices();
        if let Some(option) = thread.config_options().iter().find(|option| {
            option.category == Some(acp::SessionConfigOptionCategory::Mode)
                && matches!(option.kind, acp::SessionConfigKind::Select(_))
        }) && let acp::SessionConfigKind::Select(select) = &option.kind
        {
            let current = opening
                .and_then(|choices| {
                    choices.config_options.iter().find_map(|(id, value)| {
                        match (id == &option.id, value) {
                            (true, acp::SessionConfigOptionValue::ValueId { value }) => Some(value),
                            _ => None,
                        }
                    })
                })
                .filter(|value| select_choice_name(&select.options, value).is_some())
                .unwrap_or(&select.current_value);
            let name = select_choice_name(&select.options, current)
                .unwrap_or_else(|| current.0.to_string().into());
            return Some((current.0.to_string(), name));
        }
        let modes = thread.modes()?;
        let offered = |id: &acp::SessionModeId| {
            modes
                .available_modes
                .iter()
                .find(|mode| mode.id == *id)
                .map(|mode| (id.0.to_string(), SharedString::from(mode.name.clone())))
        };
        opening
            .and_then(|choices| choices.mode.as_ref())
            .and_then(offered)
            .or_else(|| offered(&modes.current_mode_id))
            .or_else(|| {
                let id = modes.current_mode_id.0.to_string();
                Some((id.clone(), id.into()))
            })
    }

    /// Exits Plan mode in one click (`design/model-picker-5`, topic 4 A), returning to the
    /// mode the thread left for it, the account's default mode, or else an offered mode that
    /// asks.
    pub(super) fn exit_plan_mode(&mut self, cx: &mut Context<Self>) {
        let default_mode_id = self.default_non_plan_mode(cx);
        // This view may have been made since the thread entered Plan: the server knows then.
        let mode_before_plan = self.last_non_plan_mode.clone().or_else(|| {
            let thread = self.store.read(cx).thread(self.thread_id)?;
            thread.mode_before_plan.clone()
        });
        let thread = self.thread.read(cx);
        if let Some(option) = thread.config_options().iter().find(|option| {
            option.category == Some(acp::SessionConfigOptionCategory::Mode)
                && matches!(option.kind, acp::SessionConfigKind::Select(_))
        }) && let acp::SessionConfigKind::Select(select) = &option.kind
        {
            let choices: Vec<(String, String)> = select_choices(&select.options)
                .into_iter()
                .map(|(_, value, name)| (value.0.to_string(), name.to_string()))
                .collect();
            if let Some(target_id) = pick_non_plan_mode(
                &choices,
                mode_before_plan.as_deref(),
                default_mode_id.as_deref(),
            ) {
                let config_id = option.id.clone();
                let value = acp::SessionConfigOptionValue::value_id(
                    acp::SessionConfigValueId::new(target_id),
                );
                self.thread.update(cx, |thread, cx| {
                    thread.set_config_option(config_id, value, cx)
                });
            }
            return;
        }
        if let Some(modes) = thread.modes() {
            let choices: Vec<(String, String)> = modes
                .available_modes
                .iter()
                .map(|mode| (mode.id.0.to_string(), mode.name.clone()))
                .collect();
            if let Some(target_id) = pick_non_plan_mode(
                &choices,
                mode_before_plan.as_deref(),
                default_mode_id.as_deref(),
            ) {
                self.thread.update(cx, |thread, cx| {
                    thread.set_mode(acp::SessionModeId::new(target_id), cx)
                });
            }
        }
    }

    fn default_non_plan_mode(&self, cx: &App) -> Option<String> {
        let (agent_id, account) = self.shown_agent(cx)?;
        let settings = self.client.read(cx).account_settings(&agent_id, account);
        if let Some(value) = settings
            .default_config_options
            .get("mode")
            .and_then(|value| value.as_value_id())
        {
            return Some(value.0.to_string());
        }
        settings.default_mode.map(|mode| mode.0.to_string())
    }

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

    /// Zed's ToggleModelSelector: the who-answers chip's menu opens, or closes. After this
    /// view's update, as a click opens it: the menu reads its targets from the view as it
    /// opens, rather than on every frame.
    pub(super) fn toggle_model_selector(
        &mut self,
        _: &ToggleModelSelector,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let menu = self.model_menu.clone();
        window.defer(cx, move |window, cx| menu.toggle(window, cx));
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
        self.remember_non_plan_mode(cx);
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

    /// Quiet violet-tinted `Plan ×` pill shown only in Plan mode (`design/model-picker-5`,
    /// topic 4 A), plus any non-mode/non-model session settings. Mode itself lives inside the
    /// model picker so everyday threads stay uncluttered.
    pub(super) fn render_session_settings(&self, cx: &Context<Self>) -> Vec<AnyElement> {
        let mut controls = Vec::new();
        if let Some((mode_id, mode_name)) = self.current_mode_id_and_name(cx)
            && is_plan_mode(&mode_id, &mode_name)
        {
            controls.push(self.render_plan_pill(mode_name, cx));
        }

        let thread = self.thread.read(cx);
        let (model_option, effort_option) = model_and_effort(thread.config_options());
        for option in thread.config_options() {
            // Model, effort, model settings and Mode live inside the model picker.
            if model_option.is_some_and(|model| model.id == option.id) {
                continue;
            }
            if model_option.is_some()
                && (effort_option.is_some_and(|effort| effort.id == option.id)
                    || is_model_setting(option))
            {
                continue;
            }
            // Switches are in the picker alone, even for an agent without models.
            if matches!(option.kind, acp::SessionConfigKind::Boolean(_)) {
                continue;
            }
            if matches!(
                option.category,
                Some(acp::SessionConfigOptionCategory::Mode)
            ) {
                continue;
            }
            if is_hidden_option(self.agent_id.as_ref(), option) {
                continue;
            }
            let config_id = option.id.clone();
            let element_id = SharedString::from(format!("config-option-{}", option.id.0));
            let tooltip_title: SharedString = option.name.clone().into();
            let tooltip_description = option.description.clone().map(SharedString::from);
            let acp::SessionConfigKind::Select(select) = &option.kind else {
                continue;
            };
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
                                                acp::SessionConfigOptionValue::value_id(value),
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
                    .anchor(gpui::Anchor::BottomLeft)
                    .into_any_element(),
            );
        }
        controls
    }

    pub(super) fn render_plan_pill(&self, label: SharedString, cx: &Context<Self>) -> AnyElement {
        let (bg, hover_bg, border, text) = plan_pill_colors(cx);
        h_flex()
            .id("composer-mode-plan")
            .debug_selector(|| "composer-mode-plan".into())
            .flex_none()
            .h(px(28.))
            .px(px(9.))
            .gap(px(5.))
            .rounded(px(8.))
            .bg(bg)
            .border_1()
            .border_color(border)
            .cursor_pointer()
            .hover(move |style| style.bg(hover_bg))
            // Without a key: Shift-Tab goes on to the agent's next mode, not back as a click.
            .tooltip(Tooltip::text("Exit Plan Mode"))
            .child(
                Icon::new(IconName::ListTodo)
                    .size(IconSize::XSmall)
                    .color(Color::Custom(text)),
            )
            .child(
                Label::new(label)
                    .size(LabelSize::Small)
                    .weight(FontWeight::MEDIUM)
                    .color(Color::Custom(text)),
            )
            .child(
                Icon::new(IconName::Close)
                    .size(IconSize::XSmall)
                    .color(Color::Custom(text.opacity(0.7))),
            )
            .on_click(cx.listener(|this, _, _, cx| this.exit_plan_mode(cx)))
            .into_any_element()
    }
}

fn plan_pill_colors(cx: &App) -> (Hsla, Hsla, Hsla, Hsla) {
    match cx.theme().appearance {
        Appearance::Dark => {
            let base = parse_hex("#8b7cf6");
            (
                base.opacity(0.16),
                base.opacity(0.24),
                base.opacity(0.38),
                parse_hex("#b9aeff"),
            )
        }
        Appearance::Light => {
            let base = parse_hex("#7c5ce0");
            (
                base.opacity(0.12),
                base.opacity(0.19),
                base.opacity(0.35),
                parse_hex("#6542c8"),
            )
        }
    }
}

pub(crate) fn is_plan_mode(id: &str, name: &str) -> bool {
    id.to_ascii_lowercase().contains("plan") || name.to_ascii_lowercase().contains("plan")
}

fn pick_non_plan_mode(
    choices: &[(String, String)],
    last_non_plan: Option<&str>,
    default_mode: Option<&str>,
) -> Option<String> {
    let offered = |candidate: &str| {
        choices
            .iter()
            .find(|(id, name)| id == candidate && !is_plan_mode(id, name))
            .map(|(id, _)| id.clone())
    };
    if let Some(id) = last_non_plan.and_then(offered) {
        return Some(id);
    }
    if let Some(id) = default_mode.and_then(offered) {
        return Some(id);
    }
    // Nobody chose these, so none that stops asking.
    let asking = || {
        choices
            .iter()
            .filter(|(id, name)| !is_plan_mode(id, name) && !approves_everything(id))
            .map(|(id, _)| id)
    };
    ["default", "code", "auto"]
        .iter()
        .find_map(|preferred| asking().find(|id| id.to_ascii_lowercase().contains(preferred)))
        .or_else(|| asking().next())
        .cloned()
}

/// Whether the mode runs everything without asking, by how agents name theirs: agentZ's and
/// others' YOLO, Claude Agent's `bypassPermissions`, Codex's full access.
fn approves_everything(id: &str) -> bool {
    let id = id.to_ascii_lowercase();
    ["yolo", "bypass", "full-access"]
        .iter()
        .any(|name| id.contains(name))
}

/// The who-answers chip's model label: a bolt while Fast mode is on (the user's pick over
/// its name), the model, then "· High" and any other of the model's settings that are on,
/// which show nowhere else once they're in its menu. A Devin pairing splits to its lead
/// with "+ sidekick" as a muted rest (`fusion` styles it, 6 B).
pub(super) struct ModelChipLabel {
    pub(super) model_name: SharedString,
    pub(super) fast: bool,
    pub(super) rest: Option<SharedString>,
    /// The model is a Devin fusion pairing: the chip mutes `rest` but not `model_name`.
    pub(super) fusion: bool,
}

pub(super) fn model_chip_label(
    model: &acp::SessionConfigOption,
    effort: Option<&acp::SessionConfigOption>,
    options: &[acp::SessionConfigOption],
    grammar: agentz_protocol::models::ModelGrammar,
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
    let rest = (!rest.is_empty()).then(|| format!("· {}", rest.join(" · ")).into());
    let mut label = ModelChipLabel {
        model_name: current_choice_name(model).unwrap_or_default(),
        fast: switched_on.iter().any(|option| is_fast_mode(option)),
        rest,
        fusion: false,
    };
    if grammar == agentz_protocol::models::ModelGrammar::Devin
        && let acp::SessionConfigKind::Select(select) = &model.kind
    {
        match agentz_protocol::models::devin::parse(&select.current_value.0) {
            agentz_protocol::models::devin::DevinModel::Fusion { .. } => {
                if let Some((lead, sidekick)) =
                    agentz_protocol::models::devin::pairing_names(&label.model_name)
                {
                    label.model_name = lead.into();
                    label.rest = Some(
                        format!(
                            "+ {sidekick}{}",
                            label
                                .rest
                                .as_ref()
                                .map(|rest| format!(" {rest}"))
                                .unwrap_or_default()
                        )
                        .into(),
                    );
                    label.fusion = true;
                }
            }
            agentz_protocol::models::devin::DevinModel::Plain { .. } => {
                label.model_name = agentz_protocol::models::devin::display_name(
                    &select.current_value.0,
                    &label.model_name,
                )
                .into();
            }
        }
    }
    label
}

fn setting_control(id: SharedString, current_name: SharedString, cx: &App) -> ButtonLike {
    ButtonLike::new(id)
        .style(ButtonStyle::Subtle)
        .size(ButtonSize::None)
        .height(px(28.).into())
        .child(
            h_flex()
                .h_full()
                .px_2()
                .gap_1()
                .rounded(px(7.))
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
