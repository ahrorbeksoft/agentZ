//! The settings page's list of pages on the left, under t3code's small headings, with an entry
//! per project after them. Pages are in the sidebar's muted text, the open one in full text, as
//! t3code's settings nav.

use gpui::{AnyElement, Context, Window};
use ui::{Tooltip, WithScrollbar as _, prelude::*};

use super::{CloseSettings, Section, SettingsPage, SettingsPageEvent};
use crate::agent_view::TOOLBAR_HEIGHT;
use crate::machines::{MachineId, ProjectKey};
use crate::project_info::render_project_icon;
use crate::sidebar::{SIDEBAR_WIDTH, render_footer_item};

impl SettingsPage {
    pub(super) fn render_nav(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let colors = cx.theme().colors().clone();
        let projects = self.machines.read(cx).project_groups(cx);
        let groups: [(&str, &[(&str, IconName, Section)]); 4] = [
            (
                "agentZ",
                &[
                    ("General", IconName::Settings, Section::General),
                    ("Appearance", IconName::Eye, Section::Appearance),
                    ("Notifications", IconName::Bell, Section::Notifications),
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
                    ("Usage", IconName::Gauge, Section::Usage),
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
        let mut items = Vec::new();
        for (heading, pages) in groups {
            items.push(render_nav_heading(heading));
            for (label, icon, section) in pages {
                items.push(self.render_nav_item(*label, Some(*icon), None, *section, cx));
            }
        }
        let fixed_count = items.len();
        let mut project_items = Vec::with_capacity(projects.len());
        // One row per project, however many copies it combines: it opens on the copy shown,
        // or else on the sidebar's first (This Mac's).
        for group in &projects {
            let Some((machine, project)) = group.primary() else {
                continue;
            };
            let copy = match self.section {
                Section::Project(open) if group.contains(open.machine, open.project) => open,
                _ => ProjectKey {
                    machine,
                    project: project.id,
                },
            };
            let icon = render_project_icon(machine, project, px(14.), cx);
            let label: SharedString = match group.machines().as_slice() {
                [MachineId::Remote(_)] => format!(
                    "{} · {}",
                    group.name(),
                    self.machines.read(cx).label(machine, cx)
                )
                .into(),
                _ => group.name(),
            };
            project_items.push(self.render_nav_item(
                label,
                None,
                Some(icon),
                Section::Project(copy),
                cx,
            ));
        }
        items.extend(project_items);
        v_flex()
            .w(SIDEBAR_WIDTH)
            .h_full()
            .flex_none()
            .border_r_1()
            .border_color(colors.border)
            .bg(colors.panel_background)
            .child(
                // Shaped like the search rows atop the other views' sidebars.
                h_flex()
                    .h(TOOLBAR_HEIGHT)
                    .flex_none()
                    .pl_3()
                    .pr_2()
                    .justify_between()
                    .border_b_1()
                    .border_color(colors.border)
                    .child(Label::new("Settings").weight(gpui::FontWeight::MEDIUM))
                    .child(
                        IconButton::new("close-settings", IconName::Close)
                            .icon_size(IconSize::Small)
                            .tooltip(|_, cx| {
                                Tooltip::for_action("Close Settings", &CloseSettings, cx)
                            })
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(SettingsPageEvent::Close))),
                    ),
            )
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
                            .p_1()
                            .gap_px()
                            .children(items.drain(..fixed_count))
                            .when(!projects.is_empty(), |nav| {
                                nav.child(render_nav_heading("Projects"))
                            })
                            .children(items),
                    )
                    .vertical_scrollbar_for(&self.nav_scroll, window, cx),
            )
            // Where the sidebar's Settings row was, so going back needs no mouse movement.
            .child(render_footer_item(
                "settings-back",
                IconName::ArrowLeft,
                "Back",
                cx.listener(|_, _, _, cx| cx.emit(SettingsPageEvent::Close)),
                cx,
            ))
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
            Section::Threads => "settings-nav-threads".into(),
            Section::Subthreads => "settings-nav-subthreads".into(),
            Section::ThreadTitles => "settings-nav-thread-titles".into(),
            Section::Artifacts => "settings-nav-artifacts".into(),
            Section::Agents => "settings-nav-agents".into(),
            Section::Usage => "settings-nav-usage".into(),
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
