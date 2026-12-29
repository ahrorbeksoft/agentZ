//! agentZ's own MCP servers (design/accounts decisions.md §19): kept by the server in
//! `mcp-servers.json` in its data directory and given to every agent's sessions, as Zed gives its
//! context servers. agentZ's own `agentz` server is listed with them, to be switched off there.

use serde::{Deserialize, Serialize};

use crate::accounts::AgentAccount;
use crate::mcp_sign_in::McpSignInStatus;

/// The name of the server agentZ gives every thread for its own tools.
pub const AGENTZ_SERVER_NAME: &str = "agentz";

/// The tools of the `agentz` server, by name, with their titles, so clients can name them
/// without asking the server. The server's tests keep it in step with its definitions.
pub const AGENTZ_TOOLS: [(&str, &str); 39] = [
    (
        "orchestrator_capabilities",
        "Get orchestration capabilities",
    ),
    ("agentz_thread_list", "List agentZ threads"),
    ("agentz_thread_read", "Read an agentZ thread"),
    ("agentz_thread_launch", "Launch an agentZ thread"),
    ("create_threads", "Create agentZ threads"),
    ("agentz_thread_send", "Send to an agentZ thread"),
    ("agentz_thread_wait", "Wait for an agentZ thread"),
    ("agentz_thread_interrupt", "Interrupt an agentZ thread"),
    ("agentz_thread_update", "Rename an agentZ thread"),
    ("agentz_thread_organize", "Organize an agentZ thread"),
    ("agentz_thread_diff", "Read an agentZ thread's changes"),
    ("delegate_task", "Delegate a child task"),
    ("delegate_tasks", "Delegate child tasks"),
    ("agentz_workspace_status", "Get this thread's workspace"),
    ("agentz_workspace_list", "List branches and workspaces"),
    (
        "agentz_workspace_handoff",
        "Hand off this thread to a new workspace",
    ),
    (
        "agentz_workspace_sync",
        "Sync this pasture from the project",
    ),
    (
        "agentz_workspace_bring_back",
        "Bring this pasture's branch to the project",
    ),
    ("task_status", "Get delegated task status"),
    ("task_cancel", "Cancel delegated task"),
    ("task_send", "Send to a delegated task"),
    ("agentz_pending_request", "Answer a pending question"),
    ("agentz_terminal_list", "List agentZ terminals"),
    ("agentz_terminal_start", "Start an agentZ terminal"),
    ("agentz_terminal_send", "Type into an agentZ terminal"),
    ("agentz_terminal_read", "Read an agentZ terminal"),
    ("agentz_terminal_wait", "Wait for an agentZ terminal"),
    ("agentz_command_run", "Run a command"),
    ("agentz_background_wait", "Wait on background work"),
    ("request_secret", "Ask for a secret"),
    ("agentz_project_add", "Add an agentZ project"),
    ("agentz_project_list", "List agentZ projects"),
    ("agentz_document_publish", "Publish a document"),
    ("agentz_design_publish", "Publish a design"),
    ("agentz_artifact_list", "List artifacts"),
    ("agentz_artifact_read", "Read an artifact"),
    ("agentz_usage", "Read agents' usage"),
    ("agentz_tool_search", "Search agentZ's tools"),
    ("agentz_tool_call", "Call an agentZ tool"),
];

/// Agents that ignore the MCP servers ACP gives them (design/accounts plan.md): their
/// sessions get none of agentZ's.
pub const IGNORES_MCP_SERVERS: [&str; 4] = ["autohand", "cline", "cortex-code", "pi-acp"];

/// One of agentZ's MCP servers, as Settings › MCP Servers lists it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpServer {
    /// What agents know it by.
    pub name: String,
    /// Turned off with its switch, it stays listed but goes to no session.
    pub enabled: bool,
    pub transport: McpTransport,
    /// The accounts its accounts menu keeps it off, so an account added later gets it.
    #[serde(default)]
    pub kept_off: Vec<AgentAccount>,
    /// Where the machine's sign-in to it stands, as the server last published it
    /// (design/mcp-auth). The server owns it: it's left out of `mcp-servers.json` and
    /// ignored on [`Request::SaveMcpServer`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sign_in: Option<McpSignInStatus>,
    /// The `${NAME}`s its variables and headers name that aren't set on the machine
    /// (topic 14). Owned by the server like [`McpServer::sign_in`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub missing_environment: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum McpTransport {
    /// A program each agent starts for its session (ACP's stdio server).
    Local {
        /// A path, or a program found on the `PATH` of the machine the agent runs on.
        command: String,
        args: Vec<String>,
        env: Vec<(String, String)>,
    },
    /// A server agents reach over HTTP (ACP's streamable HTTP server). Only agents that
    /// announce `mcpCapabilities.http` take it.
    Remote {
        url: String,
        headers: Vec<(String, String)>,
        /// A client the user registered with the server's issuer themselves, tried once
        /// agentZ's own client document and dynamic registration both failed for a sign-in
        /// (design/mcp-auth topic 7). Only its ID is kept here: a secret goes to the server
        /// on [`McpSignInRequest::Start`](crate::mcp_sign_in::McpSignInRequest::Start) and
        /// stays privately with the grant it makes. Shared carries the ID, never a secret.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        oauth: Option<OAuthClient>,
    },
    /// agentZ's own tools (`agentz-server mcp-bridge`), named [`AGENTZ_SERVER_NAME`]. It's
    /// always listed, first, and can be switched off and kept off accounts, but not configured
    /// or removed.
    Agentz,
}

/// The edit an `agentz_mcp_server_save` describes, before the destination merges it over
/// the server of the name: `None` transport fields keep theirs on an unchanged endpoint.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpServerEdit {
    pub name: String,
    /// `None` keeps the switch it has.
    #[serde(default)]
    pub enabled: Option<bool>,
    pub transport: McpTransportEdit,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum McpTransportEdit {
    Local {
        command: String,
        #[serde(default)]
        args: Option<Vec<String>>,
        #[serde(default)]
        env: Option<Vec<(String, String)>>,
    },
    Remote {
        url: String,
        #[serde(default)]
        headers: Option<Vec<(String, String)>>,
    },
}

impl McpServerEdit {
    /// The edit merged over `previous`: an unchanged endpoint (the same command or URL)
    /// keeps the args, env and headers the edit leaves out — its stored secrets too —
    /// while a changed endpoint takes only what the edit gives, and refuses when that
    /// would silently drop the ones it had. `enabled` and `kept_off` keep what they had
    /// unless the edit says otherwise.
    pub fn merged(&self, previous: Option<&McpServer>) -> Result<McpServer, String> {
        let enabled = self
            .enabled
            .or(previous.map(|server| server.enabled))
            .unwrap_or(true);
        let kept_off = previous.map_or_else(Vec::new, |server| server.kept_off.clone());
        let transport = match (&self.transport, previous.map(|server| &server.transport)) {
            (
                McpTransportEdit::Local { command, args, env },
                Some(McpTransport::Local {
                    command: old,
                    args: old_args,
                    env: old_env,
                }),
            ) if command == old => McpTransport::Local {
                command: command.clone(),
                args: args.clone().unwrap_or_else(|| old_args.clone()),
                env: env.clone().unwrap_or_else(|| old_env.clone()),
            },
            (
                McpTransportEdit::Remote { url, headers },
                Some(McpTransport::Remote {
                    url: old,
                    headers: old_headers,
                    oauth,
                }),
            ) if url == old => McpTransport::Remote {
                url: url.clone(),
                headers: headers.clone().unwrap_or_else(|| old_headers.clone()),
                oauth: oauth.clone(),
            },
            (edit, previous_transport) => {
                let holds = previous_transport.is_some_and(|transport| match transport {
                    McpTransport::Local { args, env, .. } => !args.is_empty() || !env.is_empty(),
                    McpTransport::Remote { headers, .. } => !headers.is_empty(),
                    McpTransport::Agentz => false,
                });
                let given = match edit {
                    McpTransportEdit::Local { args, env, .. } => args.is_some() || env.is_some(),
                    McpTransportEdit::Remote { headers, .. } => headers.is_some(),
                };
                if holds && !given {
                    return Err(
                        "Changing the endpoint drops the server's stored args, env or \
                         headers; give them again with the new endpoint, or remove it and \
                         add it fresh."
                            .into(),
                    );
                }
                match edit {
                    McpTransportEdit::Local { command, args, env } => McpTransport::Local {
                        command: command.clone(),
                        args: args.clone().unwrap_or_default(),
                        env: env.clone().unwrap_or_default(),
                    },
                    // A client registered with the old address's issuer doesn't carry over.
                    McpTransportEdit::Remote { url, headers } => McpTransport::Remote {
                        url: url.clone(),
                        headers: headers.clone().unwrap_or_default(),
                        oauth: None,
                    },
                }
            }
        };
        // Where its sign-in stands and what its environment lacks are the server's to
        // publish, so an edit carries none.
        Ok(McpServer {
            name: self.name.clone(),
            enabled,
            transport,
            kept_off,
            sign_in: None,
            missing_environment: Vec::new(),
        })
    }
}

/// A server as a catalog read may show it: its name and state, env and header *names* —
/// never command args, env or header values, or more of a remote URL than its host.
/// The one projection both a machine's `mcp_server_list` and the app's Shared list use.
pub fn mcp_summary(server: &McpServer) -> serde_json::Value {
    use serde_json::json;
    let transport = match &server.transport {
        McpTransport::Local { command, env, .. } => json!({
            "kind": "local",
            "command": command,
            "env": env.iter().map(|(key, _)| key.clone()).collect::<Vec<_>>(),
        }),
        McpTransport::Remote { url, headers, .. } => json!({
            "kind": "remote",
            "host": endpoint_host(url),
            "headers": headers.iter().map(|(key, _)| key.clone()).collect::<Vec<_>>(),
        }),
        McpTransport::Agentz => json!({"kind": "agentz"}),
    };
    json!({
        "name": server.name,
        "enabled": server.enabled,
        "keptOff": server.kept_off.len(),
        "transport": transport,
    })
}

/// `url`'s authority without credentials — never its path or query.
fn endpoint_host(url: &str) -> &str {
    let after_scheme = url.split("://").nth(1).unwrap_or(url);
    let authority = after_scheme
        .split(['/', '?', '#'])
        .next()
        .unwrap_or_default();
    authority.rsplit('@').next().unwrap_or(authority)
}

/// A client the user registered with a server's issuer themselves (design/mcp-auth topic 7):
/// only the ID. A secret is submitted on sign-in and kept privately with the grant it makes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OAuthClient {
    pub client_id: String,
}

impl McpServer {
    /// agentZ's own server as it's first listed: on for every account.
    pub fn agentz() -> Self {
        Self {
            name: AGENTZ_SERVER_NAME.into(),
            enabled: true,
            transport: McpTransport::Agentz,
            kept_off: Vec::new(),
            sign_in: None,
            missing_environment: Vec::new(),
        }
    }

    pub fn is_agentz(&self) -> bool {
        matches!(self.transport, McpTransport::Agentz)
    }

    /// Whether a session of the account gets it.
    pub fn reaches(&self, account: &AgentAccount) -> bool {
        self.enabled
            && !IGNORES_MCP_SERVERS.contains(&account.agent_id.0.as_ref())
            && !self.kept_off.contains(account)
    }

    pub fn is_remote(&self) -> bool {
        matches!(self.transport, McpTransport::Remote { .. })
    }

    /// A server with an `Authorization` header is never signed in (topic 13): the header is
    /// used instead, so it gets no Authenticate and keeps no grant.
    pub fn has_static_authorization(&self) -> bool {
        match &self.transport {
            McpTransport::Remote { headers, .. } => headers
                .iter()
                .any(|(name, _)| name.eq_ignore_ascii_case("authorization")),
            _ => false,
        }
    }

    /// The `${NAME}`s its variables and headers name, filled on each machine from its
    /// environment (topic 14). [`McpServer::missing_environment`] lists the unset ones.
    pub fn environment_references(&self) -> Vec<String> {
        let values: &[(String, String)] = match &self.transport {
            McpTransport::Local { env, .. } => env,
            McpTransport::Remote { headers, .. } => headers,
            McpTransport::Agentz => &[],
        };
        let mut names = Vec::new();
        for (_, value) in values {
            let mut rest = value.as_str();
            while let Some(from) = rest.find("${") {
                rest = &rest[from + 2..];
                let Some(to) = rest.find('}') else {
                    break;
                };
                let name = &rest[..to];
                if environment_name_valid(name) && !names.iter().any(|seen| seen == name) {
                    names.push(name.to_string());
                }
                rest = &rest[to + 1..];
            }
        }
        names
    }

    /// The names in `environment_references` that `lookup` can't fill — the row then
    /// says they're missing, and sessions skip the server (it would start without its
    /// credential).
    pub fn missing_environment(&self, lookup: impl Fn(&str) -> Option<String>) -> Vec<String> {
        self.environment_references()
            .into_iter()
            .filter(|name| lookup(name).is_none())
            .collect()
    }

    /// The command line or the URL, as its row shows it.
    pub fn detail(&self) -> String {
        match &self.transport {
            McpTransport::Local { command, args, .. } => std::iter::once(command)
                .chain(args)
                .map(String::as_str)
                .collect::<Vec<_>>()
                .join(" "),
            McpTransport::Remote { url, .. } => url.clone(),
            McpTransport::Agentz => {
                "agentZ's own tools: threads, tasks, workspaces, terminals and commands.".into()
            }
        }
    }

    /// Zed's checks of its form. `others` are the names of the other servers.
    pub fn validate<'a>(
        &self,
        others: impl IntoIterator<Item = &'a str>,
    ) -> Result<(), ServerProblem> {
        let problem = |part: ServerPart, message: String| Err(ServerProblem { part, message });
        let name = self.name.trim();
        if name.is_empty() {
            return problem(ServerPart::Name, "Server name is required.".into());
        }
        if name == AGENTZ_SERVER_NAME || others.into_iter().any(|other| other == name) {
            return problem(
                ServerPart::Name,
                format!("A server named \"{name}\" already exists."),
            );
        }
        match &self.transport {
            McpTransport::Local { command, env, .. } => {
                if command.trim().is_empty() {
                    return problem(ServerPart::Command, "Command is required.".into());
                }
                no_duplicates(env, "environment variable")
            }
            McpTransport::Remote {
                url,
                headers,
                oauth,
            } => {
                if url.trim().is_empty() {
                    return problem(ServerPart::Url, "URL is required.".into());
                }
                if let Err(error) = url::Url::parse(url) {
                    return problem(ServerPart::Url, format!("Invalid URL: {error}"));
                }
                if oauth
                    .as_ref()
                    .is_some_and(|oauth| oauth.client_id.trim().is_empty())
                {
                    return problem(ServerPart::Client, "OAuth client ID is required.".into());
                }
                no_duplicates(headers, "header")
            }
            McpTransport::Agentz => problem(
                ServerPart::Name,
                "agentZ's own server can't be configured.".into(),
            ),
        }
    }
}

/// What a server can't be kept with, and where in its form that is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerProblem {
    pub part: ServerPart,
    pub message: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServerPart {
    Name,
    Command,
    Url,
    Client,
    /// The variable or header at the index.
    Pair(usize),
}

impl std::fmt::Display for ServerProblem {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message)
    }
}

fn no_duplicates(pairs: &[(String, String)], label: &str) -> Result<(), ServerProblem> {
    for (index, (key, _)) in pairs.iter().enumerate() {
        if pairs[..index].iter().any(|(other, _)| other == key) {
            return Err(ServerProblem {
                part: ServerPart::Pair(index),
                message: format!("Duplicate {label} \"{key}\"."),
            });
        }
    }
    Ok(())
}

/// A `${NAME}` environment reference's name: `[A-Za-z_][A-Za-z0-9_]*` — anything else is
/// literal text.
pub fn environment_name_valid(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// A server name for the relay's path — percent-encoded so spaces are `%20`, never `+`.
pub fn relay_path_name(name: &str) -> String {
    percent_encoding::utf8_percent_encode(name, percent_encoding::NON_ALPHANUMERIC).to_string()
}

/// Fills each `${NAME}` in `value` from `lookup`, one pass — the replacement text is
/// not expanded again, and a name `lookup` doesn't know is left as written (callers
/// check [`McpServer::missing_environment`] first). Only `[A-Za-z_][A-Za-z0-9_]*` names
/// are references.
pub fn expand_environment(value: &str, lookup: &dyn Fn(&str) -> Option<String>) -> String {
    let mut expanded = String::with_capacity(value.len());
    let mut rest = value;
    while let Some(from) = rest.find("${") {
        expanded.push_str(&rest[..from]);
        rest = &rest[from + 2..];
        let Some(to) = rest.find('}') else {
            expanded.push_str("${");
            break;
        };
        let name = &rest[..to];
        if environment_name_valid(name)
            && let Some(filled) = lookup(name)
        {
            expanded.push_str(&filled);
        } else {
            expanded.push_str("${");
            expanded.push_str(name);
            expanded.push('}');
        }
        rest = &rest[to + 1..];
    }
    expanded.push_str(rest);
    expanded
}

#[cfg(test)]
mod tests {
    use super::*;

    fn local(name: &str, command: &str, env: &[(&str, &str)]) -> McpServer {
        McpServer {
            name: name.into(),
            enabled: true,
            transport: McpTransport::Local {
                command: command.into(),
                args: vec!["-y".into(), "server-github".into()],
                env: env
                    .iter()
                    .map(|(key, value)| (key.to_string(), value.to_string()))
                    .collect(),
            },
            kept_off: Vec::new(),
            sign_in: None,
            missing_environment: Vec::new(),
        }
    }

    fn remote(url: &str, headers: &[(&str, &str)]) -> McpServer {
        McpServer {
            name: "docs".into(),
            enabled: true,
            transport: McpTransport::Remote {
                url: url.into(),
                headers: headers
                    .iter()
                    .map(|(key, value)| (key.to_string(), value.to_string()))
                    .collect(),
                oauth: None,
            },
            kept_off: Vec::new(),
            sign_in: None,
            missing_environment: Vec::new(),
        }
    }

    #[test]
    fn checks_the_form_as_zed_does() {
        assert_eq!(local("github", "npx", &[]).validate([]), Ok(()));
        assert_eq!(local("github", "npx", &[]).detail(), "npx -y server-github");
        assert_eq!(
            local(" ", "npx", &[])
                .validate([])
                .map_err(|problem| problem.message),
            Err("Server name is required.".into())
        );
        assert_eq!(
            local("github", "  ", &[])
                .validate([])
                .map_err(|problem| problem.message),
            Err("Command is required.".into())
        );
        assert_eq!(
            local("github", "npx", &[])
                .validate(["linear", "github"])
                .map_err(|problem| problem.message),
            Err("A server named \"github\" already exists.".into())
        );
        assert_eq!(
            local("agentz", "npx", &[])
                .validate([])
                .map_err(|problem| problem.message),
            Err("A server named \"agentz\" already exists.".into())
        );
        assert_eq!(
            local("github", "npx", &[("FOO", "1"), ("FOO", "2")])
                .validate([])
                .map_err(|problem| problem.message),
            Err("Duplicate environment variable \"FOO\".".into())
        );
        assert_eq!(
            remote("https://mcp.linear.app/mcp", &[]).validate([]),
            Ok(())
        );
        assert_eq!(
            remote("", &[])
                .validate([])
                .map_err(|problem| problem.message),
            Err("URL is required.".into())
        );
        assert!(
            remote("mcp.linear.app", &[])
                .validate([])
                .is_err_and(|error| error.message.starts_with("Invalid URL"))
        );
        assert_eq!(
            remote(
                "https://mcp.linear.app/mcp",
                &[("Authorization", "a"), ("Authorization", "b")]
            )
            .validate([])
            .map_err(|problem| problem.message),
            Err("Duplicate header \"Authorization\".".into())
        );
    }
}
