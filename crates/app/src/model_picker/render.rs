//! The cascading menus: the first menu's search, favorites and targets; a target's models and
//! settings beside it; and an effort or setting's choices beside those.

use gpui::{AnyElement, ScrollHandle, anchored, canvas};
use ui::{Chip, HighlightedLabel, ListItem, ListItemSpacing, Switch, Tooltip, prelude::*};

use crate::agent_icons::agent_logo_or;
use crate::agent_view::subthreads::{render_working_dot, working_tooltip};
use crate::app_settings::AppSettingsStore;
use crate::controls::{AgentIcon, account_color};

use super::data::{FavoriteEntry, SearchEntry, Setting, SettingKind};
use super::*;

mod submenus;
const FIRST_WIDTH: f32 = 15.625;
const MODELS_WIDTH: f32 = 13.125;
const LEVELS_WIDTH: f32 = 8.75;
const MENU_GAP: f32 = 0.25;
const MENU_PADDING: f32 = 0.25;
const SEARCH_HEIGHT: f32 = 2.125;
const ROW_HEIGHT: f32 = 1.625;
const LABEL_HEIGHT: f32 = 1.3125;
const DIVIDER_HEIGHT: f32 = 0.5625;

/// Positions a cascading menu relative to the first menu, snapping it back inside the
/// window when a lower target would otherwise put its rows below the screen.
fn cascade_menu(
    menu: AnyElement,
    left: Rems,
    top: Rems,
    attach: Option<Bounds<Pixels>>,
    rem_size: gpui::Pixels,
) -> AnyElement {
    let anchored = anchored()
        .anchor(gpui::Anchor::TopLeft)
        .snap_to_window_with_margin(gpui::px(8.));
    let anchored = if let Some(row) = attach {
        let gap = rems(MENU_PADDING + MENU_GAP).to_pixels(rem_size);
        let padding = rems(MENU_PADDING).to_pixels(rem_size);
        anchored
            .attach(row, gpui::Anchor::TopRight)
            .offset(gpui::point(gap, -padding))
    } else {
        anchored
            .position_mode(gpui::AnchoredPositionMode::Local)
            .position(gpui::point(
                left.to_pixels(rem_size),
                top.to_pixels(rem_size),
            ))
    };
    anchored.child(menu).into_any_element()
}

fn width(menu: MenuWidth) -> Rems {
    rems(match menu {
        MenuWidth::First => FIRST_WIDTH,
        MenuWidth::Models => MODELS_WIDTH,
        MenuWidth::Levels => LEVELS_WIDTH,
    })
}

/// A scroll offset as a shift for the menu positioned beside the rows: offsets are negative
/// once rows move up.
fn scroll_shift(handle: &ScrollHandle) -> Rems {
    rems_from_px(f32::from(handle.offset().y))
}

#[derive(Clone, Copy)]
enum MenuWidth {
    First,
    Models,
    Levels,
}

fn first_menu_left() -> Rems {
    width(MenuWidth::First) + rems(MENU_GAP)
}

fn third_menu_left() -> Rems {
    width(MenuWidth::First) + width(MenuWidth::Models) + rems(MENU_GAP * 2.)
}

fn first_favorite_top(index: usize) -> Rems {
    rems(SEARCH_HEIGHT + MENU_PADDING + LABEL_HEIGHT + ROW_HEIGHT * index as f32)
}

fn first_target_top(favorites: usize, target: usize) -> Rems {
    let favorites_height = if favorites == 0 {
        0.
    } else {
        LABEL_HEIGHT + ROW_HEIGHT * favorites as f32 + DIVIDER_HEIGHT
    };
    rems(SEARCH_HEIGHT + MENU_PADDING + favorites_height + ROW_HEIGHT * target as f32)
}

/// Where a model's row is in its menu, including the headings of the groups before it.
fn model_row_top(models: &[PickerModel], index: usize) -> Rems {
    let mut top = MENU_PADDING;
    let mut heading: Option<Option<SharedString>> = None;
    for model in models.iter().take(index) {
        if model.group.is_some() && heading.as_ref() != Some(&model.group) {
            top += LABEL_HEIGHT;
            heading = Some(model.group.clone());
        }
        top += ROW_HEIGHT;
    }
    if let Some(model) = models.get(index)
        && model.group.is_some()
        && (index == 0
            || models
                .get(index - 1)
                .is_some_and(|before| before.group != model.group))
    {
        top += LABEL_HEIGHT;
    }
    rems(top)
}

fn models_menu_rows_height(models: &[PickerModel]) -> f32 {
    let mut height = MENU_PADDING;
    let mut heading: Option<Option<SharedString>> = None;
    for model in models {
        if model.group.is_some() && heading.as_ref() != Some(&model.group) {
            height += LABEL_HEIGHT;
            heading = Some(model.group.clone());
        }
        height += ROW_HEIGHT;
    }
    height
}

fn key_cap(label: SharedString) -> impl IntoElement {
    div()
        .px_1()
        .rounded_sm()
        .border_1()
        .border_color(gpui::transparent_black())
        .child(
            Label::new(label)
                .size(LabelSize::XSmall)
                .color(Color::Muted),
        )
}

fn chevron() -> Icon {
    Icon::new(IconName::ChevronRight)
        .size(IconSize::XSmall)
        .color(Color::Muted)
}

fn check() -> Icon {
    Icon::new(IconName::Check)
        .size(IconSize::Small)
        .color(Color::Accent)
}

fn menu_heading(label: impl Into<SharedString>) -> gpui::Div {
    div().px_2().pt_1().h(rems(LABEL_HEIGHT)).child(
        Label::new(label.into())
            .size(LabelSize::XSmall)
            .color(Color::Muted),
    )
}

fn divider(cx: &App) -> gpui::Div {
    div().my_1().h_px().bg(cx.theme().colors().border)
}

/// A favorite row on its way onto another, drawn outside the menu while it drags.
#[derive(Clone)]
struct DraggedFavorite {
    favorite: FavoriteModel,
    name: SharedString,
}

impl Render for DraggedFavorite {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors();
        div()
            .px_2()
            .py_1()
            .rounded_md()
            .border_1()
            .border_color(colors.border)
            .bg(colors.elevated_surface_background)
            .child(Label::new(self.name.clone()).size(LabelSize::Small))
    }
}

impl ModelPicker {
    /// Records a row's painted bounds without adding a hitbox, so the next menu can attach to
    /// the row after scrolling or window snapping moved it.
    fn row_bounds_canvas(&self, key: RowKey) -> AnyElement {
        let bounds = self.row_bounds.clone();
        canvas(
            move |area, _, _| {
                bounds.borrow_mut().insert(key, area);
            },
            |_, _, _, _| {},
        )
        .absolute()
        .left_0()
        .top_0()
        .size_full()
        .into_any_element()
    }

    fn row_bounds(&self, key: RowKey) -> Option<Bounds<Pixels>> {
        self.row_bounds.borrow().get(&key).copied()
    }

    fn target_icon(&self, target: &PickerTarget, cx: &App) -> AnyElement {
        let icon = agent_logo_or(&target.agent_id, IconName::Sparkle, Color::Muted, cx);
        if target.multi_account {
            let color = target
                .color
                .as_deref()
                .and_then(|color| account_color(color, cx));
            AgentIcon::new(icon, color)
                .size(IconSize::XSmall)
                .into_any_element()
        } else {
            icon.size(IconSize::XSmall).into_any_element()
        }
    }

    /// The row's usage: `6%`, red under 10; a used-up account is dimmed and names its reset
    /// date, as the cascade's mock does.
    fn usage_label(&self, target: &PickerTarget) -> Option<Label> {
        let window = target.usage.as_ref()?;
        let left = window.left_percent();
        if left == 0 {
            let text = window
                .resets_at
                .map(|at| {
                    chrono::DateTime::<chrono::Local>::from(at)
                        .format("%b %-d")
                        .to_string()
                })
                .unwrap_or_else(|| "Used up".to_string());
            return Some(Label::new(text).size(LabelSize::XSmall).color(Color::Muted));
        }
        Some(
            Label::new(format!("{left}%"))
                .size(LabelSize::XSmall)
                .color(if left < 10 {
                    Color::Error
                } else {
                    Color::Muted
                }),
        )
    }

    fn star_button(
        &self,
        target: usize,
        model: acp::SessionConfigValueId,
        is_favorite: bool,
        always_visible: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let selector = format!("picker-star-{target}-{}", model.0);
        let button = IconButton::new(
            SharedString::from(selector.clone()),
            if is_favorite {
                IconName::StarFilled
            } else {
                IconName::Star
            },
        )
        .icon_size(IconSize::XSmall)
        .icon_color(if is_favorite {
            Color::Warning
        } else {
            Color::Muted
        })
        .tooltip(Tooltip::text(if is_favorite {
            "Remove from favorites"
        } else {
            "Add to favorites"
        }))
        .on_click(
            cx.listener(move |this, _, _, cx| this.toggle_favorite(target, model.clone(), cx)),
        );
        div()
            .debug_selector(move || selector)
            .when(!always_visible, |star| star.visible_on_hover("list_item"))
            .child(button)
            .into_any_element()
    }

    fn render_search_row(&self, cx: &mut Context<Self>) -> AnyElement {
        h_flex()
            .debug_selector(|| "model-picker-search".into())
            .h(rems(SEARCH_HEIGHT))
            .px_3()
            .gap_2()
            .border_b_1()
            .border_color(cx.theme().colors().border)
            .child(
                Icon::new(IconName::MagnifyingGlass)
                    .size(IconSize::Small)
                    .color(Color::Muted),
            )
            .child(self.search.clone())
            .into_any_element()
    }

    fn render_favorite_row(
        &self,
        index: usize,
        favorite: FavoriteEntry,
        is_selected: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let target = self.targets[favorite.target].clone();
        let is_open = matches!(
            &self.levels,
            Some(OpenLevels {
                source: LevelsSource::Favorite(open),
                ..
            }) if *open == index
        );
        let model = favorite.value.clone();
        let target_index = favorite.target;
        let favorite_model = favorite.favorite.clone();
        let drop_target = favorite.favorite.clone();
        let drop_color = cx.theme().colors().drop_target_background;
        let row = ListItem::new(("model-picker-favorite", index))
            .inset(true)
            .height(rems(ROW_HEIGHT))
            .spacing(ListItemSpacing::Dense)
            .toggle_state(is_selected || is_open)
            .start_slot(self.target_icon(&target, cx))
            .child(
                div()
                    .min_w_0()
                    .child(Label::new(favorite.name.clone()).truncate()),
            )
            .end_slot(
                h_flex()
                    .gap_1()
                    .when(index < 9, |row| {
                        row.child(key_cap(format!("⌘{}", index + 1).into()))
                    })
                    .child(self.star_button(target_index, model.clone(), true, false, cx))
                    .when(is_selected || is_open, |row| row.child(chevron())),
            )
            .on_hover(cx.listener({
                let model = model.clone();
                move |this, hovered, _, cx| {
                    if *hovered {
                        this.open_levels_on_hover(
                            target_index,
                            model.clone(),
                            LevelsSource::Favorite(index),
                            cx,
                        );
                    }
                }
            }))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.choose_model(target_index, model.clone(), window, cx)
            }));
        let selector = format!("picker-favorite-{index}");
        div()
            .id(("model-picker-favorite-row", index))
            .relative()
            .debug_selector(move || selector)
            .cursor_grab()
            .on_drag(
                DraggedFavorite {
                    favorite: favorite_model,
                    name: favorite.name,
                },
                |dragged, _, _, cx| cx.new(|_| dragged.clone()),
            )
            .drag_over::<DraggedFavorite>(move |style, _, _, _| style.bg(drop_color))
            .on_drop(move |dragged: &DraggedFavorite, _, cx| {
                let target = drop_target.clone();
                let dragged = dragged.favorite.clone();
                AppSettingsStore::global(cx).update(cx, |store, cx| {
                    store.update(
                        |settings| settings.move_favorite_model(&dragged, &target),
                        cx,
                    )
                });
            })
            .child(row)
            .child(self.row_bounds_canvas(RowKey::Favorite(index)))
            .into_any_element()
    }

    fn render_target_row(
        &self,
        index: usize,
        is_selected: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let target = self.targets[index].clone();
        let is_open = self
            .models
            .as_ref()
            .is_some_and(|open| open.target == index);
        let label = target.label();
        let account_selector = target
            .account
            .map_or_else(|| "default".to_string(), |account| account.to_string());
        let usage_selector = format!(
            "picker-target-usage-{}-{account_selector}",
            target.agent_id.0
        );
        let usage = self.usage_label(&target).map(|usage| {
            div()
                .debug_selector(move || usage_selector)
                .child(usage)
                .into_any_element()
        });
        let used_up = target
            .usage
            .as_ref()
            .is_some_and(|window| window.left_percent() == 0);
        let working_selector = format!(
            "picker-target-working-{}-{account_selector}",
            target.agent_id.0
        );
        let working = target.working;
        let row = ListItem::new(("model-picker-target", index))
            .inset(true)
            .height(rems(ROW_HEIGHT))
            .spacing(ListItemSpacing::Dense)
            .toggle_state(is_selected || is_open)
            .start_slot(self.target_icon(&target, cx))
            .child(
                h_flex()
                    .min_w_0()
                    .gap_1()
                    .child(
                        div().min_w_0().child(
                            Label::new(label)
                                .when(used_up, |label| label.color(Color::Placeholder))
                                .truncate(),
                        ),
                    )
                    .when(working > 0, |name| {
                        name.child(render_working_dot(working_selector, cx).ml_0p5())
                    }),
            )
            .end_slot(h_flex().gap_1p5().children(usage).child(chevron()))
            .when(working > 0, |row| {
                row.tooltip(Tooltip::text(working_tooltip(working)))
            })
            .on_hover(cx.listener(move |this, hovered, _, cx| {
                if *hovered {
                    this.open_models_on_hover(index, cx);
                }
            }))
            .on_click(cx.listener(move |this, _, _, cx| this.open_models_on_hover(index, cx)));
        let selector = format!("picker-target-{}-{account_selector}", target.agent_id.0);
        div()
            .relative()
            .debug_selector(move || selector)
            .child(row)
            .child(self.row_bounds_canvas(RowKey::Target(index)))
            .into_any_element()
    }

    fn render_search_result(
        &self,
        index: usize,
        result: SearchEntry,
        is_selected: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let target = self.targets[result.target].clone();
        let target_index = result.target;
        let model = result.model.value.clone();
        let selector = format!("picker-search-{}-{}", target_index, model.0);
        let row = ListItem::new(("model-picker-search-result", index))
            .inset(true)
            .height(rems(ROW_HEIGHT))
            .spacing(ListItemSpacing::Dense)
            .toggle_state(is_selected)
            .start_slot(self.target_icon(&target, cx))
            .child(
                h_flex()
                    .min_w_0()
                    .gap_1p5()
                    .child(
                        HighlightedLabel::new(result.model.name.clone(), result.positions)
                            .truncate(),
                    )
                    .child(
                        Label::new(target.label())
                            .size(LabelSize::XSmall)
                            .color(Color::Muted),
                    ),
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                this.choose_model(target_index, model.clone(), window, cx)
            }));
        div()
            .debug_selector(move || selector)
            .child(row)
            .into_any_element()
    }

    fn render_first_menu(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let search_active = self.search_active(cx);
        let rows = self.rows(cx);
        let selected = rows.get(self.selected_index).copied();
        let mut content = Vec::new();
        if search_active {
            let results = self.search_entries(cx);
            if results.is_empty() {
                content.push(
                    div()
                        .debug_selector(|| "picker-no-matches".into())
                        .px_2()
                        .py_1p5()
                        .child(
                            Label::new("No matching models")
                                .size(LabelSize::Small)
                                .color(Color::Muted),
                        )
                        .into_any_element(),
                );
            }
            for (index, result) in results.into_iter().enumerate() {
                content.push(self.render_search_result(
                    index,
                    result,
                    selected == Some(PickerRow::SearchResult(index)),
                    cx,
                ));
            }
        } else {
            let favorites = self.favorite_entries(cx);
            if !favorites.is_empty() {
                content.push(
                    h_flex()
                        .h(rems(LABEL_HEIGHT))
                        .px_2()
                        .pt_1()
                        .gap_1()
                        .child(
                            Icon::new(IconName::StarFilled)
                                .size(IconSize::XSmall)
                                .color(Color::Warning),
                        )
                        .child(
                            Label::new("Favorites")
                                .size(LabelSize::XSmall)
                                .color(Color::Muted),
                        )
                        .into_any_element(),
                );
                for (index, favorite) in favorites.into_iter().enumerate() {
                    content.push(self.render_favorite_row(
                        index,
                        favorite,
                        selected == Some(PickerRow::Favorite(index)),
                        cx,
                    ));
                }
                content.push(divider(cx).into_any_element());
            }
            for index in 0..self.targets.len() {
                content.push(self.render_target_row(
                    index,
                    selected == Some(PickerRow::Target(index)),
                    cx,
                ));
            }
        }
        v_flex()
            .debug_selector(|| "model-picker".into())
            .w(width(MenuWidth::First))
            .elevation_3(cx)
            .overflow_hidden()
            .child(self.render_search_row(cx))
            .child(
                v_flex()
                    .id("model-picker-first-rows")
                    .max_h(rems(18.))
                    .overflow_y_scroll()
                    .track_scroll(&self.first_scroll)
                    .on_scroll(cx.listener(|_, _, _, cx| cx.notify()))
                    .p_1()
                    .children(content),
            )
            .into_any_element()
    }

    fn render_model_row(
        &self,
        target: usize,
        index: usize,
        model: PickerModel,
        is_current: bool,
        is_selected: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let value = model.value.clone();
        let is_favorite = self.favorite_for(target, &value, cx).is_some();
        let star = self.star_button(target, value.clone(), is_favorite, is_favorite, cx);
        let is_open = matches!(
            &self.levels,
            Some(OpenLevels {
                target: open_target,
                model,
                source: LevelsSource::Model,
                ..
            }) if *open_target == target && *model == value
        );
        let selector = format!("picker-model-{target}-{}", value.0);
        let row = ListItem::new(("model-picker-model", index))
            .inset(true)
            .height(rems(ROW_HEIGHT))
            .spacing(ListItemSpacing::Dense)
            .toggle_state(is_selected || is_open)
            .child(
                h_flex()
                    .min_w_0()
                    .gap_1()
                    .child(
                        Label::new(model.name.clone())
                            .when(model.is_hidden, |label| label.color(Color::Placeholder))
                            .truncate(),
                    )
                    .when(is_current, |row| row.child(check()))
                    .when(model.is_hidden, |row| {
                        row.child(Chip::new("Hidden").label_color(Color::Muted))
                    }),
            )
            .end_slot(h_flex().gap_1().child(star).child(chevron()))
            .on_hover(cx.listener({
                let value = value.clone();
                move |this, hovered, _, cx| {
                    if *hovered {
                        this.open_levels_on_hover(target, value.clone(), LevelsSource::Model, cx);
                    }
                }
            }))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.choose_model(target, value.clone(), window, cx)
            }));
        div()
            .relative()
            .debug_selector(move || selector)
            .child(row)
            .child(self.row_bounds_canvas(RowKey::Model(index)))
            .into_any_element()
    }

    fn render_setting_row(
        &self,
        target: usize,
        index: usize,
        setting: Setting,
        is_selected: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = setting.id.clone();
        let selector = format!("picker-setting-{target}-{}", setting.id.0);
        let description = setting.description.clone();
        match setting.kind {
            SettingKind::Switch { is_on } => {
                let row = ListItem::new(SharedString::from(format!(
                    "model-setting-{}",
                    setting.id.0
                )))
                .inset(true)
                .height(rems(ROW_HEIGHT))
                .spacing(ListItemSpacing::Dense)
                .toggle_state(is_selected)
                .child(
                    div()
                        .min_w_0()
                        .child(Label::new(setting.name.clone()).truncate()),
                )
                .end_slot(Switch::new(
                    SharedString::from(format!("model-setting-{}-switch", setting.id.0)),
                    if is_on {
                        ToggleState::Selected
                    } else {
                        ToggleState::Unselected
                    },
                ))
                .when_some(description, |row, description| {
                    row.tooltip(Tooltip::text(description))
                })
                .on_hover(
                    cx.listener(|this, hovered, _, cx| this.close_submenus_on_hover(*hovered, cx)),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.set_target_setting(
                        target,
                        id.clone(),
                        acp::SessionConfigOptionValue::boolean(!is_on),
                        cx,
                    )
                }));
                div()
                    .relative()
                    .debug_selector(move || selector)
                    .child(row)
                    .child(self.row_bounds_canvas(RowKey::Setting(index)))
                    .into_any_element()
            }
            SettingKind::Levels {
                ref levels,
                ref current,
            } => {
                let current_name = levels
                    .iter()
                    .find(|(value, _)| value == current)
                    .map(|(_, name)| name.clone())
                    .unwrap_or_else(|| current.0.to_string().into());
                self.render_select_setting_row(
                    target,
                    setting.id.clone(),
                    setting.name.clone(),
                    current_name,
                    false,
                    is_selected,
                    description,
                    selector,
                    RowKey::Setting(index),
                    cx,
                )
            }
            SettingKind::Speed { is_on } => self.render_select_setting_row(
                target,
                setting.id,
                "Speed".into(),
                if is_on {
                    "Fast".into()
                } else {
                    "Standard".into()
                },
                true,
                is_selected,
                description,
                selector,
                RowKey::Setting(index),
                cx,
            ),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn render_select_setting_row(
        &self,
        target: usize,
        id: acp::SessionConfigId,
        name: SharedString,
        current: SharedString,
        speed: bool,
        is_selected: bool,
        description: Option<SharedString>,
        selector: String,
        key: RowKey,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let open = self
            .setting
            .as_ref()
            .is_some_and(|open| open.target == target && open.id == id);
        let hover_id = id.clone();
        let row = ListItem::new(SharedString::from(format!("model-setting-{}", id.0)))
            .inset(true)
            .height(rems(ROW_HEIGHT))
            .spacing(ListItemSpacing::Dense)
            .toggle_state(is_selected || open)
            .when(speed, |row| {
                row.start_slot(
                    Icon::new(IconName::BoltFilled)
                        .size(IconSize::Small)
                        .color(Color::Muted),
                )
            })
            .child(div().min_w_0().child(Label::new(name).truncate()))
            .end_slot(
                h_flex()
                    .gap_1()
                    .child(
                        Label::new(current)
                            .size(LabelSize::Small)
                            .color(Color::Muted),
                    )
                    .child(chevron()),
            )
            .when_some(description, |row, description| {
                row.tooltip(Tooltip::text(description))
            })
            .on_hover(cx.listener(move |this, hovered, _, cx| {
                if *hovered {
                    this.open_setting_on_hover(target, hover_id.clone(), cx);
                }
            }))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.open_setting_on_hover(target, id.clone(), cx)
            }));
        div()
            .relative()
            .debug_selector(move || selector)
            .child(row)
            .child(self.row_bounds_canvas(key))
            .into_any_element()
    }

    fn render_models_menu(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Option<(AnyElement, Rems, Option<Bounds<Pixels>>)> {
        let open = self.models?;
        let target = open.target;
        let models = self.models_for_target(target, cx);
        if models.is_empty() {
            return None;
        }
        let (model_option, _) = self.model_and_effort_for(target, cx)?;
        let current = match &model_option.kind {
            acp::SessionConfigKind::Select(select) => Some(select.current_value.clone()),
            _ => None,
        };
        let mut rows = Vec::new();
        let mut heading: Option<Option<SharedString>> = None;
        for (index, model) in models.iter().cloned().enumerate() {
            if model.group.is_some() && heading.as_ref() != Some(&model.group) {
                heading = Some(model.group.clone());
                rows.push(menu_heading(model.group.clone().unwrap_or_default()).into_any_element());
            }
            rows.push(self.render_model_row(
                target,
                index,
                model.clone(),
                current.as_ref() == Some(&model.value),
                open.selected == Some(index),
                cx,
            ));
        }
        let settings = self.target_settings(target, cx);
        let settings_len = settings.len();
        if !settings.is_empty() {
            rows.push(divider(cx).into_any_element());
            for (index, setting) in settings.into_iter().enumerate() {
                rows.push(self.render_setting_row(
                    target,
                    index,
                    setting,
                    open.selected == Some(models.len() + index),
                    cx,
                ));
            }
        }
        rows.push(divider(cx).into_any_element());
        let manage = ListItem::new("model-picker-manage")
            .inset(true)
            .height(rems(ROW_HEIGHT))
            .spacing(ListItemSpacing::Dense)
            .toggle_state(open.selected == Some(models.len() + settings_len))
            .start_slot(
                Icon::new(IconName::Settings)
                    .size(IconSize::Small)
                    .color(Color::Muted),
            )
            .child(Label::new("Manage Models…"))
            .on_hover(
                cx.listener(|this, hovered, _, cx| this.close_submenus_on_hover(*hovered, cx)),
            )
            .on_click(
                cx.listener(move |this, _, window, cx| this.manage_models(target, window, cx)),
            );
        rows.push(
            div()
                .debug_selector(move || format!("picker-manage-{target}"))
                .child(manage)
                .into_any_element(),
        );
        let bounds = self.submenu_bounds.clone();
        let menu = v_flex()
            .id("model-picker-models-menu")
            .debug_selector(move || format!("picker-models-{target}"))
            .relative()
            .w(width(MenuWidth::Models))
            .max_h(rems(20.))
            .overflow_y_scroll()
            .track_scroll(&self.models_scroll)
            .on_scroll(cx.listener(|_, _, _, cx| cx.notify()))
            .p_1()
            .elevation_3(cx)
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
        let top = first_target_top(self.favorite_entries(cx).len(), target) - rems(MENU_PADDING)
            + scroll_shift(&self.first_scroll);
        Some((menu, top, self.row_bounds(RowKey::Target(target))))
    }
}

impl Render for ModelPicker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.submenu_bounds.borrow_mut().clear();
        let rem_size = window.rem_size();
        let first = self.render_first_menu(cx);
        let models = self.render_models_menu(cx);
        let levels = self.render_levels_menu(cx);
        let setting = self.render_setting_menu(cx);
        let third = levels.or(setting);
        let mut key_context = KeyContext::new_with_defaults(cx.platform_info().os);
        key_context.add(KEY_CONTEXT);
        div()
            .key_context(key_context)
            .relative()
            .on_mouse_down_out(cx.listener(Self::dismiss_on_mouse_down_out))
            .on_action(cx.listener(Self::select_next))
            .on_action(cx.listener(Self::select_previous))
            .on_action(cx.listener(Self::confirm))
            .on_action(cx.listener(Self::cancel))
            .on_action(cx.listener(Self::select_child))
            .on_action(cx.listener(Self::select_parent))
            .child(first)
            .when_some(models, |this, (menu, top, attach)| {
                this.child(cascade_menu(menu, first_menu_left(), top, attach, rem_size))
            })
            .when_some(third, |this, (menu, left, top, attach)| {
                this.child(cascade_menu(menu, left, top, attach, rem_size))
            })
    }
}
