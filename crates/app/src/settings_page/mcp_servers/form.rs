//! Zed's Add Local Server and Add Remote Server forms, which also configure a server: its name,
//! command and variables, or URL and headers, saved to the machine or to Shared.

use agentz_protocol::Request;
use agentz_protocol::mcp_servers::{McpServer, McpTransport, OAuthClient};
use gpui::{AnyElement, App, Context, Entity, Focusable, Window};
use text_input::TextInput;
use ui::{Tooltip, prelude::*};
use util::ResultExt as _;

use super::super::kept_forms::{KeptForms, field_texts};
use super::super::sharing::MachineScope;
use super::super::skills::render_error;
use super::super::{
    EnvRow, SettingsPage, new_text_input, new_variable_row, render_row, render_section,
    render_section_with_actions,
};
use super::{McpServerForm, McpServersPage};
use crate::controls::{ActionButton, ActionStyle, text_field};
use crate::server_client::ServerClient;
use crate::shared_settings::SharedSection;

#[derive(Clone, Copy)]
enum Pairs {
    Env,
    Headers,
}

impl Pairs {
    fn rows(self, form: &mut McpServerForm) -> &mut Vec<EnvRow> {
        match self {
            Pairs::Env => &mut form.env,
            Pairs::Headers => &mut form.headers,
        }
    }
}

impl McpServerForm {
    fn fields(&self) -> Vec<&Entity<TextInput>> {
        let mut fields = vec![&self.name];
        let rows = if self.remote {
            fields.push(&self.url);
            &self.headers
        } else {
            fields.extend([&self.command, &self.args]);
            &self.env
        };
        fields.extend(rows.iter().flat_map(|row| [&row.key, &row.value]));
        if self.remote {
            fields.extend([&self.client_id, &self.client_secret]);
        }
        fields
    }

    /// Whether anything changed in it would be lost with it.
    pub(in super::super) fn is_changed(&self, cx: &App) -> bool {
        self.saving.is_none() && field_texts(self.fields(), cx) != self.opened_with
    }

    /// What the form says, as the server keeps it. Rows without a name are left out, as Zed's
    /// form leaves them out.
    pub(super) fn server(&self, cx: &App) -> McpServer {
        let text = |input: &Entity<TextInput>| input.read(cx).text().trim().to_string();
        let pairs = |rows: &[EnvRow]| {
            rows.iter()
                .map(|row| (text(&row.key), row.value.read(cx).text().to_string()))
                .filter(|(key, _)| !key.is_empty())
                .collect()
        };
        let transport = if self.remote {
            // The client ID field's, falling back to the configured client's — a client
            // the user registered is kept with the server (its secret never is).
            let client_id = text(&self.client_id);
            McpTransport::Remote {
                url: text(&self.url),
                headers: pairs(&self.headers),
                oauth: (!client_id.is_empty())
                    .then(|| OAuthClient { client_id })
                    .or_else(|| self.oauth.clone()),
            }
        } else {
            McpTransport::Local {
                command: text(&self.command),
                args: self
                    .args
                    .read(cx)
                    .text()
                    .split_whitespace()
                    .map(str::to_string)
                    .collect(),
                env: pairs(&self.env),
            }
        };
        McpServer {
            name: text(&self.name),
            enabled: self.enabled,
            transport,
            kept_off: self.kept_off.clone(),
            sign_in: None,
            missing_environment: Vec::new(),
        }
    }
}

impl SettingsPage {
    pub(super) fn open_mcp_server_form(
        &mut self,
        remote: bool,
        server: Option<&McpServer>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let scope = self.lists_view(SharedSection::McpServers, cx);
        let replacing = server.map(|server| server.name.clone());
        self.mcp_server_error = None;
        let kept = &mut cx.default_global::<KeptForms>().mcp_server;
        if let Some(form) = kept.take_if(|form| {
            form.remote == remote && form.replacing == replacing && form.scope == scope
        }) {
            window.focus(&form.name.focus_handle(cx), cx);
            self.mcp_servers_page = McpServersPage::Form(form);
            cx.notify();
            return;
        }
        let (command, args, env, url, headers, oauth) = match server.map(|server| &server.transport)
        {
            Some(McpTransport::Local { command, args, env }) => (
                command.clone(),
                args.join(" "),
                env.clone(),
                String::new(),
                Vec::new(),
                None,
            ),
            Some(McpTransport::Remote {
                url,
                headers,
                oauth,
            }) => (
                String::new(),
                String::new(),
                Vec::new(),
                url.clone(),
                headers.clone(),
                oauth.clone(),
            ),
            Some(McpTransport::Agentz) | None => Default::default(),
        };
        let rows = |kind: Pairs, pairs: Vec<(String, String)>, cx: &mut Context<Self>| {
            pairs
                .iter()
                .map(|(key, value)| pair_row(kind, key, value, cx))
                .collect::<Vec<_>>()
        };
        let name = new_text_input(
            "my-mcp-server",
            server.map_or("", |server| server.name.as_str()),
            cx,
        );
        let client_id = new_text_input(
            "Client ID",
            oauth
                .as_ref()
                .map(|oauth| oauth.client_id.as_str())
                .unwrap_or(""),
            cx,
        );
        let client_secret = cx.new(|cx| {
            let mut input = TextInput::new("Client secret, if the issuer gave one", cx).masked();
            input.set_text("", cx);
            input
        });
        window.focus(&name.focus_handle(cx), cx);
        let mut form = McpServerForm {
            scope,
            remote,
            replacing,
            enabled: server.is_none_or(|server| server.enabled),
            kept_off: server
                .map(|server| server.kept_off.clone())
                .unwrap_or_default(),
            name,
            command: new_text_input("/path/to/server", &command, cx),
            args: new_text_input("--flag value", &args, cx),
            env: rows(Pairs::Env, env, cx),
            url: new_text_input("https://example.com/mcp", &url, cx),
            headers: rows(Pairs::Headers, headers, cx),
            oauth,
            client_id,
            client_secret,
            static_auth_confirmed: false,
            error: None,
            saving: None,
            opened_with: Vec::new(),
        };
        form.opened_with = field_texts(form.fields(), cx);
        self.mcp_servers_page = McpServersPage::Form(form);
        cx.notify();
    }

    /// Cancel, which throws what was changed away.
    fn cancel_mcp_server_form(&mut self, cx: &mut Context<Self>) {
        self.mcp_servers_page = McpServersPage::List;
        cx.notify();
    }

    pub(in super::super) fn save_mcp_server_form(&mut self, cx: &mut Context<Self>) {
        let client: Entity<ServerClient> = self.agents_client(cx);
        let (shared, server) = match &mut self.mcp_servers_page {
            McpServersPage::Form(form) if form.saving.is_none() => {
                (form.scope == MachineScope::Shared, form.server(cx))
            }
            _ => return,
        };
        if self.confirm_mcp_static_auth(&server, cx) {
            return;
        }
        if shared {
            self.save_shared_mcp_server(cx);
            return;
        }
        let McpServersPage::Form(form) = &mut self.mcp_servers_page else {
            return;
        };
        let others = client
            .read(cx)
            .mcp_servers()
            .iter()
            .map(|other| other.name.as_str())
            .filter(|other| Some(*other) != form.replacing.as_deref());
        if let Err(error) = server.validate(others) {
            form.error = Some(error.into());
            cx.notify();
            return;
        }
        let request = client.read(cx).request(Request::SaveMcpServer {
            replacing: form.replacing.clone(),
            server,
        });
        form.error = None;
        form.saving = Some(cx.spawn(async move |this, cx| {
            let saved = request.await;
            this.update(cx, |this, cx| {
                let McpServersPage::Form(form) = &mut this.mcp_servers_page else {
                    return;
                };
                form.saving = None;
                match saved {
                    Ok(_) => this.mcp_servers_page = McpServersPage::List,
                    Err(error) => form.error = Some(format!("{error:#}").into()),
                }
                cx.notify();
            })
            .log_err();
        }));
        cx.notify();
    }

    /// Keeps the form's server in Shared, in place of the one configured.
    fn save_shared_mcp_server(&mut self, cx: &mut Context<Self>) {
        let McpServersPage::Form(form) = &mut self.mcp_servers_page else {
            return;
        };
        let server = form.server(cx);
        let replacing = form.replacing.clone();
        let others = self
            .app_settings
            .read(cx)
            .settings()
            .shared
            .mcp_servers
            .iter()
            .map(|other| other.name.as_str())
            .filter(|other| Some(*other) != replacing.as_deref());
        if let Err(error) = server.validate(others) {
            form.error = Some(error.into());
            cx.notify();
            return;
        }
        self.update_shared(
            |shared| {
                let servers = &mut shared.mcp_servers;
                match replacing.and_then(|name| servers.iter().position(|other| other.name == name))
                {
                    Some(index) => servers[index] = server,
                    None => servers.push(server),
                }
            },
            cx,
        );
        self.mcp_servers_page = McpServersPage::List;
        cx.notify();
    }

    /// Zed's form in its words: Server Name, then Command, Arguments and Environment Variables,
    /// or URL and Headers; then Cancel and Save. Zed's timeout and OAuth client ID are left
    /// out: ACP gives agents neither.
    pub(super) fn render_mcp_server_form(
        &self,
        form: &McpServerForm,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let field = |input: &Entity<TextInput>, monospace: bool, cx: &App| {
            div()
                .w(px(320.))
                .child(
                    text_field(input, false, window, cx).when(monospace, |field| {
                        field.font_buffer(cx).text_size(rems_from_px(12_f32))
                    }),
                )
                .into_any_element()
        };
        let mut rows = vec![render_row(
            "Server Name",
            "Required. A unique name used to identify this MCP server.",
            field(&form.name, false, cx),
            cx,
        )];
        if form.remote {
            rows.push(render_row(
                "URL",
                "Required. The base URL of the remote MCP server.",
                field(&form.url, true, cx),
                cx,
            ));
        } else {
            rows.push(render_row(
                "Command",
                "Required. Path to the executable that launches the server.",
                field(&form.command, true, cx),
                cx,
            ));
            rows.push(render_row(
                "Arguments",
                "Space-separated arguments passed to the command.",
                field(&form.args, true, cx),
                cx,
            ));
        }
        let server = render_section("Server", rows, cx);
        let pairs = if form.remote {
            self.render_mcp_pairs(
                form,
                Pairs::Headers,
                "Headers",
                "HTTP headers sent with each request to the server.",
                window,
                cx,
            )
        } else {
            self.render_mcp_pairs(
                form,
                Pairs::Env,
                "Environment variables",
                // The machine's own variables fill `${NAME}` in the pairs (topic 14).
                "Environment variables provided to the server process. ${NAME} uses the \
                 machine's own environment variable.",
                window,
                cx,
            )
        };
        let sign_in = self.render_mcp_sign_in_section(form, window, cx);
        let error = form
            .error
            .clone()
            .map(|error| render_error(error, "mcp-server-form-error"));
        let is_saving = form.saving.is_some();
        let actions = h_flex()
            .justify_end()
            .gap_2()
            .child(
                div().debug_selector(|| "mcp-server-cancel".into()).child(
                    ActionButton::new("mcp-server-cancel", "Cancel")
                        .style(ActionStyle::Ghost)
                        .on_click(cx.listener(|this, _, _, cx| this.cancel_mcp_server_form(cx))),
                ),
            )
            .child(
                div().debug_selector(|| "mcp-server-save".into()).child(
                    ActionButton::new(
                        "mcp-server-save",
                        if is_saving { "Saving…" } else { "Save" },
                    )
                    .style(ActionStyle::Primary)
                    .disabled(is_saving)
                    .on_click(cx.listener(|this, _, _, cx| this.save_mcp_server_form(cx))),
                ),
            )
            .into_any_element();
        [server, pairs]
            .into_iter()
            .chain(sign_in)
            .chain(error)
            .chain([actions])
            .collect()
    }

    /// The environment variables or headers, a name and a value a row, as the custom agent
    /// form's.
    fn render_mcp_pairs(
        &self,
        form: &McpServerForm,
        kind: Pairs,
        title: &'static str,
        description: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (rows, add_id, remove_id) = match kind {
            Pairs::Env => (&form.env, "mcp-server-add-env", "mcp-server-remove-env"),
            Pairs::Headers => (
                &form.headers,
                "mcp-server-add-header",
                "mcp-server-remove-header",
            ),
        };
        let field = |input: &Entity<TextInput>, cx: &App| {
            text_field(input, false, window, cx)
                .font_buffer(cx)
                .text_size(rems_from_px(12_f32))
        };
        let mut items: Vec<AnyElement> = rows
            .iter()
            .enumerate()
            .map(|(index, row)| {
                h_flex()
                    .px_4()
                    .py_2()
                    .gap_2()
                    .child(div().w(px(180.)).child(field(&row.key, cx)))
                    .child(Label::new("=").color(Color::Muted))
                    .child(div().flex_1().min_w_0().child(field(&row.value, cx)))
                    .child(
                        IconButton::new((remove_id, index), IconName::Close)
                            .icon_size(IconSize::Small)
                            .tooltip(Tooltip::text("Remove"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let McpServersPage::Form(form) = &mut this.mcp_servers_page {
                                    let rows = kind.rows(form);
                                    if index < rows.len() {
                                        rows.remove(index);
                                    }
                                }
                                cx.notify();
                            })),
                    )
                    .into_any_element()
            })
            .collect();
        if items.is_empty() {
            items.push(
                div()
                    .px_4()
                    .py_3()
                    .child(Label::new("None.").color(Color::Muted))
                    .into_any_element(),
            );
        }
        let add = div()
            .debug_selector(move || add_id.into())
            .child(
                Button::new(add_id, "Add")
                    .style(ButtonStyle::Subtle)
                    .label_size(LabelSize::Small)
                    .color(Color::Muted)
                    .start_icon(
                        Icon::new(IconName::Plus)
                            .size(IconSize::XSmall)
                            .color(Color::Muted),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        let row = pair_row(kind, "", "", cx);
                        // So the new name can be typed straight away.
                        window.focus(&row.key.focus_handle(cx), cx);
                        if let McpServersPage::Form(form) = &mut this.mcp_servers_page {
                            kind.rows(form).push(row);
                        }
                        cx.notify();
                    })),
            )
            .into_any_element();
        v_flex()
            .gap_2()
            .child(render_section_with_actions(title, items, add, cx))
            .child(
                Label::new(description)
                    .size(LabelSize::Small)
                    .color(Color::Muted),
            )
            .into_any_element()
    }
}

/// A row of the environment variables or headers.
fn pair_row(kind: Pairs, key: &str, value: &str, cx: &mut App) -> EnvRow {
    let row = new_variable_row(key, value, cx);
    if let Pairs::Headers = kind {
        row.key
            .update(cx, |input, cx| input.set_placeholder("Name", cx));
    }
    row
}
