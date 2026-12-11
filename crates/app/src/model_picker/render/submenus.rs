//! The third cascade menu: an effort's levels, or a Speed/select setting's choices.

use gpui::{AnyElement, Bounds, DismissEvent, canvas};
use ui::{ListItem, ListItemSpacing, prelude::*};

use super::super::data::{SettingChoice, SettingKind};
use super::super::{LevelsSource, ModelPicker, RowKey};
use super::{
    DIVIDER_HEIGHT, MENU_PADDING, MenuWidth, ROW_HEIGHT, check, first_favorite_top,
    first_menu_left, first_target_top, menu_heading, model_row_top, models_menu_rows_height,
    scroll_shift, third_menu_left, width,
};

impl ModelPicker {
    pub(super) fn render_levels_menu(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Option<(AnyElement, Rems, Rems, Option<Bounds<Pixels>>)> {
        let open = self.levels.clone()?;
        let (effort, values, current) = self.open_levels(cx)?;
        let SettingKind::Levels { levels, .. } = effort.kind else {
            return None;
        };
        let rows = levels
            .into_iter()
            .enumerate()
            .map(|(index, (value, name))| {
                let is_current = values.get(current) == Some(&value);
                let selector = format!("picker-level-{}", value.0);
                let model = open.model.clone();
                let effort_id = effort.id.clone();
                let target = open.target;
                let row = ListItem::new(("model-picker-level", index))
                    .inset(true)
                    .height(rems(ROW_HEIGHT))
                    .spacing(ListItemSpacing::Dense)
                    .toggle_state(
                        open.selected == Some(index) || (open.selected.is_none() && is_current),
                    )
                    .child(div().min_w_0().child(Label::new(name).truncate()))
                    .end_slot(
                        div()
                            .w(IconSize::Small.rems())
                            .when(is_current, |slot| slot.child(check())),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.choose_model_with_effort(
                            target,
                            model.clone(),
                            effort_id.clone(),
                            value.clone(),
                            window,
                            cx,
                        )
                    }));
                div()
                    .debug_selector(move || selector)
                    .child(row)
                    .into_any_element()
            })
            .collect::<Vec<_>>();
        let bounds = self.submenu_bounds.clone();
        let menu = v_flex()
            .debug_selector(|| "picker-levels".into())
            .relative()
            .w(width(MenuWidth::Levels))
            .p_1()
            .elevation_3(cx)
            .child(menu_heading("Effort"))
            .children(rows)
            .child(
                canvas(
                    move |area, _, _| bounds.borrow_mut().push(area),
                    |_, _, _, _| {},
                )
                .absolute()
                .left_0()
                .top_0()
                .size_full(),
            )
            .into_any_element();
        let (left, top, attach) = match &open.source {
            LevelsSource::Favorite(index) => (
                first_menu_left(),
                first_favorite_top(*index) - rems(MENU_PADDING) + scroll_shift(&self.first_scroll),
                self.row_bounds(RowKey::Favorite(*index)),
            ),
            LevelsSource::Model => {
                let models = self.models_for_target(open.target, cx);
                let index = models
                    .iter()
                    .position(|model| model.value == open.model)
                    .unwrap_or_default();
                let target_top = first_target_top(self.favorite_entries(cx).len(), open.target)
                    - rems(MENU_PADDING)
                    + scroll_shift(&self.first_scroll);
                (
                    third_menu_left(),
                    target_top + model_row_top(&models, index) - rems(MENU_PADDING)
                        + scroll_shift(&self.models_scroll),
                    self.row_bounds(RowKey::Model(index)),
                )
            }
        };
        Some((menu, left, top, attach))
    }

    pub(super) fn render_setting_menu(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Option<(AnyElement, Rems, Rems, Option<Bounds<Pixels>>)> {
        let open = self.setting.clone()?;
        let setting = self.open_setting(cx)?;
        let choices: Vec<SettingChoice> = self.open_setting_choices(cx)?;
        let title = if matches!(setting.kind, SettingKind::Speed { .. }) {
            "Speed".into()
        } else {
            setting.name
        };
        let rows = choices
            .into_iter()
            .enumerate()
            .map(|(index, choice)| {
                let selector = format!("picker-setting-choice-{index}");
                let target = open.target;
                let id = open.id.clone();
                let value = choice.value.clone();
                let row = ListItem::new(("model-picker-setting-choice", index))
                    .inset(true)
                    .height(rems(ROW_HEIGHT))
                    .spacing(ListItemSpacing::Dense)
                    .toggle_state(open.selected == Some(index))
                    .when(choice.is_fast, |row| {
                        row.start_slot(
                            Icon::new(IconName::BoltFilled)
                                .size(IconSize::Small)
                                .color(Color::Muted),
                        )
                    })
                    .child(
                        div()
                            .min_w_0()
                            .child(Label::new(choice.name.clone()).truncate()),
                    )
                    .end_slot(
                        div()
                            .w(IconSize::Small.rems())
                            .when(choice.is_current, |slot| slot.child(check())),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.set_target_setting(target, id.clone(), value.clone(), cx);
                        cx.emit(DismissEvent);
                    }));
                div()
                    .debug_selector(move || selector)
                    .child(row)
                    .into_any_element()
            })
            .collect::<Vec<_>>();
        let bounds = self.submenu_bounds.clone();
        let menu = v_flex()
            .debug_selector(|| "picker-setting-menu".into())
            .relative()
            .w(width(MenuWidth::Levels))
            .p_1()
            .elevation_3(cx)
            .child(menu_heading(title))
            .children(rows)
            .child(
                canvas(
                    move |area, _, _| bounds.borrow_mut().push(area),
                    |_, _, _, _| {},
                )
                .absolute()
                .left_0()
                .top_0()
                .size_full(),
            )
            .into_any_element();
        let models = self.models_for_target(open.target, cx);
        let settings = self.target_settings(open.target, cx);
        let setting_index = settings
            .iter()
            .position(|setting| setting.id == open.id)
            .unwrap_or_default();
        let target_top = first_target_top(self.favorite_entries(cx).len(), open.target)
            - rems(MENU_PADDING)
            + scroll_shift(&self.first_scroll);
        let top = target_top
            + rems(
                models_menu_rows_height(&models)
                    + DIVIDER_HEIGHT
                    + ROW_HEIGHT * setting_index as f32,
            )
            - rems(MENU_PADDING)
            + scroll_shift(&self.models_scroll);
        Some((
            menu,
            third_menu_left(),
            top,
            self.row_bounds(RowKey::Setting(setting_index)),
        ))
    }
}
