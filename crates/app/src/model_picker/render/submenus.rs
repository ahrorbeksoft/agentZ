//! The third cascade menu: a select setting's choices (Effort, or another select setting)
//! opening beside its row in the pinned footer of the models menu.

use gpui::{AnyElement, Bounds, canvas};
use ui::{ListItem, ListItemSpacing, prelude::*};

use super::super::data::SettingChoice;
use super::super::{ModelPicker, RowKey};
use super::{
    MENU_PADDING, MenuWidth, ROW_HEIGHT, SEARCH_HEIGHT, check, first_target_top, menu_heading,
    models_list_height, scroll_shift, third_menu_left, width,
};

impl ModelPicker {
    pub(super) fn render_setting_menu(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Option<(AnyElement, Rems, Rems, Option<Bounds<Pixels>>)> {
        let open = self.setting.clone()?;
        let setting = self.open_setting(cx)?;
        let choices: Vec<SettingChoice> = self.open_setting_choices(cx)?;
        let title = setting.name;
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
                    .toggle_state(
                        open.selected == Some(index)
                            || (open.selected.is_none() && choice.is_current),
                    )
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
                        this.choose_setting_choice(target, id.clone(), value.clone(), cx);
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
        let models = self.filtered_models_for_target(open.target, cx);
        let settings = self.target_settings(open.target, cx);
        let setting_index = settings
            .iter()
            .position(|setting| setting.id == open.id)
            .unwrap_or_default();
        let target_top = first_target_top(self.favorite_entries(cx).len(), open.target)
            - rems(MENU_PADDING)
            + scroll_shift(&self.first_scroll);
        let top = target_top
            + rems(SEARCH_HEIGHT + models_list_height(&models) + ROW_HEIGHT * setting_index as f32);
        Some((
            menu,
            third_menu_left(),
            top,
            self.row_bounds(RowKey::Setting(setting_index)),
        ))
    }
}
