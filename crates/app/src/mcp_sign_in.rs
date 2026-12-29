//! Signing an MCP server in, from its row in Settings or a thread's card
//! (`design/mcp-auth` topics 5–7): "Sign in to <server>" in the shell's modal layer.
//!
//! The server binds `127.0.0.1:<port>/callback` and answers `Start` with the page to
//! open. On This Mac the browser reaches it on its own; on an SSH machine its port is
//! forwarded over the connection first, as a login page's is (agent_login); for a
//! machine reached over the network or the relay the app listens on the port itself and
//! sends what comes back as `Complete` over its connection (`loopback_callback`). Where
//! nothing can listen — the web app, or the port is taken here — the dialog falls back to
//! pasting the address the browser lands on (topic 6 B), which the same `Complete`
//! checks take.

use std::time::Duration;

use agentz_protocol::Request;
use agentz_protocol::mcp_sign_in::{McpSignInRequest, McpSignInState};
use gpui::{
    AnyElement, App, Context, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable,
    KeyBinding, MouseButton, SharedString, Subscription, Task, Window, div,
};
use text_input::{TextInput, TextInputEvent};
use ui::prelude::*;
use util::ResultExt as _;

#[cfg(not(target_family = "wasm"))]
use agentz_client::ssh::HeldForward;

use crate::controls::{ActionButton, error_line};
use crate::dialog_layout::{
    DialogFrame, FooterRole, dialog_body, dialog_footer, dialog_input, dialog_surface,
    dialog_title, footer_button,
};
use crate::quick_loading::loading_line;
use crate::server_client::ServerClient;

const KEY_CONTEXT: &str = "McpSignInDialog";
/// The mock's (`web-app-B`).
const DIALOG_WIDTH: Pixels = px(470.);
/// No attempt outlives the server's own expiry, so the dialog doesn't watch longer.
const WATCH: Duration = Duration::from_secs(11 * 60);

pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("enter", menu::Confirm, Some(KEY_CONTEXT)),
        KeyBinding::new("escape", menu::Cancel, Some(KEY_CONTEXT)),
    ]);
}

/// The dialog over the thread or Settings, as `web-app-B`: the page to open, then the
/// address to paste back where nothing can listen for it.
pub(crate) struct McpSignInDialog {
    client: Entity<ServerClient>,
    server: String,
    /// Where the browser lands, pasted back.
    callback: Entity<TextInput>,
    /// The page `Start` answered, for "Open Sign-In Page".
    page: Option<SharedString>,
    /// The attempt went out: a `SignedIn` that arrived before it — a stale copy — is
    /// no finish, only one the attempt made is.
    attempt_began: bool,
    /// `Complete` is in flight.
    submitting: bool,
    /// The server needs a client registered with it by hand: its Configure's fields
    /// take one (topic 7).
    client_needed: bool,
    /// What went wrong, without secrets: the server's own words are sanitized already.
    error: Option<SharedString>,
    /// The machine's port couldn't be forwarded over SSH: pasting is the way.
    #[cfg(not(target_family = "wasm"))]
    forward_failed: bool,
    /// The forwarded ports, held until the sign-in settles.
    #[cfg(not(target_family = "wasm"))]
    forwards: Vec<HeldForward>,
    #[cfg(not(target_family = "wasm"))]
    _forwarding: Task<()>,
    /// The page's callback listening on this computer, for a machine reached without SSH,
    /// until the dialog goes.
    #[cfg(not(target_family = "wasm"))]
    callback_listener: Option<crate::loopback_callback::CallbackListener>,
    #[cfg(not(target_family = "wasm"))]
    _sending_callbacks: Task<()>,
    finished: bool,
    focus_handle: FocusHandle,
    _start: Task<()>,
    _watch: Task<()>,
    _subscriptions: Vec<Subscription>,
}

impl McpSignInDialog {
    /// The dialog for `server`'s sign-in on `client`'s machine, asking once. `client_secret`
    /// is the secret Configure's field collected when the issuer wants a client the user
    /// registered themselves — it's never kept.
    pub(crate) fn new(
        client: Entity<ServerClient>,
        server: String,
        client_secret: Option<String>,
        cx: &mut Context<Self>,
    ) -> Self {
        let callback = cx.new(|cx| TextInput::new("http://127.0.0.1:…/callback?code=…", cx));
        let request = client
            .read(cx)
            .request(Request::McpSignIn(McpSignInRequest::Start {
                server: server.clone(),
                client_secret,
            }));
        let start = cx.spawn(async move |this, cx| {
            let answer = request.await;
            this.update(cx, |this, cx| {
                match answer {
                    Ok(agentz_protocol::Response::McpSignInStarted { authorization_url }) => {
                        this.attempt_began = true;
                        this.page = Some(authorization_url.clone().into());
                        this.open_page(&authorization_url, cx);
                    }
                    // ClientNeeded: the status's note says why.
                    Ok(_) => {
                        this.client_needed = true;
                    }
                    Err(error) => {
                        this.error = Some(format!("{error:#}").into());
                    }
                }
                cx.notify();
            })
            .log_err();
        });
        // The server ends an attempt that never finishes; the dialog doesn't wait past it.
        let watch = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(WATCH).await;
            this.update(cx, |this, cx| {
                if !this.finished && this.error.is_none() && !this.client_needed {
                    this.error = Some("The sign-in didn't finish. Cancel and try again.".into());
                    cx.notify();
                }
            })
            .log_err();
        });
        let observer = cx.observe(&client, |this, _, cx| this.status_changed(cx));
        let editor = cx.subscribe(&callback, |this, _, _: &TextInputEvent, cx| {
            // A full pasted address finishes the sign-in on its own.
            this.submit_ready_paste(cx);
        });
        Self {
            client,
            server,
            callback,
            page: None,
            attempt_began: false,
            submitting: false,
            client_needed: false,
            error: None,
            #[cfg(not(target_family = "wasm"))]
            forward_failed: false,
            #[cfg(not(target_family = "wasm"))]
            forwards: Vec::new(),
            #[cfg(not(target_family = "wasm"))]
            _forwarding: Task::ready(()),
            #[cfg(not(target_family = "wasm"))]
            callback_listener: None,
            #[cfg(not(target_family = "wasm"))]
            _sending_callbacks: Task::ready(()),
            finished: false,
            focus_handle: cx.focus_handle(),
            _start: start,
            _watch: watch,
            _subscriptions: vec![observer, editor],
        }
    }

    /// The server's status for this dialog's server.
    fn status(&self, cx: &App) -> Option<agentz_protocol::mcp_sign_in::McpSignInStatus> {
        self.client
            .read(cx)
            .mcp_servers()
            .iter()
            .find(|server| server.name == self.server)
            .and_then(|server| server.sign_in.clone())
    }

    /// Follows the server's sign-in: the attempt's `SignedIn` closes the dialog;
    /// `ClientNeeded` and a failure say what to do.
    fn status_changed(&mut self, cx: &mut Context<Self>) {
        if self.finished {
            return;
        }
        let Some(status) = self.status(cx) else {
            return;
        };
        match &status.state {
            McpSignInState::Authenticating => self.attempt_began = true,
            McpSignInState::SignedIn if self.attempt_began => {
                self.finished = true;
                cx.emit(DismissEvent);
                return;
            }
            McpSignInState::ClientNeeded => {
                self.client_needed = true;
            }
            McpSignInState::Error(error) if self.attempt_began => {
                self.error = Some(error.clone().into());
            }
            // The attempt's expiry landed: it never completed.
            McpSignInState::NeedsSignIn if self.attempt_began && !self.submitting => {
                self.error = Some("The sign-in didn't finish. Cancel and try again.".into());
            }
            _ => {}
        }
        cx.notify();
    }

    /// Opens the attempt's page. On an SSH machine its `localhost` ports are forwarded
    /// first so the callback lands there, as a browser login's are; where that can't be
    /// done the paste field is the way. The web app never opens the page itself — a
    /// browser blocks it — its button does.
    fn open_page(&mut self, url: &str, cx: &mut Context<Self>) {
        #[cfg(target_family = "wasm")]
        {
            let _ = url;
            let _ = cx;
        }
        #[cfg(not(target_family = "wasm"))]
        {
            let forwards = self
                .client
                .read(cx)
                .ssh()
                .map(|ssh| (ssh, crate::agent_login::loopback_forwards(url)))
                .filter(|(_, forwards)| !forwards.is_empty());
            let Some((ssh, forwards)) = forwards else {
                self.listen_for_callback(url, cx);
                cx.open_url(url);
                return;
            };
            self.forward_failed = false;
            let runtime = reqwest_client::runtime().handle().clone();
            let forwarding = runtime.spawn({
                let runtime = runtime.clone();
                async move {
                    let mut held = Vec::new();
                    for forward in forwards {
                        held.push(ssh.hold_forward(forward, runtime.clone()).await?);
                    }
                    anyhow::Ok(held)
                }
            });
            let url = url.to_string();
            self._forwarding = cx.spawn(async move |this, cx| {
                let held = forwarding
                    .await
                    .map_err(anyhow::Error::from)
                    .and_then(|held| held);
                this.update(cx, |this, cx| {
                    match held {
                        Ok(held) => {
                            this.forwards.extend(held);
                            cx.open_url(&url);
                        }
                        Err(error) => {
                            log::error!("couldn't forward the sign-in page's port: {error:#}");
                            this.forward_failed = true;
                        }
                    }
                    cx.notify();
                })
                .log_err();
            });
        }
    }

    /// For a machine reached without SSH, listens here on the port the page sends the
    /// browser back to and sends what comes back as `Complete`. Where the port is taken
    /// here, the paste field is the way.
    #[cfg(not(target_family = "wasm"))]
    fn listen_for_callback(&mut self, url: &str, cx: &mut Context<Self>) {
        use crate::loopback_callback::{AnswerPages, Callback, listen, send_hits};

        if matches!(
            self.client.read(cx).transport(),
            crate::server_client::Transport::Local | crate::server_client::Transport::Ssh(_)
        ) {
            return;
        }
        let Some(callback) = Callback::of_page(url) else {
            return;
        };
        match listen(
            &callback,
            AnswerPages {
                theme: crate::shell::artifact_pages::page_theme(cx),
                worked: format!("Signed in to {}", self.server),
                failed: "The sign-in didn't work",
                shows_reason: false,
            },
        ) {
            Ok((listener, hits)) => {
                self.callback_listener = Some(listener);
                self._sending_callbacks = send_hits(
                    hits,
                    |this: &mut Self, callback_url, cx| {
                        this.client.read(cx).request(Request::McpSignIn(
                            McpSignInRequest::Complete {
                                server: this.server.clone(),
                                callback_url,
                            },
                        ))
                    },
                    cx,
                );
            }
            Err(error) => log::info!("pasting the sign-in's address back: {error:#}"),
        }
    }

    /// The field's whole text, when it parses as an address: a pasted callback.
    fn submit_ready_paste(&mut self, cx: &mut Context<Self>) {
        let text = self.callback.read(cx).text().trim().to_string();
        if text.is_empty() || self.submitting || self.finished {
            return;
        }
        if url::Url::parse(&text)
            .ok()
            .is_some_and(|url| url.query().is_some())
        {
            self.submit(cx);
        }
    }

    /// Sends the pasted address to the attempt (`Complete`); the server checks it's the
    /// callback it registered.
    fn submit(&mut self, cx: &mut Context<Self>) {
        if self.submitting || self.finished {
            return;
        }
        let text = self.callback.read(cx).text().trim().to_string();
        if url::Url::parse(&text).is_err() {
            self.error = Some("That isn't an address. Paste the whole address.".into());
            cx.notify();
            return;
        }
        self.submitting = true;
        self.error = None;
        let request =
            self.client
                .read(cx)
                .request(Request::McpSignIn(McpSignInRequest::Complete {
                    server: self.server.clone(),
                    callback_url: text,
                }));
        cx.spawn(async move |this, cx| {
            let answer = request.await;
            this.update(cx, |this, cx| {
                this.submitting = false;
                if let Err(error) = answer {
                    this.error = Some(format!("{error:#}").into());
                }
                cx.notify();
            })
            .log_err();
        })
        .detach();
        cx.notify();
    }

    /// The dialog going away without `dismiss` (the shell's modal layer dropping it):
    /// an attempt still waiting for its browser step ends with it.
    pub(crate) fn will_dismiss(&mut self, cx: &mut Context<Self>) {
        if self.is_authenticating(cx) {
            self.client.read(cx).send(
                Request::McpSignIn(McpSignInRequest::Cancel {
                    server: self.server.clone(),
                }),
                cx,
            );
        }
        self.finished = true;
    }

    /// Whether the attempt waits for its browser step.
    pub(crate) fn is_authenticating(&self, cx: &App) -> bool {
        !self.finished
            && self
                .status(cx)
                .is_some_and(|status| status.state == McpSignInState::Authenticating)
    }

    /// Escape, a click beside it, or Cancel: an attempt still waiting ends with the
    /// dialog.
    fn dismiss(&mut self, cx: &mut Context<Self>) {
        self.will_dismiss(cx);
        cx.emit(DismissEvent);
    }

    fn body(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if self.client_needed {
            return v_flex()
                .gap_2p5()
                .child(
                    Label::new(format!(
                        "{} needs a client you register with it. Add its client ID (and \
                         secret) to the server.",
                        self.server
                    ))
                    .size(LabelSize::Small)
                    .color(Color::Muted),
                )
                .into_any_element();
        }
        if self.page.is_none() && self.error.is_none() {
            return div()
                .py_4()
                .child(loading_line("Asking for a sign-in page…").label_size(LabelSize::Default))
                .into_any_element();
        }
        let error = self
            .error
            .clone()
            .map(|error| error_line(error).into_any_element());
        let open = self.page.clone().map(|page| {
            div()
                .debug_selector(|| "mcp-sign-in-open".into())
                .child(
                    ActionButton::new("mcp-sign-in-open", "Open Sign-In Page")
                        .end_icon(Icon::new(IconName::ArrowUpRight))
                        .on_click(move |_, _, cx| cx.open_url(&page)),
                )
                .into_any_element()
        });
        v_flex()
            .gap_3()
            .child(
                Label::new(
                    "Approve access in your browser. It then opens a page that may not \
                     load: copy that page's address and paste it here.",
                )
                .size(LabelSize::Small)
                .color(Color::Muted),
            )
            .children(open)
            .child(
                div()
                    .debug_selector(|| "mcp-sign-in-callback".into())
                    .child(dialog_input(
                        &self.callback,
                        self.error.is_some(),
                        window,
                        cx,
                    )),
            )
            .children(error)
            .into_any_element()
    }
}

impl EventEmitter<DismissEvent> for McpSignInDialog {}

impl Focusable for McpSignInDialog {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        // The field is the dialog's focus, as the mock focuses it.
        self.callback.read(cx).focus_handle(cx)
    }
}

impl Render for McpSignInDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = self.body(window, cx);
        dialog_surface(DialogFrame::Card, DIALOG_WIDTH, window, cx)
            .key_context(KEY_CONTEXT)
            .track_focus(&self.focus_handle)
            .debug_selector(|| "mcp-sign-in-dialog".into())
            .on_action(cx.listener(|this, _: &menu::Cancel, _, cx| this.dismiss(cx)))
            .on_action(cx.listener(|this, _: &menu::Confirm, _, cx| this.submit(cx)))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .text_ui(cx)
            .child(
                dialog_body(window)
                    .gap_1()
                    .child(dialog_title(
                        format!("Sign in to {}", self.server),
                        window,
                        cx,
                    ))
                    .child(body),
            )
            .child(dialog_footer(
                None,
                vec![footer_button(
                    "mcp-sign-in-cancel",
                    "Cancel",
                    FooterRole::Cancel,
                    false,
                    cx.listener(|this, _, _, cx| this.dismiss(cx)),
                    window,
                )],
                window,
                cx,
            ))
    }
}
