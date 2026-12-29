//! The 3-column model picker (`design/model-picker-5`, sized by `design/model-picker-6`):
//! - Left 40 px icon rail: Favorites star + every agent/account with colored square tiles for
//!   multi-account agents, right-edge accent active bar, and quiet ⚙ Manage Models at bottom.
//! - Middle column: cross-agent search over a hairline and scrollable 28 px models (zero usage).
//! - Right 176 px docked column (`controls`): Thinking radio levels, hairline, single
//!   canonical Mode row with side flyout, Speed row, and inline switches.
//!
//! Every size is written as its pixels at the default 14 px text and laid out in rems
//! (`rems_from_px`), so the whole card scales with the app's text size (topic 6 B).

use gpui::{AnyElement, FontWeight, canvas, relative};
use ui::{Chip, HighlightedLabel, Tooltip, prelude::*};

use crate::agent_icons::agent_logo_or;
use crate::agent_view::PickFavorite;
use crate::agent_view::subthreads::working_tooltip;
use crate::app_settings::AppSettingsStore;
use crate::controls::{AgentIcon, account_fill_color};
use crate::quick_loading::loading_line;
use crate::status_marks::CornerMark;

use super::data::FavoriteEntry;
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

/// The key of the favorite at `index`, ⌘1–⌘9 on a Mac, as plain muted text (topic 5 B).
fn favorite_key(index: usize, focus: &FocusHandle, cx: &App) -> impl IntoElement + use<> {
    div().flex_none().child(
        ui::KeyBinding::for_action_in(&PickFavorite(index), focus, cx)
            .style(ui::KeyBindingStyle::Label)
            .size(sized(11.))
            .color(Color::Muted),
    )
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

/// Which of the three lists a row is in.
#[derive(Clone, Copy, PartialEq, Eq)]
enum RowList {
    Favorites,
    /// One agent's, on its tab.
    Agent,
    Search,
}

/// A square of the rail: the open tab's is filled, with the accent bar at its right.
fn rail_tile(id: impl Into<gpui::ElementId>, is_active: bool, cx: &App) -> gpui::Stateful<Div> {
    let colors = cx.theme().colors();
    let hover = colors.element_hover;
    div()
        .id(id)
        .relative()
        .size(sized(TILE_SIZE))
        .flex_none()
        .rounded(sized(ROW_RADIUS))
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_center()
        .when(!is_active, |tile| tile.hover(move |style| style.bg(hover)))
        .when(is_active, |tile| {
            tile.bg(colors.element_selected).child(
                div()
                    .absolute()
                    .right(sized(2.))
                    .top(sized(6.))
                    .bottom(sized(6.))
                    .w(sized(2.5))
                    .rounded_full()
                    .bg(colors.border_focused),
            )
        })
}

impl ModelPicker {
    /// Target icon (`design/model-picker-5`, topic 5 C): white brand glyph inside a colored
    /// rounded square for multi-account agents, or the agent's full-color logo otherwise.
    fn target_icon(&self, target: &PickerTarget, cx: &App) -> AnyElement {
        let icon = agent_logo_or(&target.agent_id, IconName::Sparkle, Color::Muted, cx);
        // The standard 16 px, in the rail's tiles and the rows alike (round 6, topic 2 B).
        let size = IconSize::Medium;
        if target.multi_account {
            let color = target.color.as_deref().and_then(account_fill_color);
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
            rail_tile("picker-tab-favorites", fav_active, cx)
                .debug_selector(|| "picker-tab-favorites".into())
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
                .tooltip(Tooltip::for_action_title_in(
                    "Favorites",
                    &PickFavorite(0),
                    &self.search.focus_handle(cx),
                ))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.select_tab(PickerTab::Favorites, window, cx)
                }));

        let manage_target = self.options_target(cx);
        let manage_button = manage_target.map(|target| {
            let selector = format!("picker-manage-{target}");
            rail_tile(("model-picker-manage", target), false, cx)
                .debug_selector(move || selector)
                .size(sized(MANAGE_SIZE))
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
            // The list clips a tile it has no room for, its outline first.
            .px(sized(3.))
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
        rail_tile("model-picker-rail-terminal", false, cx)
            .debug_selector(|| "picker-terminal".into())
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

        let group = SharedString::from(format!("picker-rail-{index}"));
        let rail = colors.surface_background;
        let mark = if is_active {
            CornerMark::working(rail.blend(colors.element_selected))
        } else {
            CornerMark::working(rail).hovered(group.clone(), colors.element_hover)
        };
        rail_tile(("model-picker-rail-target", index), is_active, cx)
            .group(group)
            .debug_selector(move || selector)
            .child(
                div()
                    .relative()
                    .flex_none()
                    .child(self.target_icon(&target, cx))
                    .when(working > 0, |icon| {
                        icon.child(mark.selector(working_selector))
                    }),
            )
            // The composer's own agent and account carry a ring, so it's found again after
            // browsing other tabs; its icon's mark already means a thread is working.
            .when(is_composers, |tab| {
                tab.child(
                    div()
                        .debug_selector(move || current_selector)
                        .absolute()
                        .inset_0()
                        .rounded(sized(ROW_RADIUS))
                        .border_1()
                        .border_color(colors.border_focused.opacity(0.6)),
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

    /// A row of [`Self::render_list_row`]'s, dragged onto another to reorder the favorites.
    fn render_favorite_row(
        &self,
        index: usize,
        favorite: &FavoriteEntry,
        is_selected: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let drop_color = cx.theme().colors().drop_target_background;
        let drop_target = favorite.favorite.clone();
        let model = PickerModel {
            group: None,
            value: favorite.value.clone(),
            name: favorite.name.clone(),
            suffix: None,
            takes_images: favorite.takes_images,
            is_hidden: false,
        };
        self.render_list_row(
            RowList::Favorites,
            index,
            favorite.target,
            &model,
            &[],
            is_selected,
            cx,
        )
        .id(("model-picker-favorite-row", index))
        .on_drag(
            DraggedFavorite {
                favorite: favorite.favorite.clone(),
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
        .into_any_element()
    }

    /// A model in any of the lists: its agent's icon, its name, what's marked on it, and its
    /// star. `positions` are the letters of its name a search found.
    fn render_list_row(
        &self,
        list: RowList,
        index: usize,
        target_index: usize,
        model: &PickerModel,
        positions: &[usize],
        is_selected: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let hover = cx.theme().colors().element_hover;
        let target = &self.targets[target_index];
        let value = model.value.clone();
        // Another agent's default model isn't the composer's: no ✓ there.
        let is_current = target.is_current
            && self.target_data(target_index).current_model.as_ref() == Some(&value);
        let (id, selector) = match list {
            RowList::Favorites => ("favorite", format!("picker-favorite-{index}")),
            RowList::Agent => ("model", format!("picker-model-{target_index}-{}", value.0)),
            RowList::Search => ("search", format!("picker-model-{target_index}-{}", value.0)),
        };
        let mut tooltip = model.full_name();
        if list != RowList::Agent {
            let label = crate::privacy::mask_emails_in(&target.label(), cx);
            tooltip = format!("{tooltip} · {label}").into();
        }
        let is_favorite =
            list == RowList::Favorites || self.favorite_for(target_index, &value).is_some();
        // On Favorites every row has one, so it waits for the pointer.
        let shows_star = is_favorite && list != RowList::Favorites;
        let name = HighlightedLabel::new(model.name.clone(), positions.to_vec())
            .size(LabelSize::Small)
            .weight(if is_current {
                FontWeight::MEDIUM
            } else {
                FontWeight::NORMAL
            })
            .when(model.is_hidden, |label| label.color(Color::Placeholder))
            .truncate();
        let whose = (list == RowList::Search).then(|| {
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
        });
        let row = h_flex()
            .id(SharedString::from(format!(
                "model-picker-{id}-{target_index}-{}",
                value.0
            )))
            .group("picker-row")
            .h(sized(ROW_HEIGHT))
            .px(sized(ROW_PADDING))
            .gap(sized(8.))
            .rounded(sized(ROW_RADIUS))
            .map(|row| match list {
                RowList::Favorites => row.cursor_grab(),
                RowList::Agent | RowList::Search => row.cursor_pointer(),
            })
            .when(is_selected, |row| row.bg(hover))
            .when(!is_selected, |row| row.hover(move |style| style.bg(hover)))
            .child(self.target_icon(target, cx))
            .child(
                h_flex()
                    .flex_auto()
                    .min_w_0()
                    .gap_1p5()
                    // Beside a sidekick the name keeps its width: that gives way first.
                    .child(
                        div()
                            .map(|label| match model.suffix {
                                Some(_) => label.flex_none(),
                                None => label.min_w_0(),
                            })
                            .child(name),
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
                row.child(no_image_mark(target_index, &value))
            })
            .children(whose)
            .child(self.star_button(target_index, value.clone(), is_favorite, shows_star, cx))
            .when(list == RowList::Favorites && index < 9, |row| {
                row.child(favorite_key(index, &self.search.focus_handle(cx), cx))
            })
            .tooltip(Tooltip::text(tooltip))
            .on_click(cx.listener(move |this, _, window, cx| {
                // The highlight follows the pick, not only the ✓.
                this.selected_index = Some(index);
                this.choose_model(target_index, value.clone(), window, cx);
                cx.notify();
            }));
        div().relative().debug_selector(move || selector).child(row)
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
                            Label::new(crate::controls::NO_MATCHES)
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
                    let row = self.render_list_row(
                        RowList::Search,
                        index,
                        entry.target,
                        &entry.model,
                        &entry.positions,
                        selected == Some(index),
                        cx,
                    );
                    list_rows.push(row.into_any_element());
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
                        list_rows.extend(self.read_failure(target).map(|error| {
                            let error = format!(
                                "Couldn't start {}: {error}",
                                self.targets[target].agent_name
                            );
                            div()
                                .debug_selector(|| "picker-read-failure".into())
                                .px_3()
                                .py_1()
                                .child(Label::new(error).size(LabelSize::Small).color(Color::Muted))
                                .into_any_element()
                        }));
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
                                    Label::new(self.no_models_line(target, cx))
                                        .size(LabelSize::Small)
                                        .color(Color::Muted)
                                        .into_any_element()
                                })
                                .into_any_element(),
                        );
                    } else {
                        list_selector = Some(format!("picker-models-{target}"));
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
                            let row = self.render_list_row(
                                RowList::Agent,
                                index,
                                target,
                                model,
                                &[],
                                selected == Some(index),
                                cx,
                            );
                            list_rows.push(row.into_any_element());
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
            Icon::new(IconName::ImageOff)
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
