//! Settings › MCP Servers: Zed's MCP Servers page for agentZ's own MCP servers on a machine
//! (design/accounts decisions.md §19), which every agent and account gets in agentZ threads.
//! Add Server offers Zed's Add Local Server and Add Remote Server, each a form like Zed's.
//! Shared's servers (design/settings-2, topic 2) go to every machine that uses shared settings.

mod form;
mod sign_in;

use std::rc::Rc;

use agentz_protocol::Request;
use agentz_protocol::accounts::AgentAccount;
use agentz_protocol::agents::AgentId;
use agentz_protocol::mcp_servers::{IGNORES_MCP_SERVERS, McpServer};
use gpui::{AnyElement, App, Context, Entity, Task, Window};
use text_input::TextInput;
use ui::{ContextMenu, ContextMenuEntry, PopoverMenu, Switch, ToggleState, Tooltip, prelude::*};
use util::ResultExt as _;

use super::accounts_menu::{AccountGroup, KeptOffItem, account_groups, render_accounts_menu};
use super::header::PageHeader;
use super::mistakes::Mistake;
use super::rows::{render_empty_row, render_row_title, render_section_with_note};
use super::search::searchable;
use super::sharing::{MachineScope, count_summary};
use super::skills::render_error;
use super::{EnvRow, SettingsPage, SettingsPageEvent, account_tag, on_page};
use crate::confirm_dialog::ConfirmRequest;
use crate::names::join_names;
use crate::shared_settings::SharedSection;

/// What Settings › MCP Servers shows.
pub(super) enum McpServersPage {
    List,
    /// Zed's form, adding a server or configuring one.
    Form(McpServerForm),
}

pub(super) struct McpServerForm {
    /// Where the server goes: Shared, or the machine the form was opened on.
    scope: MachineScope,
    remote: bool,
    /// The server being configured; `None` adds one.
    replacing: Option<String>,
    /// Kept as they were when one is configured.
    enabled: bool,
    kept_off: Vec<AgentAccount>,
    name: Entity<TextInput>,
    command: Entity<TextInput>,
    /// Split as `command_args` does.
    args: Entity<TextInput>,
    env: Vec<EnvRow>,
    url: Entity<TextInput>,
    headers: Vec<EnvRow>,
    /// The client the user registered with the issuer, shown once the server asks for one
    /// (topic 7): its ID is kept with the server, the secret only handed to Start.
    client_id: Entity<TextInput>,
    client_secret: Entity<TextInput>,
    /// The "Log out …? Its header will be used instead." answer's been given once.
    static_auth_confirmed: bool,
    /// What the form itself can tell is wrong, under its field.
    mistake: Option<Mistake>,
    /// Why the server couldn't keep it.
    error: Option<SharedString>,
    saving: Option<Task<()>>,
    /// Its fields' texts as it was opened.
    opened_with: Vec<String>,
}

/// Whose server a row is.
#[derive(Clone, Copy, PartialEq)]
enum ServerRow {
    /// The machine's own.
    Own,
    /// Given to the machine by Shared while it uses shared settings, so changed there.
    Given,
    /// One of Shared's.
    Shared,
}

impl SettingsPage {
    /// The page's crumbs (the form's after MCP Servers, a way back), the machine whose servers
    /// it shows, and Add Server over the list.
    pub(super) fn mcp_servers_header(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> PageHeader {
        let header = PageHeader::new("MCP Servers");
        let header = match &self.mcp_servers_page {
            McpServersPage::Form(form) => header.sub_page(
                match (&form.replacing, form.remote) {
                    (Some(_), _) => "Configure MCP server",
                    (None, false) => "Add local MCP server",
                    (None, true) => "Add remote MCP server",
                },
                "settings-crumb-mcp-servers",
                |this, window, cx| this.leave_form(window, cx),
            ),
            McpServersPage::List => header,
        };
        let machine = match &self.mcp_servers_page {
            _ if !self.offers_shared_list(SharedSection::McpServers, cx) => None,
            // The form belongs to where it was opened.
            McpServersPage::Form(form) => Some(self.render_scope_label(form.scope, cx)),
            McpServersPage::List => Some(self.render_scope_picker(
                "mcp-servers-machine",
                self.lists_view(SharedSection::McpServers, cx),
                |this, scope, cx| this.show_scope(scope, cx),
                window,
                cx,
            )),
        };
        let header = header.actions(machine);
        match &self.mcp_servers_page {
            McpServersPage::List => header.action(self.render_add_mcp_server_menu(cx)),
            McpServersPage::Form(_) => header,
        }
    }

    pub(super) fn render_mcp_servers(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        match &self.mcp_servers_page {
            McpServersPage::List => self.render_mcp_server_list(cx),
            McpServersPage::Form(form) => self.render_mcp_server_form(form, window, cx),
        }
    }

    /// A machine's servers, after "Use shared settings" once Shared is offered.
    fn render_mcp_server_list(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let machine = match self.lists_view(SharedSection::McpServers, cx) {
            MachineScope::Shared => return self.render_shared_mcp_server_list(cx),
            MachineScope::Machine(machine) => machine,
        };
        let servers = self.agents_client(cx).read(cx).mcp_servers().to_vec();
        let mut rows = Vec::new();
        if self.offers_shared_list(SharedSection::McpServers, cx) {
            let count = self.shared_settings(cx).mcp_servers.len();
            rows.push(self.render_use_shared_row(
                machine,
                SharedSection::McpServers,
                count_summary(count, "shared server", "shared servers"),
                cx,
            ));
        }
        if servers.is_empty() {
            rows.push(render_no_servers(
                "No MCP servers added yet. Click \"Add Server\" to get started.",
            ));
        } else {
            let agents = self.mcp_agents(cx);
            let groups = account_groups(
                self.registry(cx).read(cx).agents(),
                self.agents_client(cx).read(cx),
                |agent| {
                    agents
                        .iter()
                        .find(|other| other.id == *agent.id())
                        .is_some_and(|agent| !agent.ignores_servers())
                },
            );
            rows.extend(servers.iter().enumerate().map(|(index, server)| {
                let row = if self.is_given_mcp_server(&server.name, cx) {
                    ServerRow::Given
                } else {
                    ServerRow::Own
                };
                self.render_mcp_server_row(index, server, &agents, &groups, row, Vec::new(), cx)
            }));
        }
        let list = render_section_with_note(
            "MCP servers",
            rows,
            "Every agent and account gets these in agentZ threads.",
            cx,
        );
        let error = self
            .mcp_server_error
            .clone()
            .map(|error| render_error(error, "mcp-server-error"));
        std::iter::once(list).chain(error).collect()
    }

    /// Shared's servers, which every machine that uses shared settings is given.
    fn render_shared_mcp_server_list(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let servers = self.shared_settings(cx).mcp_servers.clone();
        let rows = if servers.is_empty() {
            vec![render_no_servers(
                "No shared MCP servers yet. Click \"Add Server\" to get started.",
            )]
        } else {
            let no_groups = Rc::default();
            let conflicts = self.conflicts(SharedSection::McpServers, cx);
            servers
                .iter()
                .enumerate()
                .map(|(index, server)| {
                    let row = ServerRow::Shared;
                    let questions = self.render_conflicts(
                        SharedSection::McpServers,
                        index,
                        &server.name,
                        &conflicts,
                        cx,
                    );
                    self.render_mcp_server_row(index, server, &[], &no_groups, row, questions, cx)
                })
                .collect()
        };
        let mut note =
            "Every machine that uses shared settings gives these to every agent and account."
                .to_string();
        if let Some(own) = self.own_note(SharedSection::McpServers, cx) {
            note.push(' ');
            note.push_str(&own);
        }
        let list = render_section_with_note("MCP servers", rows, note, cx);
        let error = self
            .mcp_server_error
            .clone()
            .map(|error| render_error(error, "mcp-server-error"));
        std::iter::once(list).chain(error).collect()
    }

    /// A server Shared gave the machine while it uses shared settings.
    fn is_given_mcp_server(&self, name: &str, cx: &App) -> bool {
        let machine = self.agents_machine;
        let shared = self.shared_settings(cx);
        !shared.sets_own(machine, SharedSection::McpServers)
            && shared
                .sharing(machine)
                .is_some_and(|sharing| sharing.mcp_servers_given.contains(name))
    }

    /// Changes one of Shared's servers, which the machines that use shared settings are then
    /// given.
    fn change_shared_mcp_server(
        &self,
        name: &str,
        change: impl FnOnce(&mut Vec<McpServer>, usize),
        cx: &mut App,
    ) {
        self.update_shared(
            |shared| {
                if let Some(index) = shared
                    .mcp_servers
                    .iter()
                    .position(|server| server.name == name)
                {
                    change(&mut shared.mcp_servers, index);
                }
            },
            cx,
        );
    }

    /// The installed agents.
    fn mcp_agents(&self, cx: &App) -> Vec<McpAgent> {
        self.registry(cx)
            .read(cx)
            .agents()
            .iter()
            .filter(|agent| agent.install_state.is_installed())
            .map(|agent| McpAgent {
                id: agent.id().clone(),
                name: agent.name().to_string(),
            })
            .collect()
    }

    /// Zed's row: the name, Local or Remote, the command or URL, and the agents that don't get
    /// it; then configure, delete and its switch. One Shared gave the machine is changed there,
    /// and Shared's have no accounts, which are each machine's; `questions` are the ones about
    /// machines with one of their own of its name.
    fn render_mcp_server_row(
        &self,
        index: usize,
        server: &McpServer,
        agents: &[McpAgent],
        groups: &Rc<Vec<AccountGroup>>,
        row: ServerRow,
        questions: Vec<AnyElement>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let accounts_menu = if row == ServerRow::Shared {
            None
        } else {
            let client = self.agents_client(cx);
            let page = cx.weak_entity();
            render_accounts_menu(
                KeptOffItem::McpServer(server.name.clone()),
                groups.clone(),
                client,
                Rc::new(move |request, cx| {
                    page.update(cx, |page, cx| {
                        page.send_mcp_server_request(request, "Couldn't change the server", cx)
                    })
                    .log_err();
                }),
                cx,
            )
        };
        let selector = format!("mcp-server-{}", server.name);
        let name = server.name.clone();
        let configured = server.clone();
        // agentZ's own server is only switched, as Zed lists an extension's without Configure.
        let editable = !server.is_agentz() && row != ServerRow::Given;
        let sign_in = if row == ServerRow::Shared {
            self.mcp_shared_sign_in(server, cx)
        } else {
            self.mcp_row_sign_in(server, row, cx)
        };
        let sign_in::RowSignIn {
            lines: sign_in_lines,
            action: sign_in_action,
            tooltip: sign_in_tooltip,
        } = sign_in;
        let element = h_flex()
            .debug_selector(move || selector)
            .px_4()
            .py_3()
            .gap_4()
            .justify_between()
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_0p5()
                    .child(
                        h_flex()
                            .min_w_0()
                            .gap_2()
                            .child(
                                div()
                                    .min_w_0()
                                    .child(render_row_title(server.name.clone()).truncate()),
                            )
                            .child(account_tag(
                                if server.is_agentz() {
                                    "Built-in"
                                } else if server.is_remote() {
                                    "Remote"
                                } else {
                                    "Local"
                                },
                                Color::Muted,
                                cx,
                            ))
                            .when(row == ServerRow::Given, |title| {
                                title.child(account_tag("Shared", Color::Muted, cx))
                            })
                            .children(
                                // A shared server's sign-in is each machine's; its row says
                                // where below instead.
                                (row != ServerRow::Shared)
                                    .then(|| self.mcp_sign_in_tag(server, cx))
                                    .flatten(),
                            ),
                    )
                    .child(
                        div().min_w_0().overflow_hidden().child(
                            Label::new(server.detail())
                                .size(LabelSize::Small)
                                .color(Color::Muted)
                                .when(editable, |label| label.buffer_font(cx))
                                .truncate(),
                        ),
                    )
                    .children(not_given_note(agents).map(|note| {
                        Label::new(note)
                            .size(LabelSize::XSmall)
                            .color(Color::Placeholder)
                    }))
                    .child(
                        v_flex()
                            .id((
                                "mcp-sign-in-lines",
                                index
                                    + match row {
                                        ServerRow::Own => 0,
                                        ServerRow::Shared => 1000,
                                        ServerRow::Given => 2000,
                                    },
                            ))
                            .gap_0p5()
                            .when_some(sign_in_tooltip, |lines, tooltip| {
                                lines.tooltip(Tooltip::text(tooltip))
                            })
                            .children(sign_in_lines),
                    )
                    .children(questions),
            )
            .child(
                h_flex()
                    .flex_none()
                    .gap_1()
                    .children(accounts_menu)
                    .children(sign_in_action)
                    .when(editable, |actions| {
                        actions
                            .child(
                                div()
                                    .debug_selector(move || format!("mcp-server-configure-{index}"))
                                    .child(
                                        IconButton::new(
                                            ("mcp-server-configure", index),
                                            IconName::Settings,
                                        )
                                        .icon_size(IconSize::Small)
                                        .tooltip(Tooltip::text("Configure MCP Server"))
                                        .on_click(
                                            cx.listener(move |this, _, window, cx| {
                                                this.open_mcp_server_form(
                                                    configured.is_remote(),
                                                    Some(&configured),
                                                    window,
                                                    cx,
                                                )
                                            }),
                                        ),
                                    ),
                            )
                            .child(
                                div()
                                    .debug_selector(move || format!("mcp-server-delete-{index}"))
                                    .child({
                                        let name = name.clone();
                                        IconButton::new(
                                            ("mcp-server-delete", index),
                                            IconName::Trash,
                                        )
                                        .icon_size(IconSize::Small)
                                        .tooltip(Tooltip::text("Uninstall MCP Server"))
                                        .on_click(
                                            cx.listener(move |this, _, _, cx| {
                                                this.confirm_delete_mcp_server(
                                                    &name,
                                                    row == ServerRow::Shared,
                                                    cx,
                                                )
                                            }),
                                        )
                                    }),
                            )
                    })
                    .child(
                        div()
                            .debug_selector(move || format!("mcp-server-switch-{index}"))
                            .child(
                                Switch::new(("mcp-server-switch", index), server.enabled.into())
                                    .disabled(row == ServerRow::Given)
                                    .on_click(cx.listener(move |this, state, _, cx| {
                                        let enabled = *state == ToggleState::Selected;
                                        if row == ServerRow::Shared {
                                            this.change_shared_mcp_server(
                                                &name,
                                                |servers, index| servers[index].enabled = enabled,
                                                cx,
                                            );
                                        } else {
                                            this.send_mcp_server_request(
                                                Request::SetMcpServerEnabled {
                                                    name: name.clone(),
                                                    enabled,
                                                },
                                                "Couldn't change the server",
                                                cx,
                                            )
                                        }
                                    })),
                            ),
                    ),
            )
            .into_any_element();
        searchable(&[&server.name, &server.detail()], element, cx)
    }

    /// Asks before a server goes, its settings and sign-in with it, since nothing brings them
    /// back.
    fn confirm_delete_mcp_server(&mut self, name: &str, is_shared: bool, cx: &mut Context<Self>) {
        let page = cx.weak_entity();
        let deleted = name.to_string();
        let request = ConfirmRequest::delete_mcp_server(name, is_shared, move |_, cx| {
            let name = deleted.clone();
            page.update(cx, |page, cx| {
                if is_shared {
                    page.update_shared(
                        |shared| {
                            shared.mcp_servers.retain(|server| server.name != name);
                            shared.forget_mcp_answers();
                        },
                        cx,
                    );
                } else {
                    page.send_mcp_server_request(
                        Request::DeleteMcpServer(name),
                        "Couldn't delete the server",
                        cx,
                    )
                }
            })
            .log_err();
        });
        cx.emit(SettingsPageEvent::Confirm(request));
    }

    fn render_add_mcp_server_menu(&self, cx: &mut Context<Self>) -> AnyElement {
        let page = cx.weak_entity();
        div()
            .debug_selector(|| "add-mcp-server".into())
            .child(
                PopoverMenu::new("add-mcp-server-menu")
                    .menu(move |window, cx| {
                        let page = page.clone();
                        Some(ContextMenu::build(window, cx, move |menu, _, _| {
                            menu.item(
                                ContextMenuEntry::new("Add Local Server")
                                    .icon(IconName::Terminal)
                                    .icon_color(Color::Muted)
                                    .handler(on_page(&page, |page, window, cx| {
                                        page.open_mcp_server_form(false, None, window, cx)
                                    })),
                            )
                            .item(
                                ContextMenuEntry::new("Add Remote Server")
                                    .icon(IconName::ToolWeb)
                                    .icon_color(Color::Muted)
                                    .handler(on_page(&page, |page, window, cx| {
                                        page.open_mcp_server_form(true, None, window, cx)
                                    })),
                            )
                        }))
                    })
                    .trigger(
                        Button::new("add-mcp-server", "Add Server")
                            .style(ButtonStyle::Subtle)
                            .label_size(LabelSize::Small)
                            .color(Color::Muted)
                            .start_icon(
                                Icon::new(IconName::Plus)
                                    .size(IconSize::XSmall)
                                    .color(Color::Muted),
                            )
                            .end_icon(
                                Icon::new(IconName::ChevronDown)
                                    .size(IconSize::XSmall)
                                    .color(Color::Muted),
                            ),
                    )
                    .anchor(gpui::Anchor::TopRight)
                    .offset(gpui::point(px(0.), px(4.))),
            )
            .into_any_element()
    }

    /// Sends a change to the machine the list is of, to say why if it fails.
    fn send_mcp_server_request(
        &mut self,
        request: Request,
        failure: &'static str,
        cx: &mut Context<Self>,
    ) {
        self.mcp_server_error = None;
        let response = self.agents_client(cx).read(cx).request(request);
        cx.spawn(async move |this, cx| {
            let Err(error) = response.await else {
                return;
            };
            this.update(cx, |this, cx| {
                this.mcp_server_error = Some(format!("{failure}: {error:#}").into());
                cx.notify();
            })
            .log_err();
        })
        .detach();
        cx.notify();
    }
}

/// What a list without servers says.
fn render_no_servers(message: &'static str) -> AnyElement {
    div()
        .debug_selector(|| "mcp-servers-empty".into())
        .child(render_empty_row(message))
        .into_any_element()
}

/// An installed agent, for the agents a server doesn't reach.
struct McpAgent {
    id: AgentId,
    name: String,
}

impl McpAgent {
    fn ignores_servers(&self) -> bool {
        IGNORES_MCP_SERVERS.contains(&self.id.0.as_ref())
    }
}

/// Which agents don't get the server: those that ignore ACP's MCP servers. The rest take a
/// remote one too, through agentZ's bridge if they only run local ones (design/mcp-auth topic
/// 13).
fn not_given_note(agents: &[McpAgent]) -> Option<String> {
    let ignoring: Vec<&str> = agents
        .iter()
        .filter(|agent| agent.ignores_servers())
        .map(|agent| agent.name.as_str())
        .collect();
    let verb = match ignoring.len() {
        0 => return None,
        1 => "ignores",
        _ => "ignore",
    };
    Some(format!(
        "Not given to {}, which {verb} the MCP servers agentZ gives agents.",
        join_names(&ignoring)
    ))
}

#[cfg(test)]
mod tests;
