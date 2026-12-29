//! Logging in to an agent with the methods it offers, alike wherever it shows: the usual one is
//! a button ([`ways`]), the others are rows folded under it, and the one picked shows its step
//! in their place, with Back to them: a one-time code to enter, the browser to
//! finish in, its terminal on the agent's machine, or the API key or gateway it takes. In an
//! empty thread the login is a card in the middle; after a message, the thread opens it in a
//! dialog ([`LoginDialog`]). Add Account's dialog and an account's card on the agent's
//! settings page show the same ways and steps.

mod layouts;
mod login_dialog;
mod paste_back;
mod steps;
mod ways;

pub(crate) use layouts::{PARTS_GAP, back_button, login_foot, login_head, login_line};
pub use login_dialog::LoginDialog;

#[cfg(not(target_family = "wasm"))]
use agentz_client::ssh::{HeldForward, LocalForward};

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::agents::AgentId;
use agentz_protocol::terminal::TerminalKey;
use agentz_protocol::thread::{
    ConnectionStatus, Elicitation, LoginInput, ThreadView, api_key_meta, gateway_meta, login_input,
    logs_in_through_terminal,
};
use gpui::{App, Context, Entity, Focusable, KeyBinding, SharedString, Subscription, Task, Window};
use markdown::Markdown;
use text_input::{TextInput, TextInputEvent};
use ui::prelude::*;

use crate::terminal_element::TerminalMode;
use crate::terminal_entity::Terminal;
use crate::terminal_view::TerminalView;
use crate::thread_entity::AgentThread;

const KEY_CONTEXT: &str = "AgentLoginForm";
/// Where Escape closes a login, or leaves an empty thread's.
pub(crate) const DIALOG_KEY_CONTEXT: &str = "LoginDialog";
/// Room for a login command's prompts, a URL and a pasted code.
const LOGIN_TERMINAL_HEIGHT: Pixels = px(240.);
/// A thread's login card and the login's dialogs.
pub(crate) const CARD_WIDTH: Pixels = px(440.);

pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("enter", menu::Confirm, Some(KEY_CONTEXT)),
        KeyBinding::new("escape", menu::Cancel, Some(KEY_CONTEXT)),
        KeyBinding::new("escape", menu::Cancel, Some(DIALOG_KEY_CONTEXT)),
    ]);
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LoginLayout {
    /// In an account's card on the agent's settings page, under its status row, which says
    /// which way a step is ([`AgentLogin::step_line`]). A step has Back under it.
    Rows,
    /// A card in the middle of an empty thread, headed "Log in to …". A step has Back under
    /// it.
    Card,
    /// A dialog's body (Add Account's, or a thread's [`LoginDialog`]), which has its own head,
    /// and its own buttons for Back and Cancel.
    Dialog,
}

/// Where a login stands, for the buttons under its step.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum LoginStep {
    Choosing,
    /// Typing in an API key or a gateway, which Log In sends.
    Entering {
        can_submit: bool,
    },
    InProgress,
    Failed,
}

pub struct AgentLogin {
    thread: Entity<AgentThread>,
    layout: LoginLayout,
    /// For the agent's logo, and the words for its ways.
    agent_id: Option<AgentId>,
    /// The account the login is for, named when the agent says nothing about logging in and
    /// has more than one: else every thread with it shares the login.
    account: Option<SharedString>,
    /// Where a terminal login method runs, on the agent's machine, with the method.
    login_terminal: Option<(acp::AuthMethodId, Entity<TerminalView>)>,
    /// The API-key or gateway method whose details are being typed in.
    entering: Option<acp::AuthMethod>,
    /// The method last picked, whose step shows until Back, and which Retry tries again
    /// after it fails.
    chosen: Option<acp::AuthMethod>,
    /// Whether the ways under the usual one are unfolded.
    shows_other_ways: bool,
    /// Whether a login was under way when the thread last changed, to notice one finishing.
    was_authenticating: bool,
    /// Whether the picked method's login was seen under way, and the failure there was as it
    /// was picked: until either changes, that failure is an earlier login's.
    chosen_started: bool,
    failure_when_chosen: Option<SharedString>,
    api_key: Entity<TextInput>,
    base_url: Entity<TextInput>,
    headers: Vec<HeaderRow>,
    input_error: Option<SharedString>,
    /// What the agent said when it asked for a login, as markdown (Zed renders it so).
    description: Option<(SharedString, Entity<Markdown>)>,
    /// The page from another machine ([`ThreadView::login_page`]) last opened here, so the
    /// step stops asking to open it.
    opened_page: Option<SharedString>,
    /// Ports forwarded from the agent's machine for the login's page, until it's over.
    #[cfg(not(target_family = "wasm"))]
    forwards: Vec<HeldForward>,
    forward_error: Option<SharedString>,
    _forwarding: Task<()>,
    /// The address the browser ended on, pasted back where nothing here reaches the agent's
    /// `localhost` ([`paste_back`]).
    address: Entity<TextInput>,
    address_error: Option<SharedString>,
    submitting_address: bool,
    _submitting_address: Task<()>,
    /// The page's callback listening on this computer, for a machine reached without SSH,
    /// until the login is over ([`crate::loopback_callback`]).
    #[cfg(not(target_family = "wasm"))]
    callback: Option<(SharedString, crate::loopback_callback::CallbackListener)>,
    #[cfg(not(target_family = "wasm"))]
    _sending_callbacks: Task<()>,
    _subscriptions: Vec<Subscription>,
}

/// One HTTP header a gateway login sends.
struct HeaderRow {
    name: Entity<TextInput>,
    value: Entity<TextInput>,
    _subscriptions: [Subscription; 2],
}

/// The page and code a login in progress waits on.
struct LoginWait {
    /// The page to finish on: the one the agent asked to open, or one it printed.
    url: Option<SharedString>,
    code: Option<String>,
    /// The agent's own request to open the page, which opening it answers.
    elicitation: Option<Elicitation>,
    /// The agent opened it on its machine, and it hasn't been opened here yet.
    must_open: bool,
}

impl AgentLogin {
    pub fn new(
        thread: Entity<AgentThread>,
        layout: LoginLayout,
        agent_id: Option<AgentId>,
        cx: &mut Context<Self>,
    ) -> Self {
        let api_key = cx.new(|cx| TextInput::new("sk-…", cx).masked());
        let base_url = cx.new(|cx| TextInput::new("https://", cx));
        let address = cx.new(|cx| TextInput::new("http://localhost:…/callback?code=…", cx));
        let subscriptions = vec![
            cx.observe(&thread, |this, thread, cx| {
                this.sync_description(cx);
                // A login started elsewhere (another window) takes over from typing one in.
                if thread.read(cx).is_authenticating() && this.entering.is_some() {
                    this.stop_entering(cx);
                }
                if thread.read(cx).is_authenticating() && this.chosen.is_some() {
                    this.chosen_started = true;
                }
                let thread = thread.read(cx);
                let is_authenticating = thread.is_authenticating();
                let finished = std::mem::replace(&mut this.was_authenticating, is_authenticating)
                    && !is_authenticating
                    && thread.auth_error().is_none();
                // A card's next login starts from the methods: once this one's done, or as the
                // agent starts again logged in after a terminal login. A dialog keeps the
                // method, to say how it logged in.
                if this.layout != LoginLayout::Dialog
                    && (finished || thread.status() == &ConnectionStatus::Connecting)
                {
                    this.chosen = None;
                    this.chosen_started = false;
                    this.login_terminal = None;
                }
                // The login's page and its forwarded ports are done with once it's over.
                let page_done = thread.login_page().is_none();
                let login_done = !thread.is_authenticating()
                    && page_done
                    && this.running_terminal_login(cx).is_none();
                if page_done {
                    this.opened_page = None;
                    this.clear_address(cx);
                }
                if login_done {
                    #[cfg(not(target_family = "wasm"))]
                    {
                        this.forwards.clear();
                        this.callback = None;
                    }
                    this.forward_error = None;
                }
                cx.notify();
            }),
            cx.subscribe(&api_key, |this, _, _: &TextInputEvent, cx| {
                this.input_changed(cx)
            }),
            cx.subscribe(&base_url, |this, _, _: &TextInputEvent, cx| {
                this.input_changed(cx)
            }),
            cx.subscribe(&address, |this, _, event: &TextInputEvent, cx| {
                if matches!(event, TextInputEvent::Changed) {
                    this.address_changed(cx)
                }
            }),
        ];
        let mut this = Self {
            thread,
            layout,
            agent_id,
            account: None,
            login_terminal: None,
            entering: None,
            chosen: None,
            shows_other_ways: false,
            was_authenticating: false,
            chosen_started: false,
            failure_when_chosen: None,
            api_key,
            base_url,
            headers: Vec::new(),
            input_error: None,
            description: None,
            opened_page: None,
            #[cfg(not(target_family = "wasm"))]
            forwards: Vec::new(),
            forward_error: None,
            _forwarding: Task::ready(()),
            address,
            address_error: None,
            submitting_address: false,
            _submitting_address: Task::ready(()),
            #[cfg(not(target_family = "wasm"))]
            callback: None,
            #[cfg(not(target_family = "wasm"))]
            _sending_callbacks: Task::ready(()),
            _subscriptions: subscriptions,
        };
        this.sync_description(cx);
        this
    }

    /// The agent the thread goes on with, once it switches to another.
    pub(crate) fn set_agent_id(&mut self, agent_id: Option<AgentId>, cx: &mut Context<Self>) {
        if self.agent_id != agent_id {
            self.agent_id = agent_id;
            cx.notify();
        }
    }

    /// Names the account the login is for, while the agent has more than one.
    pub(crate) fn set_account(&mut self, account: Option<SharedString>, cx: &mut Context<Self>) {
        if self.account != account {
            self.account = account;
            cx.notify();
        }
    }

    /// The method last picked, to say how the login went in.
    pub(crate) fn chosen_method(&self) -> Option<&acp::AuthMethod> {
        self.chosen.as_ref()
    }

    fn sync_description(&mut self, cx: &mut Context<Self>) {
        let text = self.thread.read(cx).auth_description().cloned();
        match (text, &self.description) {
            (Some(text), Some((current, _))) if text == *current => {}
            (Some(text), _) => {
                let markdown = cx.new(|cx| Markdown::new(text.clone(), None, None, cx));
                self.description = Some((text, markdown));
            }
            (None, _) => self.description = None,
        }
    }

    /// Log In is enabled by what's typed, and typing clears the last complaint about it.
    fn input_changed(&mut self, cx: &mut Context<Self>) {
        self.input_error = None;
        cx.notify();
    }

    /// Agent methods log in through the agent, terminal methods in a terminal on its machine,
    /// and methods that take an API key or a gateway ask for it first.
    pub(crate) fn choose(
        &mut self,
        method: acp::AuthMethod,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.failure_when_chosen = self.failure(cx);
        self.chosen = Some(method.clone());
        self.chosen_started = false;
        if logs_in_through_terminal(&method) {
            self.stop_entering(cx);
            self.start_terminal_login(method.id().clone(), window, cx);
            return;
        }
        match login_input(&method) {
            LoginInput::Nothing => {
                self.stop_entering(cx);
                let method_id = method.id().clone();
                self.thread
                    .update(cx, |thread, cx| thread.authenticate(method_id, None, cx));
            }
            LoginInput::ApiKey => {
                self.stop_entering(cx);
                self.entering = Some(method);
                window.focus(&self.api_key.focus_handle(cx), cx);
            }
            LoginInput::Gateway => {
                self.stop_entering(cx);
                self.entering = Some(method);
                self.add_header(cx);
                window.focus(&self.base_url.focus_handle(cx), cx);
            }
        }
        cx.notify();
    }

    fn can_submit(&self, cx: &App) -> bool {
        match self.entering.as_ref().map(login_input) {
            Some(LoginInput::ApiKey) => !self.api_key.read(cx).text().trim().is_empty(),
            Some(LoginInput::Gateway) => !self.base_url.read(cx).text().trim().is_empty(),
            _ => false,
        }
    }

    pub(crate) fn submit(&mut self, cx: &mut Context<Self>) {
        let Some(method) = self.entering.clone() else {
            return;
        };
        if !self.can_submit(cx) {
            return;
        }
        let meta = match login_input(&method) {
            LoginInput::ApiKey => api_key_meta(self.api_key.read(cx).text().trim()),
            LoginInput::Gateway => {
                let base_url = self.base_url.read(cx).text().trim().to_string();
                if !url::Url::parse(&base_url)
                    .is_ok_and(|url| matches!(url.scheme(), "http" | "https"))
                {
                    self.input_error =
                        Some("The base URL must start with http:// or https://.".into());
                    cx.notify();
                    return;
                }
                let headers: Vec<(String, String)> = self
                    .headers
                    .iter()
                    .filter_map(|row| {
                        let name = row.name.read(cx).text().trim().to_string();
                        (!name.is_empty())
                            .then(|| (name, row.value.read(cx).text().trim().to_string()))
                    })
                    .collect();
                gateway_meta(&base_url, &headers)
            }
            LoginInput::Nothing => return,
        };
        let method_id = method.id().clone();
        self.thread.update(cx, |thread, cx| {
            thread.authenticate(method_id, Some(meta), cx)
        });
        self.stop_entering(cx);
    }

    /// Forgets what was typed: keys and headers are secrets.
    fn stop_entering(&mut self, cx: &mut Context<Self>) {
        self.entering = None;
        self.input_error = None;
        self.api_key.update(cx, |input, cx| {
            input.set_text(String::new(), cx);
            input.set_masked(true, cx);
        });
        self.headers.clear();
        cx.notify();
    }

    fn add_header(&mut self, cx: &mut Context<Self>) {
        let name = cx.new(|cx| TextInput::new("Header", cx));
        let value = cx.new(|cx| TextInput::new("Value", cx).masked());
        let subscriptions = [
            cx.subscribe(&name, |this, _, _: &TextInputEvent, cx| {
                this.input_changed(cx)
            }),
            cx.subscribe(&value, |this, _, _: &TextInputEvent, cx| {
                this.input_changed(cx)
            }),
        ];
        self.headers.push(HeaderRow {
            name,
            value,
            _subscriptions: subscriptions,
        });
        cx.notify();
    }

    /// Runs a terminal login method on the agent's machine and shows its terminal, reusing
    /// the view from an earlier attempt.
    fn start_terminal_login(
        &mut self,
        method_id: acp::AuthMethodId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(connection) = self.thread.read(cx).connection() else {
            return;
        };
        self.thread.update(cx, |thread, cx| {
            thread.terminal_login(method_id.clone(), cx)
        });
        let view = match self.login_terminal.take() {
            Some((_, view)) => {
                // The server started the login over in a new terminal.
                let terminal = view.read(cx).terminal().clone();
                terminal.update(cx, |terminal, cx| terminal.reconnected(cx));
                view
            }
            None => {
                let client = self.thread.read(cx).client().clone();
                let terminal = Terminal::shared(&client, TerminalKey::Login(connection), cx);
                cx.new(|cx| TerminalView::new(terminal, TerminalMode::Scrollable, cx))
            }
        };
        window.focus(&view.focus_handle(cx), cx);
        self.login_terminal = Some((method_id, view));
        self.chosen_started = true;
        cx.notify();
    }

    /// The method whose terminal login runs. The server closes the terminal once the login
    /// succeeds; a failed one stays to show why.
    fn running_terminal_login(
        &self,
        cx: &App,
    ) -> Option<(&acp::AuthMethodId, Entity<TerminalView>)> {
        let (method_id, view) = self.login_terminal.as_ref()?;
        if view.read(cx).terminal().read(cx).error().is_some() {
            return None;
        }
        Some((method_id, view.clone()))
    }

    /// Opens the login's page here. Opening the page the agent asked for answers it. A page from
    /// an agent on another machine sends the browser back to `localhost` there, so those ports
    /// are forwarded from it first, over its SSH connection; for a machine reached without SSH
    /// the app listens on the port itself and sends what comes back over its connection
    /// ([`crate::loopback_callback`]), or where it can't, takes the address the browser ends
    /// on ([`paste_back`]).
    fn open(&mut self, wait: &LoginWait, cx: &mut Context<Self>) {
        let Some(url) = wait.url.clone() else {
            return;
        };
        let thread = self.thread.read(cx);
        if thread.login_page() == Some(&url) {
            self.opened_page = Some(url.clone());
        }
        // A browser can't forward the machine's ports: the address a page that comes back to
        // `localhost` there ends on is pasted back ([`paste_back`]).
        #[cfg(target_family = "wasm")]
        cx.open_url(&url);
        #[cfg(not(target_family = "wasm"))]
        let forwards = thread
            .client()
            .read(cx)
            .ssh()
            .map(|ssh| (ssh, loopback_forwards(&url)))
            .filter(|(_, forwards)| !forwards.is_empty());
        #[cfg(not(target_family = "wasm"))]
        match forwards {
            None => {
                self.listen_for_callback(&url, cx);
                cx.open_url(&url);
            }
            Some((ssh, forwards)) => {
                self.forward_error = None;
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
                    this.update(cx, |this, cx| {
                        match held {
                            Ok(held) => {
                                this.forwards.extend(held);
                                cx.open_url(&url);
                            }
                            Err(error) => {
                                log::error!("couldn't forward the login page's port: {error:#}");
                                this.forward_error = Some(format!("{error:#}").into());
                            }
                        }
                        cx.notify();
                    })
                    .ok();
                });
            }
        }
        if let Some(elicitation) = wait
            .elicitation
            .as_ref()
            .filter(|elicitation| !elicitation.opened)
        {
            let id = elicitation.id;
            self.thread.update(cx, |thread, cx| {
                thread.respond_to_elicitation(
                    id,
                    acp::ElicitationAction::Accept(acp::ElicitationAcceptAction::new()),
                    cx,
                )
            });
        }
        // The page from another machine is opened now.
        cx.notify();
    }

    fn cancel_login(&mut self, cx: &mut Context<Self>) {
        self.thread
            .update(cx, |thread, cx| thread.cancel_authentication(cx));
    }

    /// Where the login stands, for the buttons under its step.
    pub(crate) fn step(&self, cx: &App) -> LoginStep {
        if self.thread.read(cx).is_authenticating() {
            return LoginStep::InProgress;
        }
        if self.entering.is_some() {
            return LoginStep::Entering {
                can_submit: self.can_submit(cx),
            };
        }
        if self.chosen.is_none() {
            return LoginStep::Choosing;
        }
        if self.chosen_failure(cx).is_some() {
            LoginStep::Failed
        } else {
            LoginStep::InProgress
        }
    }

    /// Why the picked method didn't log in, once it's tried.
    fn chosen_failure(&self, cx: &App) -> Option<SharedString> {
        self.chosen.as_ref()?;
        let failure = self.failure(cx)?;
        (self.chosen_started || self.failure_when_chosen.as_ref() != Some(&failure))
            .then_some(failure)
    }

    /// Why the last login didn't work: what the agent said, or the terminal login's error.
    fn failure(&self, cx: &App) -> Option<SharedString> {
        if let Some((_, view)) = &self.login_terminal
            && let Some(error) = view.read(cx).terminal().read(cx).error()
        {
            return Some(error.clone());
        }
        self.thread.read(cx).auth_error().cloned()
    }

    /// Back: the login in progress stops, and the methods show again.
    pub(crate) fn back(&mut self, cx: &mut Context<Self>) {
        if self.thread.read(cx).is_authenticating() {
            self.cancel_login(cx);
        }
        self.stop_entering(cx);
        self.chosen = None;
        self.login_terminal = None;
        cx.notify();
    }
}

#[cfg(not(target_family = "wasm"))]
/// The ports to forward from the agent's machine for a login page ([`loopback_ports`]).
pub(crate) fn loopback_forwards(page: &str) -> Vec<LocalForward> {
    loopback_ports(page)
        .into_iter()
        .map(|(host, port)| LocalForward { host, port })
        .collect()
}

/// The `localhost` hosts and ports a login page reaches on the agent's machine: the page's
/// own, when it's on `localhost`, and those of the `localhost` addresses it sends the browser
/// back to (OAuth's `redirect_uri`, and whatever else it names in its query).
fn loopback_ports(page: &str) -> Vec<(String, u16)> {
    let Ok(page) = url::Url::parse(page) else {
        return Vec::new();
    };
    let named = page
        .query_pairs()
        .filter_map(|(_, value)| url::Url::parse(&value).ok());
    let mut forwards = Vec::new();
    for url in std::iter::once(page.clone()).chain(named) {
        if !matches!(url.scheme(), "http" | "https") {
            continue;
        }
        let host = match url.host() {
            Some(url::Host::Domain("localhost")) => "localhost".to_string(),
            Some(url::Host::Ipv4(address)) if address.is_loopback() => address.to_string(),
            Some(url::Host::Ipv6(address)) if address.is_loopback() => address.to_string(),
            _ => continue,
        };
        let Some(port) = url.port() else {
            continue;
        };
        let forward = (host, port);
        if !forwards.contains(&forward) {
            forwards.push(forward);
        }
    }
    forwards
}

/// While a login runs, the page the agent asks to open for it (a device or browser login):
/// the login's step shows it, not a card of its own.
pub(crate) fn login_elicitation(thread: &ThreadView) -> Option<&Elicitation> {
    if !thread.is_authenticating() {
        return None;
    }
    thread.elicitations().iter().find(|elicitation| {
        elicitation.url().is_some()
            && matches!(
                elicitation.request.scope(),
                acp::ElicitationScope::Request(_)
            )
    })
}

#[cfg(test)]
mod tests;
