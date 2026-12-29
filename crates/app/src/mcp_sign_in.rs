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
use ui::prelude::*;
use util::ResultExt as _;

use crate::controls::ActionButton;
use crate::dialog_layout::{
    DialogFrame, FooterRole, dialog_body, dialog_footer, dialog_input, dialog_surface,
    dialog_title, footer_button,
};
use crate::form_fields::tabs_within;
use crate::page_callback::PageCallback;
use crate::quick_loading::loading_line;
use crate::server_client::ServerClient;
use crate::status_marks::render_failed_icon;

const KEY_CONTEXT: &str = "McpSignInDialog";
/// The mock's (`web-app-B`).
const DIALOG_WIDTH: Pixels = px(470.);
const DIDNT_FINISH: &str = "The sign-in didn't finish.";
/// No attempt outlives the server's own expiry, so the dialog doesn't watch longer.
const WATCH: Duration = Duration::from_secs(11 * 60);

pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("enter", menu::Confirm, Some(KEY_CONTEXT)),
        KeyBinding::new("escape", menu::Cancel, Some(KEY_CONTEXT)),
    ]);
    crate::form_fields::bind_keys(KEY_CONTEXT, cx);
}

/// Where the dialog's attempt at signing in stands.
enum Attempt {
    /// `Start` hasn't been answered yet.
    Starting,
    /// Its page waits for the user in their browser.
    Waiting(SharedString),
    /// The server needs a client registered with it by hand: its Configure's fields take one
    /// (topic 7).
    ClientNeeded,
    /// Why it's over, without secrets: the server's own words are sanitized already.
    Failed(SharedString),
}

/// The dialog over the thread or Settings, as `web-app-B`: the page to open, then the
/// address to paste back where nothing else takes the browser back.
pub(crate) struct McpSignInDialog {
    client: Entity<ServerClient>,
    server: String,
    /// The secret Configure's field collected, when the issuer wants a client the user
    /// registered themselves: kept only here, for Retry.
    client_secret: Option<String>,
    attempt: Attempt,
    /// The attempt got its page: a sign-in the server reports from then on is its own, also
    /// after a status meanwhile read as the attempt's end.
    got_page: bool,
    /// The page opened here, and the browser's way back from it.
    page_callback: Entity<PageCallback>,
    /// The paste field was given the keys as it appeared.
    focused_field: bool,
    finished: bool,
    focus_handle: FocusHandle,
    _start: Task<()>,
    _watch: Task<()>,
    _subscriptions: [Subscription; 2],
}

impl McpSignInDialog {
    /// The dialog for `server`'s sign-in on `client`'s machine, asking once.
    pub(crate) fn new(
        client: Entity<ServerClient>,
        server: String,
        client_secret: Option<String>,
        cx: &mut Context<Self>,
    ) -> Self {
        let page_callback = cx.new(|cx| {
            let sender = client.clone();
            let server = server.clone();
            PageCallback::new(
                client.clone(),
                "http://127.0.0.1:…/callback?code=…",
                "Signed in. You can close this tab and go back to agentZ.",
                move |callback_url, cx| {
                    sender
                        .read(cx)
                        .request(Request::McpSignIn(McpSignInRequest::Complete {
                            server: server.clone(),
                            callback_url,
                        }))
                },
                cx,
            )
        });
        let subscriptions = [
            cx.observe(&client, |this, _, cx| this.status_changed(cx)),
            cx.observe(&page_callback, |_, _, cx| cx.notify()),
        ];
        let mut this = Self {
            client,
            server,
            client_secret,
            attempt: Attempt::Starting,
            got_page: false,
            page_callback,
            focused_field: false,
            finished: false,
            focus_handle: cx.focus_handle(),
            _start: Task::ready(()),
            _watch: Task::ready(()),
            _subscriptions: subscriptions,
        };
        this.start(cx);
        this
    }

    /// Asks the server for a page to sign in on, and opens it. Again after one that failed.
    fn start(&mut self, cx: &mut Context<Self>) {
        self.attempt = Attempt::Starting;
        self.got_page = false;
        self.focused_field = false;
        self.page_callback
            .update(cx, |callback, cx| callback.close(cx));
        let request = self
            .client
            .read(cx)
            .request(Request::McpSignIn(McpSignInRequest::Start {
                server: self.server.clone(),
                client_secret: self.client_secret.clone(),
            }));
        self._start = cx.spawn(async move |this, cx| {
            let answer = request.await;
            this.update(cx, |this, cx| {
                match answer {
                    Ok(agentz_protocol::Response::McpSignInStarted { authorization_url }) => {
                        let page = SharedString::from(authorization_url);
                        this.attempt = Attempt::Waiting(page.clone());
                        this.got_page = true;
                        // A browser blocks a page the web app opens by itself: its button does.
                        if cfg!(not(target_family = "wasm")) {
                            this.open_page(page, cx);
                        }
                    }
                    // ClientNeeded: the status's note says why.
                    Ok(_) => this.attempt = Attempt::ClientNeeded,
                    Err(error) => this.failed(format!("{error:#}"), cx),
                }
                cx.notify();
            })
            .log_err();
        });
        // The server ends an attempt that never finishes; the dialog doesn't wait past it.
        self._watch = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(WATCH).await;
            this.update(cx, |this, cx| {
                if !this.finished && matches!(this.attempt, Attempt::Starting | Attempt::Waiting(_))
                {
                    this.failed(DIDNT_FINISH, cx);
                }
            })
            .log_err();
        });
        cx.notify();
    }

    /// The attempt is over: nothing takes its page's address any more.
    fn failed(&mut self, error: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.attempt = Attempt::Failed(error.into());
        self.page_callback
            .update(cx, |callback, cx| callback.close(cx));
        cx.notify();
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

    /// Follows the server's sign-in while its page waits: signed in, the dialog closes, and an
    /// attempt that failed or ran out says so. Before that what the server says is older.
    fn status_changed(&mut self, cx: &mut Context<Self>) {
        if self.finished || !self.got_page {
            return;
        }
        let Some(status) = self.status(cx) else {
            return;
        };
        let is_waiting = matches!(self.attempt, Attempt::Waiting(_));
        match status.state {
            McpSignInState::SignedIn => {
                self.finished = true;
                cx.emit(DismissEvent);
            }
            _ if !is_waiting => {}
            McpSignInState::Error(error) => self.failed(error, cx),
            // The attempt's expiry landed: it never completed.
            McpSignInState::NeedsSignIn if !self.page_callback.read(cx).is_submitting() => {
                self.failed(DIDNT_FINISH, cx)
            }
            _ => cx.notify(),
        }
    }

    fn open_page(&mut self, page: SharedString, cx: &mut Context<Self>) {
        self.page_callback
            .update(cx, |callback, cx| callback.open(page, cx));
    }

    /// Whether the address the browser lands on is asked for: nothing else takes it back.
    fn pastes_address(&self, cx: &App) -> bool {
        match &self.attempt {
            Attempt::Waiting(page) => self.page_callback.read(cx).needs_pasting(page, cx),
            _ => false,
        }
    }

    /// Enter: sends what's pasted, or tries again what failed.
    fn confirm(&mut self, cx: &mut Context<Self>) {
        if matches!(self.attempt, Attempt::Failed(_)) {
            self.start(cx);
        } else if self.pastes_address(cx) {
            self.page_callback
                .update(cx, |callback, cx| callback.submit_address(cx));
        }
    }

    /// The dialog going away without `dismiss` (the shell's modal layer dropping it):
    /// an attempt still waiting for its browser step ends with it, as does one the server is
    /// still starting, which would wait there until it expires.
    pub(crate) fn will_dismiss(&mut self, cx: &mut Context<Self>) {
        let is_under_way = matches!(self.attempt, Attempt::Starting)
            || self
                .status(cx)
                .is_some_and(|status| status.state == McpSignInState::Authenticating);
        if !self.finished && is_under_way {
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
        let error_line =
            |error: SharedString| Label::new(error).size(LabelSize::Small).color(Color::Error);
        let page = match &self.attempt {
            Attempt::Starting => {
                return div()
                    .py_4()
                    .child(
                        loading_line("Asking for a sign-in page…").label_size(LabelSize::Default),
                    )
                    .into_any_element();
            }
            Attempt::ClientNeeded => {
                return Label::new(format!(
                    "{} needs a client you register with it. Add its client ID (and secret) to \
                     the server.",
                    self.server
                ))
                .size(LabelSize::Small)
                .color(Color::Muted)
                .into_any_element();
            }
            Attempt::Failed(error) => {
                return h_flex()
                    .debug_selector(|| "mcp-sign-in-failed".into())
                    .py_1()
                    .gap_2()
                    .items_start()
                    .child(render_failed_icon())
                    .child(div().min_w_0().child(error_line(error.clone())))
                    .into_any_element();
            }
            Attempt::Waiting(page) => page.clone(),
        };
        let callback = self.page_callback.read(cx);
        let page_error = callback.error().cloned();
        let address_error = callback.address_error().cloned();
        let address = callback.address().clone();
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
                        .child(dialog_input(&address, address_error.is_some(), window, cx)),
                )
                .children(address_error.map(error_line))
        });
        v_flex()
            .gap_3()
            .child(
                Label::new("Approve access in your browser.")
                    .size(LabelSize::Small)
                    .color(Color::Muted),
            )
            .child(
                div().debug_selector(|| "mcp-sign-in-open".into()).child(
                    ActionButton::new("mcp-sign-in-open", "Open Sign-In Page")
                        .end_icon(Icon::new(IconName::ArrowUpRight))
                        .on_click(
                            cx.listener(move |this, _, _, cx| this.open_page(page.clone(), cx)),
                        ),
                ),
            )
            .children(page_error.map(error_line))
            .children(field)
            .child(loading_line("Waiting for you to finish…"))
            .into_any_element()
    }
}

impl EventEmitter<DismissEvent> for McpSignInDialog {}

impl Focusable for McpSignInDialog {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        // The field is the dialog's focus while it's asked for, as the mock focuses it.
        if self.pastes_address(cx) {
            self.page_callback
                .read(cx)
                .address()
                .read(cx)
                .focus_handle(cx)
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
                window.focus(&self.focus_handle(cx), cx);
            }
        }
        let body = self.body(window, cx);
        let mut buttons = vec![footer_button(
            "mcp-sign-in-cancel",
            "Cancel",
            FooterRole::Cancel,
            false,
            cx.listener(|this, _, _, cx| this.dismiss(cx)),
            window,
        )];
        if matches!(self.attempt, Attempt::Failed(_)) {
            buttons.push(footer_button(
                "mcp-sign-in-retry",
                "Retry",
                FooterRole::Primary,
                false,
                cx.listener(|this, _, window, cx| {
                    // The button goes with what failed.
                    window.focus(&this.focus_handle, cx);
                    this.start(cx)
                }),
                window,
            ));
        }
        let surface = dialog_surface(DialogFrame::Card, DIALOG_WIDTH, window, cx);
        tabs_within(surface, &self.focus_handle)
            .key_context(KEY_CONTEXT)
            .track_focus(&self.focus_handle)
            .debug_selector(|| "mcp-sign-in-dialog".into())
            .on_action(cx.listener(|this, _: &menu::Cancel, _, cx| this.dismiss(cx)))
            .on_action(cx.listener(|this, _: &menu::Confirm, _, cx| this.confirm(cx)))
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
            .child(dialog_footer(None, buttons, window, cx))
    }
}

#[cfg(test)]
mod tests;
