//! Bottom controls of the unified model picker (`design/model-picker-3`):
//! - Effort segmented pill bar with quiet `"Effort   <Model>"` header (topic 3 A).
//! - Compact footer toolbar: `[Standard | Fast]` pill pair (no bolt), `[Ultracode]` / other
//!   model toggle pills, and `⚙ Manage…` on the right (topic 4 B).

use agent_client_protocol::v1::schema as acp;
use gpui::AnyElement;
use ui::{Tooltip, prelude::*};

use super::super::ModelPicker;
use super::super::data::{Setting, SettingKind};

impl ModelPicker {
    /// Quiet `"Effort   <Model>"` header above a full-width rounded segmented pill track
    /// (`design/model-picker-3`, topic 3 A). One click switches effort with immediate highlight.
    pub(super) fn render_effort_bar(
        &self,
        target: usize,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let effort = self.effort_for(target, cx)?;
        let SettingKind::Levels { levels, current } = effort.kind else {
            return None;
        };
        if levels.is_empty() {
            return None;
        }
        let colors = cx.theme().colors();
        let model_name = self.current_model_name(target, cx);
        let setting_id = effort.id.clone();
        let track_selector = format!("picker-setting-{target}-{}", effort.id.0);

        let segments = levels
            .into_iter()
            .enumerate()
            .map(|(index, (value, name))| {
                let is_active = value == current;
                let id = setting_id.clone();
                let choice_selector = format!("picker-setting-choice-{index}");
                div()
                    .id(("picker-effort-choice", index))
                    .debug_selector(move || choice_selector)
                    .flex_1()
                    .min_w_0()
                    .h(px(24.))
                    .px_1()
                    .rounded_md()
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(is_active, |seg| {
                        seg.bg(colors.element_selected)
                            .border_1()
                            .border_color(colors.border)
                    })
                    .when(!is_active, |seg| {
                        seg.border_1()
                            .border_color(gpui::transparent_black())
                            .hover(|style| style.bg(colors.element_hover))
                    })
                    .child(
                        Label::new(name)
                            .size(LabelSize::XSmall)
                            .color(if is_active {
                                Color::Default
                            } else {
                                Color::Muted
                            })
                            .truncate(),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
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
                .flex_none()
                .border_t_1()
                .border_color(colors.border)
                .px_2p5()
                .pt_1p5()
                .pb_2()
                .gap_1()
                .child(
                    h_flex()
                        .justify_between()
                        .items_center()
                        .px_0p5()
                        .child(
                            Label::new("Effort")
                                .size(LabelSize::XSmall)
                                .color(Color::Muted),
                        )
                        .when_some(model_name, |header, name| {
                            header.child(
                                Label::new(name)
                                    .size(LabelSize::XSmall)
                                    .color(Color::Placeholder)
                                    .truncate(),
                            )
                        }),
                )
                .child(
                    h_flex()
                        .debug_selector(move || track_selector)
                        .w_full()
                        .p(px(2.))
                        .gap(px(2.))
                        .rounded_lg()
                        .bg(colors.element_background)
                        .border_1()
                        .border_color(colors.border_variant)
                        .children(segments),
                )
                .into_any_element(),
        )
    }

    /// Bottom toolbar: `[Standard | Fast]` pill pair (no bolt), `[Ultracode]` / other toggle
    /// pills, and `⚙ Manage…` at the right (`design/model-picker-3`, topic 4 B).
    pub(super) fn render_footer_bar(&self, target: usize, cx: &mut Context<Self>) -> AnyElement {
        let settings = self.footer_settings(target, cx);
        let pills: Vec<AnyElement> = settings
            .into_iter()
            .map(|setting| self.render_footer_setting(target, setting, cx))
            .collect();
        let colors = cx.theme().colors();

        let manage = div()
            .id(("model-picker-manage", target))
            .debug_selector(move || format!("picker-manage-{target}"))
            .flex_none()
            .h(px(24.))
            .px_1p5()
            .rounded_md()
            .cursor_pointer()
            .flex()
            .items_center()
            .gap_1()
            .hover(|style| style.bg(colors.element_hover))
            .child(
                Icon::new(IconName::Settings)
                    .size(IconSize::XSmall)
                    .color(Color::Muted),
            )
            .child(
                Label::new("Manage…")
                    .size(LabelSize::XSmall)
                    .color(Color::Muted),
            )
            .tooltip(Tooltip::text("Manage Models…"))
            .on_click(
                cx.listener(move |this, _, window, cx| this.manage_models(target, window, cx)),
            );

        h_flex()
            .debug_selector(|| "picker-footer".into())
            .flex_none()
            .border_t_1()
            .border_color(colors.border)
            .px_2p5()
            .py_1p5()
            .gap_2()
            .justify_between()
            .items_center()
            .child(
                h_flex()
                    .min_w_0()
                    .flex_wrap()
                    .gap_1p5()
                    .items_center()
                    .children(pills),
            )
            .child(manage)
            .into_any_element()
    }

    fn render_footer_setting(
        &self,
        target: usize,
        setting: Setting,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors();
        let id = setting.id.clone();
        let selector = format!("picker-setting-{target}-{}", setting.id.0);
        let description = setting.description.clone();

        match setting.kind {
            SettingKind::Switch { is_on } if setting.is_fast => {
                // Two-segment `[Standard | Fast]` pill (no bolt icon; topic 4 B).
                let id_std = id.clone();
                let id_fast = id.clone();
                h_flex()
                    .id(SharedString::from(format!("picker-fast-pill-{}", id.0)))
                    .debug_selector(move || selector)
                    .flex_none()
                    .p(px(2.))
                    .gap(px(2.))
                    .rounded_md()
                    .bg(colors.element_background)
                    .border_1()
                    .border_color(colors.border_variant)
                    .when_some(description, |pill, description| {
                        pill.tooltip(Tooltip::text(description))
                    })
                    .child(
                        div()
                            .id(SharedString::from(format!("picker-fast-std-{}", id.0)))
                            .debug_selector(|| "picker-fast-standard".into())
                            .h(px(20.))
                            .px_1p5()
                            .rounded_sm()
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .when(!is_on, |seg| seg.bg(colors.element_selected))
                            .when(is_on, |seg| {
                                seg.hover(|style| style.bg(colors.element_hover))
                            })
                            .child(
                                Label::new("Standard")
                                    .size(LabelSize::XSmall)
                                    .color(if !is_on { Color::Default } else { Color::Muted }),
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if is_on {
                                    this.set_target_setting(
                                        target,
                                        id_std.clone(),
                                        acp::SessionConfigOptionValue::boolean(false),
                                        cx,
                                    );
                                }
                            })),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("picker-fast-on-{}", id.0)))
                            .debug_selector(|| "picker-fast-on".into())
                            .h(px(20.))
                            .px_1p5()
                            .rounded_sm()
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .when(is_on, |seg| seg.bg(colors.element_selected))
                            .when(!is_on, |seg| {
                                seg.hover(|style| style.bg(colors.element_hover))
                            })
                            .child(Label::new("Fast").size(LabelSize::XSmall).color(if is_on {
                                Color::Default
                            } else {
                                Color::Muted
                            }))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if !is_on {
                                    this.set_target_setting(
                                        target,
                                        id_fast.clone(),
                                        acp::SessionConfigOptionValue::boolean(true),
                                        cx,
                                    );
                                }
                            })),
                    )
                    .into_any_element()
            }
            SettingKind::Switch { is_on } => div()
                .id(SharedString::from(format!("picker-toggle-pill-{}", id.0)))
                .debug_selector(move || selector)
                .flex_none()
                .h(px(24.))
                .px_2()
                .rounded_md()
                .cursor_pointer()
                .flex()
                .items_center()
                .border_1()
                .when(is_on, |pill| {
                    pill.bg(colors.text_accent.opacity(0.14))
                        .border_color(colors.text_accent.opacity(0.45))
                })
                .when(!is_on, |pill| {
                    pill.bg(colors.element_background)
                        .border_color(colors.border_variant)
                        .hover(|style| style.bg(colors.element_hover))
                })
                .when_some(description, |pill, description| {
                    pill.tooltip(Tooltip::text(description))
                })
                .child(
                    Label::new(setting.name)
                        .size(LabelSize::XSmall)
                        .color(if is_on { Color::Accent } else { Color::Muted }),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.set_target_setting(
                        target,
                        id.clone(),
                        acp::SessionConfigOptionValue::boolean(!is_on),
                        cx,
                    );
                }))
                .into_any_element(),
            SettingKind::Levels { levels, current } => {
                let current_idx = levels
                    .iter()
                    .position(|(value, _)| value == &current)
                    .unwrap_or(0);
                let current_name = levels
                    .get(current_idx)
                    .map(|(_, name)| name.clone())
                    .unwrap_or_else(|| current.0.to_string().into());
                let next_value = levels
                    .get((current_idx + 1) % levels.len().max(1))
                    .map(|(value, _)| value.clone());
                div()
                    .id(SharedString::from(format!("picker-select-pill-{}", id.0)))
                    .debug_selector(move || selector)
                    .flex_none()
                    .h(px(24.))
                    .px_2()
                    .rounded_md()
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .gap_1()
                    .bg(colors.element_background)
                    .border_1()
                    .border_color(colors.border_variant)
                    .hover(|style| style.bg(colors.element_hover))
                    .when_some(description, |pill, description| {
                        pill.tooltip(Tooltip::text(description))
                    })
                    .child(
                        Label::new(format!("{}: {current_name}", setting.name))
                            .size(LabelSize::XSmall)
                            .color(Color::Muted),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(value) = next_value.clone() {
                            this.set_target_setting(
                                target,
                                id.clone(),
                                acp::SessionConfigOptionValue::value_id(value),
                                cx,
                            );
                        }
                    }))
                    .into_any_element()
            }
        }
    }
}
