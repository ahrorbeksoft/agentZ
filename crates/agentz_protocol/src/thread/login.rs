//! Logging an agent in: the account it reports, what its login methods take, and codes it
//! prints.

use std::path::PathBuf;

use agent_client_protocol::v1::schema as acp;
use serde::{Deserialize, Serialize};

use super::LoginIdentity;
use crate::agents::AgentCommand;

/// The account an agent says it's logged in to, from its `_auth/status_update` notifications
/// (Claude Agent and Codex send them). Kept as the agent words it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AuthStatus {
    /// `none` when logged out; otherwise how it's logged in (`account`, `api_key`, …).
    pub kind: String,
    pub label: Option<String>,
    pub account: Option<AuthAccount>,
    pub detail: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AuthAccount {
    pub email: Option<String>,
    pub plan: Option<String>,
    pub organization: Option<String>,
}

impl AuthStatus {
    pub fn is_logged_in(&self) -> bool {
        !self.kind.is_empty() && self.kind != "none"
    }

    /// Which login this is, compared as Claude Agent compares them: by the account's email,
    /// by where an API key comes from, or by the kind alone.
    pub fn identity(&self) -> LoginIdentity {
        let key = match self.kind.as_str() {
            "account" => self
                .account
                .as_ref()
                .and_then(|account| account.email.clone()),
            "api_key" => self.detail.clone(),
            _ => None,
        };
        LoginIdentity {
            kind: self.kind.clone(),
            key: key.filter(|key| !key.trim().is_empty()),
        }
    }
}

/// What a login method takes from the user before `authenticate`, as its `_meta` says. Agents
/// read it back from `authenticate`'s `_meta` under the same key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoginInput {
    /// Nothing: the agent logs in by itself, often in a browser on its machine.
    Nothing,
    /// An API key: `_meta["api-key"]` (Codex's `api-key`), answered with
    /// `{"api-key": {"apiKey": …}}`, which Antigravity also reads.
    ApiKey,
    /// An LLM gateway: `_meta["gateway"]` (Claude Agent's and Codex's), answered with
    /// `{"gateway": {"baseUrl": …, "headers": {…}}}`.
    Gateway,
}

pub fn login_input(method: &acp::AuthMethod) -> LoginInput {
    let Some(meta) = method.meta() else {
        return LoginInput::Nothing;
    };
    if meta.contains_key("api-key") {
        LoginInput::ApiKey
    } else if meta.contains_key("gateway") {
        LoginInput::Gateway
    } else {
        LoginInput::Nothing
    }
}

/// `authenticate`'s `_meta` for an [`LoginInput::ApiKey`] method.
pub fn api_key_meta(api_key: &str) -> acp::Meta {
    acp::Meta::from_iter([(
        "api-key".to_string(),
        serde_json::json!({ "apiKey": api_key }),
    )])
}

/// `authenticate`'s `_meta` for a [`LoginInput::Gateway`] method.
pub fn gateway_meta(base_url: &str, headers: &[(String, String)]) -> acp::Meta {
    let headers: serde_json::Map<String, serde_json::Value> = headers
        .iter()
        .map(|(name, value)| (name.clone(), value.clone().into()))
        .collect();
    acp::Meta::from_iter([(
        "gateway".to_string(),
        serde_json::json!({ "baseUrl": base_url, "headers": headers }),
    )])
}

/// A one-time code in what an agent says while logging in, as device logins print one ("Enter
/// this one-time code: ABCD-1234"). Only in text that talks about a code, and only a word shaped
/// like one: two or three groups of capitals and digits joined by dashes.
pub fn login_code(text: &str) -> Option<String> {
    let text = strip_ansi_escapes(text);
    if !text.to_lowercase().contains("code") {
        return None;
    }
    text.split_whitespace()
        .map(|word| word.trim_matches(|character: char| !character.is_ascii_alphanumeric()))
        .find(|word| is_login_code(word))
        .map(str::to_string)
}

fn is_login_code(word: &str) -> bool {
    let groups: Vec<&str> = word.split('-').collect();
    (2..=3).contains(&groups.len())
        && groups.iter().all(|group| {
            (3..=8).contains(&group.len())
                && group
                    .chars()
                    .all(|character| character.is_ascii_uppercase() || character.is_ascii_digit())
        })
}

/// Text without the terminal color and cursor sequences agents put in what they print.
fn strip_ansi_escapes(text: &str) -> String {
    let mut stripped = String::with_capacity(text.len());
    let mut characters = text.chars().peekable();
    while let Some(character) = characters.next() {
        if character != '\u{1b}' {
            stripped.push(character);
            continue;
        }
        if characters.peek() == Some(&'[') {
            characters.next();
            for character in characters.by_ref() {
                if character.is_ascii_alphabetic() || character == '~' {
                    break;
                }
            }
        }
    }
    stripped
}

/// Whether the login method runs in a terminal rather than through ACP's `authenticate`.
pub fn logs_in_through_terminal(method: &acp::AuthMethod) -> bool {
    matches!(method, acp::AuthMethod::Terminal(_)) || meta_terminal_auth(method).is_some()
}

/// What a terminal login method runs, given the agent's own command. A `terminal` method runs
/// the agent with its arguments and environment added. Agents from before terminal methods
/// were stabilized name a command in `_meta["terminal-auth"]` instead, which Zed still reads.
pub fn terminal_login_command(
    agent: &AgentCommand,
    method: &acp::AuthMethod,
) -> Option<AgentCommand> {
    if let acp::AuthMethod::Terminal(terminal) = method {
        let mut command = agent.clone();
        command.args.extend(terminal.args.iter().cloned());
        command.env.extend(
            terminal
                .env
                .iter()
                .map(|(key, value)| (key.clone(), value.clone())),
        );
        return Some(command);
    }
    let meta = meta_terminal_auth(method)?;
    // A bare `node` or `opencode` means the program the agent itself runs from, which may not
    // be on `PATH` (Zed swaps in its own Node the same way).
    let path = if agent
        .path
        .file_name()
        .is_some_and(|name| name.to_string_lossy() == meta.command)
    {
        agent.path.clone()
    } else {
        PathBuf::from(meta.command)
    };
    let mut env = agent.env.clone();
    env.extend(meta.env);
    Some(AgentCommand {
        path,
        args: meta.args,
        env,
        env_remove: agent.env_remove.clone(),
    })
}

#[derive(Deserialize)]
struct MetaTerminalAuth {
    command: String,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default)]
    env: std::collections::HashMap<String, String>,
}

fn meta_terminal_auth(method: &acp::AuthMethod) -> Option<MetaTerminalAuth> {
    let value = method.meta()?.get("terminal-auth")?.clone();
    serde_json::from_value(value).ok()
}
