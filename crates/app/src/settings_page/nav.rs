//! The settings page's list of pages on the left, under its search and t3code's small headings,
//! with an entry per project after them; a search leaves the pages that match. As t3code's
//! settings nav (`design/settings-3` topic 2 A): 32 px rows with 16 px icons and medium labels
//! in the muted color, the open one filled and in full text. The search sits in a band as tall
//! as the page's header, so their lines meet.

use gpui::{AnyElement, App, Context, FontWeight, Window};
use projects::Project;
use ui::{Tooltip, WithScrollbar as _, prelude::*};

use super::header::HEADER_HEIGHT;
use super::{NAV_WIDTH, SETTINGS_CORNER_RADIUS, Section, SettingsPage};
use crate::machines::{MachineId, ProjectKey};
use crate::project_info::render_project_icon;

/// The pages before the projects', under their headings.
pub(super) const PAGES: [(&str, &[(&str, IconName, Section)]); 4] = [
    (
        "agentZ",
        &[
            ("General", IconName::Settings, Section::General),
            ("Account", IconName::Person, Section::Account),
            ("Appearance", IconName::Eye, Section::Appearance),
            ("Notifications", IconName::Bell, Section::Notifications),
            ("Permissions", IconName::Lock, Section::Permissions),
            ("Dictation", IconName::Mic, Section::Dictation),
        ],
    ),
    (
        "Threads",
        &[
            ("Threads", IconName::Thread, Section::Threads),
            ("Subthreads", IconName::Bot, Section::Subthreads),
            ("Thread titles", IconName::Pencil, Section::ThreadTitles),
            ("Artifacts", IconName::File, Section::Artifacts),
        ],
    ),
    (
        "Agents",
        &[
            ("Agents", IconName::Sparkle, Section::Agents),
            ("Skills", IconName::Book, Section::Skills),
            ("Instructions", IconName::Notepad, Section::Instructions),
            ("MCP Servers", IconName::ToolHammer, Section::McpServers),
            ("Activity", IconName::Clock, Section::Activity),
        ],
    ),
    (
        "Machines",
        &[
            ("Machines", IconName::Server, Section::Machines),
            ("Sharing", IconName::Share, Section::Sharing),
            ("Storage", IconName::DatabaseZap, Section::Storage),
        ],
    ),
];

/// A project's entry: one per project, however many copies it combines.
pub(super) struct ProjectPage {
    pub(super) title: SharedString,
    pub(super) section: Section,
    pub(super) machine: MachineId,
    pub(super) project: Project,
}

/// Whether the page is listed here: Permissions is macOS's alone.
pub(super) fn is_listed(section: Section) -> bool {
    match section {
        Section::Permissions => cfg!(target_os = "macos"),
        _ => true,
    }
}

/// The stable element id each settings page's row keeps across layouts.
pub(super) fn settings_nav_id(section: Section) -> SharedString {
    match section {
        Section::General => SharedString::from("settings-nav-general"),
        Section::Account => "settings-nav-account".into(),
        Section::Appearance => "settings-nav-appearance".into(),
        Section::Notifications => "settings-nav-notifications".into(),
        Section::Permissions => "settings-nav-permissions".into(),
        Section::Dictation => "settings-nav-dictation".into(),
        Section::Threads => "settings-nav-threads".into(),
        Section::Subthreads => "settings-nav-subthreads".into(),
        Section::ThreadTitles => "settings-nav-thread-titles".into(),
        Section::Artifacts => "settings-nav-artifacts".into(),
        Section::Agents => "settings-nav-agents".into(),
        Section::Skills => "settings-nav-skills".into(),
        Section::Instructions => "settings-nav-instructions".into(),
        Section::McpServers => "settings-nav-mcp-servers".into(),
        Section::Activity => "settings-nav-activity".into(),
        Section::Machines => "settings-nav-machines".into(),
        Section::Sharing => "settings-nav-sharing".into(),
        Section::Storage => "settings-nav-storage".into(),
        Section::Project(key) => format!(
            "settings-nav-project-{}-{}",
            key.machine.slug(),
            key.project.0
        )
        .into(),
    }
}

impl SettingsPage {
    /// Every page in the sections list's order, with its title.
    pub(super) fn pages(&self, cx: &App) -> Vec<(SharedString, Section)> {
        PAGES
            .iter()
            .flat_map(|(_, pages)| pages.iter())
            .filter(|(_, _, section)| is_listed(*section))
            .map(|(title, _, section)| (SharedString::new_static(title), *section))
            .chain(
                self.project_pages(cx)
                    .into_iter()
                    .map(|page| (page.title, page.section)),
            )
            .collect()
    }

    /// The arrows in the sections list and its search: the page above or below the open one, of
    /// those the search shows.
    fn select_adjacent_page(&mut self, down: bool, window: &mut Window, cx: &mut Context<Self>) {
        let pages: Vec<Section> = self
            .pages(cx)
            .into_iter()
            .map(|(_, section)| section)
            .filter(|section| self.search.shows(*section))
            .collect();
        let open = pages.iter().position(|section| *section == self.section);
        let next = match (open, down) {
            (None, _) => 0,
            (Some(open), true) => (open + 1).min(pages.len().saturating_sub(1)),
            (Some(open), false) => open.saturating_sub(1),
        };
        if let Some(section) = pages.get(next)
            && *section != self.section
        {
            self.select(*section, window, cx);
        }
    }

    /// Enter there: the open page's first control gets the keys.
    fn enter_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.content_focus, cx);
        window.focus_next_in_scope(true, cx);
    }

    pub(super) fn page_title(&self, section: Section, cx: &App) -> SharedString {
        let fixed = PAGES
            .iter()
            .flat_map(|(_, pages)| pages.iter())
            .find(|(_, _, listed)| *listed == section)
            .map(|(title, _, _)| SharedString::new_static(title));
        fixed.unwrap_or_else(|| {
            self.project_pages(cx)
                .into_iter()
                .find(|page| page.section == section)
                .map(|page| page.title)
                .unwrap_or_default()
        })
    }

    /// Each project's entry: it opens on the copy shown, or else on the sidebar's first (This
    /// Mac's).
    pub(super) fn project_pages(&self, cx: &App) -> Vec<ProjectPage> {
        let machines = self.machines.read(cx);
        machines
            .project_groups(cx)
            .iter()
            .filter_map(|group| {
                let (machine, project) = group.primary()?;
                let copy = match self.section {
                    Section::Project(open) if group.contains(open.machine, open.project) => open,
                    _ => ProjectKey {
                        machine,
                        project: project.id,
                    },
                };
                let title: SharedString = match group.machines().as_slice() {
                    [MachineId::Remote(_)] => {
                        format!("{} · {}", group.name(), machines.label(machine, cx)).into()
                    }
                    _ => group.name(),
                };
                Some(ProjectPage {
                    title,
                    section: Section::Project(copy),
                    machine,
                    project: project.clone(),
                })
            })
            .collect()
    }

    pub(super) fn render_nav(
        &self,
        reveals_open_page: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let colors = cx.theme().colors().clone();
        let is_phone = crate::responsive::is_phone(window);
        let mut items = Vec::new();
        let mut open_page = None;
        for (heading, pages) in PAGES {
            let pages: Vec<_> = pages
                .iter()
                .filter(|(_, _, section)| is_listed(*section) && self.search.shows(*section))
                .collect();
            if pages.is_empty() {
                continue;
            }
            items.push(render_nav_heading(heading));
            for (label, icon, section) in pages {
                if *section == self.section {
                    open_page = Some(items.len());
                }
                items.push(self.render_nav_item(
                    *label,
                    Some(*icon),
                    None,
                    *section,
                    is_phone,
                    window,
                    cx,
                ));
            }
        }
        let projects: Vec<ProjectPage> = self
            .project_pages(cx)
            .into_iter()
            .filter(|page| self.search.shows(page.section))
            .collect();
        if !projects.is_empty() {
            items.push(render_nav_heading("Projects"));
        }
        for page in projects {
            let icon = render_project_icon(page.machine, &page.project, px(16.), cx);
            if page.section == self.section {
                open_page = Some(items.len());
            }
            items.push(self.render_nav_item(
                page.title,
                None,
                Some(icon),
                page.section,
                is_phone,
                window,
                cx,
            ));
        }
        if let Some(index) = open_page.filter(|_| reveals_open_page) {
            self.nav_scroll.scroll_to_item(index);
        }
        // An empty list's padding alone overflows it, for a scrollbar as tall as the list.
        let has_items = !items.is_empty();
        v_flex()
            .key_context(super::NAV_KEY_CONTEXT)
            .on_action(cx.listener(|this, _: &menu::SelectNext, window, cx| {
                this.select_adjacent_page(true, window, cx)
            }))
            .on_action(cx.listener(|this, _: &menu::SelectPrevious, window, cx| {
                this.select_adjacent_page(false, window, cx)
            }))
            .on_action(
                cx.listener(|this, _: &menu::Confirm, window, cx| this.enter_page(window, cx)),
            )
            .map(|el| {
                if is_phone {
                    el.w_full().flex_1()
                } else {
                    el.w(NAV_WIDTH)
                        .flex_none()
                        .rounded_l(SETTINGS_CORNER_RADIUS - px(1.))
                        .border_r_1()
                        .border_color(colors.border)
                }
            })
            .h_full()
            .bg(colors.panel_background)
            .when(is_phone, |el| {
                el.child(
                    h_flex()
                        .debug_selector(|| "mobile-settings-root-header".into())
                        .h(HEADER_HEIGHT)
                        .flex_none()
                        .px_4()
                        .items_center()
                        .justify_between()
                        .border_b_1()
                        .border_color(colors.border)
                        .child(Label::new("Settings").weight(FontWeight::SEMIBOLD))
                        .child(
                            IconButton::new("mobile-close-settings", IconName::Close)
                                .tooltip(Tooltip::text("Close"))
                                .icon_size(IconSize::Small)
                                .on_click(cx.listener(|_, _, _, cx| {
                                    cx.emit(super::SettingsPageEvent::Close)
                                })),
                        ),
                )
            })
            .child(
                v_flex()
                    .debug_selector(|| "settings-nav-top".into())
                    .justify_center()
                    .h(HEADER_HEIGHT)
                    .flex_none()
                    .px_2()
                    .border_b_1()
                    .border_color(colors.border)
                    .child(self.render_search_box(window, cx)),
            )
            .child(if is_phone && self.shows_no_results() {
                // No page beside the list to say it on.
                self.render_no_results()
            } else {
                // The scrollbar belongs to this non-scrolling wrapper, as in Zed, so it stays put
                // while the list moves.
                div()
                    .id("settings-nav-scroll")
                    .flex_1()
                    .min_h_0()
                    .child(
                        v_flex()
                            .id("settings-nav")
                            .track_focus(&self.nav_focus)
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(&self.nav_scroll)
                            .px_1p5()
                            .py_1()
                            .gap_1()
                            .children(items),
                    )
                    .when(has_items, |list| {
                        list.vertical_scrollbar_for(&self.nav_scroll, window, cx)
                    })
                    .into_any_element()
            })
    }

    fn render_nav_item(
        &self,
        label: impl Into<SharedString>,
        icon: Option<IconName>,
        icon_element: Option<AnyElement>,
        section: Section,
        is_phone: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors().clone();
        let is_selected = self.section == section;
        let id = settings_nav_id(section);
        // t3code's settings nav (`SettingsSidebarNav`, `sidebarMenuButtonVariants`): pages in
        // the sidebar's muted text, the open one and the hovered one in full text, 10 px in, with
        // t3code's control radius.
        let (text, icon_color) = if is_selected {
            (colors.text, Color::Default)
        } else {
            (colors.text_muted, Color::Muted)
        };
        let full_text = colors.text;
        let label: SharedString = label.into();
        h_flex()
            .flex_none()
            .id(id.clone())
            .group(id.clone())
            .debug_selector({
                let id = id.clone();
                move || id.to_string()
            })
            .h(rems(2.))
            .when(is_phone, |item| item.h(crate::responsive::TOUCH_TARGET_MIN))
            .px_2p5()
            .gap_2()
            .rounded_lg()
            .cursor_pointer()
            .when(!is_phone && is_selected, |item| {
                item.bg(colors.ghost_element_selected)
            })
            .hover(|item| item.bg(colors.ghost_element_hover))
            .skip_tab_scope()
            .when(
                is_selected
                    && self.nav_focus.is_focused(window)
                    && window.last_input_was_keyboard(),
                |item| item.shadow(crate::theme_colors::focus_ring(cx)),
            )
            .children(icon.map(|icon| {
                Icon::new(icon)
                    .size(IconSize::Medium)
                    .color(if is_phone { Color::Muted } else { icon_color })
                    .into_any_element()
            }))
            .children(icon_element)
            .child(
                // Text rather than a `Label`, whose own color a hover can't change.
                div()
                    // Without an id of its own, text doesn't take its group's hover color.
                    .id("label")
                    .flex_1()
                    .min_w_0()
                    .overflow_x_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_ui(cx)
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(if is_phone { colors.text } else { text })
                    .group_hover(id, move |style| style.text_color(full_text))
                    .child(label),
            )
            .when(is_phone, |item| {
                item.child(
                    Icon::new(IconName::ChevronRight)
                        .size(IconSize::Small)
                        .color(Color::Muted),
                )
            })
            .on_click(cx.listener(move |this, _, window, cx| this.select(section, window, cx)))
            .into_any_element()
    }
}

/// A small muted heading over a group of the settings sidebar's pages, 12 px medium as the
/// sidebar's shelves.
fn render_nav_heading(title: &'static str) -> AnyElement {
    div()
        .flex_none()
        .px_2()
        .pt_3()
        .pb_1()
        .child(
            Label::new(title)
                .size(LabelSize::Small)
                .weight(FontWeight::MEDIUM)
                .color(Color::Muted),
        )
        .into_any_element()
}
