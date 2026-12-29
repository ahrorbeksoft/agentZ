//! A server's sign-in on the MCP Servers page (design/mcp-auth topics 1–2, 12–14): the
//! row's tag and its one signed-in line, a shared row's list of the machines signed in,
//! and Configure's Sign-in section with its client fields. Each machine signs in by
//! itself; none uses another's sign-in.

use std::time::SystemTime;

use agentz_protocol::Request;
use agentz_protocol::mcp_servers::{McpServer, McpTransport, OAuthClient};
use agentz_protocol::mcp_sign_in::{McpSignInRequest, McpSignInState, McpSignInStatus};
use gpui::{AnyElement, App, Context, Entity, Window};
use text_input::TextInput;
use ui::prelude::*;
use util::ResultExt as _;

use super::super::sharing::MachineScope;
use super::super::{SettingsPage, SettingsPageEvent, account_tag, render_row, render_section};
use super::{McpServerForm, McpServersPage, ServerRow};
use crate::confirm_dialog::ConfirmRequest;
use crate::controls::text_field;
use crate::machines::Machines;
use crate::mcp_sign_in::McpSignInDialog;
use crate::names::join_names;
use crate::server_client::ServerClient;
use crate::settings_page::rows::row_button;
use crate::times::{format_ago, format_moment};

/// What a row's sign-in needs: a small line and a button.
pub(super) struct RowSignIn {
    /// Under the URL: "Signed in here", "Signed in on This Mac and proton", and the
    /// missing-environment warning.
    pub lines: Vec<AnyElement>,
    /// The row's action: Log Out or Authenticate.
    pub action: Option<AnyElement>,
    /// A shared row's per-machine list, on hover.
    pub tooltip: Option<String>,
}

impl RowSignIn {
    fn empty() -> Self {
        Self {
            lines: Vec::new(),
            action: None,
            tooltip: None,
        }
    }
}

/// A shared row's sign-in, as [`SettingsPage::shared_mcp_sign_in`] reads the machines.
#[derive(Debug, PartialEq)]
pub(super) struct SharedSignIn {
    /// "Signed in on This Mac and proton", or "Not signed in on any machine".
    pub line: String,
    /// Each machine's take, a line each, on hover.
    pub tooltip: Option<String>,
    /// This Mac has the server and isn't signed in: the row offers it.
    pub authenticate_here: bool,
}

/// A machine's take on a shared server, for the shared row's tooltip.
enum MachineSignIn {
    SignedIn,
    SigningIn,
    Off,
    NotAsked,
    Needs,
}

impl MachineSignIn {
    fn of(server: &McpServer) -> Self {
        if !server.enabled {
            return Self::Off;
        }
        match server.sign_in.as_ref().map(|status| &status.state) {
            Some(McpSignInState::SignedIn) => Self::SignedIn,
            Some(McpSignInState::Authenticating) => Self::SigningIn,
            Some(McpSignInState::NotAsked) => Self::NotAsked,
            _ => Self::Needs,
        }
    }

    /// Its tooltip's tail after the machine's name.
    fn line(&self, status: Option<&McpSignInStatus>) -> String {
        match self {
            Self::SignedIn => match status.and_then(|status| status.signed_in_at) {
                Some(at) => format!("signed in {}", short_date(at)),
                None => "signed in".into(),
            },
            Self::SigningIn => "signing in".into(),
            Self::Off => "switched off".into(),
            Self::NotAsked => "needs no sign-in".into(),
            Self::Needs => "not signed in".into(),
        }
    }
}

/// The machine's server that a shared one is there, once its list is in. Matching the address
/// too keeps a re-pointed server out: its save signed it out.
fn given_server<'a>(client: &'a ServerClient, shared: &McpServer) -> Option<&'a McpServer> {
    let McpTransport::Remote { url, .. } = &shared.transport else {
        return None;
    };
    if !client.is_session_loaded() {
        return None;
    }
    client.mcp_servers().iter().find(|other| {
        other.name == shared.name
            && matches!(&other.transport, McpTransport::Remote { url: other, .. } if other == url)
    })
}

/// "Dec 14", as the rows show a sign-in's day.
fn short_date(at: SystemTime) -> String {
    chrono::DateTime::<chrono::Local>::from(at)
        .format("%b %-d")
        .to_string()
}

impl SettingsPage {
    /// The tag after a remote row's kind: "Needs sign-in" yellow or "Signed in" green
    /// (topic 1 C). A static Authorization header means no sign-in at all (topic 13 A).
    pub(super) fn mcp_sign_in_tag(&self, server: &McpServer, cx: &App) -> Option<gpui::Div> {
        if !server.is_remote() || server.has_static_authorization() {
            return None;
        }
        let status = server.sign_in.as_ref()?;
        let (label, color, selector) = match &status.state {
            McpSignInState::SignedIn => ("Signed in", Color::Success, "signed-in"),
            McpSignInState::Authenticating => ("Signing in", Color::Muted, "signing-in"),
            McpSignInState::NotAsked => return None,
            _ => ("Needs sign-in", Color::Warning, "needs-sign-in"),
        };
        let name = server.name.clone();
        Some(
            account_tag(label, color, cx)
                .debug_selector(move || format!("mcp-server-{selector}-{name}")),
        )
    }

    /// A machine row's sign-in: its line and button, and the missing-environment note
    /// (topic 14). Shared's row is derived from the machines instead.
    pub(super) fn mcp_row_sign_in(
        &self,
        server: &McpServer,
        row: ServerRow,
        cx: &mut Context<Self>,
    ) -> RowSignIn {
        let mut parts = RowSignIn::empty();
        // `${NAME}` this machine can't fill in (topic 14 B).
        let label = self.agents_client(cx).read(cx).label().clone();
        for name in &server.missing_environment {
            let selector = format!("mcp-server-unset-{name}");
            parts.lines.push(
                div()
                    .debug_selector(move || selector)
                    .child(
                        Label::new(format!("{name} isn't set on {label}."))
                            .size(LabelSize::XSmall)
                            .color(Color::Warning),
                    )
                    .into_any_element(),
            );
        }
        if !server.is_remote() || server.has_static_authorization() || row == ServerRow::Shared {
            return parts;
        }
        let Some(status) = &server.sign_in else {
            return self.needs_sign_in_parts(server, parts, cx);
        };
        // Signing in to it would only fail. Configure still offers it, as an answer that wasn't
        // "sign in" may not have been the server's last word.
        if status.state == McpSignInState::NotAsked {
            return parts;
        }
        if status.state != McpSignInState::SignedIn {
            return self.needs_sign_in_parts(server, parts, cx);
        }
        let mut line = "Signed in here".to_string();
        if let Some(at) = status.signed_in_at {
            line.push_str(&format!(" · {}", short_date(at)));
        }
        parts.lines.push(
            Label::new(line)
                .size(LabelSize::Small)
                .color(Color::Muted)
                .into_any_element(),
        );
        let server_name = server.name.clone();
        let clicked = server_name.clone();
        parts.action = Some(
            div()
                .debug_selector(move || format!("mcp-server-sign-out-{server_name}"))
                .child(
                    row_button(format!("mcp-server-sign-out-{}", server.name), "Log Out").on_click(
                        cx.listener(move |this, _, _, cx| this.log_out_mcp_server(&clicked, cx)),
                    ),
                )
                .into_any_element(),
        );
        parts
    }

    /// A machine's row that asks for a sign-in: Authenticate signs this machine in by
    /// itself, as every machine does (the user's change of December 14, 2026, in place of
    /// topics 10 and 11).
    fn needs_sign_in_parts(
        &self,
        server: &McpServer,
        mut parts: RowSignIn,
        cx: &mut Context<Self>,
    ) -> RowSignIn {
        let server_name = server.name.clone();
        let clicked = server_name.clone();
        parts.action = Some(
            div()
                .debug_selector(move || format!("mcp-server-authenticate-{server_name}"))
                .child(
                    row_button(
                        format!("mcp-server-authenticate-{}", server.name),
                        "Authenticate",
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.authenticate_mcp_server(&clicked, None, cx)
                    })),
                )
                .into_any_element(),
        );
        parts
    }

    /// What a shared server's row says of its sign-ins (topic 12 A): Shared holds no
    /// token, so it lists the machines whose server of that name and address is signed
    /// in. `None` for a server that doesn't sign in, by its header or by what every machine
    /// heard from it.
    pub(super) fn shared_mcp_sign_in(&self, server: &McpServer, cx: &App) -> Option<SharedSignIn> {
        if !server.is_remote() || server.has_static_authorization() {
            return None;
        }
        let local = Machines::local(cx);
        let mut signed_in_on: Vec<SharedString> = Vec::new();
        let mut authenticate_here = false;
        let mut asked = false;
        let mut tooltip = Vec::new();
        for client in self.machines.read(cx).clients() {
            let is_local = *client == local;
            let client = client.read(cx);
            let Some(found) = given_server(client, server) else {
                continue;
            };
            let state = MachineSignIn::of(found);
            tooltip.push(format!(
                "{} · {}",
                client.label(),
                state.line(found.sign_in.as_ref())
            ));
            asked |= !matches!(state, MachineSignIn::NotAsked);
            match state {
                MachineSignIn::SignedIn => signed_in_on.push(client.label().clone()),
                MachineSignIn::Needs => authenticate_here |= is_local,
                _ => {}
            }
        }
        if !tooltip.is_empty() && !asked {
            return None;
        }
        Some(SharedSignIn {
            line: if signed_in_on.is_empty() {
                "Not signed in on any machine".to_string()
            } else {
                format!("Signed in on {}", join_names(&signed_in_on))
            },
            tooltip: (!tooltip.is_empty()).then(|| tooltip.join("\n")),
            authenticate_here,
        })
    }

    /// A shared row's sign-in: [`Self::shared_mcp_sign_in`]'s line, each machine's take
    /// on hover, and Authenticate on This Mac while it isn't signed in there.
    pub(super) fn mcp_shared_sign_in(
        &self,
        server: &McpServer,
        cx: &mut Context<Self>,
    ) -> RowSignIn {
        let mut parts = RowSignIn::empty();
        let Some(summary) = self.shared_mcp_sign_in(server, cx) else {
            return parts;
        };
        parts.tooltip = summary.tooltip;
        parts.lines.push(
            Label::new(summary.line)
                .size(LabelSize::Small)
                .color(Color::Muted)
                .into_any_element(),
        );
        if summary.authenticate_here {
            let server_name = server.name.clone();
            let clicked = server_name.clone();
            parts.action = Some(
                div()
                    .debug_selector(move || format!("mcp-server-authenticate-{server_name}"))
                    .child(
                        row_button(
                            format!("mcp-server-authenticate-{}", server.name),
                            format!("Authenticate on {}", Machines::local(cx).read(cx).label()),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.open_mcp_sign_in(Machines::local(cx), &clicked, None, cx)
                        })),
                    )
                    .into_any_element(),
            );
        }
        parts
    }

    /// Signing `name` in on the machine the list shows: the dialog over the page (the
    /// shell hosts it). `secret` is Configure's field's, only ever handed to `Start`.
    fn authenticate_mcp_server(
        &mut self,
        name: &str,
        secret: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let client = self.agents_client(cx);
        self.open_mcp_sign_in(client, name, secret, cx);
    }

    /// Opens the sign-in's dialog.
    pub(super) fn open_mcp_sign_in(
        &mut self,
        client: Entity<ServerClient>,
        name: &str,
        secret: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let name = name.to_string();
        let dialog = cx.new(|cx| McpSignInDialog::new(client, name, secret, cx));
        cx.emit(SettingsPageEvent::OpenMcpSignIn(dialog));
    }

    /// Log Out on a signed-in server's row or section: this machine's sign-in only.
    fn log_out_mcp_server(&mut self, name: &str, cx: &mut Context<Self>) {
        let request = Request::McpSignIn(McpSignInRequest::LogOut {
            server: name.to_string(),
        });
        self.send_mcp_server_request(request, "Couldn't log out", cx);
    }

    /// A save adding a static Authorization header to a server signed in now ends the
    /// sign-in, so it asks first (topic 13 A). Returns whether it asked: the save
    /// continues on the answer.
    pub(super) fn confirm_mcp_static_auth(
        &mut self,
        server: &McpServer,
        cx: &mut Context<Self>,
    ) -> bool {
        let (confirmed, shared, replacing) = match &self.mcp_servers_page {
            McpServersPage::Form(form) => (
                form.static_auth_confirmed,
                form.scope == MachineScope::Shared,
                form.replacing.clone(),
            ),
            _ => return false,
        };
        if confirmed || !server.has_static_authorization() {
            return false;
        }
        let Some(saved) = self.saved_mcp_server(shared, replacing.as_deref(), cx) else {
            return false;
        };
        let is_signed_in = |server: &McpServer| {
            server
                .sign_in
                .as_ref()
                .is_some_and(|status| status.state == McpSignInState::SignedIn)
        };
        // Shared holds no sign-in: the header would end each machine's.
        let signed_in = if shared {
            self.machines
                .read(cx)
                .clients()
                .iter()
                .any(|client| given_server(client.read(cx), &saved).is_some_and(is_signed_in))
        } else {
            is_signed_in(&saved)
        };
        if !signed_in || saved.has_static_authorization() {
            return false;
        }
        let page = cx.weak_entity();
        let name = server.name.clone();
        cx.emit(SettingsPageEvent::Confirm(ConfirmRequest {
            icon: IconName::Exit,
            title: format!("Log out of {name}?").into(),
            message: "Its header will be used instead.".into(),
            confirm_label: "Log Out".into(),
            ..ConfirmRequest::question(move |_, cx| {
                page.update(cx, |page, cx| {
                    if let McpServersPage::Form(form) = &mut page.mcp_servers_page {
                        form.static_auth_confirmed = true;
                    }
                    page.save_mcp_server_form(cx)
                })
                .log_err();
            })
        }));
        true
    }

    /// The server the open form configures, as the machine or Shared keeps it — what a
    /// Sign-in section is of, whatever the form's fields say now.
    fn saved_mcp_server(&self, shared: bool, name: Option<&str>, cx: &App) -> Option<McpServer> {
        let name = name?;
        if shared {
            return self
                .shared_settings(cx)
                .mcp_servers
                .iter()
                .find(|server| server.name == name)
                .cloned();
        }
        self.agents_client(cx)
            .read(cx)
            .mcp_servers()
            .iter()
            .find(|server| server.name == name)
            .cloned()
    }

    /// The state of the sign-in the open form's Authenticate starts: the machine's, or for a
    /// shared server the one on the app's own machine, since Shared itself holds none.
    fn form_sign_in_state(
        &self,
        form: &McpServerForm,
        saved: &McpServer,
        cx: &App,
    ) -> Option<McpSignInState> {
        let status = if form.scope == MachineScope::Shared {
            given_server(Machines::local(cx).read(cx), saved)?
                .sign_in
                .clone()
        } else {
            saved.sign_in.clone()
        };
        status.map(|status| status.state)
    }

    /// Whether the form shows the fields for a client the user registered with the issuer
    /// themselves (topic 7): once the server asks for one, and while one is kept, to sign in
    /// again with its secret, which isn't kept, or to correct it. Not while signed in.
    pub(in super::super) fn mcp_form_asks_for_client(
        &self,
        form: &McpServerForm,
        cx: &App,
    ) -> bool {
        if !form.remote {
            return false;
        }
        let is_shared = form.scope == MachineScope::Shared;
        let Some(saved) = self
            .saved_mcp_server(is_shared, form.replacing.as_deref(), cx)
            .filter(|saved| !saved.has_static_authorization())
        else {
            return false;
        };
        let has_client = matches!(
            &saved.transport,
            McpTransport::Remote { oauth: Some(_), .. }
        );
        match self.form_sign_in_state(form, &saved, cx) {
            Some(McpSignInState::ClientNeeded) => true,
            Some(McpSignInState::SignedIn | McpSignInState::Authenticating) => false,
            _ => has_client,
        }
    }

    /// Configure's Sign-in section under Headers (topic 2 C): which machine it's signed
    /// in on, when, the last renewal, the access granted, the issuer and how agentZ
    /// registered — and Log Out, or Authenticate. Only a saved remote server has one,
    /// and never one with a static Authorization header.
    pub(super) fn render_mcp_sign_in_section(
        &self,
        form: &McpServerForm,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !form.remote || form.replacing.is_none() {
            return None;
        }
        let saved = self.saved_mcp_server(
            form.scope == MachineScope::Shared,
            form.replacing.as_deref(),
            cx,
        )?;
        if saved.has_static_authorization() {
            return None;
        }
        let is_shared = form.scope == MachineScope::Shared;
        let state = self.form_sign_in_state(form, &saved, cx);
        if is_shared {
            return self.render_shared_sign_in_section(form, &saved, state, window, cx);
        }
        let status = saved.sign_in.clone();
        let empty = || gpui::Empty.into_any_element();
        let mut rows = Vec::new();
        match &state {
            Some(McpSignInState::SignedIn) => {
                let Some(status) = &status else {
                    return None;
                };
                let label = self.agents_client(cx).read(cx).label().clone();
                let server_name = saved.name;
                let (title, action) = (
                    format!("Signed in on {label}"),
                    div()
                        .debug_selector(|| "mcp-sign-in-log-out".into())
                        .child(
                            row_button("mcp-sign-in-log-out", "Log Out").on_click(cx.listener(
                                move |this, _, _, cx| this.log_out_mcp_server(&server_name, cx),
                            )),
                        )
                        .into_any_element(),
                );
                let now = crate::clock::now();
                let mut line = status
                    .signed_in_at
                    .map(|at| format_moment(at, now))
                    .unwrap_or_else(|| "Signed in".into());
                if let Some(renewed) = status.renewed_at {
                    line.push_str(&format!(
                        " · renewed {}, renews by itself",
                        format_ago(renewed, now)
                    ));
                } else if status.expires_at.is_some() {
                    line.push_str(" · renews by itself");
                }
                rows.push(render_row(title, line, action, cx));
                if !status.scopes.is_empty() {
                    rows.push(render_row(
                        "Access",
                        format!("{} · as the server granted it", status.scopes.join(" | ")),
                        empty(),
                        cx,
                    ));
                }
                let mut issuer = status.issuer.clone().unwrap_or_default();
                if let Ok(url) = url::Url::parse(&issuer)
                    && let Some(host) = url.host_str()
                {
                    issuer = host.to_string();
                }
                if !issuer.is_empty() {
                    let registered = match status.registration.as_deref() {
                        Some("configured") => " · client you added",
                        Some(_) => " · client registered by agentZ",
                        None => "",
                    };
                    rows.push(render_row(
                        "Signs in with",
                        format!("{issuer}{registered}"),
                        empty(),
                        cx,
                    ));
                }
            }
            Some(McpSignInState::Authenticating) => {
                let server_name = saved.name;
                let action = div()
                    .debug_selector(|| "mcp-sign-in-cancel".into())
                    .child(
                        row_button("mcp-sign-in-cancel", "Cancel").on_click(cx.listener(
                            move |this, _, _, cx| {
                                this.send_mcp_server_request(
                                    Request::McpSignIn(McpSignInRequest::Cancel {
                                        server: server_name.clone(),
                                    }),
                                    "Couldn't cancel the sign-in",
                                    cx,
                                )
                            },
                        )),
                    )
                    .into_any_element();
                rows.push(render_row(
                    "Signing in…",
                    "Finish it in your browser.",
                    action,
                    cx,
                ));
            }
            _ => {
                let title = match state {
                    Some(McpSignInState::NotAsked) => "No sign-in",
                    _ => "Needs sign-in",
                };
                let action = self.render_authenticate(form, saved.name, false, cx);
                rows.push(render_row(title, why_sign_in(state.as_ref()), action, cx));
            }
        }
        rows.extend(self.render_client_fields(form, window, cx));
        Some(render_section("Sign-in", rows, cx))
    }

    /// A shared server's section: each machine signs in by itself, so it says where it is
    /// signed in, as its row does, and signs in the app's own machine. `None` for a server no
    /// machine asks a sign-in for.
    fn render_shared_sign_in_section(
        &self,
        form: &McpServerForm,
        saved: &McpServer,
        state: Option<McpSignInState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let summary = self.shared_mcp_sign_in(saved, cx)?;
        let (description, action) = if summary.authenticate_here {
            (
                why_sign_in(state.as_ref()),
                self.render_authenticate(form, saved.name.clone(), true, cx),
            )
        } else {
            (
                "Each machine signs in by itself.".to_string(),
                gpui::Empty.into_any_element(),
            )
        };
        let mut rows = vec![render_row(summary.line, description, action, cx)];
        rows.extend(self.render_client_fields(form, window, cx));
        Some(render_section("Sign-in", rows, cx))
    }

    fn render_authenticate(
        &self,
        form: &McpServerForm,
        server_name: String,
        is_shared: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let secret = form.client_secret.clone();
        div()
            .debug_selector(|| "mcp-sign-in-authenticate".into())
            .child(
                row_button("mcp-sign-in-authenticate", "Authenticate").on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.authenticate_from_form(&server_name, is_shared, secret.clone(), cx)
                    },
                )),
            )
            .into_any_element()
    }

    /// Client ID, kept with the server, and Client Secret, only handed to the sign-in, while
    /// [`Self::mcp_form_asks_for_client`].
    fn render_client_fields(
        &self,
        form: &McpServerForm,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        if !self.mcp_form_asks_for_client(form, cx) {
            return Vec::new();
        }
        let field = |input: &Entity<TextInput>, window: &mut Window, cx: &App| {
            div()
                .debug_selector({
                    let is_secret = *input == form.client_secret;
                    move || {
                        if is_secret {
                            "mcp-client-secret".into()
                        } else {
                            "mcp-client-id".into()
                        }
                    }
                })
                .w(px(320.))
                .max_w_full()
                .child(text_field(input, false, window, cx))
                .into_any_element()
        };
        vec![
            render_row(
                "Client ID",
                "A client you registered with the server's issuer.",
                field(&form.client_id, window, cx),
                cx,
            ),
            render_row(
                "Client secret",
                "If the issuer gave one. It's handed to the sign-in only.",
                field(&form.client_secret, window, cx),
                cx,
            ),
        ]
    }

    /// Configure's Authenticate: the client the fields name is kept with the server first
    /// (topic 7), or taken off it once the ID is emptied, then the dialog starts on it: on the
    /// machine the form was opened on, or for a shared server on the app's own.
    fn authenticate_from_form(
        &mut self,
        name: &str,
        shared: bool,
        secret_input: Entity<TextInput>,
        cx: &mut Context<Self>,
    ) {
        let secret = secret_input.read(cx).text().trim().to_string();
        let secret = (!secret.is_empty()).then_some(secret);
        self.mcp_server_error = None;
        let client_id = match &self.mcp_servers_page {
            McpServersPage::Form(form) => form.client_id.read(cx).text().trim().to_string(),
            _ => String::new(),
        };
        let oauth_client = (!client_id.is_empty()).then_some(OAuthClient { client_id });
        let client = if shared {
            Machines::local(cx)
        } else {
            self.agents_client(cx)
        };
        let changed = client
            .read(cx)
            .mcp_servers()
            .iter()
            .find(|server| server.name == name)
            .cloned()
            .and_then(|mut server| {
                let McpTransport::Remote { oauth, .. } = &mut server.transport else {
                    return None;
                };
                if *oauth == oauth_client {
                    return None;
                }
                *oauth = oauth_client.clone();
                Some(server)
            });
        let Some(changed) = changed else {
            secret_input.update(cx, |input, cx| input.set_text("", cx));
            self.open_mcp_sign_in(client, name, secret, cx);
            return;
        };
        let request = client.read(cx).request(Request::SaveMcpServer {
            replacing: Some(name.to_string()),
            server: changed.clone(),
        });
        let name = name.to_string();
        cx.spawn(async move |page, cx| {
            let saved = request.await;
            page.update(cx, |page, cx| match saved {
                Ok(_) => {
                    // Kept until here, so a failure doesn't lose what was typed.
                    secret_input.update(cx, |input, cx| input.set_text("", cx));
                    if shared {
                        // The machine has it already, and is shown to: giving it Shared's
                        // again would end the sign-in that starts here.
                        client.update(cx, |client, cx| client.show_mcp_server(changed, cx));
                        page.change_shared_mcp_server(
                            &name,
                            |servers, index| {
                                if let McpTransport::Remote { oauth, .. } =
                                    &mut servers[index].transport
                                {
                                    *oauth = oauth_client;
                                }
                            },
                            cx,
                        );
                    }
                    page.open_mcp_sign_in(client, &name, secret, cx)
                }
                Err(error) => {
                    page.mcp_server_error =
                        Some(format!("Couldn't save the client: {error:#}").into());
                    cx.notify();
                }
            })
            .log_err();
        })
        .detach();
    }
}

/// Why a server's sign-in is needed, under Authenticate's title.
fn why_sign_in(state: Option<&McpSignInState>) -> String {
    match state {
        Some(McpSignInState::Expired) => "The sign-in ended; sign in again.".into(),
        Some(McpSignInState::Error(error)) => error.clone(),
        Some(McpSignInState::ClientNeeded) => {
            "It needs a client registered with it by hand — its client ID (and secret, if it \
             asks for one) below."
                .into()
        }
        Some(McpSignInState::NotAsked) => "The server didn't ask for one.".into(),
        _ => "The server asks for one.".into(),
    }
}
