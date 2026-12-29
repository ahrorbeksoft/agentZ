//! The address the browser ends on, pasted back where nothing on this computer reaches the
//! agent's `localhost` ([`crate::page_callback`]): the page doesn't load there, and the server
//! replays its address where the login waits ([`Request::CompleteLoginPage`]). The field is
//! MCP sign-in's (`mcp_sign_in.rs`, topic 6 B): a full pasted address submits on its own.

use agentz_protocol::Request;
use gpui::{AnyElement, App, Context, Window, div};
use ui::prelude::*;
use util::ResultExt as _;

use super::{AgentLogin, KEY_CONTEXT};

impl AgentLogin {
    /// Whether the login's page comes back to the agent's `localhost` where nothing on this
    /// computer reaches it.
    fn pastes_address(&self, cx: &App) -> bool {
        self.thread
            .read(cx)
            .login_page()
            .is_some_and(|page| self.page_callback.read(cx).needs_pasting(page, cx))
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
                .child(div().debug_selector(|| "login-paste-address".into()).child(
                    self.login_field(&self.address, self.address_error.is_some(), window, cx),
                ))
                .children(error)
                .into_any_element(),
        )
    }
}
