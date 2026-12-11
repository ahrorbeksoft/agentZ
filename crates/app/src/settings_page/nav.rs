//! The settings page's list of pages on the left, under Settings and its search and t3code's
//! small headings, with an entry per project after them; a search leaves the pages that match.
//! Pages are in the sidebar's muted text, the open one in full text, as t3code's settings nav.

use gpui::{AnyElement, App, Context, Window};
use projects::Project;
use ui::{WithScrollbar as _, prelude::*};

use super::{NAV_WIDTH, SETTINGS_CORNER_RADIUS, Section, SettingsPage};
use crate::machines::{MachineId, ProjectKey};
use crate::project_info::render_project_icon;

/// The pages before the projects', under their headings.
const PAGES: [(&str, &[(&str, IconName, Section)]); 4] = [
    (
        "agentZ",
        &[
            ("General", IconName::Settings, Section::General),
            ("Appearance", IconName::Eye, Section::Appearance),
            ("Notifications", IconName::Bell, Section::Notifications),
            ("Permissions", IconName::Lock, Section::Permissions),
            ("Dictation", IconName::Mic, Section::Dictation),
        ],
    ),
    (
        "Threads",
        &[
            ("Threads", IconName::Chat, Section::Threads),
            ("Subthreads", IconName::UserGroup, Section::Subthreads),
            ("Thread titles", IconName::Pencil, Section::ThreadTitles),
            ("Artifacts", IconName::File, Section::Artifacts),
        ],
    ),
    (
        "Agents",
        &[
            ("Agents", IconName::Sparkle, Section::Agents),
            ("Skills", IconName::Book, Section::Skills),
            ("MCP Servers", IconName::ToolHammer, Section::McpServers),
        ],
    ),
    (
        "Machines",
        &[
            ("Machines", IconName::Server, Section::Machines),
            ("Storage", IconName::DatabaseZap, Section::Storage),
        ],
    ),
];

/// A project's entry: one per project, however many copies it combines.
struct ProjectPage {
    title: SharedString,
    section: Section,
    machine: MachineId,
    project: Project,
}

/// Whether the page is listed here: Permissions is macOS's alone.
fn is_listed(section: Section) -> bool {
    !matches!(section, Section::Permissions | Section::Dictation) || cfg!(target_os = "macos")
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
    fn project_pages(&self, cx: &App) -> Vec<ProjectPage> {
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
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let colors = cx.theme().colors().clone();
        let mut items = Vec::new();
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
                items.push(self.render_nav_item(*label, Some(*icon), None, *section, cx));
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
            let icon = render_project_icon(page.machine, &page.project, px(14.), cx);
            items.push(self.render_nav_item(page.title, None, Some(icon), page.section, cx));
        }
        v_flex()
            .w(NAV_WIDTH)
            .h_full()
            .flex_none()
            .rounded_l(SETTINGS_CORNER_RADIUS - px(1.))
            .border_r_1()
            .border_color(colors.border)
            .bg(colors.panel_background)
            .child(
                div()
                    .px_3()
                    .pt_3()
                    .flex_none()
                    .child(Label::new("Settings").weight(gpui::FontWeight::SEMIBOLD)),
            )
            .child(self.render_search_box(cx))
            .child(
                // The scrollbar belongs to this non-scrolling wrapper, as in Zed, so it stays put
                // while the list moves.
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
                            .px_1()
                            .pb_1()
                            .gap_px()
                            .children(items),
                    )
                    .vertical_scrollbar_for(&self.nav_scroll, window, cx),
            )
    }

    fn render_nav_item(
        &self,
        label: impl Into<SharedString>,
        icon: Option<IconName>,
        icon_element: Option<AnyElement>,
        section: Section,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors().clone();
        let is_selected = self.section == section;
        let id = match section {
            Section::General => SharedString::from("settings-nav-general"),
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
            Section::McpServers => "settings-nav-mcp-servers".into(),
            Section::Machines => "settings-nav-machines".into(),
            Section::Storage => "settings-nav-storage".into(),
            Section::Project(key) => format!(
                "settings-nav-project-{}-{}",
                key.machine.slug(),
                key.project.0
            )
            .into(),
        };
        // t3code's settings nav (`SettingsSidebarNav`, `sidebarMenuButtonVariants`): pages in
        // the sidebar's muted text, the open one and the hovered one in full text.
        let (text, icon_color) = if is_selected {
            (colors.text, Color::Default)
        } else {
            (colors.text_muted, Color::Muted)
        };
        let full_text = colors.text;
        let label: SharedString = label.into();
        h_flex()
            .id(id.clone())
            .group(id.clone())
            .debug_selector({
                let id = id.clone();
                move || id.to_string()
            })
            .h(px(28.))
            .px_2()
            .gap_2()
            .rounded_md()
            .cursor_pointer()
            .when(is_selected, |item| item.bg(colors.ghost_element_selected))
            .hover(|item| item.bg(colors.ghost_element_hover))
            .children(icon.map(|icon| {
                Icon::new(icon)
                    .size(IconSize::Small)
                    .color(icon_color)
                    .into_any_element()
            }))
            .children(icon_element)
            .child(
                // Text rather than a `Label`, whose own color a hover can't change.
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_x_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_ui(cx)
                    .text_color(text)
                    .group_hover(id, move |style| style.text_color(full_text))
                    .child(label),
            )
            .on_click(cx.listener(move |this, _, window, cx| this.select(section, window, cx)))
            .into_any_element()
    }
}

/// A small muted heading over a group of the settings sidebar's pages.
fn render_nav_heading(title: &'static str) -> AnyElement {
    div()
        .px_2()
        .pt_3()
        .pb_1()
        .child(Label::new(title).size(LabelSize::Small).color(Color::Muted))
        .into_any_element()
}
