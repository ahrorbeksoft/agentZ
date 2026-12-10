//! Settings › Agents' lists: the installed agents and Zed's ACP Registry page, with the machine
//! picker over them and each agent's tile, version and links.

use std::ops::Range;

use agentz_protocol::agents::{AgentId, AgentListing, InstallState};
use gpui::{AnyElement, App, ClickEvent, Context, Window, uniform_list};
use ui::{
    ContextMenu, ContextMenuEntry, DropdownMenu, IconButtonShape, IconPosition, PopoverMenu,
    ScrollableHandle as _, TintColor, ToggleButtonGroup, ToggleButtonGroupSize,
    ToggleButtonGroupStyle, ToggleButtonSimple, Tooltip, WithScrollbar as _, prelude::*,
};
use util::ResultExt as _;

use super::rows::{ContentRow, render_section_with_actions};
use super::search::searchable;
use super::{AgentsPage, CONTENT_WIDTH, RegistryFilter, SettingsPage};
use crate::agent_icons::agent_icon;
use crate::machines::MachineId;
use crate::search_text::{SearchText as _, fold_search_text};
use crate::settings_page::rows::SettingsSelect as _;

impl SettingsPage {
    /// Settings › Agents: the installed agents, the ACP Registry, or one agent's page.
    pub(super) fn render_agents(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<ContentRow> {
        let sections = match &self.agents_page {
            AgentsPage::Installed => self.render_installed_agents(cx),
            // Laid out by `render_registry` instead, as its list scrolls on its own.
            AgentsPage::Registry => Vec::new(),
            AgentsPage::Agent(_) => return self.render_agent_page(window, cx),
            AgentsPage::CustomAgent(_) => self.render_custom_agent_form(window, cx),
        };
        sections.into_iter().map(ContentRow::section).collect()
    }

    /// The page's title (Zed's back button and breadcrumb on a sub-page) and the machine whose
    /// agents it shows.
    pub(super) fn render_agents_header(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors().clone();
        let heading = match &self.agents_page {
            AgentsPage::Installed => Headline::new("Agents")
                .size(HeadlineSize::Small)
                .into_any_element(),
            // The agent's own heading follows, so a plain way back is enough.
            AgentsPage::Agent(_) => h_flex()
                .id("agents-back")
                .debug_selector(|| "agents-back".into())
                .ml_neg_1p5()
                .px_1p5()
                .py_0p5()
                .gap_1p5()
                .rounded_md()
                .cursor_pointer()
                .hover(|style| style.bg(colors.ghost_element_hover))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.show_agents_page(AgentsPage::Installed, window, cx)
                }))
                .child(
                    Icon::new(IconName::ArrowLeft)
                        .size(IconSize::XSmall)
                        .color(Color::Muted),
                )
                .child(
                    Label::new("Agents")
                        .size(LabelSize::Small)
                        .color(Color::Muted),
                )
                .into_any_element(),
            AgentsPage::Registry => self.render_breadcrumb("ACP Registry", cx),
            AgentsPage::CustomAgent(form) => self.render_breadcrumb(
                if form.agent_id.is_some() {
                    "Configure Custom Agent"
                } else {
                    "Add Custom Agent"
                },
                cx,
            ),
        };
        let machine = if !self.machines.read(cx).has_remotes() {
            None
        } else if let AgentsPage::Agent(_) | AgentsPage::CustomAgent(_) = self.agents_page {
            // An agent's page, or its form, belongs to the machine it was opened on.
            Some(self.render_machine_label(cx))
        } else {
            Some(self.render_agents_machine_picker(window, cx))
        };
        h_flex()
            .h(px(28.))
            .gap_4()
            .justify_between()
            .child(heading)
            .children(machine)
            .into_any_element()
    }

    /// The machine a page belongs to, where a picker would let it change.
    fn render_machine_label(&self, cx: &mut Context<Self>) -> AnyElement {
        let machines = self.machines.read(cx);
        h_flex()
            .gap_1p5()
            .child(
                Icon::new(machines.machine_icon(self.agents_machine, cx))
                    .size(IconSize::Small)
                    .color(Color::Muted),
            )
            .child(Label::new(machines.label(self.agents_machine, cx)).color(Color::Muted))
            .into_any_element()
    }

    fn render_breadcrumb(&self, title: &'static str, cx: &mut Context<Self>) -> AnyElement {
        self.render_sub_page_heading(
            "agents-back",
            "Agents",
            title,
            |this, window, cx| {
                if let AgentsPage::CustomAgent(_) = this.agents_page {
                    this.close_custom_agent_form(window, cx)
                } else {
                    this.show_agents_page(AgentsPage::Installed, window, cx)
                }
            },
            cx,
        )
    }

    /// Zed's sub-page heading: a back button and "`parent` / `title`".
    pub(super) fn render_sub_page_heading(
        &self,
        back_id: &'static str,
        parent: &'static str,
        title: &'static str,
        on_back: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        h_flex()
            .min_w_0()
            .ml_neg_1p5()
            .gap_1()
            .child(
                div().debug_selector(move || back_id.into()).child(
                    IconButton::new(back_id, IconName::ArrowLeft)
                        .icon_size(IconSize::Small)
                        .shape(IconButtonShape::Square)
                        .tooltip(Tooltip::text("Back"))
                        .on_click(
                            cx.listener(move |this, _, window, cx| on_back(this, window, cx)),
                        ),
                ),
            )
            .child(
                Headline::new(parent)
                    .size(HeadlineSize::Small)
                    .color(Color::Muted),
            )
            .child(
                Headline::new("/")
                    .size(HeadlineSize::Small)
                    .color(Color::Muted),
            )
            .child(Headline::new(title).size(HeadlineSize::Small))
            .into_any_element()
    }

    /// The installed agents, each a link to its page.
    fn render_installed_agents(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let registry = self.registry(cx);
        let mut installed: Vec<AgentListing> = registry
            .read(cx)
            .agents()
            .iter()
            .filter(|agent| counts_as_installed(&agent.install_state))
            .cloned()
            .collect();
        installed.sort_by_key(|agent| agent.name().to_lowercase());
        let count = installed.len();
        let mut rows: Vec<AnyElement> = installed
            .iter()
            .enumerate()
            .map(|(index, agent)| {
                let row = self.render_installed_agent(agent, index == 0, index + 1 == count, cx);
                searchable(agent.name(), "", row, cx)
            })
            .collect();
        if rows.is_empty() {
            rows.push(self.render_agents_message(
                "No agents installed yet. Add one from the ACP Registry.",
                cx,
            ));
        }
        let page = cx.weak_entity();
        let add = PopoverMenu::new("agents-add-menu")
            .trigger(
                Button::new("agents-add", "Add Agent")
                    .style(ButtonStyle::Subtle)
                    .label_size(LabelSize::Small)
                    .color(Color::Muted)
                    .start_icon(
                        Icon::new(IconName::Plus)
                            .size(IconSize::XSmall)
                            .color(Color::Muted),
                    ),
            )
            .anchor(gpui::Anchor::TopRight)
            .menu(move |window, cx| {
                let page = page.clone();
                Some(ContextMenu::build(window, cx, move |menu, _, _| {
                    let registry_page = page.clone();
                    menu.entry("Install from Registry", None, move |window, cx| {
                        registry_page
                            .update(cx, |page, cx| {
                                page.show_agents_page(AgentsPage::Registry, window, cx)
                            })
                            .log_err();
                    })
                    .entry("Add Custom Agent", None, move |window, cx| {
                        page.update(cx, |page, cx| page.open_custom_agent_form(None, window, cx))
                            .log_err();
                    })
                    .separator()
                    .header("Learn More")
                    .item(
                        ContextMenuEntry::new("ACP Docs")
                            .icon(IconName::ArrowUpRight)
                            .icon_color(Color::Muted)
                            .icon_position(IconPosition::End)
                            .handler(|_, cx| cx.open_url("https://agentclientprotocol.com/")),
                    )
                }))
            });
        vec![render_section_with_actions(
            "Installed",
            rows,
            div()
                .debug_selector(|| "agents-add".into())
                .child(add)
                .into_any_element(),
            cx,
        )]
    }

    /// A settings row that opens the agent's page: its icon, name and version, Update when
    /// there's a newer one, and a chevron.
    fn render_installed_agent(
        &self,
        agent: &AgentListing,
        is_first: bool,
        is_last: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors().clone();
        let id = agent.id().clone();
        let name = agent.name().clone();
        let (detail, has_update) =
            installed_version(agent).unwrap_or_else(|| ("Installing…".into(), false));
        // Its files are being replaced, so it can't be started to show its page.
        let is_installing = matches!(agent.install_state, InstallState::Installing);
        let row_id = format!("agent-row-{}", id.0);
        h_flex()
            .id(SharedString::from(row_id.clone()))
            .debug_selector(move || row_id)
            .px_4()
            .py_2p5()
            .gap_3()
            // So the hover fills the row up to the group's rounded border.
            .when(is_first, |row| row.rounded_t_lg())
            .when(is_last, |row| row.rounded_b_lg())
            .child(render_agent_tile(agent.id(), px(32.), cx))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(Label::new(name.clone()).truncate())
                    .child(
                        Label::new(detail)
                            .size(LabelSize::Small)
                            .color(Color::Muted)
                            .truncate(),
                    ),
            )
            .when(has_update, |row| {
                row.child(
                    Button::new(
                        SharedString::from(format!("agent-update-{}", id.0)),
                        "Update",
                    )
                    .style(ButtonStyle::Tinted(TintColor::Accent))
                    .label_size(LabelSize::Small)
                    .on_click(self.install_listener(&id, cx)),
                )
            })
            .when(!is_installing, |row| {
                row.cursor_pointer()
                    .hover(|row| row.bg(colors.ghost_element_hover))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.open_agent(&id, &name, window, cx)
                    }))
                    .child(
                        Icon::new(IconName::ChevronRight)
                            .size(IconSize::Small)
                            .color(Color::Muted),
                    )
            })
            .into_any_element()
    }

    /// Zed's ACP Registry page: a search, the All / Installed / Not Installed filter, and a
    /// card for each agent that runs on the machine.
    /// The whole content area: the header and search stay put above Zed's `uniform_list` of
    /// cards. Scrolling re-renders the page every frame, so only the visible cards are built.
    pub(super) fn render_registry(
        &self,
        header: AnyElement,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors().clone();
        let query = fold_search_text(self.agent_search.read(cx).text().trim());
        let filter = self.registry_filter;
        let registry = self.registry(cx);
        let mut matches: Vec<(usize, &AgentListing)> = registry
            .read(cx)
            .agents()
            .iter()
            .enumerate()
            .filter(|(_, agent)| {
                let matches_query = query.is_empty()
                    || agent.name().search_contains(&query)
                    || agent.id().0.search_contains(&query)
                    || agent.description().search_contains(&query);
                let is_installed = counts_as_installed(&agent.install_state);
                let matches_filter = match filter {
                    RegistryFilter::All => true,
                    RegistryFilter::Installed => is_installed,
                    RegistryFilter::NotInstalled => !is_installed,
                };
                !agent.is_custom()
                    && agent.supports_current_platform()
                    && matches_query
                    && matches_filter
            })
            .collect();
        matches.sort_by_cached_key(|(_, agent)| agent.name().to_lowercase());
        let matches: Vec<usize> = matches.into_iter().map(|(index, _)| index).collect();

        let search = h_flex()
            .flex_1()
            .min_w_0()
            .h(px(32.))
            .px_3()
            .gap_2()
            .rounded_md()
            .border_1()
            .border_color(colors.border)
            .bg(colors.editor_background)
            .child(
                Icon::new(IconName::MagnifyingGlass)
                    .size(IconSize::Small)
                    .color(Color::Muted),
            )
            .child(div().flex_1().min_w_0().child(self.agent_search.clone()));
        let filter_buttons = ToggleButtonGroup::single_row(
            "registry-filter",
            [
                ToggleButtonSimple::new(
                    "All",
                    cx.listener(|this, _, _, cx| this.set_registry_filter(RegistryFilter::All, cx)),
                ),
                ToggleButtonSimple::new(
                    "Installed",
                    cx.listener(|this, _, _, cx| {
                        this.set_registry_filter(RegistryFilter::Installed, cx)
                    }),
                ),
                ToggleButtonSimple::new(
                    "Not Installed",
                    cx.listener(|this, _, _, cx| {
                        this.set_registry_filter(RegistryFilter::NotInstalled, cx)
                    }),
                ),
            ],
        )
        .style(ToggleButtonGroupStyle::Outlined)
        .size(ToggleButtonGroupSize::Custom(rems_from_px(32_f32)))
        .label_size(LabelSize::Default)
        .auto_width()
        .selected_index(match filter {
            RegistryFilter::All => 0,
            RegistryFilter::Installed => 1,
            RegistryFilter::NotInstalled => 2,
        });

        let column = || div().w_full().max_w(CONTENT_WIDTH).px_8();
        let list = if matches.is_empty() {
            let has_query = !query.is_empty();
            let empty = match (filter, has_query) {
                (RegistryFilter::All, true) => "No agents match your search.",
                (RegistryFilter::All, false) => "No agents available.",
                (RegistryFilter::Installed, true) => "No installed agents match your search.",
                (RegistryFilter::Installed, false) => "No installed agents.",
                (RegistryFilter::NotInstalled, true) => "No uninstalled agents match your search.",
                (RegistryFilter::NotInstalled, false) => "No uninstalled agents.",
            };
            h_flex()
                .flex_1()
                .min_h_0()
                .items_start()
                .justify_center()
                .child(
                    column().child(
                        div()
                            .rounded_md()
                            .border_1()
                            .border_dashed()
                            .border_color(colors.border)
                            .child(self.render_agents_message(empty, cx)),
                    ),
                )
                .into_any_element()
        } else {
            let count = matches.len();
            let render_cards = move |this: &mut Self,
                                     range: Range<usize>,
                                     _: &mut Window,
                                     cx: &mut Context<Self>| {
                let registry = this.registry(cx);
                let agents: Vec<AgentListing> = matches
                    .get(range)
                    .unwrap_or_default()
                    .iter()
                    .filter_map(|index| registry.read(cx).agents().get(*index).cloned())
                    .collect();
                agents
                    .iter()
                    .map(|agent| {
                        // Each row spans the list, so its scrollbar sits at the window's edge
                        // as on the other pages.
                        h_flex()
                            .w_full()
                            .justify_center()
                            .child(column().pb_2().child(this.render_registry_card(agent, cx)))
                            .into_any_element()
                    })
                    .collect::<Vec<_>>()
            };
            div()
                .id("registry-cards-scroll")
                .flex_1()
                .min_h_0()
                .child(
                    uniform_list("registry-cards", count, cx.processor(render_cards))
                        .size_full()
                        .pb_4()
                        .track_scroll(&self.registry_scroll),
                )
                .vertical_scrollbar_for(&self.registry_scroll, window, cx)
                .into_any_element()
        };
        v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(
                h_flex().flex_none().w_full().justify_center().child(
                    column()
                        .flex()
                        .flex_col()
                        .pt_6()
                        .pb_3()
                        .gap_6()
                        .child(header)
                        .child(
                            h_flex()
                                .gap_2()
                                .child(search)
                                .child(div().flex_none().child(filter_buttons)),
                        ),
                ),
            )
            .child(list)
            .into_any_element()
    }

    pub(super) fn set_registry_filter(&mut self, filter: RegistryFilter, cx: &mut Context<Self>) {
        self.registry_filter = filter;
        self.registry_scroll.set_offset(gpui::point(px(0.), px(0.)));
        cx.notify();
    }

    /// Zed's registry card: the agent's icon, name, version and description, links to its
    /// repository, website and license, and what can be done with it.
    fn render_registry_card(&self, agent: &AgentListing, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors().clone();
        let id = agent.id().clone();
        let element_id = |action: &str| SharedString::from(format!("registry-{action}-{}", id.0));
        let mut actions: Vec<AnyElement> = Vec::new();
        match &agent.install_state {
            InstallState::NotInstalled => actions.push(
                Button::new(element_id("install"), "Install")
                    .style(ButtonStyle::Tinted(TintColor::Accent))
                    .start_icon(
                        Icon::new(IconName::Download)
                            .size(IconSize::Small)
                            .color(Color::Muted),
                    )
                    .on_click(self.install_listener(&id, cx))
                    .into_any_element(),
            ),
            InstallState::Installing => actions.push(
                Button::new(element_id("installing"), "Installing…")
                    .style(ButtonStyle::OutlinedGhost)
                    .disabled(true)
                    .into_any_element(),
            ),
            InstallState::Installed {
                update_available, ..
            } => {
                if *update_available {
                    actions.push(
                        Button::new(element_id("update"), "Update")
                            .style(ButtonStyle::Tinted(TintColor::Accent))
                            .on_click(self.install_listener(&id, cx))
                            .into_any_element(),
                    );
                }
                let uninstall = {
                    let id = id.clone();
                    let name = agent.name().clone();
                    cx.listener(move |this, _, window, cx| {
                        this.confirm_uninstall(&id, &name, window, cx)
                    })
                };
                actions.push(
                    Button::new(element_id("uninstall"), "Uninstall")
                        .style(ButtonStyle::OutlinedGhost)
                        .on_click(uninstall)
                        .into_any_element(),
                );
            }
            InstallState::Failed(error) => actions.push(
                Button::new(element_id("retry"), "Retry")
                    .style(ButtonStyle::Outlined)
                    .color(Color::Error)
                    .tooltip(Tooltip::text(error.clone()))
                    .on_click(self.install_listener(&id, cx))
                    .into_any_element(),
            ),
        }
        let card_id = format!("registry-card-{}", id.0);
        h_flex()
            .debug_selector(move || card_id)
            .p_3()
            .gap_3()
            .rounded_md()
            .border_1()
            .border_color(colors.border)
            .bg(colors.elevated_surface_background.opacity(0.5))
            .child(render_agent_tile(agent.id(), px(32.), cx))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        h_flex()
                            .min_w_0()
                            .gap_2()
                            .child(Label::new(agent.name().clone()).truncate())
                            .child(
                                Label::new(version_label(agent.version()))
                                    .size(LabelSize::Small)
                                    .color(Color::Muted),
                            ),
                    )
                    .child(
                        Label::new(agent.description().clone())
                            .size(LabelSize::Small)
                            .color(Color::Muted)
                            .truncate(),
                    ),
            )
            .child(
                h_flex()
                    .flex_none()
                    .gap_1()
                    .children(render_agent_links(agent))
                    .children(actions),
            )
            .into_any_element()
    }

    /// In place of a list of agents: the registry loading, failing to load (with Retry), or
    /// `empty` once it has loaded.
    fn render_agents_message(&self, empty: &str, cx: &mut Context<Self>) -> AnyElement {
        let registry = self.registry(cx);
        let registry = registry.read(cx);
        let has_agents = !registry.agents().is_empty();
        let fetch_error = registry.fetch_error().filter(|_| !has_agents);
        let message: SharedString = if registry.is_fetching() && !has_agents {
            "Loading agents from the ACP Registry…".into()
        } else if let Some(error) = &fetch_error {
            format!("Couldn't load the ACP Registry: {error}").into()
        } else {
            empty.to_string().into()
        };
        h_flex()
            .px_4()
            .py_3()
            .gap_3()
            .justify_between()
            .child(Label::new(message).color(Color::Muted))
            .when(fetch_error.is_some(), |row| {
                row.child(
                    Button::new("retry-registry", "Retry")
                        .style(ButtonStyle::Outlined)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.registry(cx)
                                .update(cx, |registry, cx| registry.refresh(cx))
                        })),
                )
            })
            .into_any_element()
    }

    pub(super) fn install_listener(
        &self,
        id: &AgentId,
        cx: &mut Context<Self>,
    ) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
        let id = id.clone();
        cx.listener(move |this, _, _, cx| {
            this.registry(cx)
                .update(cx, |registry, cx| registry.install(&id, cx))
        })
    }

    /// Which machine's agents the Agents page shows, once there's more than this Mac.
    pub(super) fn render_agents_machine_picker(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let machines: Vec<(MachineId, SharedString)> = self
            .machines
            .read(cx)
            .clients()
            .iter()
            .map(|client| (client.read(cx).machine(), client.read(cx).label().clone()))
            .collect();
        let current = self.agents_machine;
        let label = self.machines.read(cx).label(current, cx);
        let icon = self.machines.read(cx).machine_icon(current, cx);
        let this = cx.entity().downgrade();
        let menu = ContextMenu::build(window, cx, move |mut menu, _, _| {
            for (machine, label) in machines {
                let this = this.clone();
                menu = menu.toggleable_entry(
                    label,
                    machine == current,
                    IconPosition::End,
                    None,
                    move |_, cx| {
                        this.update(cx, |this, cx| this.set_agents_machine(machine, cx))
                            .ok();
                    },
                );
            }
            menu
        });
        let trigger = h_flex()
            .gap_1p5()
            .child(Icon::new(icon).size(IconSize::Small).color(Color::Muted))
            .child(Label::new(label))
            .into_any_element();
        DropdownMenu::new_with_element("agents-machine", trigger, menu)
            .settings_select()
            .trigger_tooltip(Tooltip::text(
                "Each machine installs and runs its own agents.",
            ))
            .into_any_element()
    }

    pub(super) fn set_agents_machine(&mut self, machine: MachineId, cx: &mut Context<Self>) {
        if self.agents_machine == machine {
            return;
        }
        self.agents_machine = machine;
        // Only the installed agents and the registry offer the picker.
        if let AgentsPage::Agent(_) = self.agents_page {
            self.agents_page = AgentsPage::Installed;
        }
        self.skill_error = None;
        self.mcp_server_error = None;
        self.storage_page.error = None;
        self.sync_storage_watch(cx);
        self.registry(cx)
            .update(cx, |registry, cx| registry.refresh_if_stale(cx));
        cx.notify();
    }
}

/// A version as t3code shows it: a bare number gets a "v", anything else (a custom agent's
/// "custom") stays as it is.
fn version_label(version: &str) -> String {
    if version.starts_with(|character: char| character.is_ascii_digit()) {
        format!("v{version}")
    } else {
        version.to_string()
    }
}

/// The installed version, with the registry's newer one when there is one, and whether there
/// is.
pub(super) fn installed_version(agent: &AgentListing) -> Option<(SharedString, bool)> {
    let InstallState::Installed {
        version,
        update_available,
    } = &agent.install_state
    else {
        return None;
    };
    let label = if *update_available {
        format!(
            "{} · {} available",
            version_label(version),
            version_label(agent.version())
        )
    } else {
        version_label(version)
    };
    Some((label.into(), *update_available))
}

/// Whether an agent belongs with the installed ones. An agent being updated reports
/// Installing, so an agent being installed for the first time joins them a little early.
pub(crate) fn counts_as_installed(state: &InstallState) -> bool {
    matches!(
        state,
        InstallState::Installed { .. } | InstallState::Installing
    )
}

/// An agent's icon at full contrast on a neutral tile. The ACP Registry's icons are drawn in
/// `currentColor`, so they take the text color.
fn render_agent_tile(agent: &AgentId, size: Pixels, cx: &App) -> AnyElement {
    let colors = cx.theme().colors();
    let icon = match agent_icon(agent, cx) {
        Some(markup) => Icon::from_svg_markup(markup),
        None => Icon::new(IconName::Sparkle),
    };
    div()
        .size(size)
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded_md()
        .border_1()
        .border_color(colors.border)
        .bg(colors.element_background)
        .child(
            icon.size(IconSize::Custom(rems_from_px(f32::from(size) / 2.)))
                .color(Color::Default),
        )
        .into_any_element()
}

/// Zed's links from an agent's registry entry: its repository, website and license.
fn render_agent_links(agent: &AgentListing) -> Vec<AnyElement> {
    let metadata = &agent.metadata;
    [
        (
            metadata.repository.clone(),
            IconName::Github,
            "repository",
            "Visit Agent Repository",
        ),
        (
            metadata.website.clone(),
            IconName::Link,
            "website",
            "Visit Agent Website",
        ),
        (
            metadata.license_url.clone(),
            IconName::FileTextOutlined,
            "license",
            "View Agent License or Terms of Service",
        ),
    ]
    .into_iter()
    .filter_map(|(url, icon, kind, title)| {
        let url = url?;
        let tooltip_url = url.clone();
        Some(
            IconButton::new(
                SharedString::from(format!("agent-{kind}-{}", agent.id().0)),
                icon,
            )
            .icon_size(IconSize::Small)
            .icon_color(Color::Muted)
            .tooltip(move |_, cx| Tooltip::with_meta(title, None, tooltip_url.clone(), cx))
            .on_click(move |_, _, cx| cx.open_url(&url))
            .into_any_element(),
        )
    })
    .collect()
}

/// The same links as words, for the line under an agent's name on its page.
pub(super) fn render_agent_text_links(agent: &AgentListing, cx: &App) -> Vec<AnyElement> {
    let accent = cx.theme().colors().text_accent;
    let metadata = &agent.metadata;
    [
        (metadata.repository.clone(), "Repository"),
        (metadata.website.clone(), "Website"),
        (metadata.license_url.clone(), "License"),
    ]
    .into_iter()
    .filter_map(|(url, label)| {
        let url = url?;
        let tooltip = url.clone();
        Some(
            div()
                .id(SharedString::from(format!(
                    "agent-link-{}",
                    label.to_lowercase()
                )))
                .flex_none()
                .whitespace_nowrap()
                .text_color(accent)
                .cursor_pointer()
                .hover(|style| style.underline())
                .tooltip(Tooltip::text(tooltip))
                .on_click(move |_, _, cx| cx.open_url(&url))
                .child(label)
                .into_any_element(),
        )
    })
    .collect()
}
