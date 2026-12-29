//! Terminals run for agents: login methods that run in a terminal, and ACP's `terminal/*`
//! requests.

use std::collections::HashMap;

use agent_client_protocol::v1::schema as acp;
use agent_thread::{AgentThread, TerminalRequest};
use agentz_protocol::ConnectionId;
use agentz_protocol::terminal::{TerminalExit, TerminalKey};
use anyhow::{Context as _, Result};
use projects::ThreadId;
use util::ResultExt as _;
use util::shell::Shell;
use util::shell_builder::ShellBuilder;

use super::RunningTerminal;
use crate::browser;
use crate::server::Server;
#[cfg(unix)]
use crate::terminals::without_variables;
use crate::terminals::{TerminalSize, TerminalSpawn};

impl Server {
    /// Runs one of a connection's terminal login methods, replacing a login already running.
    /// It runs here rather than on the client's machine because the agent keeps its login
    /// where it runs.
    pub(in crate::server) fn start_terminal_login(
        &mut self,
        connection: ConnectionId,
        method_id: acp::AuthMethodId,
    ) -> Result<()> {
        let thread = match connection {
            ConnectionId::Thread(thread_id) => self.threads.get(&thread_id),
            ConnectionId::LoginSession(login_session_id) => self
                .login_sessions
                .get(&login_session_id)
                .map(|login_session| &login_session.thread),
        }
        .context("the agent isn't running")?;
        let command = thread
            .terminal_auth_command(&method_id)
            .context("the agent has no such terminal login")?;
        let mut env: HashMap<String, String> = command.env.into_iter().collect();
        let path = env
            .get("PATH")
            .cloned()
            .or_else(|| std::env::var("PATH").ok());
        // The login command opens its page with whatever is first on its `PATH`: agentZ's
        // own where the page goes to the clients, the machine's browser otherwise.
        if let Some(directory) = &self.browser_programs
            && self.login_pages_to_clients(connection)
        {
            env.extend(browser::agent_env(directory, connection, path.as_deref()));
        }
        let removed = command
            .env_remove
            .into_iter()
            .filter(|variable| !env.contains_key(variable))
            .collect();
        #[cfg(unix)]
        let (program, env_remove) = (
            without_variables(
                command.path.to_string_lossy().into_owned(),
                command.args,
                removed,
            ),
            Vec::new(),
        );
        #[cfg(windows)]
        let (program, env_remove) = (
            (command.path.to_string_lossy().into_owned(), command.args),
            removed,
        );
        let spawn = TerminalSpawn {
            program: Some(program),
            cwd: thread.state.cwd.clone(),
            env,
            env_remove,
        };
        self.update_thread(connection, AgentThread::terminal_login_started)?;
        self.terminals.logins.insert(connection, method_id);
        self.start_terminal(
            TerminalKey::Login(connection),
            spawn,
            TerminalSize::default(),
        )
    }

    /// Whether the connection's login terminal still runs its login.
    pub(in crate::server) fn terminal_login_runs(&self, connection: ConnectionId) -> bool {
        self.terminals
            .running
            .get(&TerminalKey::Login(connection))
            .is_some_and(|running| running.terminal.exit().is_none())
    }

    /// A login terminal exited successfully: it closes, and its agent restarts logged in.
    pub(super) fn terminal_login_finished(&mut self, connection: ConnectionId) {
        let Some(method_id) = self.terminals.logins.get(&connection).cloned() else {
            return;
        };
        self.close_terminal(&TerminalKey::Login(connection));
        self.update_thread(connection, |thread| {
            thread.terminal_login_finished(&method_id)
        })
        .log_err();
    }

    /// Answers an agent's `terminal/*` request (ACP's client terminals, as Zed runs them).
    pub(in crate::server) fn agent_terminal_request(
        &mut self,
        thread_id: ThreadId,
        request: TerminalRequest,
    ) {
        match request {
            TerminalRequest::Create(request, responder) => {
                let result = self.create_agent_terminal(thread_id, request);
                match result {
                    Ok(terminal_id) => {
                        responder.respond(acp::CreateTerminalResponse::new(terminal_id))
                    }
                    Err(error) => responder.respond_with_internal_error(format!("{error:#}")),
                }
                .log_err();
            }
            TerminalRequest::Output(request, responder) => {
                match self.agent_terminal(thread_id, &request.terminal_id) {
                    Ok(running) => {
                        let (output, truncated) =
                            truncate_start(running.terminal.text(), running.output_byte_limit);
                        // The first errors of a long build can be among what scrolled away.
                        let truncated = truncated || running.terminal.is_history_full();
                        responder.respond(
                            acp::TerminalOutputResponse::new(output, truncated)
                                .exit_status(running.terminal.exit().map(acp_exit_status)),
                        )
                    }
                    Err(error) => responder.respond_with_internal_error(format!("{error:#}")),
                }
                .log_err();
            }
            TerminalRequest::WaitForExit(request, responder) => {
                let key = agent_terminal_key(thread_id, &request.terminal_id);
                let exit = match self.agent_terminal(thread_id, &request.terminal_id) {
                    Ok(_) => self
                        .terminals
                        .running
                        .get_mut(&key)
                        .map(|running| running.terminal.wait_for_exit()),
                    Err(error) => {
                        responder
                            .respond_with_internal_error(format!("{error:#}"))
                            .log_err();
                        return;
                    }
                };
                let Some(exit) = exit else {
                    return;
                };
                self.runtime.spawn(async move {
                    match exit.await {
                        Ok(exit) => responder.respond(acp::WaitForTerminalExitResponse::new(
                            acp_exit_status(&exit),
                        )),
                        Err(_) => responder.respond_with_internal_error("the terminal was closed"),
                    }
                    .log_err();
                });
            }
            TerminalRequest::Kill(request, responder) => {
                let key = agent_terminal_key(thread_id, &request.terminal_id);
                match self.terminals.running.get_mut(&key) {
                    Some(running) if !running.released => {
                        running.terminal.kill();
                        self.terminal_changed(key);
                        responder.respond(acp::KillTerminalResponse::new())
                    }
                    _ => responder.respond_with_internal_error("no such terminal"),
                }
                .log_err();
            }
            TerminalRequest::Release(request, responder) => {
                let key = agent_terminal_key(thread_id, &request.terminal_id);
                match self.terminals.running.get_mut(&key) {
                    Some(running) if !running.released => {
                        running.terminal.kill();
                        running.released = true;
                        self.terminal_changed(key);
                        responder.respond(acp::ReleaseTerminalResponse::new())
                    }
                    _ => responder.respond_with_internal_error("no such terminal"),
                }
                .log_err();
            }
        }
    }

    fn agent_terminal(
        &self,
        thread_id: ThreadId,
        terminal_id: &acp::TerminalId,
    ) -> Result<&RunningTerminal> {
        self.terminals
            .running
            .get(&agent_terminal_key(thread_id, terminal_id))
            .filter(|running| !running.released)
            .context("no such terminal")
    }

    fn create_agent_terminal(
        &mut self,
        thread_id: ThreadId,
        request: acp::CreateTerminalRequest,
    ) -> Result<String> {
        let folder = self
            .projects
            .thread_folder(thread_id)
            .context("no such thread")?;
        let cwd = match request.cwd {
            Some(cwd) if cwd.is_absolute() => cwd,
            Some(cwd) => folder.join(cwd),
            None => folder,
        };
        let mut env = self.terminal_env(Some(thread_id));
        // Nothing waits at a pager for a key the agent can't press (Zed).
        env.insert("PAGER".into(), String::new());
        env.insert("GIT_PAGER".into(), "cat".into());
        env.extend(
            request
                .env
                .into_iter()
                .map(|variable| (variable.name, variable.value)),
        );
        let shell = self
            .terminal_shell
            .clone()
            .unwrap_or_else(util::shell::get_default_system_shell_preferring_bash);
        let (program, args) = ShellBuilder::new(&Shell::Program(shell), false)
            .non_interactive()
            .redirect_stdin_to_dev_null()
            .build(Some(request.command), &request.args);
        let terminal_id = uuid::Uuid::new_v4().to_string();
        let key = agent_terminal_key(thread_id, &acp::TerminalId::new(terminal_id.clone()));
        self.start_terminal(
            key.clone(),
            TerminalSpawn {
                program: Some((program, args)),
                cwd,
                env,
                env_remove: Vec::new(),
            },
            TerminalSize::default(),
        )?;
        if let Some(running) = self.terminals.running.get_mut(&key) {
            running.output_byte_limit = request
                .output_byte_limit
                .map(|limit| usize::try_from(limit).unwrap_or(usize::MAX));
        }
        Ok(terminal_id)
    }
}

fn agent_terminal_key(thread_id: ThreadId, terminal_id: &acp::TerminalId) -> TerminalKey {
    TerminalKey::Agent {
        thread_id,
        terminal_id: terminal_id.0.to_string(),
    }
}

fn acp_exit_status(exit: &TerminalExit) -> acp::TerminalExitStatus {
    acp::TerminalExitStatus::new()
        .exit_code(exit.code)
        .signal(exit.signal.clone())
}

/// ACP keeps the end of the output: past the limit, the start is dropped, at a line break
/// when there's one.
fn truncate_start(text: String, limit: Option<usize>) -> (String, bool) {
    let Some(limit) = limit.filter(|limit| text.len() > *limit) else {
        return (text, false);
    };
    let mut start = text.len() - limit;
    while !text.is_char_boundary(start) {
        start += 1;
    }
    let at_line_start = text.as_bytes().get(start.wrapping_sub(1)) == Some(&b'\n');
    if !at_line_start && let Some(line_end) = text[start..].find('\n') {
        start += line_end + 1;
    }
    (text[start..].to_string(), true)
}

#[cfg(test)]
mod tests {
    use super::truncate_start;

    #[test]
    fn output_is_cut_from_the_start() {
        assert_eq!(truncate_start("abc".into(), None), ("abc".into(), false));
        assert_eq!(truncate_start("abc".into(), Some(3)), ("abc".into(), false));
        assert_eq!(
            truncate_start("one\ntwo\nthree".into(), Some(8)),
            ("three".into(), true)
        );
        assert_eq!(
            truncate_start("one\ntwo\nthree".into(), Some(9)),
            ("two\nthree".into(), true)
        );
        assert_eq!(
            truncate_start("héllo".into(), Some(4)),
            ("llo".into(), true)
        );
    }
}
