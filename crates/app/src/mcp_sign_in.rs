//! Signing an MCP server in, from its row in Settings or a thread's card
//! (`design/mcp-auth` topics 5–7): "Sign in to <server>" in the shell's modal layer.
//!
//! The server binds `127.0.0.1:<port>/callback` and answers `Start` with the page to
//! open, which comes back to it as an agent login's does ([`crate::page_callback`]), and the
//! dialog closes by itself. Only where nothing here can take the browser back there — the web
//! app, or the port is taken here — it asks for the address the browser lands on (topic 6 B),
//! which the same `Complete` checks take.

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

use crate::controls::ActionButton;
use crate::dialog_layout::{
    DialogFrame, FooterRole, dialog_body, dialog_footer, dialog_input, dialog_surface,
    dialog_title, footer_button,
};
use crate::page_callback::PageCallback;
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
/// address to paste back where nothing else takes the browser back.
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
    /// The page opened here, and the browser's way back from it.
    page_callback: Entity<PageCallback>,
    /// The paste field was given the keys as it appeared.
    focused_field: bool,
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
                        let page = SharedString::from(authorization_url);
                        this.page = Some(page.clone());
                        // A browser blocks a page the web app opens by itself: its button does.
                        if cfg!(not(target_family = "wasm")) {
                            this.open_page(page, cx);
                        }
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
        let page_callback = cx.new(|_| {
            let sender = client.clone();
            let server = server.clone();
            PageCallback::new(
                client.clone(),
                "Signed in. You can close this tab and go back to agentZ.",
                move |callback_url, cx| {
                    sender
                        .read(cx)
                        .request(Request::McpSignIn(McpSignInRequest::Complete {
                            server: server.clone(),
                            callback_url,
                        }))
                },
            )
        });
        let page_observer = cx.observe(&page_callback, |_, _, cx| cx.notify());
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
            page_callback,
            focused_field: false,
            finished: false,
            focus_handle: cx.focus_handle(),
            _start: start,
            _watch: watch,
            _subscriptions: vec![observer, editor, page_observer],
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

    fn open_page(&mut self, page: SharedString, cx: &mut Context<Self>) {
        self.page_callback
            .update(cx, |callback, cx| callback.open(page, cx));
    }

    /// Whether the address the browser lands on is asked for: nothing else takes it back.
    fn pastes_address(&self, cx: &App) -> bool {
        self.page
            .as_ref()
            .is_some_and(|page| self.page_callback.read(cx).needs_pasting(page, cx))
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
        if self.submitting || self.finished || !self.pastes_address(cx) {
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
        if !self.finished
            && self
                .status(cx)
                .is_some_and(|status| status.state == McpSignInState::Authenticating)
        {
            self.client.read(cx).send(
                Request::McpSignIn(McpSignInRequest::Cancel {
                    server: self.server.clone(),
                }),
                cx,
            );
        }
        self.finished = true;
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
        let error =
            |error: SharedString| Label::new(error).size(LabelSize::Small).color(Color::Error);
        let page_error = self.page_callback.read(cx).error().cloned().map(error);
        let failed = self.error.is_some();
        let open = self.page.clone().map(|page| {
            div().debug_selector(|| "mcp-sign-in-open".into()).child(
                ActionButton::new("mcp-sign-in-open", "Open Sign-In Page")
                    .end_icon(Icon::new(IconName::ArrowUpRight))
                    .on_click(cx.listener(move |this, _, _, cx| this.open_page(page.clone(), cx))),
            )
        });
        let field = self.pastes_address(cx).then(|| {
            v_flex()
                .gap_1p5()
                .child(
                    Label::new(
                        "If the page doesn't load after you approve, copy its address and paste \
                         it here.",
                    )
                    .size(LabelSize::Small)
                    .color(Color::Muted),
                )
                .child(
                    div()
                        .debug_selector(|| "mcp-sign-in-callback".into())
                        .child(dialog_input(&self.callback, failed, window, cx)),
                )
        });
        v_flex()
            .gap_3()
            .child(
                Label::new("Approve access in your browser.")
                    .size(LabelSize::Small)
                    .color(Color::Muted),
            )
            .children(open)
            .children(page_error)
            .children(field)
            .children(self.error.clone().map(error))
            .when(!failed && self.page.is_some(), |body| {
                body.child(loading_line("Waiting for you to finish…"))
            })
            .into_any_element()
    }
}

impl EventEmitter<DismissEvent> for McpSignInDialog {}

impl Focusable for McpSignInDialog {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        // The field is the dialog's focus while it's asked for, as the mock focuses it.
        if self.pastes_address(cx) {
            self.callback.read(cx).focus_handle(cx)
        } else {
            self.focus_handle.clone()
        }
    }
}

impl Render for McpSignInDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The field appears once the page is known, after the dialog took the keys.
        if !self.focused_field && self.pastes_address(cx) {
            self.focused_field = true;
            if self.focus_handle.is_focused(window) {
                window.focus(&self.callback.focus_handle(cx), cx);
            }
        }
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

#[cfg(test)]
mod tests;
