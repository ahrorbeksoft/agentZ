//! The fixed-size 3-column model picker (`design/model-picker-5`):
//! - Left 44 px icon rail: Favorites star + every agent/account with colored square tiles for
//!   multi-account agents, right-edge accent active bar, and quiet ⚙ Manage Models at bottom.
//! - Middle column: accent-underlined cross-agent search and scrollable models (zero usage).
//! - Right 192 px docked column (`controls`): Thinking/Effort radio levels, hairline, single
//!   canonical Mode row with side flyout, Speed row, and inline switches.

use gpui::{AnyElement, FontWeight, canvas};
use ui::{Chip, HighlightedLabel, Tooltip, prelude::*};

use crate::agent_icons::agent_logo_or;
use crate::agent_view::subthreads::{render_working_dot, working_tooltip};
use crate::app_settings::AppSettingsStore;
use crate::controls::{AgentIcon, account_color};

use super::data::{FavoriteEntry, SearchMatch};
use super::*;

mod controls;

pub(super) const CARD_WIDTH: Pixels = px(560.);
pub(super) const CARD_HEIGHT: Pixels = px(356.);
const RAIL_WIDTH: Pixels = px(44.);
pub(super) const RIGHT_COL_WIDTH: Pixels = px(192.);
pub(super) const HEADER_HEIGHT: Pixels = px(44.);
const ROW_HEIGHT: Pixels = px(34.);
const LABEL_HEIGHT: Pixels = px(22.);

fn key_cap(label: SharedString, cx: &App) -> impl IntoElement {
    let colors = cx.theme().colors();
    h_flex()
        .flex_none()
        .h(px(21.))
        .min_w(px(26.))
        .px(px(5.))
        .justify_center()
        .rounded(px(6.))
        .bg(colors.element_background)
        .border_1()
        .border_color(colors.border_variant)
        .child(
            Label::new(label)
                .size(LabelSize::XSmall)
                .weight(FontWeight::MEDIUM)
                .color(Color::Muted),
        )
}

fn accent_check() -> Icon {
    Icon::new(IconName::Check)
        .size(IconSize::Small)
        .color(Color::Accent)
}

fn menu_heading(label: impl Into<SharedString>) -> gpui::Div {
    div()
        .px(px(9.))
        .pt(px(4.))
        .h(LABEL_HEIGHT)
        .flex()
        .items_center()
        .child(
            Label::new(label.into())
                .size(LabelSize::XSmall)
                .color(Color::Muted),
        )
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
    /// Target icon (`design/model-picker-5`, topic 5 C): white brand glyph inside a colored
    /// rounded square for multi-account agents, or the agent's full-color logo otherwise.
    fn target_icon(&self, target: &PickerTarget, size_px: f32, cx: &App) -> AnyElement {
        let icon = agent_logo_or(&target.agent_id, IconName::Sparkle, Color::Muted, cx);
        let size = IconSize::Custom(rems_from_px(size_px));
        if target.multi_account {
            let color = target
                .color
                .as_deref()
                .and_then(|color| account_color(color, cx));
            AgentIcon::new(icon, color).size(size).into_any_element()
        } else {
            icon.size(size).into_any_element()
        }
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
        .on_click(cx.listener(move |this, _, _, cx| {
            this.toggle_favorite(target, model.clone(), cx);
        }));
        div()
            .flex_none()
            .debug_selector(move || selector)
            .when(!always_visible, |star| star.visible_on_hover("picker-row"))
            .child(button)
            .into_any_element()
    }

    /// Left 44 px icon rail: Favorites star, hairline, scrollable account/agent icons with
    /// right-edge accent active bar, and quiet ⚙ Manage Models pinned at bottom.
    fn render_rail(&self, cx: &mut Context<Self>) -> AnyElement {
        let target_tabs: Vec<AnyElement> = (0..self.targets.len())
            .map(|index| self.render_rail_target(index, cx))
            .collect();
        let colors = cx.theme().colors();
        let fav_count = self.favorites.len();
        let fav_active = !self.search_active(cx) && self.active_tab == PickerTab::Favorites;

        let favorites_tab =
            div()
                .id("picker-tab-favorites")
                .debug_selector(|| "picker-tab-favorites".into())
                .relative()
                .size(px(36.))
                .flex_none()
                .rounded(px(8.))
                .cursor_pointer()
                .flex()
                .items_center()
                .justify_center()
                .when(fav_active, |tab| tab.bg(colors.element_selected))
                .when(!fav_active, |tab| {
                    tab.hover(|style| style.bg(colors.element_hover))
                })
                .when(fav_active, |tab| {
                    tab.child(
                        div()
                            .absolute()
                            .right(px(2.))
                            .top(px(7.))
                            .bottom(px(7.))
                            .w(px(2.5))
                            .rounded_full()
                            .bg(colors.text_accent),
                    )
                })
                .child(
                    Icon::new(if fav_active || fav_count > 0 {
                        IconName::StarFilled
                    } else {
                        IconName::Star
                    })
                    .size(IconSize::Small)
                    .color(if fav_active || fav_count > 0 {
                        Color::Default
                    } else {
                        Color::Muted
                    }),
                )
                .tooltip(Tooltip::text("Favorites (⌘1–⌘9)"))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.select_tab(PickerTab::Favorites, window, cx)
                }));

        let manage_target = self.options_target(cx);
        let manage_button = manage_target.map(|target| {
            let selector = format!("picker-manage-{target}");
            div()
                .id(("model-picker-manage", target))
                .debug_selector(move || selector)
                .flex_none()
                .size(px(32.))
                .rounded(px(8.))
                .cursor_pointer()
                .flex()
                .items_center()
                .justify_center()
                .hover(|style| style.bg(colors.element_hover))
                .child(
                    Icon::new(IconName::Settings)
                        .size(IconSize::Small)
                        .color(Color::Muted),
                )
                .tooltip(Tooltip::text("Manage Models…"))
                .on_click(
                    cx.listener(move |this, _, window, cx| this.manage_models(target, window, cx)),
                )
        });

        v_flex()
            .debug_selector(|| "model-picker-rail".into())
            .w(RAIL_WIDTH)
            .h_full()
            .flex_none()
            .items_center()
            .bg(colors.surface_background)
            .border_r_1()
            .border_color(colors.border)
            .pt(px(5.))
            .pb(px(6.))
            .px(px(4.))
            .gap(px(3.))
            .child(favorites_tab)
            .child(div().w(px(26.)).h_px().my(px(3.)).bg(colors.border))
            .child(
                v_flex()
                    .id("model-picker-rail-targets")
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .items_center()
                    .overflow_y_scroll()
                    .track_scroll(&self.rail_scroll)
                    .gap(px(3.))
                    .children(target_tabs),
            )
            .children(manage_button)
            .into_any_element()
    }

    fn render_rail_target(&self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors();
        let target = self.targets[index].clone();
        let is_active = !self.search_active(cx) && self.active_tab == PickerTab::Target(index);
        let account_selector = target
            .account
            .map_or_else(|| "default".to_string(), |account| account.to_string());
        let selector = format!("picker-target-{}-{account_selector}", target.agent_id.0);
        let working_selector = format!(
            "picker-target-working-{}-{account_selector}",
            target.agent_id.0
        );
        let working = target.working;

        let tooltip: SharedString = if working > 0 {
            format!("{} · {}", target.label(), working_tooltip(working)).into()
        } else {
            target.label()
        };

        div()
            .id(("model-picker-rail-target", index))
            .debug_selector(move || selector)
            .relative()
            .size(px(36.))
            .flex_none()
            .rounded(px(8.))
            .cursor_pointer()
            .flex()
            .items_center()
            .justify_center()
            .when(is_active, |tab| tab.bg(colors.element_selected))
            .when(!is_active, |tab| {
                tab.hover(|style| style.bg(colors.element_hover))
            })
            .when(is_active, |tab| {
                tab.child(
                    div()
                        .absolute()
                        .right(px(2.))
                        .top(px(7.))
                        .bottom(px(7.))
                        .w(px(2.5))
                        .rounded_full()
                        .bg(colors.text_accent),
                )
            })
            .child(self.target_icon(&target, 20., cx))
            .when(working > 0, |tab| {
                tab.child(
                    div()
                        .absolute()
                        .top(px(4.))
                        .left(px(4.))
                        .child(render_working_dot(working_selector, cx)),
                )
            })
            .tooltip(Tooltip::text(tooltip))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.select_tab(PickerTab::Target(index), window, cx)
            }))
            .into_any_element()
    }

    /// Top 44 px borderless search bar with accent bottom rule aligned with the right column header.
    fn render_search_row(&self, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors();
        let has_query = self.search_active(cx);
        h_flex()
            .debug_selector(|| "model-picker-search".into())
            .h(HEADER_HEIGHT)
            .flex_none()
            .px(px(12.))
            .items_center()
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .gap_2()
                    .items_center()
                    .border_b(px(1.5))
                    .border_color(colors.text_accent)
                    .child(
                        Icon::new(IconName::MagnifyingGlass)
                            .size(IconSize::Small)
                            .color(Color::Muted),
                    )
                    .child(div().flex_1().min_w_0().child(self.search.clone()))
                    .when(has_query, |row| {
                        row.child(
                            IconButton::new("model-picker-clear-search", IconName::Close)
                                .icon_size(IconSize::XSmall)
                                .icon_color(Color::Muted)
                                .tooltip(Tooltip::text("Clear search"))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.clear_search(cx);
                                    this.selected_index = 0;
                                    window.focus(&this.search.focus_handle(cx), cx);
                                    cx.notify();
                                })),
                        )
                    }),
            )
            .into_any_element()
    }

    fn render_favorite_row(
        &self,
        index: usize,
        favorite: &FavoriteEntry,
        is_selected: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors();
        let target = &self.targets[favorite.target];
        let model = favorite.value.clone();
        let target_index = favorite.target;
        let favorite_model = favorite.favorite.clone();
        let drop_target = favorite.favorite.clone();
        let drop_color = colors.drop_target_background;
        let is_current = target.is_current
            && self.target_data(target_index).current_model.as_ref() == Some(&model);
        let selector = format!("picker-favorite-{index}");

        let row = h_flex()
            .id(("model-picker-favorite", index))
            .group("picker-row")
            .h(ROW_HEIGHT)
            .px(px(9.))
            .gap(px(9.))
            .rounded(px(8.))
            .cursor_grab()
            .when(is_selected, |row| row.bg(colors.element_hover))
            .when(!is_selected, |row| {
                row.hover(|style| style.bg(colors.element_hover))
            })
            .child(self.target_icon(target, 17., cx))
            .child(
                h_flex()
                    .min_w_0()
                    .gap_1p5()
                    .child(
                        div().min_w_0().child(
                            Label::new(favorite.name.clone())
                                .weight(if is_current {
                                    FontWeight::MEDIUM
                                } else {
                                    FontWeight::NORMAL
                                })
                                .truncate(),
                        ),
                    )
                    .when(is_current, |row| row.child(accent_check())),
            )
            .child(div().flex_1())
            .child(self.star_button(target_index, model.clone(), true, false, cx))
            .when(index < 9, |row| {
                row.child(key_cap(format!("⌘{}", index + 1).into(), cx))
            })
            .tooltip(Tooltip::text(format!(
                "{} · {}",
                favorite.name,
                target.label()
            )))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.choose_model(target_index, model.clone(), window, cx)
            }));

        div()
            .id(("model-picker-favorite-row", index))
            .relative()
            .debug_selector(move || selector)
            .on_drag(
                DraggedFavorite {
                    favorite: favorite_model,
                    name: favorite.name.clone(),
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
            .into_any_element()
    }

    fn render_model_row(
        &self,
        target: usize,
        index: usize,
        model: &PickerModel,
        is_current: bool,
        is_selected: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let hover_bg = cx.theme().colors().element_hover;
        let target_info = &self.targets[target];
        let value = model.value.clone();
        let tooltip_name = model.name.clone();
        let is_favorite = self.favorite_for(target, &value).is_some();
        let star = self.star_button(target, value.clone(), is_favorite, is_favorite, cx);
        let selector = format!("picker-model-{target}-{}", value.0);

        let row = h_flex()
            .id(("model-picker-model", index))
            .group("picker-row")
            .h(ROW_HEIGHT)
            .px(px(9.))
            .gap(px(9.))
            .rounded(px(8.))
            .cursor_pointer()
            .when(is_selected, |row| row.bg(hover_bg))
            .when(!is_selected, |row| {
                row.hover(move |style| style.bg(hover_bg))
            })
            .child(self.target_icon(target_info, 17., cx))
            .child(
                h_flex()
                    .min_w_0()
                    .gap_1p5()
                    .child(
                        div().min_w_0().child(
                            Label::new(model.name.clone())
                                .weight(if is_current {
                                    FontWeight::MEDIUM
                                } else {
                                    FontWeight::NORMAL
                                })
                                .when(model.is_hidden, |label| label.color(Color::Placeholder))
                                .truncate(),
                        ),
                    )
                    .when(is_current, |row| row.child(accent_check()))
                    .when(model.is_hidden, |row| {
                        row.child(Chip::new("Hidden").label_color(Color::Muted))
                    }),
            )
            .child(div().flex_1())
            .child(star)
            .tooltip(Tooltip::text(tooltip_name))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.choose_model(target, value.clone(), window, cx)
            }));

        div()
            .relative()
            .debug_selector(move || selector)
            .child(row)
            .into_any_element()
    }

    fn render_search_match_row(
        &self,
        index: usize,
        entry: &SearchMatch,
        is_selected: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors();
        let target_index = entry.target;
        let target = &self.targets[target_index];
        let model = &entry.model;
        let positions = entry.positions.clone();
        let value = model.value.clone();
        let is_favorite = self.favorite_for(target_index, &value).is_some();
        let is_current = target.is_current
            && self.target_data(target_index).current_model.as_ref() == Some(&value);
        let name_label = if positions.is_empty() {
            Label::new(model.name.clone())
                .weight(if is_current {
                    FontWeight::MEDIUM
                } else {
                    FontWeight::NORMAL
                })
                .when(model.is_hidden, |label| label.color(Color::Placeholder))
                .truncate()
                .into_any_element()
        } else {
            HighlightedLabel::new(model.name.clone(), positions)
                .truncate()
                .into_any_element()
        };
        let selector = format!("picker-model-{target_index}-{}", value.0);

        let row = h_flex()
            .id(("model-picker-search-match", index))
            .group("picker-row")
            .h(ROW_HEIGHT)
            .px(px(9.))
            .gap(px(9.))
            .rounded(px(8.))
            .cursor_pointer()
            .when(is_selected, |row| row.bg(colors.element_hover))
            .when(!is_selected, |row| {
                row.hover(|style| style.bg(colors.element_hover))
            })
            .child(self.target_icon(target, 17., cx))
            .child(
                h_flex()
                    .min_w_0()
                    .gap_1p5()
                    .child(div().min_w_0().child(name_label))
                    .when(is_current, |row| row.child(accent_check()))
                    .when(model.is_hidden, |row| {
                        row.child(Chip::new("Hidden").label_color(Color::Muted))
                    }),
            )
            .child(div().flex_1())
            .child(
                Label::new(target.row_label())
                    .size(LabelSize::XSmall)
                    .color(Color::Muted),
            )
            .child(self.star_button(target_index, value.clone(), is_favorite, is_favorite, cx))
            .tooltip(Tooltip::text(format!(
                "{} · {}",
                model.name,
                target.label()
            )))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.choose_model(target_index, value.clone(), window, cx)
            }));

        div()
            .relative()
            .debug_selector(move || selector)
            .child(row)
            .into_any_element()
    }

    fn render_middle_column(&self, cx: &mut Context<Self>) -> AnyElement {
        let search_active = self.search_active(cx);
        let mut list_rows = Vec::new();
        let mut list_selector: Option<String> = None;

        if search_active {
            let matches = &self.search_matches;
            if matches.is_empty() {
                list_rows.push(
                    div()
                        .debug_selector(|| "picker-no-matches".into())
                        .px_3()
                        .py_3()
                        .child(
                            Label::new("No matching models")
                                .size(LabelSize::Small)
                                .color(Color::Muted),
                        )
                        .into_any_element(),
                );
            } else {
                let selected = self.selected_index.min(matches.len() - 1);
                for (index, entry) in matches.iter().enumerate() {
                    list_rows.push(self.render_search_match_row(
                        index,
                        entry,
                        index == selected,
                        cx,
                    ));
                }
            }
        } else {
            match self.active_tab {
                PickerTab::Favorites => {
                    let favorites = &self.favorites;
                    if favorites.is_empty() {
                        list_rows.push(
                            div()
                                .px_3()
                                .py_3()
                                .child(
                                    Label::new("Star any model to pin it here")
                                        .size(LabelSize::Small)
                                        .color(Color::Muted),
                                )
                                .into_any_element(),
                        );
                    } else {
                        let selected = self.selected_index.min(favorites.len() - 1);
                        for (index, favorite) in favorites.iter().enumerate() {
                            list_rows.push(self.render_favorite_row(
                                index,
                                favorite,
                                index == selected,
                                cx,
                            ));
                        }
                    }
                }
                PickerTab::Target(target) => {
                    let data = self.target_data(target);
                    let models = &data.models;
                    if models.is_empty() {
                        list_rows.push(
                            div()
                                .px_3()
                                .py_3()
                                .child(
                                    Label::new("Models load when this agent starts")
                                        .size(LabelSize::Small)
                                        .color(Color::Muted),
                                )
                                .into_any_element(),
                        );
                    } else {
                        list_selector = Some(format!("picker-models-{target}"));
                        let current = data.current_model.as_ref();
                        let selected = self.selected_index.min(models.len() - 1);
                        let mut heading: Option<Option<SharedString>> = None;
                        for (index, model) in models.iter().enumerate() {
                            if model.group.is_some() && heading.as_ref() != Some(&model.group) {
                                heading = Some(model.group.clone());
                                list_rows.push(
                                    menu_heading(model.group.clone().unwrap_or_default())
                                        .into_any_element(),
                                );
                            }
                            let is_current = current == Some(&model.value);
                            list_rows.push(self.render_model_row(
                                target,
                                index,
                                model,
                                is_current,
                                index == selected,
                                cx,
                            ));
                        }
                    }
                }
            }
        }

        let models_list = v_flex()
            .id("model-picker-models-menu")
            .when_some(list_selector, |list, selector| {
                list.debug_selector(move || selector)
            })
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.models_scroll)
            .p(px(8.))
            .gap(px(2.))
            .children(list_rows);

        v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(self.render_search_row(cx))
            .child(models_list)
            .into_any_element()
    }
}

/// Records an element's painted window bounds in `bounds` so a flyout can attach beside it or
/// detect clicks inside it.
pub(super) fn record_bounds(on_bounds: impl Fn(Bounds<Pixels>) + 'static) -> gpui::Canvas<()> {
    canvas(move |area, _, _| on_bounds(area), |_, _, _, _| {})
        .absolute()
        .left_0()
        .top_0()
        .size_full()
}

impl Render for ModelPicker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        *self.flyout_bounds.borrow_mut() = None;
        self.row_bounds.borrow_mut().clear();

        let mut context = KeyContext::new_with_defaults(cx.platform_info().os);
        context.add(KEY_CONTEXT);

        let card = h_flex()
            .id("model-picker")
            .debug_selector(|| "model-picker".into())
            .w(CARD_WIDTH)
            .h(CARD_HEIGHT)
            .items_stretch()
            .elevation_3(cx)
            .rounded(px(14.))
            .overflow_hidden()
            .child(self.render_rail(cx))
            .child(self.render_middle_column(cx))
            .child(self.render_right_column(cx));

        let flyout = self.render_flyout(window, cx);

        div()
            .relative()
            .key_context(context)
            .on_action(cx.listener(Self::select_next))
            .on_action(cx.listener(Self::select_previous))
            .on_action(cx.listener(Self::confirm))
            .on_action(cx.listener(Self::cancel))
            .on_action(cx.listener(Self::select_child))
            .on_action(cx.listener(Self::select_parent))
            .on_mouse_down_out(cx.listener(Self::dismiss_on_mouse_down_out))
            .child(card)
            .children(flyout)
    }
}
