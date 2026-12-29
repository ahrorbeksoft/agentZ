//! Settings with the phone chrome (`design/mobile-view`, topic 12 A): a root list of grouped
//! cards, and pushed pages with a back control and the left-edge swipe.

use gpui::{AnyElement, Context, FontWeight, Window};
use ui::prelude::*;
use ui::utils::calculate_contrast_ratio;
use ui::{WithScrollbar as _, rems_from_px};

use super::header::PageHeader;
use super::nav::{PAGES, ProjectPage, is_listed, settings_nav_id};
use super::{Section, SettingsPage, SettingsPageEvent};
use crate::controls::avatar;
use crate::edge_swipe::{self, edge_swipe_layer, render_edge_swipe};
use crate::project_info::render_project_icon;
use crate::responsive::SafeAreaInsets;
use crate::user_account::UserAccountStore;

impl SettingsPage {
    /// The root list: the account card first when an account store exists, then the settings
    /// pages and projects as grouped cards.
    pub(super) fn render_phone_root_page(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors().clone();
        let account_store = UserAccountStore::try_global(cx);
        let show_account_card = account_store.is_some() && self.search.shows(Section::Account);
        let mut groups = Vec::new();
        if show_account_card && let Some(store) = account_store {
            groups.push(self.render_phone_account_card(store, cx));
        }
        let mut index = 0;
        for (heading, pages) in PAGES {
            // A page's color is its place's in the whole list, whatever a search leaves out.
            let first_index = index;
            index += pages.len();
            let pages: Vec<_> = pages
                .iter()
                .zip(first_index..)
                .filter(|((_, _, section), _)| {
                    is_listed(*section)
                        && self.search.shows(*section)
                        && !(show_account_card && *section == Section::Account)
                })
                .collect();
            if pages.is_empty() {
                continue;
            }
            let mut rows = Vec::new();
            for ((label, icon, section), index) in pages {
                rows.push(self.render_phone_nav_row(
                    SharedString::new_static(label),
                    Some(*icon),
                    None,
                    *section,
                    index,
                    cx,
                ));
            }
            groups.push(render_phone_group(heading, rows, cx));
        }
        let projects: Vec<ProjectPage> = self
            .project_pages(cx)
            .into_iter()
            .filter(|page| self.search.shows(page.section))
            .collect();
        if !projects.is_empty() {
            let mut rows = Vec::new();
            for page in projects {
                let icon = render_project_icon(page.machine, &page.project, px(16.), cx);
                rows.push(self.render_phone_nav_row(
                    page.title,
                    None,
                    Some(icon),
                    page.section,
                    0,
                    cx,
                ));
            }
            groups.push(render_phone_group("Projects", rows, cx));
        }

        v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .bg(colors.editor_background)
            .child(
                h_flex()
                    .debug_selector(|| "mobile-settings-root-header".into())
                    .h(px(52.))
                    .flex_none()
                    .w_full()
                    .px_2()
                    .border_b_1()
                    .border_color(colors.border)
                    .bg(colors.panel_background)
                    .child(
                        div()
                            .id("mobile-settings-close")
                            .debug_selector(|| "mobile-settings-close".into())
                            .size(crate::responsive::TOUCH_TARGET_MIN)
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(SettingsPageEvent::Close)))
                            .child(
                                Icon::new(IconName::ChevronLeft)
                                    .size(ui::IconSize::Custom(rems_from_px(20_f32)))
                                    .color(Color::Accent),
                            ),
                    )
                    .child(
                        div().flex_1().min_w_0().flex().justify_center().child(
                            Label::new("Settings")
                                .size(LabelSize::Custom(rems_from_px(16_f32)))
                                .weight(FontWeight::SEMIBOLD),
                        ),
                    )
                    .child(div().size(crate::responsive::TOUCH_TARGET_MIN).flex_none()),
            )
            .child(
                div()
                    .w_full()
                    .flex_none()
                    .px_4()
                    .py_2()
                    .bg(colors.panel_background)
                    .child(self.render_phone_search_box(cx)),
            )
            .child(if self.shows_no_results() {
                self.render_no_results()
            } else {
                div()
                    .id("settings-nav-scroll")
                    .flex_1()
                    .min_h_0()
                    .child(
                        v_flex()
                            .id("settings-nav")
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(&self.nav_scroll)
                            .pb(px(16.) + SafeAreaInsets::current().bottom)
                            .children(groups),
                    )
                    .vertical_scrollbar_for(&self.nav_scroll, window, cx)
                    .into_any_element()
            })
            .into_any_element()
    }

    /// The account row's card. Signed in it carries the same picture as the phone
    /// header's avatar; signed out, a person icon and the sign-in invitation.
    fn render_phone_account_card(
        &self,
        store: gpui::Entity<UserAccountStore>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors().clone();
        let account = store.read(cx);
        let signed_in = account.is_signed_in();
        let username = account.username().unwrap_or_default().to_string();
        let status_label =
            crate::settings_page::sync_status_short(account.status(), account.last_synced_at());
        let avatar = if signed_in {
            avatar(&username, None, px(44.), cx)
        } else {
            div()
                .size(px(44.))
                .rounded_full()
                .border_1()
                .border_color(colors.border)
                .flex()
                .items_center()
                .justify_center()
                .child(
                    Icon::new(IconName::Person)
                        .size(IconSize::Medium)
                        .color(Color::Muted),
                )
                .into_any_element()
        };
        let title = if signed_in {
            username
        } else {
            "Sign In".into()
        };
        let detail = if signed_in {
            format!("Signed in · {status_label}")
        } else {
            "Sync machines and settings".into()
        };
        div()
            .id("settings-nav-account")
            .debug_selector(|| "settings-account-card".into())
            .mx_4()
            .mt_3()
            .rounded(px(12.))
            .border_1()
            .border_color(colors.border)
            .bg(colors.elevated_surface_background)
            .p_3()
            .cursor_pointer()
            .on_click(cx.listener(|this, _, window, cx| this.select(Section::Account, window, cx)))
            .child(
                h_flex()
                    .debug_selector(|| "settings-nav-account".into())
                    .w_full()
                    .gap_3()
                    .items_center()
                    .child(avatar)
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(2.))
                            .child(
                                Label::new(title)
                                    .size(LabelSize::Custom(rems_from_px(15_f32)))
                                    .weight(FontWeight::SEMIBOLD)
                                    .truncate(),
                            )
                            .child(
                                Label::new(detail)
                                    .size(LabelSize::Custom(rems_from_px(12_f32)))
                                    .color(Color::Muted)
                                    .truncate(),
                            ),
                    )
                    .child(
                        Icon::new(IconName::ChevronRight)
                            .size(IconSize::Small)
                            .color(Color::Muted),
                    ),
            )
            .into_any_element()
    }

    /// One settings row in a phone group card. Fixed pages sit behind colored tiles; projects
    /// carry their own icon without one.
    fn render_phone_nav_row(
        &self,
        label: SharedString,
        icon: Option<IconName>,
        icon_element: Option<AnyElement>,
        section: Section,
        color_index: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let leading = if let Some(icon) = icon {
            let tile = cx
                .theme()
                .players()
                .color_for_participant(color_index as u32)
                .cursor;
            div()
                .size(px(28.))
                .rounded(px(7.))
                .bg(tile)
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    Icon::new(icon)
                        .size(ui::IconSize::Custom(rems_from_px(16_f32)))
                        .color(Color::Custom(icon_on(tile))),
                )
                .into_any_element()
        } else {
            div()
                .size(px(28.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .children(icon_element)
                .into_any_element()
        };
        let id = settings_nav_id(section);
        let pressed = cx.theme().colors().element_active;
        h_flex()
            .id(id.clone())
            .active(move |style| style.bg(pressed))
            .debug_selector(move || id.to_string())
            .h(px(48.))
            .flex_none()
            .w_full()
            .px_3()
            .gap_3()
            .items_center()
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, window, cx| this.select(section, window, cx)))
            .child(leading)
            .child(
                div().flex_1().min_w_0().child(
                    Label::new(label)
                        .size(LabelSize::Custom(rems_from_px(15_f32)))
                        .truncate(),
                ),
            )
            .child(
                Icon::new(IconName::ChevronRight)
                    .size(IconSize::XSmall)
                    .color(Color::Muted),
            )
            .into_any_element()
    }

    /// A pushed settings page: its own phone header, then the page, with the edge swipe back
    /// over the root list, or over the bar of the page Back goes to: the page itself isn't
    /// there until Back changes to it.
    pub(super) fn render_phone_detail_page(
        &mut self,
        header: PageHeader,
        content: AnyElement,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors().clone();
        let last = header.crumbs.last().map(|crumb| crumb.label.clone());
        let linked_back = header.crumbs[..header.crumbs.len().saturating_sub(1)]
            .iter()
            .rev()
            .find_map(|crumb| {
                crumb
                    .link
                    .clone()
                    .map(|(_, back)| (crumb.label.clone(), back))
            });
        self.mobile_linked_pages = header.crumbs[..header.crumbs.len().saturating_sub(1)]
            .iter()
            .filter(|crumb| crumb.link.is_some())
            .count();
        self.mobile_page_back = linked_back.as_ref().map(|(_, back)| back.clone());
        let under_title = linked_back.as_ref().map(|(label, _)| label.clone());
        let back_label = linked_back
            .as_ref()
            .map(|(label, _)| label.clone())
            .unwrap_or_else(|| "Settings".into());
        let back = linked_back.map(|(_, back)| back);
        let title = last.unwrap_or_else(|| "Settings".into());
        // Beside buttons there's no room for a title in the middle, nor for where Back goes.
        let has_actions = !header.actions.is_empty();
        let page_header = h_flex()
            .h(px(52.))
            .flex_none()
            .w_full()
            .border_b_1()
            .border_color(colors.border)
            .bg(colors.panel_background)
            .child(
                div()
                    .map(|back| {
                        if has_actions {
                            back.flex_none()
                        } else {
                            back.flex_1().flex_basis(px(0.)).min_w_0()
                        }
                    })
                    .child(
                        h_flex()
                            .id("mobile-settings-back")
                            .debug_selector(|| "mobile-settings-back".into())
                            .min_h(crate::responsive::TOUCH_TARGET_MIN)
                            .pl_2()
                            .pr_1()
                            .gap_1()
                            .items_center()
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, window, cx| {
                                if let Some(back) = &back {
                                    back(this, window, cx)
                                } else {
                                    this.mobile_detail_open = false;
                                    cx.notify();
                                }
                            }))
                            .child(
                                Icon::new(IconName::ChevronLeft)
                                    .size(ui::IconSize::Custom(rems_from_px(20_f32)))
                                    .color(Color::Accent),
                            )
                            .when(has_actions, |back| {
                                back.min_w(crate::responsive::TOUCH_TARGET_MIN)
                            })
                            .when(!has_actions, |back| {
                                back.child(Label::new(back_label).color(Color::Accent).truncate())
                            }),
                    ),
            )
            .child(
                div()
                    .map(|title| {
                        if has_actions {
                            title.flex_1().min_w_0()
                        } else {
                            title.flex_none().max_w(px(180.))
                        }
                    })
                    .overflow_hidden()
                    .child(render_phone_page_title(title)),
            )
            .child(
                div()
                    .map(|actions| {
                        if has_actions {
                            actions.flex_none()
                        } else {
                            actions.flex_1().flex_basis(px(0.)).min_w_0()
                        }
                    })
                    .flex()
                    .justify_end()
                    .pr_2()
                    .child(h_flex().gap_1().children(header.actions)),
            )
            .into_any_element();
        let page = v_flex()
            .size_full()
            .child(page_header)
            .child(content)
            .into_any_element();
        let width = window.viewport_size().width;
        let swiping = !self.edge_swipe.is_idle();
        let page = if swiping {
            let under = match under_title {
                Some(title) => v_flex()
                    .debug_selector(|| "mobile-settings-page-under".into())
                    .size_full()
                    .bg(colors.editor_background)
                    .child(
                        h_flex()
                            .h(px(52.))
                            .flex_none()
                            .justify_center()
                            .px_4()
                            .border_b_1()
                            .border_color(colors.border)
                            .bg(colors.panel_background)
                            .child(render_phone_page_title(title)),
                    )
                    .into_any_element(),
                None => self.render_phone_root_page(window, cx),
            };
            render_edge_swipe(
                under,
                page,
                width,
                colors.border,
                colors.editor_background,
                self.edge_swipe.offset_for_render(),
            )
        } else {
            div().size_full().child(page).into_any_element()
        };
        let settings = cx.entity().downgrade();
        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .relative()
            .child(page)
            .child(edge_swipe_layer(move |event, window, cx| {
                settings
                    .update(cx, |this, cx| {
                        edge_swipe::pan(
                            this,
                            |this| &mut this.edge_swipe,
                            Self::mobile_back,
                            event,
                            window,
                            cx,
                        )
                    })
                    .ok();
            }))
            .into_any_element()
    }

    /// How many pages are pushed over the root list, each closed by one Back.
    #[cfg_attr(not(any(test, target_family = "wasm")), allow(dead_code))]
    pub(crate) fn phone_page_depth(&self) -> usize {
        if self.mobile_detail_open {
            1 + self.mobile_linked_pages
        } else {
            0
        }
    }

    /// What the pushed header's back control does: up one sub-page level when it has one, else
    /// to the root list.
    pub(crate) fn mobile_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(back) = self.mobile_page_back.clone() {
            back(self, window, cx);
        } else {
            self.mobile_detail_open = false;
        }
        cx.notify();
    }
}

/// White or near-black, whichever reads better on the tile: a theme's colors go up to a pale
/// yellow.
fn icon_on(tile: gpui::Hsla) -> gpui::Hsla {
    let (white, black) = (gpui::white(), gpui::hsla(0., 0., 0.1, 1.));
    if calculate_contrast_ratio(white, tile) >= calculate_contrast_ratio(black, tile) {
        white
    } else {
        black
    }
}

fn render_phone_page_title(title: SharedString) -> Label {
    Label::new(title)
        .size(LabelSize::Custom(rems_from_px(16_f32)))
        .weight(FontWeight::SEMIBOLD)
        .truncate()
}

fn render_phone_group(
    heading: &'static str,
    rows: Vec<AnyElement>,
    cx: &mut Context<SettingsPage>,
) -> AnyElement {
    let colors = cx.theme().colors().clone();
    let mut card_rows = Vec::new();
    for (index, row) in rows.into_iter().enumerate() {
        if index > 0 {
            card_rows.push(
                div()
                    .h(px(1.))
                    .ml(px(52.))
                    .bg(colors.border)
                    .into_any_element(),
            );
        }
        card_rows.push(row);
    }
    v_flex()
        .w_full()
        .child(
            div().px_4().pt(px(18.)).pb(px(6.)).child(
                Label::new(heading.to_uppercase())
                    .size(LabelSize::Custom(rems_from_px(11_f32)))
                    .weight(FontWeight::SEMIBOLD)
                    .color(Color::Custom(colors.text_placeholder)),
            ),
        )
        .child(
            v_flex()
                .mx_4()
                .rounded(px(12.))
                .border_1()
                .border_color(colors.border)
                .bg(colors.elevated_surface_background)
                .overflow_hidden()
                .children(card_rows),
        )
        .into_any_element()
}
