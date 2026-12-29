//! The Thread settings sheet (`design/mobile-view`, topic 9, mock `pickers-A`): the desktop
//! model picker's cascade as a bottom sheet — who answers (agent and account, with what's
//! left of their window), the model, its thinking level, a pairing's sidekick, the mode, and
//! the session's other settings. It re-reads targets and data on every render, so a pick shows
//! at once.

use agent_client_protocol::v1::schema as acp;
use gpui::{AnyElement, App, Context, Div, SharedString, Stateful, px};
use ui::prelude::*;
use util::ResultExt as _;

use crate::agent_icons::agent_logo_or;
use crate::controls::{AgentIcon, account_fill_color};
use crate::model_picker::devin::SidekickSetting;
use crate::model_picker::{ModeSetting, PickerTarget, Setting, SettingKind, TabPicks, TargetData};
use crate::settings_page::account_entry;
use crate::usage_limits::model_limits::usage_tone;

use super::super::AgentView;
use super::super::agent_picker::PickerFor;
use super::{sheet_row, sheet_section_header};

impl AgentView {
    pub(super) fn render_thread_settings_sheet(
        &self,
        picker: PickerFor,
        cx: &mut Context<Self>,
    ) -> Div {
        let group_label_color = cx.theme().colors().text_placeholder;
        let targets = self.model_picker_targets(picker, cx);
        let current = targets
            .iter()
            .position(|target| target.is_current)
            .unwrap_or(0);
        let data = targets
            .get(current)
            .map(|target| TargetData::read(target, &self.thread, &self.client, cx));
        let mut sections: Vec<AnyElement> = Vec::new();

        // AGENT: every target, its account and what's left under its name.
        sections.push(sheet_section_header("Agent", true, cx).into_any_element());
        for (index, target) in targets.iter().enumerate() {
            sections.push(self.render_sheet_agent_row(picker, target, index, cx));
        }

        if let Some(data) = &data {
            let Some(target) = targets.get(current).cloned() else {
                return v_flex().children(sections);
            };

            // MODEL: the current target's, grouped as the picker lists them.
            let models: Vec<_> = data
                .models
                .iter()
                .filter(|model| !model.is_hidden)
                .collect();
            if !models.is_empty() {
                sections.push(sheet_section_header("Model", false, cx).into_any_element());
                let mut group: Option<SharedString> = None;
                for (index, model) in models.iter().enumerate() {
                    if model.group != group
                        && let Some(name) = &model.group
                    {
                        sections.push(
                            div()
                                .px(px(16.))
                                .pt(px(8.))
                                .pb(px(2.))
                                .text_size(rems_from_px(11_f32))
                                .text_color(group_label_color)
                                .child(name.clone())
                                .into_any_element(),
                        );
                        group = model.group.clone();
                    }
                    sections
                        .push(self.render_sheet_model_row(picker, &target, model, data, index, cx));
                }
            }

            // THINKING: one button per level.
            if let Some(effort) = &data.effort
                && let SettingKind::Levels { levels, current } = &effort.kind
            {
                sections.push(sheet_section_header("Thinking", false, cx).into_any_element());
                sections.push(self.render_sheet_levels(
                    &target,
                    &effort.id,
                    levels,
                    current,
                    "phone-sheet-effort",
                    cx,
                ));
            }

            // SIDEKICK: the other half of a pairing, as the picker's flyout lists them.
            if let Some(sidekick) = &data.sidekick {
                sections.push(sheet_section_header("Sidekick", false, cx).into_any_element());
                sections.push(self.render_sheet_sidekicks(picker, &target, data, sidekick, cx));
            }

            // MODE: rows like the models', with their descriptions.
            if let Some(mode) = &data.mode {
                sections.push(sheet_section_header("Mode", false, cx).into_any_element());
                sections.push(self.render_sheet_modes(&target, mode, cx));
            }

            // The rest of the session's settings: switches inline, selects as level rows.
            for (index, setting) in data.extra_settings.iter().enumerate() {
                sections.push(self.render_sheet_extra(&target, setting, index, cx));
            }
            // The select options the desktop footer draws as popovers (not model, effort,
            // mode or model settings) are sections here too.
            sections.extend(self.render_sheet_config_selects(&target, data, cx));
        }

        v_flex().children(sections)
    }

    /// One target in AGENT: the icon as the picker's rail draws it, the name, and under it
    /// the account and what's left of its window. The current one is checked.
    fn render_sheet_agent_row(
        &self,
        picker: PickerFor,
        target: &PickerTarget,
        index: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors();
        let icon = agent_logo_or(&target.agent_id, IconName::Sparkle, Color::Muted, cx);
        let icon = if target.multi_account {
            let color = target.color.as_deref().and_then(account_fill_color);
            AgentIcon::new(icon, color)
                .size(IconSize::Custom(gpui::rems(1.5)))
                .into_any_element()
        } else {
            icon.size(IconSize::Custom(gpui::rems(1.5)))
                .into_any_element()
        };
        // The account's name: the target's own when the agent has several, else its entry's.
        let accounts = self.client.read(cx).accounts(&target.agent_id);
        let entry = account_entry(&accounts, target.account);
        let account_name = target
            .account_name
            .clone()
            .or_else(|| entry.is_named.then(|| entry.name.clone()));
        // The small meter's number, in its tone.
        let left = self
            .account_window(&target.agent_id, target.account, cx)
            .map(|window| {
                let words = match window.left_percent() {
                    0 => "Used up".to_string(),
                    left => format!("{left}% left"),
                };
                let color = usage_tone(&window, crate::clock::now()).hsla(cx);
                div().flex_none().text_color(color).child(words)
            });
        let has_both = account_name.is_some() && left.is_some();
        let subtitle = (account_name.is_some() || left.is_some()).then(|| {
            h_flex()
                .min_w_0()
                .text_size(px(11.))
                .text_color(colors.text_muted)
                .children(account_name.map(|name| div().min_w_0().truncate().child(name)))
                .when(has_both, |subtitle| {
                    subtitle.child(div().flex_none().mx_1().child("·"))
                })
                .children(left)
        });
        let selected = target.is_current;
        let agent_name = target.agent_name.clone();
        let target = target.clone();
        sheet_row(("phone-sheet-agent", index), cx)
            .min_h(px(52.))
            .debug_selector(move || format!("phone-sheet-agent-{index}"))
            .when(selected, |row| row.bg(colors.element_selected))
            .on_click(cx.listener(move |this, _: &gpui::ClickEvent, _, cx| {
                // An agent or account switch keeps its own model; the sheet stays open.
                this.pick_model_target(picker, target.clone(), Vec::new(), cx);
            }))
            .child(div().flex_none().child(icon))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .text_size(rems_from_px(15_f32))
                            .child(agent_name),
                    )
                    .children(subtitle),
            )
            .when(selected, |row| {
                row.child(
                    Icon::new(IconName::Check)
                        .size(IconSize::Small)
                        .color(Color::Accent),
                )
            })
            .into_any_element()
    }

    /// One model in MODEL, the current checked.
    fn render_sheet_model_row(
        &self,
        picker: PickerFor,
        target: &PickerTarget,
        model: &crate::model_picker::PickerModel,
        data: &TargetData,
        index: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors();
        let selected = data.current_model.as_ref() == Some(&model.value);
        let value = model.value.clone();
        let model_option = data.model_option.clone();
        let target = target.clone();
        sheet_row(("phone-sheet-model", index), cx)
            .min_h(px(46.))
            .debug_selector(move || format!("phone-sheet-model-{index}"))
            .when(selected, |row| row.bg(colors.element_selected))
            .on_click(cx.listener(move |this, _: &gpui::ClickEvent, _, cx| {
                let Some(model_option) = &model_option else {
                    return;
                };
                // Exactly as `ModelPicker::choose_model` builds the choice.
                let choices = vec![(model_option.0.to_string(), (&*value.0).into())];
                let choices = TabPicks::default().go_with(&target, choices, &this.client, cx);
                this.pick_model_target(picker, target.clone(), choices, cx);
            }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(rems_from_px(15_f32))
                    .child(model.full_name()),
            )
            .when(selected, |row| {
                row.child(
                    Icon::new(IconName::Check)
                        .size(IconSize::Small)
                        .color(Color::Accent),
                )
            })
            .into_any_element()
    }

    fn set_sheet_setting(
        &mut self,
        target: &PickerTarget,
        id: acp::SessionConfigId,
        value: acp::SessionConfigOptionValue,
        cx: &mut Context<Self>,
    ) {
        let mut picks = TabPicks::default();
        crate::model_picker::set_target_setting(
            &self.thread,
            &self.client,
            target,
            &mut picks,
            id,
            value,
            cx,
        );
        self.start_with_picks(target, picks, cx);
    }

    /// The sheet's agent without a session yet starts with what was picked, as one picked with
    /// its model does.
    fn start_with_picks(&mut self, target: &PickerTarget, picks: TabPicks, cx: &mut Context<Self>) {
        if target.has_session {
            return;
        }
        let choices = picks.over(target).pending_choices;
        self.pick_model_target(self.picker_kind(cx), target.clone(), choices, cx);
    }

    /// One row of level buttons (THINKING, or another select setting), the current accented.
    fn render_sheet_levels(
        &self,
        target: &PickerTarget,
        config_id: &acp::SessionConfigId,
        levels: &[crate::model_picker::SettingLevel],
        current: &acp::SessionConfigValueId,
        selector: &'static str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut row = level_buttons();
        for (index, (value, name, _)) in levels.iter().enumerate() {
            let is_current = value == current;
            let value = value.clone();
            let config_id = config_id.clone();
            let target = target.clone();
            row = row.child(
                level_button(selector, index, name.clone(), is_current, cx).on_click(cx.listener(
                    move |this, _: &gpui::ClickEvent, _, cx| {
                        let value = acp::SessionConfigOptionValue::value_id(value.clone());
                        this.set_sheet_setting(&target, config_id.clone(), value, cx);
                    },
                )),
            );
        }
        row.into_any_element()
    }

    /// SIDEKICK's rows, the current checked: every one the agent offers, dimmed and inert where
    /// the current lead doesn't pair with it.
    fn render_sheet_sidekicks(
        &self,
        picker: PickerFor,
        target: &PickerTarget,
        data: &TargetData,
        sidekick: &SidekickSetting,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors().clone();
        let mut column = v_flex();
        for (index, (name, value)) in sidekick.choices.iter().enumerate() {
            let selected = *name == sidekick.current_name;
            let is_offered = value.is_some();
            // Exactly as `ModelPicker::choose_sidekick` builds the choice: the pair's model with
            // the effort it runs on, which the pair's own name would otherwise set.
            let pick =
                value
                    .as_ref()
                    .zip(data.model_option.as_ref())
                    .map(|(value, model_option)| {
                        let mut choices = vec![(model_option.0.to_string(), (&*value.0).into())];
                        if let Some(effort) = &data.effort
                            && let SettingKind::Levels { current, .. } = &effort.kind
                        {
                            choices.push((effort.id.0.to_string(), (&*current.0).into()));
                        }
                        choices
                    });
            let target = target.clone();
            column = column.child(
                sheet_row(("phone-sheet-sidekick", index), cx)
                    .min_h(px(46.))
                    .debug_selector(move || format!("phone-sheet-sidekick-{index}"))
                    .when(selected, |row| row.bg(colors.element_selected))
                    .when(!is_offered, |row| {
                        row.cursor_default().text_color(colors.text_muted)
                    })
                    .on_click(cx.listener(move |this, _: &gpui::ClickEvent, _, cx| {
                        if let Some(choices) = &pick {
                            let choices = TabPicks::default().go_with(
                                &target,
                                choices.clone(),
                                &this.client,
                                cx,
                            );
                            this.pick_model_target(picker, target.clone(), choices, cx);
                        }
                    }))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(15.))
                            .child(name.clone()),
                    )
                    .when(selected, |row| {
                        row.child(
                            Icon::new(IconName::Check)
                                .size(IconSize::Small)
                                .color(Color::Accent),
                        )
                    }),
            );
        }
        column.into_any_element()
    }

    /// MODE's rows, the current checked.
    fn render_sheet_modes(
        &self,
        target: &PickerTarget,
        mode: &ModeSetting,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors();
        let mut column = v_flex();
        for (index, choice) in mode.choices.iter().enumerate() {
            let selected = choice.value == mode.current;
            let value = choice.value.clone();
            let target = target.clone();
            column = column.child(
                sheet_row(("phone-sheet-mode", index), cx)
                    .min_h(px(46.))
                    .debug_selector(move || format!("phone-sheet-mode-{index}"))
                    .when(selected, |row| row.bg(colors.element_selected))
                    .on_click(cx.listener(move |this, _: &gpui::ClickEvent, _, cx| {
                        let mut picks = TabPicks::default();
                        crate::model_picker::set_target_mode(
                            &this.thread,
                            &this.client,
                            &target,
                            &mut picks,
                            value.clone(),
                            cx,
                        );
                        this.start_with_picks(&target, picks, cx);
                    }))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .py(px(4.))
                            .child(
                                div()
                                    .truncate()
                                    .text_size(rems_from_px(15_f32))
                                    .child(choice.name.clone()),
                            )
                            .children(choice.description.clone().map(|description| {
                                div()
                                    .truncate()
                                    .text_size(rems_from_px(11_f32))
                                    .text_color(colors.text_muted)
                                    .child(description)
                            })),
                    )
                    .when(selected, |row| {
                        row.child(
                            Icon::new(IconName::Check)
                                .size(IconSize::Small)
                                .color(Color::Accent),
                        )
                    }),
            );
        }
        column.into_any_element()
    }

    /// One of the picker's right-column settings beyond effort and mode: a switch inline, a
    /// select, and Speed's Standard and Fast, as its own section of level buttons.
    fn render_sheet_extra(
        &self,
        target: &PickerTarget,
        setting: &Setting,
        index: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match &setting.kind {
            // "Speed" beside a switch wouldn't say what on means.
            &SettingKind::Switch { is_on } if setting.is_fast => {
                let mut row = level_buttons();
                for (index, (name, is_fast)) in [("Standard", false), ("Fast", true)]
                    .into_iter()
                    .enumerate()
                {
                    let config_id = setting.id.clone();
                    let target = target.clone();
                    row = row.child(
                        level_button(
                            "phone-sheet-speed",
                            index,
                            name.into(),
                            is_on == is_fast,
                            cx,
                        )
                        .on_click(cx.listener(
                            move |this, _: &gpui::ClickEvent, _, cx| {
                                let value = acp::SessionConfigOptionValue::boolean(is_fast);
                                this.set_sheet_setting(&target, config_id.clone(), value, cx);
                            },
                        )),
                    );
                }
                v_flex()
                    .child(sheet_section_header(setting.name.clone(), false, cx))
                    .child(row)
                    .into_any_element()
            }
            SettingKind::Switch { is_on } => {
                let config_id = setting.id.clone();
                let target = target.clone();
                let view = cx.weak_entity();
                sheet_row(("phone-sheet-setting", index), cx)
                    .min_h(px(46.))
                    .debug_selector(move || format!("phone-sheet-setting-{index}"))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(rems_from_px(15_f32))
                            .child(setting.name.clone()),
                    )
                    .child(
                        ui::Switch::new(("phone-sheet-switch", index), (*is_on).into()).on_click({
                            move |state, _, cx| {
                                let value = acp::SessionConfigOptionValue::boolean(
                                    *state == ui::ToggleState::Selected,
                                );
                                view.update(cx, |view, cx| {
                                    view.set_sheet_setting(&target, config_id.clone(), value, cx)
                                })
                                .log_err();
                            }
                        }),
                    )
                    .into_any_element()
            }
            SettingKind::Levels { levels, current } => {
                let mut section =
                    v_flex().child(sheet_section_header(setting.name.clone(), false, cx));
                section = section.child(self.render_sheet_levels(
                    target,
                    &setting.id,
                    levels,
                    current,
                    "phone-sheet-levels",
                    cx,
                ));
                section.into_any_element()
            }
        }
    }

    /// The select options the desktop draws as composer's popovers (`render_session_settings`):
    /// not model, effort, mode or model settings, not hidden. Each a levels section set on
    /// the session.
    fn render_sheet_config_selects(
        &self,
        target: &PickerTarget,
        data: &TargetData,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        use crate::model_picker::{
            is_hidden_option, is_model_setting, model_and_effort, setting_levels,
        };
        let mut sections = Vec::new();
        let thread = self.thread.read(cx);
        let options: Vec<acp::SessionConfigOption> = if target.has_session {
            thread.config_options().to_vec()
        } else {
            return sections;
        };
        let (model_option, effort_option) = model_and_effort(&options);
        for option in &options {
            if model_option.is_some_and(|model| model.id == option.id) {
                continue;
            }
            if model_option.is_some()
                && (effort_option.is_some_and(|effort| effort.id == option.id)
                    || is_model_setting(option))
            {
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
            let acp::SessionConfigKind::Select(select) = &option.kind else {
                continue;
            };
            // Switches and the picker's own settings are already rows of the sheet.
            let already_shown = data
                .effort
                .as_ref()
                .is_some_and(|effort| effort.id == option.id)
                || data
                    .extra_settings
                    .iter()
                    .any(|setting| setting.id == option.id)
                || matches!(&data.mode, Some(mode) if matches!(&mode.current, crate::model_picker::ModeChoiceValue::ConfigValue { config_id, .. } if *config_id == option.id));
            if already_shown {
                continue;
            }
            let levels = setting_levels(&select.options);
            sections.push(
                v_flex()
                    .child(sheet_section_header(
                        SharedString::from(option.name.clone()),
                        false,
                        cx,
                    ))
                    .child(self.render_sheet_levels(
                        target,
                        &option.id,
                        &levels,
                        &select.current_value,
                        "phone-sheet-config",
                        cx,
                    ))
                    .into_any_element(),
            );
        }
        sections
    }
}

/// The row a setting's levels are in.
fn level_buttons() -> Div {
    h_flex().flex_wrap().gap(px(8.)).px(px(16.)).py(px(4.))
}

/// One level of a setting, the current accented.
fn level_button(
    selector: &'static str,
    index: usize,
    name: SharedString,
    is_current: bool,
    cx: &App,
) -> Stateful<Div> {
    let colors = cx.theme().colors();
    let (fill, text, border) = if is_current {
        (colors.element_selected, colors.text, colors.border_focused)
    } else {
        (colors.element_hover, colors.text_muted, colors.border)
    };
    div()
        .id((selector, index))
        .debug_selector(move || format!("{selector}-{index}"))
        .flex_1()
        .min_w(px(64.))
        .h(px(40.))
        .rounded(px(10.))
        .border_1()
        .border_color(border)
        .bg(fill)
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .text_size(rems_from_px(14_f32))
        .text_color(text)
        .child(name)
}
