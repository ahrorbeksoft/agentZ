//! Logging in and out: ACP's auth methods and `auth/status`, the login pages and terminal
//! logins agents ask for, and the message that waits for a login. Apart because a login
//! restarts or reopens what the other modules run.

use agent_client_protocol::Agent;
use agent_client_protocol::v1::ConnectionTo;
use agent_client_protocol::v1::schema as acp;
use agentz_protocol::thread::{
    AuthStatus, ConnectionStatus, FailedMessage, FailedTurn, terminal_login_command,
};
use gpui_shared_string::SharedString;
use projects::TurnFailure;
use registry::AgentCommand;
use tokio::task::JoinSet;

use crate::{
    AUTH_STATUS_TIMEOUT, AgentThread, AgentThreadEvent, MessageKind, MessageSender, error_message,
};

impl AgentThread {
    /// Tells the thread whether opening a session proves the agent is logged in. Agents whose
    /// sessions open while logged out (Claude, Devin) report login via `auth/status` or the
    /// server's status command instead.
    pub fn set_session_proves_login(&mut self, proves_login: bool) {
        self.session_proves_login = proves_login;
    }

    /// Records the result of the server's own login status command. Held until the agent
    /// finishes connecting so login options aren't shown before `auth_methods` arrive.
    pub fn set_logged_in_from_check(&mut self, logged_in: bool) {
        self.checked_logged_in = Some(logged_in);
        if self.connection.is_some() && self.view.state.authenticating.is_none() {
            self.view.state.logged_in = Some(logged_in);
        }
    }

    pub(crate) fn apply_auth_status(&mut self, status: AuthStatus) {
        self.view.state.logged_in = Some(status.is_logged_in());
        self.emit(AgentThreadEvent::AccountReported(status.clone()));
        self.view.state.auth_status = Some(status);
        self.note_session_login();
        // The agent may report its login only after the session opened.
        if self.view.state.lost_history.is_some() {
            self.view.state.lost_history = Some(self.why_history_lost());
        }
    }

    /// Marks `method_id`, a login the agent reads from a variable in its environment, as
    /// taking an API key, so clients ask for one
    /// ([`agentz_protocol::thread::LoginInput::ApiKey`]).
    /// Whoever starts the agent passes the key in that variable.
    pub fn set_key_method(&mut self, method_id: acp::AuthMethodId) {
        self.key_method = Some(method_id);
        self.mark_key_method();
    }

    pub(crate) fn mark_key_method(&mut self) {
        let Some(method_id) = &self.key_method else {
            return;
        };
        for method in &mut self.view.state.auth_methods {
            if let acp::AuthMethod::Agent(method) = method
                && method.id == *method_id
            {
                method
                    .meta
                    .get_or_insert_default()
                    .entry("api-key")
                    .or_insert_with(|| serde_json::json!({}));
            }
        }
    }

    /// Has `method_id` log in through the agent's terminal login `terminal_method_id` in its
    /// place, under its own name: Antigravity's Google login, which `agy acp` refuses through
    /// `authenticate` where it believes it runs over SSH, and does with `agy acp --login`.
    /// The terminal login isn't offered apart from it then.
    pub fn set_terminal_login(
        &mut self,
        method_id: acp::AuthMethodId,
        terminal_method_id: acp::AuthMethodId,
    ) {
        self.terminal_login = Some((method_id, terminal_method_id));
        self.merge_terminal_login();
    }

    pub(crate) fn merge_terminal_login(&mut self) {
        let Some((method_id, terminal_method_id)) = &self.terminal_login else {
            return;
        };
        let methods = &mut self.view.state.auth_methods;
        let terminal = methods.iter().find_map(|method| match method {
            acp::AuthMethod::Terminal(terminal) if terminal.id == *terminal_method_id => {
                Some(terminal.clone())
            }
            _ => None,
        });
        let Some(mut terminal) = terminal else {
            return;
        };
        let Some(method) = methods.iter_mut().find(|method| method.id() == method_id) else {
            return;
        };
        terminal.id = method_id.clone();
        terminal.name = method.name().to_string();
        terminal.description = method.description().map(str::to_string);
        terminal.meta = None;
        *method = acp::AuthMethod::Terminal(terminal);
        methods.retain(|method| method.id() != terminal_method_id);
    }

    /// Gives up on the login in flight. Agents' browser logins only return once the user
    /// finishes (or the login expires), and some keep a callback server on a fixed port, so the
    /// agent restarts, as t3code does. A message that failed for want of the login can still be
    /// retried after one.
    pub fn cancel_authentication(&mut self) {
        if self.view.state.authenticating.is_none() {
            return;
        }
        self.restart_keeping_prompts();
    }

    /// Zed's "Reauthenticate": shows the agent's login methods again.
    pub fn reauthenticate(&mut self) {
        if self.view.state.auth_methods.is_empty() || self.connection.is_none() {
            return;
        }
        self.view.state.status = ConnectionStatus::AuthRequired;
        self.view.state.auth_error = None;
        self.view.state.login_notice = None;
    }

    /// Logs out of the agent, once it's connected. A thread then asks to log in again, as in
    /// Zed.
    pub fn logout(&mut self) {
        let Some(connection) = self.connection.clone() else {
            self.logout_once_connected = self.view.state.status == ConnectionStatus::Connecting;
            return;
        };
        if !self.supports_logout() {
            return;
        }
        let request = connection
            .send_request(acp::LogoutRequest::new())
            .block_task();
        self.view.state.login_notice = None;
        self.spawn(async move { MessageKind::LoggedOut(request.await.map(|_| ())) });
    }

    /// For a connection made from settings: opens a fresh empty session (sending no prompt) to
    /// learn again whether the agent is logged in, e.g. after logging in through a terminal.
    pub fn check_login(&mut self) {
        if self.opens_session || self.connection.is_none() {
            return;
        }
        self.drop_session();
        self.view.state.login_notice = None;
        self.open_session();
    }

    /// The agent asked for a login, so whatever logged it in, agentZ or something else, no
    /// longer does.
    pub(crate) fn found_logged_out(&mut self) {
        self.auth_status_updated = true;
        self.checked_logged_in = Some(false);
        if self.view.state.logged_in != Some(false) {
            self.emit(AgentThreadEvent::LoggedOut);
        }
        self.view.state.logged_in = Some(false);
    }

    /// Once the agent takes messages again after a login, the message that failed for want of
    /// it goes by itself, as if the user pressed Retry.
    pub(crate) fn send_message_that_needed_login(&mut self) {
        if self.view.state.failed_message == Some(FailedMessage::NeedsLogin) {
            self.retry_message();
        }
    }

    /// Logs in with one of the agent's own methods, then opens the session. `meta` carries
    /// what the method takes from the user (an API key, a gateway), as the agent reads it.
    pub fn authenticate(&mut self, method_id: acp::AuthMethodId, meta: Option<acp::Meta>) {
        let Some(connection) = self.connection.clone() else {
            return;
        };
        if self.view.state.authenticating.is_some() {
            return;
        }
        let method_name = self
            .view
            .state
            .auth_methods
            .iter()
            .find(|method| *method.id() == method_id)
            .map(|method| SharedString::from(method.name().to_string()));
        let request = connection
            .send_request(acp::AuthenticateRequest::new(method_id.clone()).meta(meta))
            .block_task();
        self.view.state.login_notice = None;
        self.view.state.auth_error = None;
        self.view.state.auth_links.clear();
        self.view.state.auth_code = None;
        self.view.state.login_page = None;
        self.view.state.authenticating = Some(method_id);
        self.spawn(async move {
            MessageKind::Authenticated {
                method_name,
                result: request.await.map(|_| ()),
            }
        });
    }

    /// The agent tried to open a page in a browser, and agentZ's `xdg-open` (or `open`) asked
    /// here first. While it's logging in, through `authenticate` or the connection's login
    /// terminal, the page goes to the clients if `for_clients` (see
    /// [`ThreadState::login_page`]). Otherwise, while its session opens, or at any time when
    /// it's a login's page ([`is_login_page`]), as when the agent's login runs out while it
    /// works, the page is a login nobody asked for ([`Self::started_login_unasked`]), and a
    /// connection made only to log in or out opens no page at all. An `Err` leaves the page to
    /// the real program: a thread's other pages, which the user may have asked for.
    ///
    /// [`ThreadState::login_page`]: crate::ThreadState::login_page
    pub fn open_login_page(
        &mut self,
        url: SharedString,
        in_terminal_login: bool,
        for_clients: bool,
    ) -> std::result::Result<(), String> {
        let logging_in = self.view.state.authenticating.is_some()
            || self.authenticate_once_connected.is_some()
            || in_terminal_login;
        if !logging_in {
            if self.view.state.status == ConnectionStatus::Connecting || is_login_page(&url) {
                self.started_login_unasked();
                return Ok(());
            }
            if !self.opens_session {
                return Ok(());
            }
            return Err(format!("{} isn't logging in", self.view.state.agent_name));
        }
        if !for_clients {
            return Err("login pages open on the agent's machine".into());
        }
        self.view.state.login_page = Some(url);
        Ok(())
    }

    /// The agent opened a login's page with nobody asking it to log in: a login it started on
    /// its own, which its session or turn waits on (Antigravity's, with a login method in its
    /// settings and none stored, waits minutes on Google's, and so does its turn once its login
    /// runs out). So it's logged out, and it starts again without a session, for the user to
    /// log in. The message whose turn it cut, and those sent meanwhile, go once the session
    /// opens after the login.
    fn started_login_unasked(&mut self) {
        self.found_logged_out();
        if self.is_working() {
            self.turn_fails(FailedTurn {
                kind: TurnFailure::LoginNeeded,
                message: "The agent's login ran out.".to_string(),
                verification_url: None,
            });
        }
        if self.view.state.failed_message.is_none() {
            self.message_failed(FailedMessage::NeedsLogin);
        }
        // Started again already, or not up yet: once it is, its session opens, and the page
        // comes again.
        if self.waits_for_login || self.command.is_none() {
            return;
        }
        self.restart_keeping_prompts();
        self.waits_for_login = true;
    }

    /// The command to run in a terminal for one of the agent's terminal login methods, without
    /// the agent's own credential for agentZ's tools: the user's terminal shows its variables.
    pub fn terminal_auth_command(&self, method_id: &acp::AuthMethodId) -> Option<AgentCommand> {
        let command = self.command.as_ref()?;
        let method = self
            .view
            .state
            .auth_methods
            .iter()
            .find(|method| method.id() == method_id)?;
        let mut command = terminal_login_command(command, method)?;
        command.env.remove(agentz_protocol::TOOL_TOKEN_VARIABLE);
        Some(command)
    }

    /// A terminal login starts over, so the page its last run asked for is moot.
    pub fn terminal_login_started(&mut self) {
        self.view.state.login_page = None;
    }

    /// A terminal login method exited successfully. The agent is restarted to pick up its new
    /// login, as Zed and t3code do, and the session opens again.
    pub fn terminal_login_finished(&mut self, method_id: &acp::AuthMethodId) {
        let method_name = self
            .view
            .state
            .auth_methods
            .iter()
            .find(|method| method.id() == method_id)
            .map(|method| SharedString::from(method.name().to_string()));
        if let Some(method_name) = method_name {
            self.emit(AgentThreadEvent::LoggedIn(method_name));
        }
        if !self.opens_session {
            self.view.state.login_notice = Some("Logged in.".into());
        }
        self.reload();
    }
}

/// The agent's message when it asks for a login, unless it's only ACP's stock wording, as
/// Zed decides.
pub(crate) fn auth_description(error: &agent_client_protocol::Error) -> Option<SharedString> {
    let message = error.message.trim();
    (!message.is_empty() && message != acp::ErrorCode::AuthRequired.to_string())
        .then(|| SharedString::from(message.to_string()))
}

/// The login ACP's `auth/status` or `auth/status_update` reports, as agentZ keeps it: the
/// active account (or the only one) gives the email that tells one login from another.
pub(crate) fn auth_status(
    state: acp::AuthState,
    accounts: Vec<acp::AuthAccount>,
) -> Option<AuthStatus> {
    let kind = match state {
        acp::AuthState::Authenticated => "account",
        acp::AuthState::NotRequired => "not_required",
        acp::AuthState::Unauthenticated => "none",
        // Says nothing of the login, which the agent's own status check then tells.
        _ => return None,
    };
    let account = accounts
        .iter()
        .find(|account| account.active == Some(true))
        .or(accounts.first())
        .filter(|_| kind == "account");
    Some(AuthStatus {
        kind: kind.to_string(),
        label: account.map(|account| account.label.clone()),
        account: account.map(|account| agentz_protocol::thread::AuthAccount {
            email: account.email.clone(),
            plan: None,
            organization: account.organization.clone(),
        }),
        detail: account.and_then(|account| account.description.clone()),
    })
}

/// Whether the page is a login's: it names where to send the browser back to once the user
/// logs in (`redirect_uri`), as OAuth's authorization requests do (Google's for Antigravity).
pub(crate) fn is_login_page(page: &str) -> bool {
    url::Url::parse(page).is_ok_and(|url| url.query_pairs().any(|(key, _)| key == "redirect_uri"))
}

/// Web links in a line the agent printed, except local callback addresses, which only the
/// agent itself can use.
pub(crate) fn login_links(line: &str) -> Vec<String> {
    let mut links = Vec::new();
    let mut rest = line;
    while let Some(start) = rest.find("http") {
        let candidate = &rest[start..];
        let end = candidate
            .find(|character: char| {
                character.is_whitespace()
                    || character.is_control()
                    || matches!(character, '"' | '\'' | '<' | '>' | '`')
            })
            .unwrap_or(candidate.len());
        let link = candidate[..end].trim_end_matches(['.', ',', ';', ':', ')', ']', '}']);
        rest = &candidate[end.max(4)..];
        let Ok(url) = url::Url::parse(link) else {
            continue;
        };
        let is_local = match url.host() {
            Some(url::Host::Domain(domain)) => domain == "localhost",
            Some(url::Host::Ipv4(address)) => address.is_loopback(),
            Some(url::Host::Ipv6(address)) => address.is_loopback(),
            None => true,
        };
        if matches!(url.scheme(), "http" | "https") && !is_local {
            links.push(link.to_string());
        }
    }
    links
}

/// Asks an agent that advertises it for its login (`auth/status`), as Zed does before opening
/// a session. If it doesn't answer within [`AUTH_STATUS_TIMEOUT`], the session opens without
/// waiting and the response is still delivered once it arrives (unless superseded by a
/// notification or login transition).
pub(crate) async fn query_auth_status(
    connection: &ConnectionTo<Agent>,
    sender: &MessageSender,
    agent_tasks: &mut JoinSet<()>,
) -> Option<AuthStatus> {
    let mut request = Box::pin(
        connection
            .send_request(acp::AuthStatusRequest::new())
            .block_task(),
    );
    match tokio::time::timeout(AUTH_STATUS_TIMEOUT, &mut request).await {
        Ok(Ok(response)) => auth_status(response.state, response.accounts),
        Ok(Err(error)) => {
            log::warn!("auth/status failed: {}", error_message(&error));
            None
        }
        Err(_) => {
            log::info!(
                "auth/status took longer than {AUTH_STATUS_TIMEOUT:?}; waiting in background"
            );
            let sender = sender.clone();
            agent_tasks.spawn(async move {
                match request.await {
                    Ok(response) => {
                        if let Some(status) = auth_status(response.state, response.accounts) {
                            sender.send(MessageKind::AuthStatusQuery(status)).ok();
                        }
                    }
                    Err(error) => log::warn!("auth/status failed: {}", error_message(&error)),
                }
            });
            None
        }
    }
}

pub(crate) fn is_auth_required(error: &agent_client_protocol::Error) -> bool {
    error.code == acp::ErrorCode::AuthRequired
}
