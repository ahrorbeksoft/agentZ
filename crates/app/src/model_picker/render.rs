//! The unified 2-column model picker (`design/model-picker-3`):
//! - Left vertical rail: Favorites tab + every agent/account tab with icon & exact usage pill.
//! - Right main pane: cross-agent search bar, scrollable models / favorites / search results,
//!   Effort segmented pill bar (`controls`), and bottom pill toolbar (`controls`).

use gpui::AnyElement;
use ui::{Chip, HighlightedLabel, ListItem, ListItemSpacing, Tooltip, prelude::*};

use crate::agent_icons::agent_logo_or;
use crate::agent_view::subthreads::{render_working_dot, working_tooltip};
use crate::app_settings::AppSettingsStore;
use crate::controls::{AgentIcon, account_color};

use agentz_protocol::accounts::LimitWindow;

use crate::usage_limits::model_limits::{UsageTone, usage_tone, window_short_label};

use super::data::{FavoriteEntry, SearchMatch};
use super::*;

mod controls;

const RAIL_WIDTH: f32 = 6.25;
const MAIN_WIDTH: f32 = 22.0;
const MODELS_LIST_MAX_HEIGHT: f32 = 14.0;
const SEARCH_HEIGHT: f32 = 2.125;
const ROW_HEIGHT: f32 = 1.75;
const LABEL_HEIGHT: f32 = 1.3125;

fn key_cap(label: SharedString, cx: &App) -> impl IntoElement {
    let colors = cx.theme().colors();
    div()
        .px_1()
        .rounded_sm()
        .bg(colors.element_background)
        .border_1()
        .border_color(colors.border_variant)
        .child(
            Label::new(label)
                .size(LabelSize::XSmall)
                .color(Color::Muted),
        )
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

    /// What's left of the tab's tightest window (`design/usage-panel`, topic 7 A): `100%`,
    /// `15%` in the panel's tiers, or the reset day (`Dec 13`) when it's used up.
    fn usage_label(&self, window: &LimitWindow) -> Label {
        let left = window.left_percent();
        if left == 0 {
            let text = window
                .resets_at
                .map(|at| {
                    chrono::DateTime::<chrono::Local>::from(at)
                        .format("%b %-d")
                        .to_string()
                })
                .unwrap_or_else(|| "0%".to_string());
            return Label::new(text).size(LabelSize::XSmall).color(Color::Muted);
        }
        Label::new(format!("{left}%"))
            .size(LabelSize::XSmall)
            .color(percent_color(window))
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
                .h(px(28.))
                .px_2()
                .rounded_md()
                .cursor_pointer()
                .flex()
                .items_center()
                .gap_1p5()
                .when(fav_active, |tab| tab.bg(colors.element_selected))
                .when(!fav_active, |tab| {
                    tab.hover(|style| style.bg(colors.element_hover))
                })
                .when(fav_active, |tab| {
                    tab.child(
                        div()
                            .absolute()
                            .left_0()
                            .top(px(5.))
                            .bottom(px(5.))
                            .w(px(2.))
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
                    .size(IconSize::XSmall)
                    .color(if fav_active || fav_count > 0 {
                        Color::Warning
                    } else {
                        Color::Muted
                    }),
                )
                .child(
                    Label::new("Favs")
                        .size(LabelSize::XSmall)
                        .color(if fav_active {
                            Color::Default
                        } else {
                            Color::Muted
                        }),
                )
                .when(fav_count > 0, |tab| {
                    tab.child(
                        div().ml_auto().child(
                            Label::new(fav_count.to_string())
                                .size(LabelSize::XSmall)
                                .color(Color::Muted),
                        ),
                    )
                })
                .tooltip(Tooltip::text("Favorites (⌘1–⌘9)"))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.select_tab(PickerTab::Favorites, window, cx)
                }));

        v_flex()
            .debug_selector(|| "model-picker-rail".into())
            .w(rems(RAIL_WIDTH))
            .flex_none()
            .bg(colors.surface_background)
            .border_r_1()
            .border_color(colors.border)
            .p_1p5()
            .gap_1()
            .child(favorites_tab)
            .child(div().h_px().mx_0p5().bg(colors.border))
            .child(
                v_flex()
                    .id("model-picker-rail-targets")
                    .flex_1()
                    .max_h(rems(18.))
                    .overflow_y_scroll()
                    .track_scroll(&self.rail_scroll)
                    .gap_0p5()
                    .children(target_tabs),
            )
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
        let usage_selector = format!(
            "picker-target-usage-{}-{account_selector}",
            target.agent_id.0
        );
        let working_selector = format!(
            "picker-target-working-{}-{account_selector}",
            target.agent_id.0
        );
        let usage = self.target_data(index).usage.clone();
        let used_up = usage
            .as_ref()
            .is_some_and(|window| window.left_percent() == 0);
        let working = target.working;

        // Full agent & account email in the hover tooltip (`design/model-picker-3`, topic 2 C).
        let tooltip: SharedString = if working > 0 {
            format!("{} · {}", target.label(), working_tooltip(working)).into()
        } else {
            target.label()
        };

        // Topic 2 C: icon + exact % pill right beside it when usage is available; fallback to
        // truncated short name when the agent doesn't report usage.
        let right_label = match usage.as_ref().map(|window| self.usage_label(window)) {
            Some(usage) => div()
                .debug_selector(move || usage_selector)
                .min_w_0()
                .child(usage.truncate())
                .into_any_element(),
            None => div()
                .min_w_0()
                .child(
                    Label::new(target.row_label())
                        .size(LabelSize::XSmall)
                        .color(if used_up {
                            Color::Placeholder
                        } else if is_active {
                            Color::Default
                        } else {
                            Color::Muted
                        })
                        .truncate(),
                )
                .into_any_element(),
        };

        div()
            .id(("model-picker-rail-target", index))
            .debug_selector(move || selector)
            .relative()
            .h(px(28.))
            .px_2()
            .rounded_md()
            .cursor_pointer()
            .flex()
            .items_center()
            .gap_1p5()
            .when(used_up && !is_active, |tab| tab.opacity(0.65))
            .when(is_active, |tab| tab.bg(colors.element_selected))
            .when(!is_active, |tab| {
                tab.hover(|style| style.bg(colors.element_hover))
            })
            .when(is_active, |tab| {
                tab.child(
                    div()
                        .absolute()
                        .left_0()
                        .top(px(5.))
                        .bottom(px(5.))
                        .w(px(2.))
                        .rounded_full()
                        .bg(colors.text_accent),
                )
            })
            .child(div().flex_none().child(self.target_icon(&target, cx)))
            .child(right_label)
            .when(working > 0, |tab| {
                tab.child(
                    div()
                        .ml_auto()
                        .flex_none()
                        .child(render_working_dot(working_selector, cx)),
                )
            })
            .tooltip(Tooltip::text(tooltip))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.select_tab(PickerTab::Target(index), window, cx)
            }))
            .into_any_element()
    }

    fn render_search_row(&self, cx: &mut Context<Self>) -> AnyElement {
        let has_query = self.search_active(cx);
        h_flex()
            .debug_selector(|| "model-picker-search".into())
            .h(rems(SEARCH_HEIGHT))
            .px_2p5()
            .gap_2()
            .border_b_1()
            .border_color(cx.theme().colors().border)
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
            })
            .into_any_element()
    }

    fn render_favorite_row(
        &self,
        index: usize,
        favorite: &FavoriteEntry,
        is_selected: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let target = &self.targets[favorite.target];
        let model = favorite.value.clone();
        let target_index = favorite.target;
        let favorite_model = favorite.favorite.clone();
        let drop_target = favorite.favorite.clone();
        let drop_color = cx.theme().colors().drop_target_background;
        let is_current = target.is_current
            && self.target_data(target_index).current_model.as_ref() == Some(&model);
        let row = ListItem::new(("model-picker-favorite", index))
            .inset(true)
            .height(rems(ROW_HEIGHT))
            .spacing(ListItemSpacing::Dense)
            .toggle_state(is_selected)
            .start_slot(self.target_icon(target, cx))
            .child(
                h_flex()
                    .min_w_0()
                    .gap_1p5()
                    .child(
                        div()
                            .min_w_0()
                            .child(Label::new(favorite.name.clone()).truncate()),
                    )
                    .when(is_current, |row| row.child(check())),
            )
            .end_slot(
                h_flex()
                    .gap_1p5()
                    .child(
                        Label::new(target.row_label())
                            .size(LabelSize::XSmall)
                            .color(Color::Muted),
                    )
                    .when(index < 9, |row| {
                        row.child(key_cap(format!("⌘{}", index + 1).into(), cx))
                    })
                    .child(self.star_button(target_index, model.clone(), true, false, cx)),
            )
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
        let value = model.value.clone();
        let tooltip_name = model.name.clone();
        let is_favorite = self.favorite_for(target, &value).is_some();
        let star = self.star_button(target, value.clone(), is_favorite, is_favorite, cx);
        let selector = format!("picker-model-{target}-{}", value.0);
        let row = ListItem::new(("model-picker-model", index))
            .inset(true)
            .height(rems(ROW_HEIGHT))
            .spacing(ListItemSpacing::Dense)
            .toggle_state(is_selected)
            .child(
                h_flex()
                    .min_w_0()
                    .gap_1p5()
                    .child(
                        div().min_w_0().child(
                            Label::new(model.name.clone())
                                .when(model.is_hidden, |label| label.color(Color::Placeholder))
                                .truncate(),
                        ),
                    )
                    .when(is_current, |row| row.child(check()))
                    .when(model.is_hidden, |row| {
                        row.child(Chip::new("Hidden").label_color(Color::Muted))
                    }),
            )
            .end_slot(
                h_flex()
                    .gap_1()
                    .children(model.own_window.as_ref().map(|window| {
                        let selector = format!("picker-model-usage-{target}-{}", value.0);
                        div()
                            .debug_selector(move || selector)
                            .child(
                                Label::new(format!("{}%", window.left_percent()))
                                    .size(LabelSize::XSmall)
                                    .color(percent_color(window)),
                            )
                            .into_any_element()
                    }))
                    .child(star),
            )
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
                .when(model.is_hidden, |label| label.color(Color::Placeholder))
                .truncate()
                .into_any_element()
        } else {
            HighlightedLabel::new(model.name.clone(), positions)
                .truncate()
                .into_any_element()
        };
        let selector = format!("picker-model-{target_index}-{}", value.0);
        let row = ListItem::new(("model-picker-search-match", index))
            .inset(true)
            .height(rems(ROW_HEIGHT))
            .spacing(ListItemSpacing::Dense)
            .toggle_state(is_selected)
            .start_slot(self.target_icon(target, cx))
            .child(
                h_flex()
                    .min_w_0()
                    .gap_1p5()
                    .child(div().min_w_0().child(name_label))
                    .when(is_current, |row| row.child(check()))
                    .when(model.is_hidden, |row| {
                        row.child(Chip::new("Hidden").label_color(Color::Muted))
                    }),
            )
            .end_slot(
                h_flex()
                    .gap_1()
                    .child(
                        Label::new(target.row_label())
                            .size(LabelSize::XSmall)
                            .color(Color::Muted),
                    )
                    .child(self.star_button(
                        target_index,
                        value.clone(),
                        is_favorite,
                        is_favorite,
                        cx,
                    )),
            )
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

    fn render_main_pane(&self, cx: &mut Context<Self>) -> AnyElement {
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
                                list_rows.push(self.render_group_heading(
                                    target,
                                    model.group.clone().unwrap_or_default(),
                                    cx,
                                ));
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

        let effort_bar = (!search_active)
            .then(|| match self.active_tab {
                PickerTab::Target(target) => self.render_effort_bar(target, cx),
                PickerTab::Favorites => None,
            })
            .flatten();
        let footer_bar = (!search_active)
            .then(|| match self.active_tab {
                PickerTab::Target(target) => Some(self.render_footer_bar(target, cx)),
                PickerTab::Favorites => None,
            })
            .flatten();

        let models_list = v_flex()
            .id("model-picker-models-menu")
            .when_some(list_selector, |list, selector| {
                list.debug_selector(move || selector)
            })
            .flex_1()
            .min_h(rems(6.0))
            .max_h(rems(MODELS_LIST_MAX_HEIGHT))
            .overflow_y_scroll()
            .track_scroll(&self.models_scroll)
            .p_1()
            .children(list_rows);

        v_flex()
            .w(rems(MAIN_WIDTH))
            .min_w_0()
            .child(self.render_search_row(cx))
            .child(models_list)
            .children(effort_bar)
            .children(footer_bar)
            .into_any_element()
    }
}

impl ModelPicker {
    /// A group's heading; a pool's has its windows' % at its right (`design/usage-panel`,
    /// topic 6 A): "Gemini Models  5h 78% · Wk 34%".
    fn render_group_heading(&self, target: usize, label: SharedString, cx: &App) -> AnyElement {
        let Some(pool) = self
            .target_data(target)
            .pool_headings
            .iter()
            .find(|pool| pool.label == label)
        else {
            return menu_heading(label).into_any_element();
        };
        let separator = Color::Custom(cx.theme().colors().text_disabled.opacity(0.6));
        let mut summary = h_flex().gap_1();
        for (index, window) in pool.windows.iter().enumerate() {
            if index > 0 {
                summary = summary.child(Label::new("·").size(LabelSize::XSmall).color(separator));
            }
            summary = summary
                .child(
                    Label::new(window_short_label(&window.label))
                        .size(LabelSize::XSmall)
                        .color(Color::Placeholder),
                )
                .child(
                    Label::new(format!("{}%", window.left_percent()))
                        .size(LabelSize::XSmall)
                        .color(percent_color(window)),
                );
        }
        let selector = format!("picker-pool-heading-{target}-{label}");
        h_flex()
            .debug_selector(move || selector)
            .px_2()
            .pt_1()
            .h(rems(LABEL_HEIGHT))
            .gap_2()
            .child(
                div().flex_1().min_w_0().child(
                    Label::new(label)
                        .size(LabelSize::XSmall)
                        .color(Color::Muted)
                        .truncate(),
                ),
            )
            .child(summary)
            .into_any_element()
    }
}

/// A % in the panel's tiers: muted while healthy, yellow when low or spending ahead of its
/// pace, red when critically low.
fn percent_color(window: &LimitWindow) -> Color {
    match usage_tone(window, std::time::SystemTime::now()) {
        UsageTone::Healthy => Color::Muted,
        UsageTone::Low => Color::Warning,
        UsageTone::Critical => Color::Error,
    }
}

impl Render for ModelPicker {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut context = KeyContext::new_with_defaults(cx.platform_info().os);
        context.add(KEY_CONTEXT);
        h_flex()
            .id("model-picker")
            .debug_selector(|| "model-picker".into())
            .items_stretch()
            .key_context(context)
            .elevation_3(cx)
            .overflow_hidden()
            .on_action(cx.listener(Self::select_next))
            .on_action(cx.listener(Self::select_previous))
            .on_action(cx.listener(Self::confirm))
            .on_action(cx.listener(Self::cancel))
            .on_action(cx.listener(Self::select_child))
            .on_action(cx.listener(Self::select_parent))
            .on_mouse_down_out(cx.listener(Self::dismiss_on_mouse_down_out))
            .child(self.render_rail(cx))
            .child(self.render_main_pane(cx))
    }
}
