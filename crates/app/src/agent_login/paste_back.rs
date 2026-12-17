//! The address the browser ends on, pasted back where nothing on this computer reaches the
//! agent's `localhost`. A login's page sends the browser back to the agent's own
//! `localhost`, where its login waits; This Mac's browser reaches it, an SSH machine's port is
//! forwarded ([`super::loopback_forwards`]), and for a machine reached over the network or the
//! relay the app listens on the port itself and carries what comes back over its connection
//! ([`crate::loopback_callback`]). Where the app can't (the web app, or the port is taken
//! here), the page doesn't load, and its address is pasted. The server replays it there
//! ([`Request::CompleteLoginPage`]) either way. The field is MCP sign-in's (`mcp_sign_in.rs`,
//! topic 6 B): a full pasted address submits on its own.

use agentz_protocol::Request;
#[cfg(not(target_family = "wasm"))]
use futures::FutureExt as _;
#[cfg(not(target_family = "wasm"))]
use gpui::SharedString;
use gpui::{AnyElement, App, Context, Window, div};
use ui::prelude::*;
use util::ResultExt as _;

use super::{AgentLogin, KEY_CONTEXT, loopback_ports};
use crate::controls::text_field;
#[cfg(not(target_family = "wasm"))]
use crate::server_client::Transport;

impl AgentLogin {
    /// Whether the login's page comes back to the agent's `localhost` where nothing on this
    /// computer reaches it: no forward, nor the app listening for it.
    pub(super) fn pastes_address(&self, cx: &App) -> bool {
        let thread = self.thread.read(cx);
        let Some(page) = thread.login_page() else {
            return false;
        };
        if loopback_ports(page).is_empty() {
            return false;
        }
        #[cfg(target_family = "wasm")]
        {
            true
        }
        #[cfg(not(target_family = "wasm"))]
        {
            let forwards = matches!(
                thread.client().read(cx).transport(),
                Transport::Local | Transport::Ssh(_)
            );
            let listens = self
                .callback
                .as_ref()
                .is_some_and(|(listening, _)| listening == page);
            !forwards && !listens
        }
    }

    /// For a machine reached without SSH, listens here on the port the page sends the browser
    /// back to, and sends what comes back to the server as a pasted address would go. Where
    /// the port is taken here, the paste field stays.
    #[cfg(not(target_family = "wasm"))]
    pub(super) fn listen_for_callback(&mut self, page: &SharedString, cx: &mut Context<Self>) {
        use crate::loopback_callback::{Callback, listen, send_hits};

        let thread = self.thread.read(cx);
        if matches!(
            thread.client().read(cx).transport(),
            Transport::Local | Transport::Ssh(_)
        ) || thread.login_page() != Some(page)
            || self
                .callback
                .as_ref()
                .is_some_and(|(listening, _)| listening == page)
        {
            return;
        }
        let Some(callback) = Callback::of_page(page) else {
            return;
        };
        match listen(
            &callback,
            "Logged in. You can close this tab and go back to agentZ.",
        ) {
            Ok((listener, hits)) => {
                self.callback = Some((page.clone(), listener));
                self._sending_callbacks = send_hits(
                    hits,
                    |this: &mut Self, address, cx| {
                        let thread = this.thread.read(cx);
                        let Some(connection) = thread.connection() else {
                            return futures::future::ready(Err(anyhow::anyhow!(
                                "the login is over"
                            )))
                            .boxed();
                        };
                        thread
                            .client()
                            .read(cx)
                            .request(Request::CompleteLoginPage {
                                connection,
                                address,
                            })
                    },
                    cx,
                );
            }
            Err(error) => log::info!("pasting the login's address back: {error:#}"),
        }
        cx.notify();
    }

    /// A full pasted address finishes the login on its own.
    pub(super) fn address_changed(&mut self, cx: &mut Context<Self>) {
        self.address_error = None;
        let text = self.address.read(cx).text().trim().to_string();
        if url::Url::parse(&text)
            .ok()
            .is_some_and(|url| url.query().is_some())
        {
            self.submit_address(cx);
        }
        cx.notify();
    }

    /// Sends the pasted address to the server, which checks it's the one the login's page
    /// comes back to and replays it there; the agent then logs in as it would have.
    fn submit_address(&mut self, cx: &mut Context<Self>) {
        if self.submitting_address {
            return;
        }
        let Some(connection) = self.thread.read(cx).connection() else {
            return;
        };
        let address = self.address.read(cx).text().trim().to_string();
        if url::Url::parse(&address).is_err() {
            self.address_error = Some("That isn't an address. Paste the whole address.".into());
            cx.notify();
            return;
        }
        self.submitting_address = true;
        self.address_error = None;
        let request = self
            .thread
            .read(cx)
            .client()
            .read(cx)
            .request(Request::CompleteLoginPage {
                connection,
                address,
            });
        self._submitting_address = cx.spawn(async move |this, cx| {
            let answer = request.await;
            this.update(cx, |this, cx| {
                this.submitting_address = false;
                if let Err(error) = answer {
                    this.address_error = Some(format!("{error:#}").into());
                }
                cx.notify();
            })
            .log_err();
        });
        cx.notify();
    }

    /// Forgets the address once the login's page is done with.
    pub(super) fn clear_address(&mut self, cx: &mut Context<Self>) {
        self.address_error = None;
        if !self.address.read(cx).text().is_empty() {
            self.address
                .update(cx, |input, cx| input.set_text(String::new(), cx));
        }
    }

    /// The field under the page's buttons, where the address is pasted back.
    pub(super) fn render_paste_address(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.pastes_address(cx) {
            return None;
        }
        let error = self
            .address_error
            .clone()
            .map(|error| Label::new(error).size(LabelSize::Small).color(Color::Error));
        Some(
            v_flex()
                .key_context(KEY_CONTEXT)
                .on_action(cx.listener(|this, _: &menu::Confirm, _, cx| this.submit_address(cx)))
                .w_full()
                .max_w(px(380.))
                .gap_1p5()
                .text_left()
                .child(
                    Label::new(
                        "If the page doesn't load after you log in, copy its address and paste \
                         it here",
                    )
                    .size(LabelSize::Small)
                    .color(Color::Muted),
                )
                .child(
                    div()
                        .debug_selector(|| "login-paste-address".into())
                        .child(text_field(
                            &self.address,
                            self.address_error.is_some(),
                            window,
                            cx,
                        )),
                )
                .children(error)
                .into_any_element(),
        )
    }
}
