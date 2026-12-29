//! The 3-column model picker (`design/model-picker-5`, sized by `design/model-picker-6`):
//! - Left 40 px icon rail: Favorites star + every agent/account with colored square tiles for
//!   multi-account agents, right-edge accent active bar, and quiet ⚙ Manage Models at bottom.
//! - Middle column: cross-agent search over a hairline and scrollable 28 px models (zero usage).
//! - Right 176 px docked column (`controls`): Thinking/Effort radio levels, hairline, single
//!   canonical Mode row with side flyout, Speed row, and inline switches.
//!
//! Every size is written as its pixels at the default 14 px text and laid out in rems
//! (`rems_from_px`), so the whole card scales with the app's text size (topic 6 B).

use gpui::{AnyElement, FontWeight, canvas, relative};
use ui::{Chip, HighlightedLabel, KeyBinding, Tooltip, prelude::*};

use crate::agent_icons::agent_logo_or;
use crate::agent_view::PickFavorite;
use crate::agent_view::subthreads::working_tooltip;
use crate::app_settings::AppSettingsStore;
use crate::controls::{AgentIcon, account_color};
use crate::quick_loading::loading_line;
use crate::status_marks::render_working_dot;

use super::data::{FavoriteEntry, SearchMatch};
use super::*;

mod controls;

// The picker's sizes in pixels at the default text size; `sized` turns them into rems.
pub(super) const CARD_WIDTH: f32 = 496.;
const CARD_HEIGHT: f32 = 316.;
/// What a narrow window keeps free on either side of it.
const WINDOW_MARGIN: Pixels = px(8.);
/// The card's and the flyout's corners.
pub(super) const CARD_RADIUS: f32 = 10.;
/// Every row's, Effort row's and rail tile's corners.
pub(super) const ROW_RADIUS: f32 = 7.;
const RAIL_WIDTH: f32 = 40.;
const TILE_SIZE: f32 = 32.;
const MANAGE_SIZE: f32 = 28.;
pub(super) const RIGHT_COL_WIDTH: f32 = 176.;
pub(super) const HEADER_HEIGHT: f32 = 36.;
pub(super) const HEADER_PADDING: f32 = 10.;
/// Model rows, Effort rows and the one-line Mode, Speed and switch rows.
pub(super) const ROW_HEIGHT: f32 = 28.;
pub(super) const ROW_PADDING: f32 = 8.;
pub(super) const LIST_PADDING: f32 = 6.;
pub(super) const LIST_GAP: f32 = 1.;
const LABEL_HEIGHT: f32 = 22.;

/// A size in pixels at the default text size, in rems.
pub(super) fn sized(pixels: f32) -> Rems {
    rems_from_px(pixels)
}

/// The picker's secondary text: headings, labels, keys and descriptions (topic 1 B).
pub(super) fn secondary_size() -> LabelSize {
    LabelSize::Custom(sized(11.))
}

/// The one check that marks every chosen thing: model, Effort level and flyout choice.
pub(super) fn accent_check() -> Icon {
    Icon::new(IconName::Check)
        .size(IconSize::XSmall)
        .color(Color::Accent)
}

/// A muted 22 px heading over a group: the model list's older models, the right column's
/// Mode and Speed.
pub(super) fn menu_heading(label: impl Into<SharedString>) -> gpui::Div {
    div()
        .px(sized(ROW_PADDING))
        .pt(sized(4.))
        .h(sized(LABEL_HEIGHT))
        .flex()
        .items_center()
        .child(
            Label::new(label.into())
                .size(secondary_size())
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
    fn target_icon(&self, target: &PickerTarget, cx: &App) -> AnyElement {
        let icon = agent_logo_or(&target.agent_id, IconName::Sparkle, Color::Muted, cx);
        // The standard 16 px, in the rail's tiles and the rows alike (round 6, topic 2 B).
        let size = IconSize::Medium;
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
            "Remove from Favorites"
        } else {
            "Add to Favorites"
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

    /// Left 40 px icon rail: Favorites star, hairline, scrollable account/agent icons with
    /// right-edge accent active bar, and quiet ⚙ Manage Models pinned at bottom.
    fn render_rail(&self, cx: &mut Context<Self>) -> AnyElement {
        let target_tabs: Vec<AnyElement> = (0..self.targets.len())
            .map(|index| self.render_rail_target(index, cx))
            .collect();
        let terminal_tile = self
            .pick_terminal
            .is_some()
            .then(|| self.render_rail_terminal(cx));
        let colors = cx.theme().colors();
        let fav_count = self.favorites.len();
        let fav_active = !self.search_active(cx) && self.active_tab == PickerTab::Favorites;

        let favorites_tab =
            div()
                .id("picker-tab-favorites")
                .debug_selector(|| "picker-tab-favorites".into())
                .relative()
                .size(sized(TILE_SIZE))
                .flex_none()
                .rounded(sized(ROW_RADIUS))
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
                            .right(sized(2.))
                            .top(sized(6.))
                            .bottom(sized(6.))
                            .w(sized(2.5))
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
                .tooltip(Tooltip::text(if cx.platform_info().is_mac() {
                    "Favorites (⌘1–⌘9)"
                } else {
                    "Favorites (Ctrl+1–Ctrl+9)"
                }))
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
                .size(sized(MANAGE_SIZE))
                .rounded(sized(ROW_RADIUS))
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
            .w(sized(RAIL_WIDTH))
            .h_full()
            .flex_none()
            .items_center()
            .bg(colors.surface_background)
            .border_r_1()
            .border_color(colors.border)
            .pt(sized(5.))
            .pb(sized(6.))
            .px(sized(4.))
            .gap(sized(2.))
            .child(favorites_tab)
            .child(div().w(sized(23.)).h_px().my(sized(3.)).bg(colors.border))
            .child(
                v_flex()
                    .id("model-picker-rail-targets")
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .items_center()
                    .overflow_y_scroll()
                    .track_scroll(&self.rail_scroll)
                    .gap(sized(2.))
                    .children(target_tabs),
            )
            .when_some(terminal_tile, |rail, tile| {
                rail.child(div().w(sized(23.)).h_px().my(sized(3.)).bg(colors.border))
                    .child(tile)
            })
            .children(manage_button)
            .into_any_element()
    }

    /// The rail's Terminal tile (design/skills-sharing topic 4 A): a click replaces the
    /// draft with the user's shell in the project's folder.
    fn render_rail_terminal(&self, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors();
        div()
            .id("model-picker-rail-terminal")
            .debug_selector(|| "picker-terminal".into())
            .size(sized(TILE_SIZE))
            .flex_none()
            .rounded(sized(ROW_RADIUS))
            .cursor_pointer()
            .flex()
            .items_center()
            .justify_center()
            .hover(|style| style.bg(colors.element_hover))
            .child(
                Icon::new(IconName::Terminal)
                    .size(IconSize::Medium)
                    .color(Color::Muted),
            )
            .tooltip(Tooltip::text("Terminal in the project's folder"))
            .on_click(cx.listener(|this, _, window, cx| this.start_terminal(window, cx)))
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
        let is_composers = target.is_current;
        let current_selector = format!(
            "picker-target-current-{}-{account_selector}",
            target.agent_id.0
        );

        let label = crate::privacy::mask_emails_in(&target.label(), cx);
        let tooltip: SharedString = if working > 0 {
            format!("{label} · {}", working_tooltip(working)).into()
        } else {
            label.into()
        };

        div()
            .id(("model-picker-rail-target", index))
            .debug_selector(move || selector)
            .relative()
            .size(sized(TILE_SIZE))
            .flex_none()
            .rounded(sized(ROW_RADIUS))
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
                        .right(sized(2.))
                        .top(sized(6.))
                        .bottom(sized(6.))
                        .w(sized(2.5))
                        .rounded_full()
                        .bg(colors.text_accent),
                )
            })
            .child(self.target_icon(&target, cx))
            .when(working > 0, |tab| {
                tab.child(
                    div()
                        .absolute()
                        .top(sized(4.))
                        .left(sized(4.))
                        .debug_selector(move || working_selector)
                        .child(render_working_dot(cx)),
                )
            })
            // The composer's own agent and account carry a ring, so it's found again after
            // browsing other tabs; a dot there already means a thread is working.
            .when(is_composers, |tab| {
                tab.child(
                    div()
                        .debug_selector(move || current_selector)
                        .absolute()
                        .inset_0()
                        .rounded(sized(ROW_RADIUS))
                        .border_1()
                        .border_color(colors.text_accent.opacity(0.6)),
                )
            })
            .tooltip(Tooltip::text(tooltip))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.select_tab(PickerTab::Target(index), window, cx)
            }))
            .into_any_element()
    }

    /// Top 36 px borderless search bar over a hairline (topic 5 B), aligned with the right
    /// column's header.
    fn render_search_row(&self, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors();
        let has_query = self.search_active(cx);
        h_flex()
            .debug_selector(|| "model-picker-search".into())
            .h(sized(HEADER_HEIGHT))
            .flex_none()
            .px(sized(HEADER_PADDING))
            .items_center()
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .gap_2()
                    .items_center()
                    .border_b_1()
                    .border_color(colors.border)
                    .text_size(sized(12.))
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
                                .tooltip(Tooltip::text("Clear Search"))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.clear_search(cx);
                                    this.selected_index = this.first_highlight_for_tab();
                                    this.scroll_selected_into_view(cx);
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

        let row_id =
            SharedString::from(format!("model-picker-favorite-{target_index}-{}", model.0));
        let row = h_flex()
            .id(row_id)
            .group("picker-row")
            .h(sized(ROW_HEIGHT))
            .px(sized(ROW_PADDING))
            .gap(sized(8.))
            .rounded(sized(ROW_RADIUS))
            .cursor_grab()
            .when(is_selected, |row| row.bg(colors.element_hover))
            .when(!is_selected, |row| {
                row.hover(|style| style.bg(colors.element_hover))
            })
            .child(self.target_icon(target, cx))
            .child(
                h_flex()
                    .min_w_0()
                    .gap_1p5()
                    .child(
                        div().min_w_0().child(
                            Label::new(favorite.name.clone())
                                .size(LabelSize::Small)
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
            .when(favorite.takes_images == Some(false), |row| {
                row.child(no_image_mark(target_index, &model))
            })
            .child(self.star_button(target_index, model.clone(), true, false, cx))
            .when(index < 9, |row| {
                row.child(
                    KeyBinding::for_action(&PickFavorite(index), cx)
                        .size(sized(11.))
                        .color(Color::Muted),
                )
            })
            .tooltip(Tooltip::text(format!(
                "{} · {}",
                favorite.name,
                crate::privacy::mask_emails_in(&target.label(), cx)
            )))
            .on_click(cx.listener(move |this, _, window, cx| {
                // The highlight follows the pick, not only the ✓.
                this.selected_index = Some(index);
                this.choose_model(target_index, model.clone(), window, cx);
                cx.notify();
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
        let tooltip_name = model.full_name();
        let is_favorite = self.favorite_for(target, &value).is_some();
        let star = self.star_button(target, value.clone(), is_favorite, is_favorite, cx);
        let selector = format!("picker-model-{target}-{}", value.0);

        let row_id = SharedString::from(format!("model-picker-model-{target}-{}", value.0));
        let row = h_flex()
            .id(row_id)
            .group("picker-row")
            .h(sized(ROW_HEIGHT))
            .px(sized(ROW_PADDING))
            .gap(sized(8.))
            .rounded(sized(ROW_RADIUS))
            .cursor_pointer()
            .when(is_selected, |row| row.bg(hover_bg))
            .when(!is_selected, |row| {
                row.hover(move |style| style.bg(hover_bg))
            })
            .child(self.target_icon(target_info, cx))
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_1p5()
                    .child(
                        div()
                            .when(model.suffix.is_some(), |this| this.flex_none())
                            .when(model.suffix.is_none(), |this| this.min_w_0())
                            .child(
                                Label::new(model.name.clone())
                                    .size(LabelSize::Small)
                                    .weight(if is_current {
                                        FontWeight::MEDIUM
                                    } else {
                                        FontWeight::NORMAL
                                    })
                                    .when(model.is_hidden, |label| label.color(Color::Placeholder))
                                    .truncate(),
                            ),
                    )
                    .when_some(model.suffix.clone(), |row, suffix| {
                        row.child(
                            div().min_w_0().child(
                                Label::new(suffix)
                                    .size(secondary_size())
                                    .color(Color::Muted)
                                    .truncate(),
                            ),
                        )
                    })
                    .when(is_current, |row| {
                        row.child(
                            div()
                                .debug_selector(|| "picker-checked".into())
                                .child(accent_check()),
                        )
                    })
                    .when(model.is_hidden, |row| {
                        row.child(
                            Chip::new("Hidden")
                                .label_size(secondary_size())
                                .label_color(Color::Muted),
                        )
                    }),
            )
            .when(model.takes_images == Some(false), |row| {
                row.child(no_image_mark(target, &value))
            })
            .child(star)
            .tooltip(Tooltip::text(tooltip_name))
            .on_click(cx.listener(move |this, _, window, cx| {
                // The highlight follows the pick, not only the ✓.
                this.selected_index = Some(index);
                this.choose_model(target, value.clone(), window, cx);
                cx.notify();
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
                .size(LabelSize::Small)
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
                .size(LabelSize::Small)
                .truncate()
                .into_any_element()
        };
        let selector = format!("picker-model-{target_index}-{}", value.0);

        let row_id = SharedString::from(format!("model-picker-search-{target_index}-{}", value.0));
        let row = h_flex()
            .id(row_id)
            .group("picker-row")
            .h(sized(ROW_HEIGHT))
            .px(sized(ROW_PADDING))
            .gap(sized(8.))
            .rounded(sized(ROW_RADIUS))
            .cursor_pointer()
            .when(is_selected, |row| row.bg(colors.element_hover))
            .when(!is_selected, |row| {
                row.hover(|style| style.bg(colors.element_hover))
            })
            .child(self.target_icon(target, cx))
            .child(
                h_flex()
                    .min_w_0()
                    .gap_1p5()
                    .child(div().min_w_0().child(name_label))
                    .when_some(model.suffix.clone(), |row, suffix| {
                        row.child(
                            Label::new(suffix)
                                .size(secondary_size())
                                .color(Color::Muted)
                                .truncate(),
                        )
                    })
                    .when(is_current, |row| row.child(accent_check()))
                    .when(model.is_hidden, |row| {
                        row.child(
                            Chip::new("Hidden")
                                .label_size(secondary_size())
                                .label_color(Color::Muted),
                        )
                    }),
            )
            .child(div().flex_1())
            .when(model.takes_images == Some(false), |row| {
                row.child(no_image_mark(target_index, &value))
            })
            .child({
                let row_label = target.row_label();
                let mut whose = h_flex()
                    .justify_end()
                    .debug_selector(move || format!("picker-match-account-{index}"))
                    .min_w(sized(48.))
                    .max_w(relative(0.4))
                    .child(crate::privacy::blur_if_email(
                        format!("model-picker-row-{index}-{target_index}"),
                        &row_label,
                        Label::new(row_label.clone())
                            .size(secondary_size())
                            .color(Color::Muted)
                            .truncate(),
                        cx,
                    ));
                // The model's name keeps its room first: it's what tells the rows apart.
                whose.style().flex_shrink = Some(100.);
                whose
            })
            .child(self.star_button(target_index, value.clone(), is_favorite, is_favorite, cx))
            .tooltip(Tooltip::text(format!(
                "{} · {}",
                model.full_name(),
                crate::privacy::mask_emails_in(&target.label(), cx)
            )))
            .on_click(cx.listener(move |this, _, window, cx| {
                // The highlight follows the pick, not only the ✓.
                this.selected_index = Some(index);
                this.choose_model(target_index, value.clone(), window, cx);
                cx.notify();
            }));

        div()
            .relative()
            .debug_selector(move || selector)
            .child(row)
            .into_any_element()
    }

    /// In place of the models of an agent that hasn't listed any: moves the thread to it, to log
    /// in there or to start it.
    fn render_agent_row(&self, target: usize, cx: &mut Context<Self>) -> AnyElement {
        let hover_bg = cx.theme().colors().element_hover;
        let info = &self.targets[target];
        let words = if self.needs_login(target, cx) {
            format!("Log In to {}", info.agent_name)
        } else {
            format!("Start with {}", info.agent_name)
        };
        h_flex()
            .id(("model-picker-agent", target))
            .debug_selector(move || format!("picker-agent-{target}"))
            .h(sized(ROW_HEIGHT))
            .px(sized(ROW_PADDING))
            .gap(sized(8.))
            .rounded(sized(ROW_RADIUS))
            .cursor_pointer()
            .hover(move |style| style.bg(hover_bg))
            .child(self.target_icon(info, cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(Label::new(words).size(LabelSize::Small).truncate()),
            )
            .on_click(cx.listener(move |this, _, window, cx| this.choose_agent(target, window, cx)))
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
                let selected = self
                    .selected_index
                    .map(|index| index.min(matches.len() - 1));
                for (index, entry) in matches.iter().enumerate() {
                    list_rows.push(self.render_search_match_row(
                        index,
                        entry,
                        selected == Some(index),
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
                        let selected = self
                            .selected_index
                            .map(|index| index.min(favorites.len() - 1));
                        for (index, favorite) in favorites.iter().enumerate() {
                            list_rows.push(self.render_favorite_row(
                                index,
                                favorite,
                                selected == Some(index),
                                cx,
                            ));
                        }
                    }
                }
                PickerTab::Target(target) => {
                    let data = self.target_data(target);
                    let models = &data.models;
                    if self.offers_agent(target) {
                        list_rows.push(self.render_agent_row(target, cx));
                    } else if models.is_empty() {
                        let is_loading = self.is_reading_offers(target);
                        list_rows.push(
                            div()
                                .when(is_loading, |row| {
                                    row.debug_selector(|| "picker-models-loading".into())
                                })
                                .px_3()
                                .py_3()
                                .child(if is_loading {
                                    loading_line("Loading models…").into_any_element()
                                } else {
                                    Label::new("Models load when this agent starts")
                                        .size(LabelSize::Small)
                                        .color(Color::Muted)
                                        .into_any_element()
                                })
                                .into_any_element(),
                        );
                    } else {
                        list_selector = Some(format!("picker-models-{target}"));
                        // Another agent's default model isn't the composer's: no ✓ there.
                        let current = data
                            .current_model
                            .as_ref()
                            .filter(|_| self.targets[target].is_current);
                        let selected = self.selected_index.map(|index| index.min(models.len() - 1));
                        let mut heading: Option<Option<SharedString>> = None;
                        for (index, model) in models.iter().enumerate() {
                            if model.group.is_some() && heading.as_ref() != Some(&model.group) {
                                heading = Some(model.group.clone());
                                let heading_selector = format!(
                                    "picker-heading-{}",
                                    model.group.clone().unwrap_or_default()
                                );
                                list_rows.push(
                                    menu_heading(model.group.clone().unwrap_or_default())
                                        .debug_selector(move || heading_selector)
                                        .into_any_element(),
                                );
                            }
                            let is_current = current == Some(&model.value);
                            list_rows.push(self.render_model_row(
                                target,
                                index,
                                model,
                                is_current,
                                selected == Some(index),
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
            .p(sized(LIST_PADDING))
            .gap(sized(LIST_GAP))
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

/// The muted crossed-out image every row of a no-images model carries, in all three lists.
fn no_image_mark(target: usize, value: &acp::SessionConfigValueId) -> impl IntoElement {
    let id = SharedString::from(format!("picker-no-images-{target}-{}", value.0));
    div()
        .id(id)
        .debug_selector({
            let value = value.clone();
            move || format!("picker-no-images-{}", value.0)
        })
        .child(
            Icon::from_path("icons/image_off.svg")
                .size(IconSize::Custom(sized(11.)))
                .color(Color::Muted),
        )
        .tooltip(Tooltip::text("Takes no images"))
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

#[cfg(test)]
thread_local! {
    static RENDERS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// How many times pickers on this test's thread were drawn: every frame that shows one draws
/// it again.
#[cfg(test)]
pub(crate) fn renders_for_test() -> usize {
    RENDERS.with(std::cell::Cell::get)
}

impl Render for ModelPicker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(test)]
        RENDERS.with(|renders| renders.set(renders.get() + 1));
        *self.flyout_bounds.borrow_mut() = None;
        // `row_bounds` keeps the rows' bounds from the last frame: they're painted after this
        // render, and the open flyout reads its row's here to sit beside it.

        let mut context = KeyContext::new_with_defaults(cx.platform_info().os);
        context.add(KEY_CONTEXT);

        let card = h_flex()
            .id("model-picker")
            .debug_selector(|| "model-picker".into())
            .w(sized(CARD_WIDTH))
            // In a narrow window the list gives way, between the rail and the settings.
            .max_w(window.viewport_size().width - WINDOW_MARGIN * 2.)
            .h(sized(CARD_HEIGHT))
            .items_stretch()
            .elevation_3(cx)
            .rounded(sized(CARD_RADIUS))
            .overflow_hidden()
            .child(self.render_rail(cx))
            .child(self.render_middle_column(cx))
            .child(self.render_right_column(window, cx));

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
