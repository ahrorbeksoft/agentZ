//! `agentz_usage`: how much of each account's limits is used, so an agent can choose where to
//! send work. It answers from the reads agentZ already keeps (each account's last
//! [`StatusRead`](agentz_protocol::accounts::StatusRead) in `agents/accounts.json`) and never
//! reads an account itself, since some vendors (Antigravity's) ask not to be polled. Nothing
//! secret is in it: an account's email is already its name.

use std::time::SystemTime;

use agentz_protocol::accounts::{AccountId, AgentAccounts, LimitWindow, used_up_window};
use agentz_protocol::agents::InstallState;
use serde_json::{Value, json};

use super::{Arguments, Outcome, Server, Step, account_key, failure, timestamp, truncate};

/// A read error is the reader's words, which can run long.
const MAX_READ_ERROR_CHARS: usize = 500;

impl Server {
    pub(super) fn usage(&self, arguments: &Arguments) -> Outcome {
        let agent_filter = arguments.string("agentId", 256)?;
        // Account keys are numbers, though they're listed as strings.
        let account_filter = match arguments.0.get("account") {
            Some(Value::Number(number)) => Some(number.to_string()),
            _ => arguments.string("account", 256)?.map(String::from),
        };
        let now = SystemTime::now();
        let registry = self.registry_snapshot();
        // As orchestrator_capabilities lists them: those agentZ runs, on accounts it keeps.
        let agents: Vec<_> = registry
            .agents
            .iter()
            .filter(|agent| matches!(agent.install_state, InstallState::Installed { .. }))
            .filter(|agent| {
                let default_account = self.accounts.get(agent.id()).new_thread_account();
                self.runs_on(agent.id(), default_account).is_ok()
            })
            .collect();
        if let Some(agent_id) = agent_filter
            && !agents.iter().any(|agent| agent.id().0.as_ref() == agent_id)
        {
            let ids: Vec<&str> = agents.iter().map(|agent| agent.id().0.as_ref()).collect();
            return Err(failure(
                "provider_unavailable",
                format!(
                    "agentZ runs no agent {agent_id} here. Its agents: {}.",
                    ids.join(", ")
                ),
            ));
        }
        let mut known_accounts = Vec::new();
        let listed: Vec<Value> = agents
            .into_iter()
            .filter(|agent| agent_filter.is_none_or(|agent_id| agent.id().0.as_ref() == agent_id))
            .filter_map(|agent| {
                let accounts = self.accounts.get(agent.id());
                let default_account = accounts.new_thread_account();
                let mut shown = Vec::new();
                // A paused account's usage isn't read, as the Usage sheet leaves it out.
                for account in accounts.offered() {
                    known_accounts.push(format!("{} {}", agent.id().0, account_key(account)));
                    if account_filter
                        .as_deref()
                        .is_none_or(|requested| names(&accounts, account, requested))
                    {
                        shown.push(account_usage(&accounts, account, default_account, now));
                    }
                }
                if account_filter.is_some() && shown.is_empty() {
                    return None;
                }
                Some(json!({
                    "agentId": agent.id().0.as_ref(),
                    "name": agent.name().as_ref(),
                    "defaultAccount": default_account.map(|account| account_key(Some(account))),
                    "accounts": shown,
                }))
            })
            .collect();
        if let Some(requested) = &account_filter
            && listed.is_empty()
        {
            return Err(failure(
                "account_unavailable",
                format!(
                    "There's no account {requested}. Accounts: {}.",
                    known_accounts.join(", ")
                ),
            ));
        }
        Ok(Step::Done(json!({
            "agents": listed,
            "checkedAt": timestamp(now),
            "note": "Each account's last reading, taken by agentZ as of readAt: this call \
                     doesn't read them anew. A window whose reset has passed since then \
                     (resetSinceRead) has started over.",
        })))
    }
}

/// Whether `requested` is the account's key or name, as `account` names it elsewhere.
fn names(accounts: &AgentAccounts, account: Option<AccountId>, requested: &str) -> bool {
    account_key(account).eq_ignore_ascii_case(requested)
        || accounts
            .name(account)
            .is_some_and(|name| name.eq_ignore_ascii_case(requested))
}

fn account_usage(
    accounts: &AgentAccounts,
    account: Option<AccountId>,
    default_account: Option<AccountId>,
    now: SystemTime,
) -> Value {
    let read = accounts.status(account);
    let status = read.map(|read| &read.status);
    let windows = status
        .map(|status| status.windows.as_slice())
        .unwrap_or_default();
    let used_up = used_up_window(windows, now);
    let other_pools: Vec<Value> = status
        .into_iter()
        .flat_map(|status| &status.other_pools)
        .map(|pool| {
            let used_up = used_up_window(&pool.windows, now);
            json!({
                "label": pool.label,
                "windows": windows_usage(&pool.windows, now),
                "usedUp": used_up.is_some(),
                "usedUpUntil": used_up.and_then(|window| window.resets_at).map(timestamp),
            })
        })
        .collect();
    let read_error = account
        .and_then(|account| accounts.account(account))
        .and_then(|account| account.read_error.as_deref())
        .map(|error| truncate(error, MAX_READ_ERROR_CHARS).0);
    json!({
        "account": account_key(account),
        "name": accounts.name(account),
        "isDefault": account == default_account,
        "loggedIn": accounts.logged_in(account),
        "email": status.and_then(|status| status.email.clone()),
        "plan": status.and_then(|status| status.plan.clone()),
        "pool": status.and_then(|status| status.pool.clone()),
        "windows": windows_usage(windows, now),
        "otherPools": other_pools,
        "usedUp": used_up.is_some(),
        "usedUpUntil": used_up.and_then(|window| window.resets_at).map(timestamp),
        "readAt": read.map(|read| timestamp(read.read_at)),
        "readError": read_error,
    })
}

fn windows_usage(windows: &[LimitWindow], now: SystemTime) -> Vec<Value> {
    windows
        .iter()
        .map(|window| {
            json!({
                "label": window.label,
                "usedPercent": window.used_percent,
                "resetsAt": window.resets_at.map(timestamp),
                "resetSinceRead": window.resets_at.is_some_and(|resets_at| resets_at <= now),
                "lengthSeconds": window.length.map(|length| length.as_secs()),
            })
        })
        .collect()
}

pub(super) fn definitions() -> Vec<Value> {
    vec![json!({
        "name": "agentz_usage",
        "title": "Read agents' usage",
        "description": "Tell how much of each account's usage limits is used, to choose which agent and account to send work to (agentId and account in delegate_task, agentz_thread_launch and the like). Lists each agent agentZ runs on this machine, then each of its accounts: its account key and name (as orchestrator_capabilities names them), whether it's logged in, its email and plan, each limit window (label, usedPercent, resetsAt, lengthSeconds), other pools of limits for some of its models when it has them, whether it's usedUp (at its limit, until usedUpUntil), when the reading was taken (readAt), and whether it's the agent's account for new threads (isDefault). These are the readings agentZ already took; this never asks the vendor.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "agentId": {"type": "string", "maxLength": 256, "description": "Only this agent, from orchestrator_capabilities."},
                "account": {"type": "string", "maxLength": 256, "description": "Only this account, by its account key or name."},
            },
            "additionalProperties": false,
        },
        "annotations": {"readOnlyHint": true, "destructiveHint": false, "idempotentHint": true},
    })]
}
