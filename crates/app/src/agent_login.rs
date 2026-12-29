//! Logging in to an agent with the methods it offers, alike wherever it shows: each method is
//! a row (its icon, its name and the agent's description of it) to pick, and the one picked
//! shows its step in their place, with Back to them: a one-time code to enter, the browser to
//! finish in, its terminal on the agent's machine, or the API key or gateway it takes. In an
//! empty thread the login is a card in the middle; after a message, the thread opens it in a
//! dialog ([`LoginDialog`]). Add Account's dialog and an account's card on the agent's
//! settings page show the same rows and steps.

mod layouts;
mod login_dialog;
mod steps;

pub(crate) use layouts::{method_button_label, method_description};
pub use login_dialog::LoginDialog;

use std::time::Duration;

#[cfg(not(target_family = "wasm"))]
use agentz_client::ssh::LocalForward;

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::Request;
use agentz_protocol::agents::AgentId;
use agentz_protocol::terminal::TerminalKey;
use agentz_protocol::thread::{
    ConnectionStatus, Elicitation, LoginInput, ThreadView, api_key_meta, gateway_meta, login_input,
    logs_in_through_terminal,
};
use futures::FutureExt as _;
use gpui::{
    App, Context, Entity, FocusHandle, Focusable, KeyBinding, SharedString, Subscription, Task,
    Window,
};
use markdown::Markdown;
use text_input::{TextInput, TextInputEvent};
use ui::prelude::*;

use crate::page_callback::{AnswerWords, PageCallback};
use crate::terminal_element::TerminalMode;
use crate::terminal_entity::Terminal;
use crate::terminal_view::TerminalView;
use crate::thread_entity::AgentThread;

const KEY_CONTEXT: &str = "AgentLoginForm";
const DIALOG_KEY_CONTEXT: &str = "LoginDialog";
/// A thread's login card, which Tab in the message under it goes to and Escape leaves.
const CARD_KEY_CONTEXT: &str = "LoginCard";
/// Room for a login command's prompts, a URL and a pasted code.
const LOGIN_TERMINAL_HEIGHT: Pixels = px(240.);
/// A thread's login card, a little narrower than Add Account's dialog.
const CARD_WIDTH: Pixels = px(440.);

pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("enter", menu::Confirm, Some(KEY_CONTEXT)),
        KeyBinding::new("escape", menu::Cancel, Some(KEY_CONTEXT)),
        KeyBinding::new("enter", menu::Confirm, Some(DIALOG_KEY_CONTEXT)),
        KeyBinding::new("escape", menu::Cancel, Some(DIALOG_KEY_CONTEXT)),
    ]);
    for context in [DIALOG_KEY_CONTEXT, CARD_KEY_CONTEXT] {
        crate::form_fields::bind_keys(context, cx);
        crate::form_fields::bind_arrows(context, cx);
    }
    cx.bind_keys([
        KeyBinding::new("enter", menu::Confirm, Some(CARD_KEY_CONTEXT)),
        KeyBinding::new(
            "escape",
            crate::agent_view::FocusMessageEditor,
            Some(CARD_KEY_CONTEXT),
        ),
    ]);
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LoginLayout {
    /// In an account's card on the agent's settings page, under its status row. A step has
    /// Back under it.
    Rows,
    /// A card in the middle of an empty thread, under the agent's icon and "Log in to …". A
    /// step has Back under it.
    Card,
    /// A dialog's body (Add Account's, or a thread's [`LoginDialog`]), which has its own
    /// buttons for Back and Cancel.
    Dialog,
}

/// Check Again, for a login made in another way.
#[derive(Clone, Copy, PartialEq, Eq)]
enum LoginCheck {
    Checking,
    StillLoggedOut,
}

/// How long Check Again says at least that it checks, and then what it found.
const CHECK_SHOWS_FOR: Duration = Duration::from_millis(600);
const CHECK_RESULT_SHOWS_FOR: Duration = Duration::from_secs(5);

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
    /// How far in the agent's words start in [`LoginLayout::Rows`], under the text above them.
    text_indent: Pixels,
    focus_handle: FocusHandle,
    /// The step last drawn, whose field or button may have the keys.
    drawn_step: Option<std::mem::Discriminant<LoginStep>>,
    check: Option<LoginCheck>,
    _checking: Task<()>,
    /// For the agent's icon on a thread's card.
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
    /// Whether a login was under way when the thread last changed, to notice one finishing.
    was_authenticating: bool,
    /// Whether the picked method's login was seen under way, and the failure there was as it
    /// was picked: until either changes, that failure is an earlier login's.
    chosen_started: bool,
    failure_when_chosen: Option<SharedString>,
    /// Why the picked method's login never started: the machine didn't take the request. Until
    /// another is picked or one starts.
    not_started: Option<SharedString>,
    _starting: Task<()>,
    api_key: Entity<TextInput>,
    base_url: Entity<TextInput>,
    headers: Vec<HeaderRow>,
    input_error: Option<SharedString>,
    /// What the agent said when it asked for a login, as markdown (Zed renders it so).
    description: Option<(SharedString, Entity<Markdown>)>,
    /// The login's page opened here, and the browser's way back from it, until the login is
    /// over.
    page_callback: Entity<PageCallback>,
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
        let page_callback = cx.new(|cx| {
            let client = thread.read(cx).client().clone();
            let thread = thread.clone();
            PageCallback::new(
                client,
                "http://localhost:…/callback?code=…",
                AnswerWords {
                    worked: "Logged in".to_string(),
                    failed: "The login didn't work",
                    shows_reason: true,
                },
                move |address, cx| {
                    let thread = thread.read(cx);
                    let Some(connection) = thread.connection() else {
                        return futures::future::ready(Err(anyhow::anyhow!("the login is over")))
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
            )
        });
        let subscriptions = vec![
            cx.observe(&page_callback, |_, _, cx| cx.notify()),
            cx.observe(&thread, |this, thread, cx| {
                this.sync_description(cx);
                // A login started elsewhere (another window) takes over from typing one in.
                if thread.read(cx).is_authenticating() && this.entering.is_some() {
                    this.stop_entering(cx);
                }
                if thread.read(cx).is_authenticating() && this.chosen.is_some() {
                    this.chosen_started = true;
                    this.not_started = None;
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
                if login_done {
                    this.page_callback
                        .update(cx, |callback, cx| callback.close(cx));
                } else if page_done {
                    this.page_callback
                        .update(cx, |callback, cx| callback.forget_page(cx));
                }
                cx.notify();
            }),
            cx.subscribe(&api_key, |this, _, _: &TextInputEvent, cx| {
                this.input_changed(cx)
            }),
            cx.subscribe(&base_url, |this, _, _: &TextInputEvent, cx| {
                this.input_changed(cx)
            }),
        ];
        let mut this = Self {
            thread,
            layout,
            // Under the methods' icons.
            text_indent: px(16.),
            focus_handle: cx.focus_handle(),
            drawn_step: None,
            check: None,
            _checking: Task::ready(()),
            agent_id,
            account: None,
            login_terminal: None,
            entering: None,
            chosen: None,
            was_authenticating: false,
            chosen_started: false,
            failure_when_chosen: None,
            not_started: None,
            _starting: Task::ready(()),
            api_key,
            base_url,
            headers: Vec::new(),
            input_error: None,
            description: None,
            page_callback,
            _subscriptions: subscriptions,
        };
        this.sync_description(cx);
        this
    }

    /// Starts the agent's words this far in, where a card has its own text.
    pub(crate) fn text_indent(mut self, indent: Pixels) -> Self {
        self.text_indent = indent;
        self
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

    /// Keeps the keys as a step goes with what had them: a field, or a way to log in.
    fn refocus_after_step(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let step = Some(std::mem::discriminant(&self.step(cx)));
        if std::mem::replace(&mut self.drawn_step, step) != step
            && self.focus_handle.contains_focused(window, cx)
        {
            window.focus(&self.focus_handle, cx);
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

    /// Opens the session again, for a login made in another way (the agent's own CLI). The
    /// server only answers that it asks, so the thread's status says what came of it.
    fn check_again(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.check == Some(LoginCheck::Checking) {
            return;
        }
        // What was pressed goes while it checks, so the keys stay with the login.
        if self.focus_handle.contains_focused(window, cx) {
            window.focus(&self.focus_handle, cx);
        }
        self.check = Some(LoginCheck::Checking);
        cx.notify();
        self.thread
            .update(cx, |thread, cx| thread.retry_session(cx));
        self._checking = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(CHECK_SHOWS_FOR).await;
                let Ok(is_checking) = this.read_with(cx, |this, cx| {
                    this.thread.read(cx).status() == &ConnectionStatus::Connecting
                }) else {
                    return;
                };
                if !is_checking {
                    break;
                }
            }
            this.update(cx, |this, cx| {
                this.check = Some(LoginCheck::StillLoggedOut);
                cx.notify();
            })
            .ok();
            cx.background_executor().timer(CHECK_RESULT_SHOWS_FOR).await;
            this.update(cx, |this, cx| {
                this.check = None;
                cx.notify();
            })
            .ok();
        });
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
        // The row picked goes with the methods, so the keys stay with the login.
        if self.focus_handle.contains_focused(window, cx) {
            window.focus(&self.focus_handle, cx);
        }
        self.failure_when_chosen = self.failure(cx);
        self.chosen = Some(method.clone());
        self.chosen_started = false;
        self.forget_start();
        if logs_in_through_terminal(&method) {
            self.stop_entering(cx);
            self.start_terminal_login(method.id().clone(), window, cx);
            return;
        }
        match login_input(&method) {
            LoginInput::Nothing => {
                self.stop_entering(cx);
                let method_id = method.id().clone();
                let answer = self.thread.read(cx).authenticate(method_id, None, cx);
                self.follow_start(answer, cx);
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
        let answer = self
            .thread
            .read(cx)
            .authenticate(method.id().clone(), Some(meta), cx);
        self.entering = None;
        self.input_error = None;
        self._starting = cx.spawn(async move |this, cx| {
            let answer = answer.await;
            this.update(cx, |this, cx| match answer {
                Ok(()) => this.stop_entering(cx),
                // What was typed is there again, to be put right or sent once more.
                Err(error) => {
                    this.entering = Some(method);
                    this.input_error = Some(format!("{error:#}").into());
                    cx.notify();
                }
            })
            .ok();
        });
        cx.notify();
    }

    /// Says why, with Retry, when the machine doesn't take the login.
    fn follow_start(
        &mut self,
        answer: futures::future::BoxFuture<'static, anyhow::Result<()>>,
        cx: &mut Context<Self>,
    ) {
        self._starting = cx.spawn(async move |this, cx| {
            let Err(error) = answer.await else {
                return;
            };
            this.update(cx, |this, cx| {
                this.not_started = Some(format!("{error:#}").into());
                this.login_terminal = None;
                cx.notify();
            })
            .ok();
        });
    }

    /// Whatever the last login's request still answers isn't about this one.
    fn forget_start(&mut self) {
        self.not_started = None;
        self._starting = Task::ready(());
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
        let answer = self.thread.read(cx).terminal_login(method_id.clone(), cx);
        self.follow_start(answer, cx);
        let Some(connection) = self.thread.read(cx).connection() else {
            return;
        };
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

    /// Opens the login's page here, with a way back to the agent's `localhost`, where its
    /// login waits ([`PageCallback`]). Opening the page the agent asked for answers it.
    fn open(&mut self, wait: &LoginWait, cx: &mut Context<Self>) {
        let Some(url) = wait.url.clone() else {
            return;
        };
        self.page_callback
            .update(cx, |callback, cx| callback.open(url, cx));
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
        if let Some(error) = &self.not_started {
            return Some(error.clone());
        }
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
        self.forget_start();
        self.chosen = None;
        self.login_terminal = None;
        cx.notify();
    }
}

impl Focusable for AgentLogin {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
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
pub(crate) fn loopback_ports(page: &str) -> Vec<(String, u16)> {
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
