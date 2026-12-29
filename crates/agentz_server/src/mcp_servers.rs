//! agentZ's own MCP servers (design/accounts decisions.md §19), kept in `mcp-servers.json` in
//! the data directory. Every session's agent gets the enabled ones beside agentZ's `agentz`
//! server, as Zed gives agents its context servers; the agent's thread leaves out remote ones
//! its agent doesn't take. `agentz` is kept in the list too, for its switch and accounts menu.

use std::path::{Path, PathBuf};

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::accounts::AgentAccount;
use agentz_protocol::mcp_servers::{AGENTZ_SERVER_NAME, McpServer, McpTransport};
use agentz_protocol::mcp_sign_in::McpSignInState;
use anyhow::{Result, anyhow};
use projects::{LoadedState, load_state};

use crate::agent_settings::write_json;

fn path(data_dir: &Path) -> PathBuf {
    data_dir.join("mcp-servers.json")
}

/// The servers, with agentZ's own first, on until its switch turns it off.
pub fn load(data_dir: &Path) -> LoadedState<Vec<McpServer>> {
    let mut servers: LoadedState<Vec<McpServer>> = load_state(&path(data_dir));
    if !servers.state.iter().any(McpServer::is_agentz) {
        servers.state.insert(0, McpServer::agentz());
    }
    servers
}

fn save(data_dir: &Path, servers: &[McpServer]) -> Result<()> {
    // `sign_in` and `missing_environment` are the machine's runtime state, not the
    // server's config: they never reach the file (or Shared, which pushes it as written).
    let stripped: Vec<McpServer> = servers
        .iter()
        .cloned()
        .map(|mut server| {
            server.sign_in = None;
            server.missing_environment.clear();
            server
        })
        .collect();
    write_json(&path(data_dir), &stripped)
}

/// Adds `server`, or puts it in place of the one named `replacing`, and saves them.
pub fn save_server(
    data_dir: &Path,
    servers: &mut Vec<McpServer>,
    replacing: Option<&str>,
    mut server: McpServer,
) -> Result<()> {
    server.name = server.name.trim().to_string();
    // The machine's runtime state: a client's Save never carries it in.
    server.sign_in = None;
    server.missing_environment.clear();
    if replacing == Some(AGENTZ_SERVER_NAME) {
        return Err(anyhow!("agentZ's own server can't be configured."));
    }
    let index = match replacing {
        Some(name) => Some(
            servers
                .iter()
                .position(|existing| existing.name == name)
                .ok_or_else(|| anyhow!("There's no MCP server named \"{name}\"."))?,
        ),
        None => None,
    };
    let others = servers
        .iter()
        .enumerate()
        .filter(|(other, _)| Some(*other) != index)
        .map(|(_, other)| other.name.as_str());
    server.validate(others).map_err(|error| anyhow!(error))?;
    // Kept only once it's written: one that couldn't be isn't given to sessions either.
    let mut changed = servers.clone();
    match index {
        Some(index) => changed[index] = server,
        None => changed.push(server),
    }
    save(data_dir, &changed)?;
    *servers = changed;
    Ok(())
}

pub fn delete_server(data_dir: &Path, servers: &mut Vec<McpServer>, name: &str) -> Result<()> {
    if name == AGENTZ_SERVER_NAME {
        return Err(anyhow!("agentZ's own server can't be removed."));
    }
    let count = servers.len();
    servers.retain(|server| server.name != name);
    if servers.len() == count {
        return Err(anyhow!("There's no MCP server named \"{name}\"."));
    }
    save(data_dir, servers)
}

/// Changes the server named `name` (its switch, its accounts menu) and saves them.
pub fn change(
    data_dir: &Path,
    servers: &mut [McpServer],
    name: &str,
    change: impl FnOnce(&mut McpServer),
) -> Result<()> {
    let server = servers
        .iter_mut()
        .find(|server| server.name == name)
        .ok_or_else(|| anyhow!("There's no MCP server named \"{name}\"."))?;
    change(server);
    save(data_dir, servers)
}

/// Whether a session on `account` gets agentZ's own server.
pub fn gives_agentz(servers: &[McpServer], account: &AgentAccount) -> bool {
    servers
        .iter()
        .find(|server| server.is_agentz())
        .is_none_or(|server| server.reaches(account))
}

/// A configured header the relay or a probe must never send as written: hop-by-hop and
/// framing headers are the transport's own (`Authorization` and `Mcp-Session-Id` are the
/// relay's to apply, not the client's to forward as configured).
fn header_the_transport_owns(name: &str) -> bool {
    name.eq_ignore_ascii_case("connection")
        || name.eq_ignore_ascii_case("keep-alive")
        || name.eq_ignore_ascii_case("proxy-authenticate")
        || name.eq_ignore_ascii_case("proxy-authorization")
        || name.eq_ignore_ascii_case("te")
        || name.eq_ignore_ascii_case("trailer")
        || name.eq_ignore_ascii_case("transfer-encoding")
        || name.eq_ignore_ascii_case("upgrade")
        || name.eq_ignore_ascii_case("host")
        || name.eq_ignore_ascii_case("content-length")
        || name.eq_ignore_ascii_case("mcp-session-id")
}

/// A remote server's configured headers with each `${NAME}` filled from the machine's
/// environment, minus the ones a client can't speak for the transport.
fn expand_headers(headers: &[(String, String)]) -> Vec<(String, String)> {
    headers
        .iter()
        .filter(|(name, _)| !header_the_transport_owns(name))
        .map(|(name, value)| {
            (
                name.clone(),
                agentz_protocol::mcp_servers::expand_environment(value, &|key| {
                    std::env::var(key).ok()
                }),
            )
        })
        .collect()
}

/// The remote server's configured headers with each `${NAME}` filled from the machine's
/// environment — split into what the relay forwards as-is and a configured
/// `Authorization` it applies itself, only on the last hop.
pub fn expanded_headers(headers: &[(String, String)]) -> (Vec<(String, String)>, Option<String>) {
    let expanded = expand_headers(headers);
    let authorization = expanded
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("authorization"))
        .map(|(_, value)| value.clone());
    let headers = expanded
        .into_iter()
        .filter(|(name, _)| !name.eq_ignore_ascii_case("authorization"))
        .collect();
    (headers, authorization)
}

/// All of a remote server's configured headers with each `${NAME}` filled — probes send
/// them as configured (a static `Authorization` means no probe runs at all).
pub fn expanded_headers_all(headers: &[(String, String)]) -> Vec<(String, String)> {
    expand_headers(headers)
}

pub use agentz_protocol::mcp_servers::relay_path_name;

/// The `${NAME}`s a server's variables and headers name that this machine's environment
/// can't fill — its row says they're missing, and sessions skip it.
pub fn missing_environment(server: &McpServer) -> Vec<String> {
    server.missing_environment(|name| std::env::var(name).ok())
}

/// The session's relay: the pages server's port, the session's credential the relay
/// trades for the machine's, the names a route was registered for, and the binary
/// `mcp-bridge` runs. `None` without agent control or a pages server — then a remote
/// goes direct as before, unless a sign-in protects it (`sign_in` isn't `None`), which
/// is never given direct.
pub struct Relay<'a> {
    pub port: u16,
    pub token: &'a str,
    pub routed: &'a std::collections::HashSet<String>,
    pub executable: &'a Path,
}

/// What a session on `account` is given of the user's servers. agentZ's own is added by the
/// thread, with its credential ([`gives_agentz`]). With a [`Relay`] each routed remote is
/// emitted twice under its name — the relayed HTTP address (which `servers_the_agent_takes`
/// keeps for agents taking HTTP) and the `mcp-bridge` stdio copy (for agents taking only
/// stdio). A configured `Authorization` still goes direct for HTTP (topic 13); the bridge
/// relays it for stdio. A server naming an environment variable the machine can't fill is
/// skipped entirely — it would run without its credential.
pub fn for_session(
    servers: &[McpServer],
    account: &AgentAccount,
    relay: Option<&Relay<'_>>,
) -> Vec<acp::McpServer> {
    servers
        .iter()
        .filter(|server| server.reaches(account))
        .filter(|server| missing_environment(server).is_empty())
        .flat_map(|server| -> Vec<acp::McpServer> {
            match &server.transport {
                McpTransport::Local { command, args, env } => {
                    vec![acp::McpServer::Stdio(
                        acp::McpServerStdio::new(server.name.clone(), find_program(command))
                            .args(args.clone())
                            .env(
                                env.iter()
                                    .map(|(name, value)| {
                                        acp::EnvVariable::new(
                                            name,
                                            agentz_protocol::mcp_servers::expand_environment(
                                                value,
                                                &|key| std::env::var(key).ok(),
                                            ),
                                        )
                                    })
                                    .collect(),
                            ),
                    )]
                }
                McpTransport::Remote { url, headers, .. } => {
                    let (mut all_headers, authorization) = expanded_headers(headers);
                    if let Some(authorization) = authorization {
                        all_headers.push(("Authorization".to_string(), authorization));
                    }
                    let direct = || {
                        acp::McpServer::Http(
                            acp::McpServerHttp::new(server.name.clone(), url.clone()).headers(
                                all_headers
                                    .iter()
                                    .map(|(name, value)| acp::HttpHeader::new(name, value))
                                    .collect(),
                            ),
                        )
                    };
                    let routed = relay.is_some_and(|relay| relay.routed.contains(&server.name));
                    match (server.has_static_authorization(), routed) {
                        // HTTP agents take a configured Authorization direct; the bridge is
                        // for the stdio-only ones (the relay then applies it itself).
                        (true, true) => match relay {
                            Some(relay) => vec![direct(), bridge(server, relay)],
                            None => vec![direct()],
                        },
                        (true, false) => vec![direct()],
                        // Remotes without a configured Authorization go through the relay —
                        // signed-in or not, so a session can sign in later (topic 13).
                        (false, true) => {
                            let Some(relay) = relay else {
                                return Vec::new();
                            };
                            let relayed = acp::McpServer::Http(
                                acp::McpServerHttp::new(
                                    server.name.clone(),
                                    format!(
                                        "http://127.0.0.1:{}/mcp/up/{}",
                                        relay.port,
                                        relay_path_name(&server.name)
                                    ),
                                )
                                .headers(vec![
                                    acp::HttpHeader::new(
                                        "Authorization",
                                        format!("Bearer {}", relay.token),
                                    ),
                                ]),
                            );
                            vec![relayed, bridge(server, relay)]
                        }
                        // No relay: direct as before, unless a sign-in protects the server —
                        // that one an agent never reaches itself.
                        (false, false) => match server.sign_in.as_ref().map(|status| &status.state)
                        {
                            None | Some(McpSignInState::NotAsked) => vec![direct()],
                            Some(_) => Vec::new(),
                        },
                    }
                }
                McpTransport::Agentz => Vec::new(),
            }
        })
        .collect()
}

/// The `mcp-bridge` stdio copy of a routed remote, carrying the session credential and the
/// relay's port — the route's name is all it needs to ask for.
fn bridge(server: &McpServer, relay: &Relay<'_>) -> acp::McpServer {
    acp::McpServer::Stdio(
        acp::McpServerStdio::new(server.name.clone(), relay.executable.to_path_buf())
            .args(vec![
                "mcp-bridge".to_string(),
                "--server".to_string(),
                server.name.clone(),
            ])
            .env(vec![
                acp::EnvVariable::new("AGENTZ_MCP_TOKEN", relay.token),
                acp::EnvVariable::new("AGENTZ_MCP_PORT", relay.port.to_string()),
            ]),
    )
}

/// ACP asks for the program's absolute path. A bare name is looked up on the server's `PATH`,
/// the user's once the login shell's environment is in; one that isn't there goes as it is,
/// for the agent to find on its own `PATH`.
fn find_program(command: &str) -> PathBuf {
    let command = command.trim();
    if command.contains('/') {
        return PathBuf::from(command);
    }
    std::env::var_os("PATH")
        .and_then(|path| {
            std::env::split_paths(&path)
                .map(|folder| folder.join(command))
                .find(|candidate| candidate.is_file())
        })
        .unwrap_or_else(|| PathBuf::from(command))
}

#[cfg(test)]
mod tests {
    use agentz_protocol::accounts::AccountId;
    use agentz_protocol::agents::AgentId;
    use agentz_protocol::mcp_sign_in::McpSignInStatus;

    use super::*;

    fn server(name: &str, transport: McpTransport) -> McpServer {
        McpServer {
            name: name.into(),
            enabled: true,
            transport,
            kept_off: Vec::new(),
            sign_in: None,
            missing_environment: Vec::new(),
        }
    }

    #[test]
    fn saves_renames_and_deletes_servers() -> Result<()> {
        let data_dir = tempfile::tempdir()?;
        let mut servers = load(data_dir.path()).state;
        assert_eq!(servers, [McpServer::agentz()]);
        let local = |command: &str| McpTransport::Local {
            command: command.into(),
            args: vec!["-y".into(), "server-github".into()],
            env: vec![("GITHUB_TOKEN".into(), "secret".into())],
        };
        save_server(
            data_dir.path(),
            &mut servers,
            None,
            server(" github ", local("npx")),
        )?;
        save_server(
            data_dir.path(),
            &mut servers,
            None,
            server(
                "linear",
                McpTransport::Remote {
                    url: "https://mcp.linear.app/mcp".into(),
                    headers: Vec::new(),
                    oauth: None,
                },
            ),
        )?;
        let error = save_server(
            data_dir.path(),
            &mut servers,
            None,
            server("github", local("uvx")),
        )
        .expect_err("a second github");
        assert_eq!(
            error.to_string(),
            "A server named \"github\" already exists."
        );
        // Saved under its own name, it isn't a duplicate of itself.
        save_server(
            data_dir.path(),
            &mut servers,
            Some("github"),
            server("gh", local("/usr/bin/env")),
        )?;
        change(data_dir.path(), &mut servers, "linear", |server| {
            server.enabled = false
        })?;
        assert_eq!(load(data_dir.path()).state, servers);
        assert_eq!(
            servers
                .iter()
                .map(|server| &server.name)
                .collect::<Vec<_>>(),
            ["agentz", "gh", "linear"]
        );

        let account = |agent_id: &str, account: Option<u64>| AgentAccount {
            agent_id: AgentId::new(agent_id.to_string()),
            account: account.map(AccountId),
        };
        let given = for_session(&servers, &account("claude", None), None);
        assert_eq!(
            given,
            [acp::McpServer::Stdio(
                acp::McpServerStdio::new("gh", "/usr/bin/env")
                    .args(vec!["-y".into(), "server-github".into()])
                    .env(vec![acp::EnvVariable::new("GITHUB_TOKEN", "secret")])
            )]
        );
        assert!(for_session(&servers, &account("cline", None), None).is_empty());

        // Kept off one account, the others still get it.
        let kept_off = vec![account("claude", Some(2))];
        change(data_dir.path(), &mut servers, "gh", |server| {
            server.kept_off = kept_off.clone()
        })?;
        assert_eq!(load(data_dir.path()).state[1].kept_off, kept_off);
        assert!(for_session(&servers, &account("claude", Some(2)), None).is_empty());
        assert_eq!(
            for_session(&servers, &account("claude", Some(3)), None),
            given
        );

        delete_server(data_dir.path(), &mut servers, "gh")?;
        assert_eq!(load(data_dir.path()).state.len(), 2);
        Ok(())
    }

    /// Without the relay, an agent is given a remote server itself, unless it's one that asks
    /// for a sign-in, which the agent never has.
    #[test]
    fn without_the_relay_only_public_servers_are_given() {
        let account = AgentAccount {
            agent_id: AgentId::new("claude".to_string()),
            account: None,
        };
        let given = |state: Option<McpSignInState>| {
            let transport = McpTransport::Remote {
                url: "https://mcp.context7.com/mcp".into(),
                headers: Vec::new(),
                oauth: None,
            };
            let mut public = server("context7", transport);
            public.sign_in = state.map(McpSignInStatus::new);
            for_session(&[public], &account, None).len()
        };
        assert_eq!(given(None), 1);
        assert_eq!(given(Some(McpSignInState::NotAsked)), 1);
        assert_eq!(given(Some(McpSignInState::NeedsSignIn)), 0);
    }

    #[test]
    fn agentz_is_switched_but_not_configured_or_removed() -> Result<()> {
        let data_dir = tempfile::tempdir()?;
        let mut servers = load(data_dir.path()).state;
        let claude = AgentAccount {
            agent_id: AgentId::new("claude".to_string()),
            account: None,
        };
        assert!(gives_agentz(&servers, &claude));
        assert!(for_session(&servers, &claude, None).is_empty());

        let replaced = save_server(
            data_dir.path(),
            &mut servers,
            Some(AGENTZ_SERVER_NAME),
            server("other", McpTransport::Agentz),
        );
        assert_eq!(
            replaced.map_err(|error| error.to_string()),
            Err("agentZ's own server can't be configured.".into())
        );
        let deleted = delete_server(data_dir.path(), &mut servers, AGENTZ_SERVER_NAME);
        assert_eq!(
            deleted.map_err(|error| error.to_string()),
            Err("agentZ's own server can't be removed.".into())
        );

        change(
            data_dir.path(),
            &mut servers,
            AGENTZ_SERVER_NAME,
            |server| server.enabled = false,
        )?;
        let servers = load(data_dir.path()).state;
        assert_eq!(servers.len(), 1);
        assert!(!gives_agentz(&servers, &claude));
        Ok(())
    }
}
