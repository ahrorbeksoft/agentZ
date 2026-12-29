//! Right docked column and side flyout of the 3-column model picker (`design/model-picker-5`,
//! sized by `design/model-picker-6`):
//! - Aligned 36 px header: `"Thinking"` (or `"Effort"`) + active model name.
//! - Vertical 28 px Effort radio list, or quiet `"No effort levels"` when the model has none
//!   (topic 3 A).
//! - Hairline + single canonical Mode (topic 2 A, fixing t3code's duplicate access bug) and
//!   Speed: each a 22 px muted heading over a 28 px row of its value and › alone, so a long
//!   value never squeezes the name out (`design/model-picker-7`, topic 1 D); and inline
//!   `Ultracode` / boolean switch rows on one 28 px line (round 6, topic 3 B).
//! - Side flyout menu floating beside the clicked Mode / Speed / Select option row: 216 px,
//!   10 px descriptions on 1.35 lines (round 7, topic 2 A).

use agent_client_protocol::v1::schema as acp;
use gpui::{Anchor, AnyElement, FontWeight, Window, anchored, deferred, point};
use ui::{ScrollAxes, Scrollbars, Tooltip, WithScrollbar as _, control_accent, prelude::*};

use super::super::data::{ModeChoice, ModeSetting, PickerTarget, Setting, SettingKind};
use super::super::{FlyoutKey, ModelPicker};
use super::{
    CARD_RADIUS, CARD_WIDTH, HEADER_HEIGHT, HEADER_PADDING, LIST_GAP, LIST_PADDING,
    RIGHT_COL_WIDTH, ROW_HEIGHT, ROW_PADDING, ROW_RADIUS, accent_check, menu_heading,
    record_bounds, secondary_size, sized,
};

const FLYOUT_WIDTH: f32 = 216.;
/// The flyout's names and descriptions, tighter than GPUI's default 1.618.
const FLYOUT_LINE_HEIGHT: f32 = 1.35;
/// How far the flyout sits right of its row, and above its top.
const FLYOUT_GAP: f32 = 14.;
const FLYOUT_RISE: f32 = 6.;

impl ModelPicker {
    /// Fixed 176 px right column, always bound to `options_target` so Favorites and Search
    /// keep the active model's Effort & Mode editable without resizing the card.
    pub(super) fn render_right_column(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let border = cx.theme().colors().border;
        let surface_bg = cx.theme().colors().surface_background.opacity(0.45);
        let target = self.options_target(cx);
        let data = target.map(|target| self.target_data(target));
        let has_effort = data.is_some_and(|data| {
            data.effort
                .as_ref()
                .is_some_and(|effort| match &effort.kind {
                    SettingKind::Levels { levels, .. } => !levels.is_empty(),
                    SettingKind::Switch { .. } => false,
                })
        });
        let heading = if has_effort { "Thinking" } else { "Effort" };
        // Another agent's settings are what its new threads start with, not the composer's: the
        // header says so where it names the composer's model, until one of its models is picked.
        let other_agent = target
            .and_then(|target| self.targets.get(target))
            .filter(|target| !target.is_current)
            .map(PickerTarget::label);
        let model_name = other_agent
            .is_none()
            .then(|| {
                data.and_then(|data| data.current_model_name.clone())
                    .or_else(|| target.and_then(|t| self.targets.get(t).map(|t| t.row_label())))
            })
            .flatten();

        let header = h_flex()
            .id("model-picker-options-header")
            .h(sized(HEADER_HEIGHT))
            .flex_none()
            .px(sized(HEADER_PADDING))
            .items_center()
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .justify_between()
                    .items_center()
                    .gap_2()
                    .border_b_1()
                    .border_color(border)
                    .child(
                        Label::new(heading)
                            .size(LabelSize::Small)
                            .color(Color::Muted),
                    )
                    .when_some(model_name, |row, name| {
                        row.child(
                            div()
                                .min_w_0()
                                .debug_selector(|| "model-picker-header-model".into())
                                .child(
                                    Label::new(name)
                                        .size(secondary_size())
                                        .color(Color::Muted)
                                        .truncate(),
                                ),
                        )
                    })
                    .when(other_agent.is_some(), |row| {
                        row.child(
                            div()
                                .flex_none()
                                .debug_selector(|| "model-picker-options-other".into())
                                .child(
                                    Label::new("For new threads")
                                        .size(secondary_size())
                                        .color(Color::Muted),
                                ),
                        )
                    }),
            )
            .when_some(other_agent, |header, agent| {
                header.tooltip(Tooltip::text(format!(
                    "What new {agent} threads start with. Pick a model to use it here."
                )))
            });

        let mut body_items: Vec<AnyElement> = Vec::new();
        if let Some(target) = target {
            let data = self.target_data(target);
            if let Some(effort_list) = self.render_effort_radios(target, data.effort.as_ref(), cx) {
                body_items.push(effort_list);
            } else {
                body_items.push(
                    h_flex()
                        .debug_selector(|| "picker-no-effort".into())
                        .h(sized(ROW_HEIGHT + 2.))
                        .px(sized(ROW_PADDING))
                        .items_center()
                        .child(
                            Label::new("No effort levels")
                                .size(LabelSize::Small)
                                .color(Color::Muted),
                        )
                        .into_any_element(),
                );
            }

            let has_below =
                data.sidekick.is_some() || data.mode.is_some() || !data.extra_settings.is_empty();
            if has_below {
                body_items.push(
                    div()
                        .h_px()
                        .mx(sized(4.))
                        .my(sized(5.))
                        .bg(border)
                        .into_any_element(),
                );
            }

            if let Some(sidekick) = data.sidekick.as_ref() {
                body_items.push(self.render_sidekick_row(target, sidekick, cx));
            }
            if let Some(mode) = data.mode.as_ref() {
                body_items.push(self.render_mode_row(target, mode, cx));
            }
            for setting in &data.extra_settings {
                body_items.push(self.render_extra_setting_row(target, setting, cx));
            }
        }

        v_flex()
            .debug_selector(|| "model-picker-right-col".into())
            .w(sized(RIGHT_COL_WIDTH))
            .h_full()
            .flex_none()
            .bg(surface_bg)
            .border_l_1()
            .border_color(border)
            .child(header)
            .child(
                // The scrollbar sits on this non-scrolling wrapper so it stays put.
                div()
                    .id("model-picker-options-scroll")
                    .flex_1()
                    .min_h_0()
                    .child(
                        v_flex()
                            .id("model-picker-options-body")
                            .debug_selector(|| "model-picker-options-body".into())
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(&self.options_scroll)
                            .p(sized(LIST_PADDING))
                            .gap(sized(LIST_GAP))
                            .children(body_items),
                    )
                    .custom_scrollbars(
                        Scrollbars::always_visible(ScrollAxes::Vertical)
                            .tracked_scroll_handle(&self.options_scroll),
                        window,
                        cx,
                    ),
            )
            .into_any_element()
    }

    fn render_effort_radios(
        &self,
        target: usize,
        effort: Option<&Setting>,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let effort = effort?;
        let SettingKind::Levels { levels, current } = &effort.kind else {
            return None;
        };
        if levels.is_empty() {
            return None;
        }
        let colors = cx.theme().colors();
        let setting_id = effort.id.clone();
        let track_selector = format!("picker-setting-{target}-{}", effort.id.0);

        let rows = levels.iter().enumerate().map(|(index, (value, name, _))| {
            let is_active = value == current;
            let row_id = SharedString::from(format!("picker-effort-{target}-{}", value.0));
            let value = value.clone();
            let id = setting_id.clone();
            let choice_selector = format!("picker-setting-choice-{index}");
            h_flex()
                .id(row_id)
                .debug_selector(move || choice_selector)
                .h(sized(ROW_HEIGHT))
                .px(sized(ROW_PADDING))
                .rounded(sized(ROW_RADIUS))
                .cursor_pointer()
                .justify_between()
                .items_center()
                .gap_2()
                .when(is_active, |row| row.bg(colors.element_selected))
                .when(!is_active, |row| {
                    row.hover(|style| style.bg(colors.element_hover))
                })
                .child(
                    div().min_w_0().child(
                        Label::new(name.clone())
                            .size(LabelSize::Small)
                            .weight(if is_active {
                                FontWeight::MEDIUM
                            } else {
                                FontWeight::NORMAL
                            })
                            .color(if is_active {
                                Color::Default
                            } else {
                                Color::Muted
                            })
                            .truncate(),
                    ),
                )
                .when(is_active, |row| row.child(accent_check()))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.open_flyout = None;
                    this.set_target_setting(
                        target,
                        id.clone(),
                        acp::SessionConfigOptionValue::value_id(value.clone()),
                        cx,
                    );
                }))
        });

        Some(
            v_flex()
                .debug_selector(move || track_selector)
                .gap(sized(LIST_GAP))
                .children(rows)
                .into_any_element(),
        )
    }

    /// The fusion lead's sidekick, opening its flyout of every offered sidekick (1 C).
    fn render_sidekick_row(
        &self,
        target: usize,
        sidekick: &super::super::devin::SidekickSetting,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let key = FlyoutKey::Sidekick(target);
        let is_open = self.open_flyout.as_ref() == Some(&key);
        let selector = format!("picker-sidekick-{target}");
        self.render_option_menu_row(
            SharedString::from(format!("picker-sidekick-row-{target}")),
            selector,
            "Sidekick".into(),
            sidekick.current_name.clone(),
            None,
            key,
            is_open,
            cx,
        )
    }

    fn render_mode_row(
        &self,
        target: usize,
        mode: &ModeSetting,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let key = FlyoutKey::Mode(target);
        let is_open = self.open_flyout.as_ref() == Some(&key);
        let selector = format!("picker-mode-{target}");
        self.render_option_menu_row(
            SharedString::from(format!("picker-mode-row-{target}")),
            selector,
            "Mode".into(),
            mode.current_name.clone(),
            None,
            key,
            is_open,
            cx,
        )
    }

    fn render_extra_setting_row(
        &self,
        target: usize,
        setting: &Setting,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = setting.id.clone();
        let selector = format!("picker-setting-{target}-{}", setting.id.0);
        let description = setting.description.clone();
        match &setting.kind {
            &SettingKind::Switch { is_on } if setting.is_fast => {
                let key = FlyoutKey::Setting(target, id.clone());
                let is_open = self.open_flyout.as_ref() == Some(&key);
                let value: SharedString = if is_on { "Fast" } else { "Standard" }.into();
                self.render_option_menu_row(
                    SharedString::from(format!("picker-setting-row-{target}-{}", id.0)),
                    selector,
                    setting.name.clone(),
                    value,
                    description,
                    key,
                    is_open,
                    cx,
                )
            }
            &SettingKind::Switch { is_on } => {
                self.render_inline_switch_row(target, setting, is_on, selector, cx)
            }
            SettingKind::Levels { levels, current } => {
                let current_name = levels
                    .iter()
                    .find(|(value, _, _)| value == current)
                    .map(|(_, name, _)| name.clone())
                    .unwrap_or_else(|| current.0.to_string().into());
                let key = FlyoutKey::Setting(target, id.clone());
                let is_open = self.open_flyout.as_ref() == Some(&key);
                self.render_option_menu_row(
                    SharedString::from(format!("picker-setting-row-{target}-{}", id.0)),
                    selector,
                    setting.name.clone(),
                    current_name,
                    description,
                    key,
                    is_open,
                    cx,
                )
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn render_option_menu_row(
        &self,
        element_id: SharedString,
        selector: String,
        label: SharedString,
        value: SharedString,
        description: Option<SharedString>,
        key: FlyoutKey,
        is_open: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors();
        let row_bounds = self.row_bounds.clone();
        let key_for_bounds = key.clone();

        let selector_for_heading = selector.clone();
        let row = h_flex()
            .id(element_id)
            .relative()
            .debug_selector(move || selector)
            .h(sized(ROW_HEIGHT))
            .px(sized(ROW_PADDING))
            .rounded(sized(ROW_RADIUS))
            .gap(sized(6.))
            .items_center()
            .cursor_pointer()
            .when(is_open, |row| row.bg(colors.element_selected))
            .when(!is_open, |row| {
                row.hover(|style| style.bg(colors.element_hover))
            })
            .when_some(description, |row, description| {
                row.tooltip(Tooltip::text(description))
            })
            .child(
                div().flex_1().min_w_0().child(
                    Label::new(value)
                        .size(LabelSize::Small)
                        .color(Color::Default)
                        .truncate(),
                ),
            )
            .child(
                Icon::new(IconName::ChevronRight)
                    .size(IconSize::XSmall)
                    .color(Color::Muted),
            )
            .child(record_bounds(move |bounds| {
                row_bounds
                    .borrow_mut()
                    .insert(key_for_bounds.clone(), bounds);
            }))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.toggle_flyout(key.clone(), cx);
            }));
        let heading_selector = format!("{selector_for_heading}-heading");
        v_flex()
            .child(menu_heading(label).debug_selector(move || heading_selector))
            .child(row)
            .into_any_element()
    }

    fn render_inline_switch_row(
        &self,
        target: usize,
        setting: &Setting,
        is_on: bool,
        selector: String,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors();
        let id = setting.id.clone();
        let description = setting.description.clone();
        // `ui::Switch`'s colors on a track that fits the row.
        let control = control_accent(cx);
        let (track, border, knob) = if is_on {
            (control.fill, control.fill, control.thumb)
        } else {
            (
                colors.element_disabled,
                control.edge,
                colors.text.opacity(0.5),
            )
        };

        h_flex()
            .id(SharedString::from(format!(
                "picker-switch-row-{target}-{}",
                id.0
            )))
            .debug_selector(move || selector)
            .h(sized(ROW_HEIGHT))
            .px(sized(ROW_PADDING))
            .rounded(sized(ROW_RADIUS))
            .gap(sized(6.))
            .items_center()
            .cursor_pointer()
            .hover(|style| style.bg(colors.element_hover))
            .when_some(description, |row, description| {
                row.tooltip(Tooltip::text(description))
            })
            .child(
                div().flex_1().min_w_0().child(
                    Label::new(setting.name.clone())
                        .size(LabelSize::Small)
                        .color(Color::Muted)
                        .truncate(),
                ),
            )
            .child(
                h_flex()
                    .flex_none()
                    .w(sized(28.))
                    .h(sized(16.))
                    .px(sized(1.))
                    .rounded_full()
                    .border_1()
                    .border_color(border)
                    .bg(track)
                    .when(is_on, |track| track.justify_end())
                    .when(!is_on, |track| track.justify_start())
                    .child(div().size(sized(12.)).rounded_full().bg(knob)),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.open_flyout = None;
                this.set_target_setting(
                    target,
                    id.clone(),
                    acp::SessionConfigOptionValue::boolean(!is_on),
                    cx,
                );
            }))
            .into_any_element()
    }

    /// Floating side flyout beside the clicked Mode / Speed / Select row.
    pub(super) fn render_flyout(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let key = self.open_flyout.as_ref()?.clone();
        let (title, rows) = match &key {
            FlyoutKey::Sidekick(target) => {
                let target = *target;
                let sidekick = self.target_data(target).sidekick.as_ref()?;
                let current = sidekick.current_name.clone();
                let rows = sidekick
                    .choices
                    .iter()
                    .enumerate()
                    .map(|(index, (name, value))| {
                        self.render_sidekick_flyout_choice(
                            target,
                            index,
                            name.clone(),
                            value.clone(),
                            *name == current,
                            cx,
                        )
                    })
                    .collect::<Vec<_>>();
                (SharedString::from("Sidekick"), rows)
            }
            FlyoutKey::Mode(target) => {
                let target = *target;
                let mode = self.target_data(target).mode.as_ref()?;
                let rows = mode
                    .choices
                    .iter()
                    .enumerate()
                    .map(|(index, choice)| {
                        self.render_mode_flyout_choice(
                            target,
                            index,
                            choice,
                            choice.value == mode.current,
                            cx,
                        )
                    })
                    .collect::<Vec<_>>();
                (SharedString::from("Agent Mode"), rows)
            }
            FlyoutKey::Setting(target, setting_id) => {
                let target = *target;
                let setting = self
                    .target_data(target)
                    .extra_settings
                    .iter()
                    .find(|setting| setting.id == *setting_id)?;
                let rows = match &setting.kind {
                    &SettingKind::Switch { is_on } if setting.is_fast => vec![
                        self.render_fast_flyout_choice(
                            target,
                            setting.id.clone(),
                            false,
                            !is_on,
                            "Standard",
                            "picker-fast-standard",
                            cx,
                        ),
                        self.render_fast_flyout_choice(
                            target,
                            setting.id.clone(),
                            true,
                            is_on,
                            "Fast",
                            "picker-fast-on",
                            cx,
                        ),
                    ],
                    SettingKind::Levels { levels, current } => levels
                        .iter()
                        .enumerate()
                        .map(|(index, (value, name, desc))| {
                            self.render_select_flyout_choice(
                                target,
                                setting.id.clone(),
                                index,
                                value.clone(),
                                name.clone(),
                                desc.clone(),
                                value == current,
                                cx,
                            )
                        })
                        .collect(),
                    _ => return None,
                };
                (setting.name.clone(), rows)
            }
        };

        let bounds_ref = self.flyout_bounds.clone();
        let flyout_card = v_flex()
            .id("model-picker-flyout")
            .relative()
            .debug_selector(|| "picker-flyout".into())
            .w(sized(FLYOUT_WIDTH))
            .elevation_3(cx)
            .rounded(sized(CARD_RADIUS))
            .p(sized(5.))
            .gap(sized(2.))
            .child(
                div().px(sized(8.)).pt(sized(4.)).pb(sized(3.)).child(
                    Label::new(title)
                        .size(secondary_size())
                        .weight(FontWeight::SEMIBOLD)
                        .color(Color::Muted),
                ),
            )
            .children(rows)
            .child(record_bounds(move |bounds| {
                *bounds_ref.borrow_mut() = Some(bounds);
            }));

        let attach = self.row_bounds.borrow().get(&key).copied();
        let viewport = window.viewport_size();
        let pixels = |size: f32| sized(size).to_pixels(window.rem_size());
        let (gap, rise, margin) = (pixels(FLYOUT_GAP), pixels(FLYOUT_RISE), pixels(8.));
        let positioned = if let Some(row) = attach {
            let fits_right = row.right() + gap + pixels(FLYOUT_WIDTH) <= viewport.width - margin;
            if fits_right {
                anchored()
                    .anchor(Anchor::TopLeft)
                    .snap_to_window_with_margin(margin)
                    .attach(row, Anchor::TopRight)
                    .offset(point(gap, -rise))
                    .child(flyout_card)
            } else {
                anchored()
                    .anchor(Anchor::TopRight)
                    .snap_to_window_with_margin(margin)
                    .attach(row, Anchor::TopLeft)
                    .offset(point(-gap, -rise))
                    .child(flyout_card)
            }
        } else {
            anchored()
                .anchor(Anchor::TopLeft)
                .snap_to_window_with_margin(margin)
                .position_mode(gpui::AnchoredPositionMode::Local)
                .position(point(pixels(CARD_WIDTH) + margin, pixels(160.)))
                .child(flyout_card)
        };

        Some(deferred(positioned).with_priority(2).into_any_element())
    }

    fn render_mode_flyout_choice(
        &self,
        target: usize,
        index: usize,
        choice: &ModeChoice,
        is_selected: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let value = choice.value.clone();
        let selector = format!("picker-mode-choice-{index}");
        self.render_flyout_choice_row(
            SharedString::from(format!("picker-mode-choice-{index}")),
            selector,
            choice.name.clone(),
            choice.description.clone(),
            is_selected,
            false,
            cx.listener(move |this, _, _, cx| {
                this.open_flyout = None;
                this.set_target_mode(target, value.clone(), cx);
            }),
            cx,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn render_fast_flyout_choice(
        &self,
        target: usize,
        id: acp::SessionConfigId,
        fast: bool,
        is_selected: bool,
        label: &'static str,
        selector: &'static str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.render_flyout_choice_row(
            SharedString::from(selector),
            selector.to_string(),
            label.into(),
            None,
            is_selected,
            false,
            cx.listener(move |this, _, _, cx| {
                this.open_flyout = None;
                this.set_target_setting(
                    target,
                    id.clone(),
                    acp::SessionConfigOptionValue::boolean(fast),
                    cx,
                );
            }),
            cx,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn render_select_flyout_choice(
        &self,
        target: usize,
        id: acp::SessionConfigId,
        index: usize,
        value: acp::SessionConfigValueId,
        name: SharedString,
        description: Option<SharedString>,
        is_selected: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let selector = format!("picker-flyout-choice-{index}");
        self.render_flyout_choice_row(
            SharedString::from(format!("picker-flyout-choice-{index}")),
            selector,
            name,
            description,
            is_selected,
            false,
            cx.listener(move |this, _, _, cx| {
                this.open_flyout = None;
                this.set_target_setting(
                    target,
                    id.clone(),
                    acp::SessionConfigOptionValue::value_id(value.clone()),
                    cx,
                );
            }),
            cx,
        )
    }

    /// A sidekick in the flyout: every one the agent offers, dimmed and inert where the
    /// current lead doesn't pair with it; an enabled one sends its real pairing value.
    fn render_sidekick_flyout_choice(
        &self,
        target: usize,
        index: usize,
        name: SharedString,
        value: Option<acp::SessionConfigValueId>,
        is_selected: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let disabled = value.is_none();
        let selector = format!("picker-sidekick-choice-{index}");
        self.render_flyout_choice_row(
            SharedString::from(format!("picker-sidekick-choice-{index}")),
            selector,
            name,
            None,
            is_selected,
            disabled,
            cx.listener(move |this, _, window, cx| {
                if let Some(value) = value.clone() {
                    this.choose_sidekick(target, value, window, cx);
                }
            }),
            cx,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn render_flyout_choice_row(
        &self,
        element_id: SharedString,
        selector: String,
        name: SharedString,
        description: Option<SharedString>,
        is_selected: bool,
        disabled: bool,
        on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
        cx: &App,
    ) -> AnyElement {
        let colors = cx.theme().colors();
        let on_click = (!disabled).then_some(on_click);
        h_flex()
            .id(element_id)
            .debug_selector(move || selector)
            .px(sized(8.))
            .py(sized(5.))
            .gap(sized(8.))
            .rounded(sized(ROW_RADIUS))
            .items_center()
            .when(!disabled, |row| row.cursor_pointer())
            .when(is_selected, |row| row.bg(colors.element_selected))
            .when(!is_selected && !disabled, |row| {
                row.hover(|style| style.bg(colors.element_hover))
            })
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(sized(1.))
                    .line_height(relative(FLYOUT_LINE_HEIGHT))
                    .child(
                        Label::new(name)
                            .size(LabelSize::Small)
                            .weight(if is_selected {
                                FontWeight::MEDIUM
                            } else {
                                FontWeight::NORMAL
                            })
                            .color(if disabled {
                                Color::Muted
                            } else {
                                Color::Default
                            })
                            .truncate(),
                    )
                    .when_some(description, |col, desc| {
                        col.child(
                            Label::new(desc)
                                .size(LabelSize::Custom(sized(10.)))
                                .color(Color::Muted),
                        )
                    }),
            )
            .when(is_selected, |row| row.child(accent_check()))
            .when_some(on_click, |row, on_click| row.on_click(on_click))
            .into_any_element()
    }
}
