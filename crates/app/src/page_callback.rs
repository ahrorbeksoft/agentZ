//! The way back of a login's page to the machine whose login waits for it: an agent's
//! (`agent_login`) or an MCP server's (`mcp_sign_in`). The page sends the browser to a
//! `localhost` port on that machine. This Mac's browser reaches it; an SSH machine's port is
//! forwarded here; and where SSH doesn't get there (a machine reached over the network or
//! the relay), the app listens on the port itself and carries what comes back over its
//! connection ([`crate::loopback_callback`]). Where that can't be done either (the port is
//! taken here, or this is the web app), the address the browser ends on is pasted back
//! ([`PageCallback::address`]), which [`PageCallback::needs_pasting`] says.

#[cfg(not(target_family = "wasm"))]
use agentz_client::ssh::HeldForward;
use agentz_protocol::Response;
use anyhow::Result;
use futures::future::BoxFuture;
use gpui::{App, AppContext as _, Context, Entity, SharedString, Subscription, Task};
use text_input::{TextInput, TextInputEvent};
use util::ResultExt as _;

use crate::agent_login::loopback_ports;
use crate::server_client::ServerClient;

/// Sends the address the browser came back to on to the server, whose login waits for it.
type SendAddress = Box<dyn Fn(String, &App) -> BoxFuture<'static, Result<Response>>>;

/// What the browser reads once it has come back here.
#[derive(Clone)]
#[cfg_attr(target_family = "wasm", allow(dead_code))]
pub(crate) struct AnswerWords {
    /// The title once the server took it: "Signed in to linear".
    pub worked: String,
    pub failed: &'static str,
    /// The server's reason goes on the page. An MCP server's can quote the callback, so it
    /// stays in the app.
    pub shows_reason: bool,
}

pub(crate) struct PageCallback {
    #[cfg_attr(target_family = "wasm", allow(dead_code))]
    client: Entity<ServerClient>,
    send: SendAddress,
    #[cfg_attr(target_family = "wasm", allow(dead_code))]
    words: AnswerWords,
    /// The page last opened here, or being opened while its ports are forwarded.
    opened: Option<SharedString>,
    /// The page whose ports couldn't be forwarded, and why.
    failed: Option<(SharedString, SharedString)>,
    /// The address the browser ended on, pasted back, and what was wrong with it.
    address: Entity<TextInput>,
    address_error: Option<SharedString>,
    /// The address is on its way to the server.
    submitting: Option<Task<()>>,
    _typing: Subscription,
    /// Held until the login is over.
    #[cfg(not(target_family = "wasm"))]
    forwards: Vec<HeldForward>,
    #[cfg(not(target_family = "wasm"))]
    listening: Option<(SharedString, crate::loopback_callback::CallbackListener)>,
    #[cfg(not(target_family = "wasm"))]
    _forwarding: Task<()>,
    #[cfg(not(target_family = "wasm"))]
    _sending: Task<()>,
}

impl PageCallback {
    /// `example` is what the address to paste looks like.
    pub(crate) fn new(
        client: Entity<ServerClient>,
        example: &'static str,
        words: AnswerWords,
        send: impl Fn(String, &App) -> BoxFuture<'static, Result<Response>> + 'static,
        cx: &mut Context<Self>,
    ) -> Self {
        let address = cx.new(|cx| TextInput::new(example, cx));
        let typing = cx.subscribe(&address, |this, _, event: &TextInputEvent, cx| {
            if matches!(event, TextInputEvent::Changed) {
                this.address_changed(cx)
            }
        });
        Self {
            client,
            send: Box::new(send),
            words,
            opened: None,
            failed: None,
            address,
            address_error: None,
            submitting: None,
            _typing: typing,
            #[cfg(not(target_family = "wasm"))]
            forwards: Vec::new(),
            #[cfg(not(target_family = "wasm"))]
            listening: None,
            #[cfg(not(target_family = "wasm"))]
            _forwarding: Task::ready(()),
            #[cfg(not(target_family = "wasm"))]
            _sending: Task::ready(()),
        }
    }

    /// Whether the page was opened here, or is about to be.
    pub(crate) fn has_opened(&self, page: &str) -> bool {
        self.opened.as_deref() == Some(page)
    }

    /// Why the browser doesn't come back here by itself, while that's so.
    pub(crate) fn error(&self) -> Option<&SharedString> {
        self.failed.as_ref().map(|(_, error)| error)
    }

    /// Whether the browser's way back from the page ends in an address to paste: nothing on
    /// this computer reaches the `localhost` it comes back to.
    pub(crate) fn needs_pasting(&self, page: &str, cx: &App) -> bool {
        if loopback_ports(page).is_empty() {
            return false;
        }
        #[cfg(target_family = "wasm")]
        {
            let _ = cx;
            true
        }
        #[cfg(not(target_family = "wasm"))]
        {
            use crate::server_client::Transport;

            if self
                .listening
                .as_ref()
                .is_some_and(|(listening, _)| listening == page)
            {
                return false;
            }
            match self.client.read(cx).transport() {
                Transport::Local => false,
                Transport::Network => true,
                // A page the machine itself serves was never opened, so it leads nowhere.
                Transport::Ssh(_) => {
                    !is_served_locally(page)
                        && self
                            .failed
                            .as_ref()
                            .is_some_and(|(failed, _)| failed == page)
                }
            }
        }
    }

    /// The field the address is pasted in.
    pub(crate) fn address(&self) -> &Entity<TextInput> {
        &self.address
    }

    /// What's wrong with the address pasted, or what the server said to it.
    pub(crate) fn address_error(&self) -> Option<&SharedString> {
        self.address_error.as_ref()
    }

    pub(crate) fn is_submitting(&self) -> bool {
        self.submitting.is_some()
    }

    /// A full pasted address goes on its own.
    fn address_changed(&mut self, cx: &mut Context<Self>) {
        self.address_error = None;
        let is_full = url::Url::parse(self.address.read(cx).text().trim())
            .is_ok_and(|address| address.query().is_some());
        if is_full {
            self.submit_address(cx);
        }
        cx.notify();
    }

    /// Sends the pasted address to the server, which checks that it's the one the page comes
    /// back to; the login then goes on as if the browser had reached it.
    pub(crate) fn submit_address(&mut self, cx: &mut Context<Self>) {
        if self.is_submitting() {
            return;
        }
        let address = self.address.read(cx).text().trim().to_string();
        if url::Url::parse(&address).is_err() {
            self.address_error = Some("That isn't an address. Paste the whole address.".into());
            cx.notify();
            return;
        }
        self.address_error = None;
        let answer = (self.send)(address, cx);
        self.submitting = Some(cx.spawn(async move |this, cx| {
            let answer = answer.await;
            this.update(cx, |this, cx| {
                this.submitting = None;
                if let Err(error) = answer {
                    this.address_error = Some(format!("{error:#}").into());
                }
                cx.notify();
            })
            .log_err();
        }));
        cx.notify();
    }

    fn clear_address(&mut self, cx: &mut Context<Self>) {
        self.address_error = None;
        if !self.address.read(cx).text().is_empty() {
            self.address
                .update(cx, |address, cx| address.set_text(String::new(), cx));
        }
    }

    /// Opens the page here, once the browser has a way back from it.
    pub(crate) fn open(&mut self, page: SharedString, cx: &mut Context<Self>) {
        self.opened = Some(page.clone());
        cx.notify();
        #[cfg(target_family = "wasm")]
        cx.open_url(&page);
        #[cfg(not(target_family = "wasm"))]
        {
            let forwards = self
                .client
                .read(cx)
                .ssh()
                .map(|ssh| (ssh, crate::agent_login::loopback_forwards(&page)))
                .filter(|(_, forwards)| !forwards.is_empty());
            let Some((ssh, forwards)) = forwards else {
                if *self.client.read(cx).transport() != crate::server_client::Transport::Local {
                    self.listen(&page, cx);
                }
                cx.open_url(&page);
                return;
            };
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
            self._forwarding = cx.spawn(async move |this, cx| {
                let held = forwarding
                    .await
                    .map_err(anyhow::Error::from)
                    .and_then(|held| held);
                this.update(cx, |this, cx| this.forwarded(page, held, cx))
                    .ok();
            });
        }
    }

    /// Opens the page whose ports were forwarded. Where they couldn't be, as when SSH doesn't
    /// reach the machine from here, the app listens for the browser itself, or else the
    /// address it ends on is pasted.
    #[cfg(not(target_family = "wasm"))]
    pub(crate) fn forwarded(
        &mut self,
        page: SharedString,
        held: Result<Vec<HeldForward>>,
        cx: &mut Context<Self>,
    ) {
        self.failed = None;
        match held {
            Ok(held) => self.forwards.extend(held),
            Err(error) => {
                log::error!("couldn't forward the login page's port: {error:#}");
                // Here its address would reach whatever has that port on this computer.
                if is_served_locally(&page) {
                    self.failed = Some((page, format!("Couldn't open the page: {error:#}").into()));
                    self.opened = None;
                    cx.notify();
                    return;
                }
                if !self.listen(&page, cx) {
                    let error = format!("The page can't come back here by itself: {error:#}");
                    self.failed = Some((page.clone(), error.into()));
                }
            }
        }
        cx.open_url(&page);
        cx.notify();
    }

    /// Listens here on the port the page sends the browser back to, and sends what comes back
    /// to the server as a pasted address would go. False where it can't: the port is taken.
    #[cfg(not(target_family = "wasm"))]
    pub(crate) fn listen(&mut self, page: &SharedString, cx: &mut Context<Self>) -> bool {
        use crate::loopback_callback::{AnswerPages, Callback, listen, send_hits};

        if self
            .listening
            .as_ref()
            .is_some_and(|(listening, _)| listening == page)
        {
            return true;
        }
        let Some(callback) = Callback::of_page(page) else {
            return false;
        };
        let pages = AnswerPages {
            theme: crate::shell::artifact_pages::page_theme(cx),
            words: self.words.clone(),
        };
        match listen(&callback, pages) {
            Ok((listener, hits)) => {
                self.listening = Some((page.clone(), listener));
                self._sending = send_hits(
                    hits,
                    |this: &mut Self, address, cx| (this.send)(address, cx),
                    cx,
                );
                cx.notify();
                true
            }
            Err(error) => {
                log::info!("pasting the login's address back: {error:#}");
                false
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn is_listening(&self) -> bool {
        self.listening.is_some()
    }

    /// The page is done with: the next is opened anew.
    pub(crate) fn forget_page(&mut self, cx: &mut Context<Self>) {
        self.clear_address(cx);
        if self.opened.take().is_some() {
            cx.notify();
        }
    }

    /// The login is over: its forwarded ports and its listener go, and a page whose ports are
    /// still being forwarded isn't opened any more.
    pub(crate) fn close(&mut self, cx: &mut Context<Self>) {
        self.forget_page(cx);
        if self.failed.take().is_some() {
            cx.notify();
        }
        #[cfg(not(target_family = "wasm"))]
        {
            self._forwarding = Task::ready(());
            self.forwards.clear();
            self.listening = None;
        }
    }
}

/// Whether the page itself is on the machine's `localhost`.
#[cfg(not(target_family = "wasm"))]
fn is_served_locally(page: &str) -> bool {
    url::Url::parse(page).is_ok_and(|page| match page.host() {
        Some(url::Host::Domain(domain)) => domain == "localhost",
        Some(url::Host::Ipv4(address)) => address.is_loopback(),
        Some(url::Host::Ipv6(address)) => address.is_loopback(),
        None => false,
    })
}
