//! The cards that are their own yes (`Tier::Card`, `design/agent-control-everything` topics
//! 2, 3 and 5): signing an account in here and pairing a device. Signing in to an MCP server
//! asks on that sign-in's own card (`mcp_cards.rs`). The card stays up while the user does its
//! step; a failed step keeps it with Try again, and the agent hears only success or a no (Not
//! Now, Deny, Cancel), which refuses the same ask until the user's next message, as a
//! Confirm's no does.
//!
//! A login card's Sign In opens a login session the card owns (no client does, so it
//! outlives the app that clicked), which every app shows as the Login round's card by
//! subscribing to it; the card folds once the session reports the account logged in. A
//! pairing card's Allow makes the code, which goes only to the app that answered, in its
//! answer — never into the card, the transcript or the log.

use agentz_protocol::accounts::AccountId;
use agentz_protocol::agents::AgentId;
use agentz_protocol::network::{NetworkRequest, NetworkResponse};
use agentz_protocol::setup::{SettingsPlace, settings_place};
use agentz_protocol::thread::{ConnectionStatus, SetupAnswer, SetupKind};
use agentz_protocol::{ConnectionId, Request, Response};
use futures::channel::oneshot;
use projects::ThreadId;
use serde_json::{Map, Value, json};

use super::super::activity::Change;
use super::super::catalog::arg;
use super::{ClientId, Failure, PendingSetup, Server, SetupPrompt, failure};
use crate::server::tools::invalid;

mod paste_back;

/// Asks on the MCP sign-ins' own card (`mcp_cards.rs`).
pub(in crate::server) const MCP_SIGN_IN_TOOL: &str = "agentz_mcp_server_sign_in";

impl Server {
    /// Raises the card of a `Tier::Card` tool for `thread_id`, its call waiting on it as a
    /// Confirm's does. Answered at once when there's nothing to do (an account already
    /// logged in).
    pub(in crate::server) fn raise_interactive(
        &mut self,
        thread_id: ThreadId,
        tool: &'static str,
        arguments: &Map<String, Value>,
        waiting: (ClientId, u64),
    ) -> Option<Result<Value, Failure>> {
        let prompt = match tool {
            "agentz_account_login" => match self.login_prompt(arguments) {
                Ok(Some(prompt)) => prompt,
                Ok(None) => return Some(Ok(json!({"loggedIn": true}))),
                Err(failure) => return Some(Err(failure)),
            },
            MCP_SIGN_IN_TOOL => return self.raise_mcp_sign_in(thread_id, arguments, waiting),
            "agentz_device_pair" => match self.pairing_prompt(arguments) {
                Ok(prompt) => prompt,
                Err(failure) => return Some(Err(failure)),
            },
            _ => {
                return Some(Err(failure(
                    "orchestration_error",
                    format!("{tool} raises no card."),
                )));
            }
        };
        match self.raise_setup_card(thread_id, prompt, None, Some(waiting)) {
            Ok(_) => None,
            Err(failure) => Some(Err(failure)),
        }
    }

    /// "Sign in to Codex here?", or `None` when the account is logged in already.
    fn login_prompt(&self, arguments: &Map<String, Value>) -> Result<Option<SetupPrompt>, Failure> {
        let agent_id = AgentId::new(arg::text(arguments, "agentId"));
        if self.registry.agent(&agent_id).is_none() && !self.custom_agents.contains_key(&agent_id) {
            return Err(invalid(format!("There's no agent {agent_id}.")));
        }
        let name = self.agent_name(&agent_id).to_string();
        if self.account_description(&agent_id).is_none() {
            return Err(invalid(format!(
                "agentZ can't keep {name}'s logins itself, so it doesn't run {name}."
            )));
        }
        let account = arg::account(arguments, "account")?
            .ok_or_else(|| invalid("account must name one of the agent's accounts, a number."))?;
        let accounts = self.accounts.get(&agent_id);
        if accounts.account(account).is_none() {
            return Err(invalid(format!("{agent_id} has no account {account}.")));
        }
        if accounts.logged_in(Some(account)) == Some(true) {
            return Ok(None);
        }
        let account_name = accounts
            .name(Some(account))
            .unwrap_or_else(|| format!("Account {}", account.0));
        Ok(Some(SetupPrompt {
            tool: "agentz_account_login",
            title: format!("Sign in to {name} here?"),
            kind: SetupKind::Login {
                agent_id: agent_id.clone(),
                account,
                name,
                account_name,
                session: None,
                error: None,
            },
            target: format!("agentz_account_login:{agent_id}:{}", account.0),
            machine: self.machine.hostname.clone(),
        }))
    }

    /// Asks the user to sign in to a remote server of this machine's, its call waiting on the
    /// thread's sign-in card (`mcp_cards.rs`); a server signed in already answers at once.
    fn raise_mcp_sign_in(
        &mut self,
        thread_id: ThreadId,
        arguments: &Map<String, Value>,
        waiting: (ClientId, u64),
    ) -> Option<Result<Value, Failure>> {
        let name = arg::text(arguments, "name");
        if let Err(failure) = self.check_mcp_sign_in(&name, arguments) {
            return Some(Err(failure));
        }
        if let Err(failure) = self.check_not_refused(thread_id, MCP_SIGN_IN_TOOL, &name) {
            return Some(Err(failure));
        }
        if self.waits_for_mcp_sign_in(thread_id, &name) {
            // The ask is up already.
            return Some(Ok(json!({
                "status": "waiting_for_user",
                "threadId": thread_id.0,
                "server": name,
            })));
        }
        // The call's own id in the thread isn't known here, so its card goes at the end of
        // the conversation, where the call is.
        let (client, call) = waiting;
        let tool_call_id = format!("sign-in-{client}-{call}");
        let (reply, answered) = oneshot::channel();
        if let Err(error) = self.wait_for_mcp_sign_in(thread_id, tool_call_id, name.clone(), reply)
        {
            return Some(Err(failure("orchestration_error", format!("{error:#}"))));
        }
        self.spawn_then(answered, move |server, answered| {
            let is_signed_in = answered
                .as_ref()
                .is_ok_and(|answer| answer["signedIn"] == json!(true));
            // Its caller is gone (the user stopped the turn): that nobody signed in is no
            // reason to start another.
            if !is_signed_in && !server.clients.contains_key(&client) {
                return;
            }
            let result = answered.map_err(|_| {
                failure(
                    "orchestration_error",
                    format!("The thread ended before {name} was signed in."),
                )
            });
            server.finish_setup(
                thread_id,
                Some(waiting),
                format!("{name} needs you to sign in"),
                result,
            );
        });
        None
    }

    /// Whether `name` is a server the user can sign in to here.
    fn check_mcp_sign_in(&self, name: &str, arguments: &Map<String, Value>) -> Result<(), Failure> {
        if arguments.get("scope").and_then(Value::as_str) == Some("shared") {
            return Err(invalid(
                "Shared's MCP servers sign in on each machine; name this machine's.",
            ));
        }
        let Some(server) = self.mcp_servers.iter().find(|server| server.name == name) else {
            return Err(invalid(format!("There's no MCP server {name}.")));
        };
        if !matches!(
            server.transport,
            agentz_protocol::mcp_servers::McpTransport::Remote { .. }
        ) {
            return Err(invalid(format!(
                "{name} isn't a remote server; only those sign in in a browser."
            )));
        }
        if !crate::mcp_auth::can_sign_in(server) {
            return Err(invalid(format!(
                "{name} has an Authorization header of its own, so it takes no sign-in."
            )));
        }
        Ok(())
    }

    /// "Pair a device with proton?": refused at once while nothing listens, since a code
    /// would reach nothing.
    fn pairing_prompt(&self, arguments: &Map<String, Value>) -> Result<SetupPrompt, Failure> {
        let browsers = arg::boolean(arguments, "browsers");
        if self.network.status().port.is_none() {
            return Err(failure(
                "not_available",
                "Network access is off here. The user turns on This network, Tailscale or \
                 Browsers in Settings › Sharing first.",
            ));
        }
        let what = if browsers { "a browser" } else { "a device" };
        Ok(SetupPrompt {
            tool: "agentz_device_pair",
            title: format!("Pair {what} with {}?", self.machine.hostname),
            kind: SetupKind::Pairing {
                browsers,
                started: false,
                error: None,
            },
            target: format!("agentz_device_pair:{browsers}"),
            machine: self.machine.hostname.clone(),
        })
    }
}

/// An interactive card's answer (`Server::answer_setup_card` checked it fits): its step
/// runs, the card staying up, or a no ends it.
pub(in crate::server) fn answer_interactive(
    server: &mut Server,
    key: (ThreadId, u64),
    answer: SetupAnswer,
) -> anyhow::Result<Response> {
    let Some(kind) = server
        .setup
        .pending
        .get(&key)
        .map(|pending| pending.kind.clone())
    else {
        anyhow::bail!("card {} was answered meanwhile", key.1);
    };
    match (kind, answer) {
        (_, SetupAnswer::NotNow) => decline(server, key, "You chose Not Now"),
        (_, SetupAnswer::Deny) => decline(server, key, "You denied it"),
        (_, SetupAnswer::Cancel) => decline(server, key, "You cancelled it"),
        (
            SetupKind::Login {
                agent_id, account, ..
            },
            _,
        ) => open_card_login(server, key, agent_id, account),
        (SetupKind::Pairing { browsers, .. }, _) => start_pairing(server, key, browsers),
        (SetupKind::Confirm { .. }, _) => anyhow::bail!("that answer doesn't fit this card"),
    }
}

/// Sign In (or Try again): the card's own login session, opened anew, which the apps show
/// as the Login round's card.
fn open_card_login(
    server: &mut Server,
    key: (ThreadId, u64),
    agent_id: AgentId,
    account: AccountId,
) -> anyhow::Result<Response> {
    server.runs_on(&agent_id, Some(account))?;
    if let Some(old) = server
        .setup
        .pending
        .get_mut(&key)
        .and_then(|pending| pending.login_session.take())
    {
        server.login_sessions.remove(&old);
    }
    let session = server.open_login_session(agent_id, Some(account), None);
    server.check_login_session_with_command(session);
    if let Some(pending) = server.setup.pending.get_mut(&key) {
        pending.login_session = Some(session);
    }
    set_card_kind(server, key, |kind| {
        if let SetupKind::Login {
            session: shown,
            error,
            ..
        } = kind
        {
            *shown = Some(session);
            *error = None;
        }
    });
    Ok(Response::Ok)
}

/// Allow (or Allow again after a failure): a code for one device, answered only to the app
/// that asked; the card folds once a device uses it.
fn start_pairing(
    server: &mut Server,
    key: (ThreadId, u64),
    browsers: bool,
) -> anyhow::Result<Response> {
    if let Some(offer) = server
        .setup
        .pending
        .get_mut(&key)
        .and_then(|pending| pending.pairing.take())
    {
        server.network.cancel_pairing(offer);
    }
    let offer = match server.network.create_pairing(browsers, false) {
        Ok(offer) => offer,
        Err(error) => {
            let message = format!("{error:#}");
            set_card_kind(server, key, |kind| {
                if let SetupKind::Pairing { started, error, .. } = kind {
                    *started = false;
                    *error = Some(message.clone());
                }
            });
            return Ok(Response::Ok);
        }
    };
    if let Some(pending) = server.setup.pending.get_mut(&key) {
        pending.pairing = Some(offer.id);
    }
    set_card_kind(server, key, |kind| {
        if let SetupKind::Pairing { started, error, .. } = kind {
            *started = true;
            *error = None;
        }
    });
    let id = offer.id;
    // The answering client's own request isn't kept waiting: the server waits on an internal
    // client of its own, which hears of the device or the code's end.
    server.run_catalog_request(
        Request::Network(NetworkRequest::WaitForPairing(id)),
        move |server, result| paired(server, key, id, result),
    );
    Ok(Response::Network(NetworkResponse::Pairing(offer)))
}

/// A device used the card's code, or the code ended (expired, withdrawn): the first folds
/// the card, the second keeps it with Try again.
fn paired(server: &mut Server, key: (ThreadId, u64), offer: u64, result: anyhow::Result<Response>) {
    let current = server
        .setup
        .pending
        .get(&key)
        .is_some_and(|pending| pending.pairing == Some(offer));
    if !current {
        return;
    }
    match result {
        Ok(Response::Network(NetworkResponse::Paired(device))) => {
            let Some(pending) = server.setup.pending.remove(&key) else {
                return;
            };
            let summary = format!("Paired {}", device.name);
            server.fold_setup_card(key.0, key.1, &summary);
            succeed(
                server,
                key.0,
                pending,
                summary,
                json!({"paired": device.name}),
            );
        }
        Ok(_) => {}
        Err(error) => {
            let message = error.to_string();
            if let Some(pending) = server.setup.pending.get_mut(&key) {
                pending.pairing = None;
            }
            set_card_kind(server, key, |kind| {
                if let SetupKind::Pairing { started, error, .. } = kind {
                    *started = false;
                    *error = Some(message.clone());
                }
            });
        }
    }
    server.send_changes();
}

/// Not Now, Deny or Cancel: the card folds, its session or code goes, the same ask is
/// refused until the user speaks, and the agent hears the no.
fn decline(server: &mut Server, key: (ThreadId, u64), outcome: &str) -> anyhow::Result<Response> {
    let Some(pending) = server.setup.pending.remove(&key) else {
        anyhow::bail!("card {} was answered meanwhile", key.1);
    };
    drop_session(server, &pending);
    server.fold_setup_card(key.0, key.1, outcome);
    server.refuse_again(&pending, key.0);
    server.finish_setup(
        key.0,
        pending.waiting,
        pending.title,
        Err(failure(
            "user_declined",
            "The user declined this; ask them first.",
        )),
    );
    Ok(Response::Ok)
}

/// Ends what an interactive card opened: its login session, its pairing code.
pub(in crate::server) fn drop_session(server: &mut Server, pending: &PendingSetup) {
    if let Some(session) = pending.login_session {
        server.login_sessions.remove(&session);
    }
    if let Some(offer) = pending.pairing {
        server.network.cancel_pairing(offer);
    }
}

/// Login cards whose sessions logged in fold to who they logged in as, and the agent goes
/// on; a session that failed to start shows why, for Try again.
pub(in crate::server) fn check_login_sessions(server: &mut Server) {
    let mut logged_in = Vec::new();
    let mut failed = Vec::new();
    for (&key, pending) in &server.setup.pending {
        let (Some(session), SetupKind::Login { error, .. }) =
            (pending.login_session, &pending.kind)
        else {
            continue;
        };
        let Some(login_session) = server.login_sessions.get(&session) else {
            continue;
        };
        if login_session.thread.logged_in() == Some(true) {
            logged_in.push(key);
        } else if let ConnectionStatus::Failed(reason) = login_session.thread.status()
            && error.as_deref() != Some(reason.as_ref())
        {
            failed.push((key, reason.to_string()));
        }
    }
    for (key, reason) in failed {
        set_card_kind(server, key, |kind| {
            if let SetupKind::Login { error, .. } = kind {
                *error = Some(reason.clone());
            }
        });
    }
    for key in logged_in {
        let Some(pending) = server.setup.pending.remove(&key) else {
            continue;
        };
        let SetupKind::Login {
            agent_id,
            account,
            name,
            ..
        } = &pending.kind
        else {
            continue;
        };
        drop_session(server, &pending);
        let accounts = server.accounts.get(agent_id);
        let who = accounts
            .name(Some(*account))
            .unwrap_or_else(|| format!("Account {}", account.0));
        let plan = accounts
            .status(Some(*account))
            .and_then(|read| read.status.plan.clone());
        let line = match plan {
            Some(plan) => format!("Logged in to {name} as {who} · {plan}"),
            None => format!("Logged in to {name} as {who}"),
        };
        server.fold_setup_card(key.0, key.1, &line);
        let summary = format!("Logged {name}'s {who} in");
        let result =
            json!({"loggedIn": true, "agentId": agent_id.to_string(), "account": account.0});
        succeed(server, key.0, pending, summary, result);
    }
}

/// A card's step succeeded: the change is logged, with where in Settings it shows, and the
/// waiting call or a notice tells the agent.
fn succeed(
    server: &mut Server,
    thread_id: ThreadId,
    pending: PendingSetup,
    summary: String,
    mut result: Value,
) {
    let place = card_place(&pending.kind);
    let setting = place.as_ref().map(SettingsPlace::label);
    let activity_id = server.log_activity(Change {
        thread_id,
        tool: pending.tool,
        summary,
        allowed: true,
        machine: server.machine.hostname.clone(),
        place,
    });
    if let Some(object) = result.as_object_mut() {
        object.insert("activityId".to_string(), json!(activity_id));
        if let Some(setting) = setting {
            object.insert("setting".to_string(), json!(setting));
        }
    }
    server.finish_setup(thread_id, pending.waiting, pending.title, Ok(result));
}

/// Where in Settings an interactive card's change shows.
fn card_place(kind: &SetupKind) -> Option<SettingsPlace> {
    match kind {
        SetupKind::Login { agent_id, .. } => Some(SettingsPlace::Agent(agent_id.clone())),
        SetupKind::Pairing { .. } => settings_place("agentz_device_pair", &Map::new()),
        SetupKind::Confirm { .. } => None,
    }
}

/// Changes the open card's kind in place — its own record and the thread's.
fn set_card_kind(server: &mut Server, key: (ThreadId, u64), change: impl Fn(&mut SetupKind)) {
    let Some(pending) = server.setup.pending.get_mut(&key) else {
        return;
    };
    change(&mut pending.kind);
    let kind = pending.kind.clone();
    if let Err(error) = server.update_thread(ConnectionId::Thread(key.0), |thread| {
        thread.update_setup_card(key.1, kind)
    }) {
        log::warn!("updating a setup card failed: {error:#}");
    }
}
