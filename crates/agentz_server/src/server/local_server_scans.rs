//! Finds the local servers threads started ([`crate::local_servers`]) every few seconds while
//! an app is open, as t3code polls while a client watches, and stops one on request. An idle
//! agent about to be stopped has them read too: one whose server listens is kept for it.

use std::collections::HashSet;
use std::time::{Duration, Instant};

use agentz_protocol::{ErrorResponse, Response, ServerMessage};
use anyhow::Context as _;
use projects::ThreadId;
use util::ResultExt as _;

use super::{ClientId, Server};
use crate::local_servers;

/// How often the listeners are read (t3code's `POLL_INTERVAL`).
pub(super) const SCAN_INTERVAL: Duration = Duration::from_secs(3);

/// How many reads go on finding nothing with nothing running before they stop, for a server
/// that starts listening just after what started it ended.
const READS_WITH_NOTHING_RUNNING: u32 = 10;

/// How long what a read found holds for stopping an idle agent.
const READ_HOLDS: Duration = Duration::from_secs(10);

impl Server {
    /// Reads which servers listen now, unless no app is open to show them, none can be or a
    /// read is already running.
    pub(super) fn scan_local_servers(&mut self) {
        if !self
            .clients
            .values()
            .any(|client| client.subscribed_to_session)
        {
            return;
        }
        if self.may_have_local_servers() {
            self.local_server_reads_in_vain = 0;
        } else if self.local_server_reads_in_vain >= READS_WITH_NOTHING_RUNNING {
            return;
        } else {
            self.local_server_reads_in_vain += 1;
        }
        self.read_local_servers();
    }

    /// Whether the next scan would read them, for the tests.
    #[cfg(all(test, target_os = "linux"))]
    pub(crate) fn looks_for_local_servers(&mut self) -> bool {
        self.scanning_local_servers = false;
        self.scan_local_servers();
        self.scanning_local_servers
    }

    /// Whether anything runs that could start a server, or one is known. On a Mac each read
    /// has `lsof` go through every process, so an app left open doesn't pay for it with
    /// nothing to find.
    fn may_have_local_servers(&self) -> bool {
        !self.terminals.running.is_empty()
            || self.agents().any(|thread| thread.agent_pid().is_some())
            || self.projects.has_local_servers()
    }

    /// The agents of threads and of logins.
    fn agents(&self) -> impl Iterator<Item = &agent_thread::AgentThread> {
        self.threads
            .values()
            .chain(self.login_sessions.values().map(|session| &session.thread))
    }

    /// Whether the servers that listen were read lately. Without its socket, which their
    /// environment names, this server never knows of any.
    pub(super) fn knows_local_servers(&self) -> bool {
        self.agent_control.is_none()
            || self
                .local_servers_read_at
                .is_some_and(|read_at| read_at.elapsed() < READ_HOLDS)
    }

    /// Whether a server the thread's agent started listens, as last read. Those of the
    /// thread's terminals aren't its agent's.
    pub(super) fn agents_server_listens(&self, thread_id: ThreadId) -> bool {
        self.threads.get(&thread_id).is_some_and(|thread| {
            self.projects
                .local_servers(thread_id)
                .iter()
                .any(|server| thread.started(server.pid))
        })
    }

    /// Reads which servers listen now, unless a read is already running.
    pub(super) fn read_local_servers(&mut self) {
        if self.scanning_local_servers {
            return;
        }
        let Some((agents, socket)) = self.servers_to_tell_apart() else {
            return;
        };
        self.scanning_local_servers = true;
        self.spawn_then(
            local_servers::scan(std::process::id(), agents, socket),
            |server, servers| {
                server.scanning_local_servers = false;
                // One that failed too: an idle agent isn't kept waiting for the next.
                server.local_servers_read_at = Some(Instant::now());
                if let Some(servers) = servers.log_err() {
                    server.projects.set_local_servers(servers);
                }
            },
        );
    }

    /// What tells the servers threads started from other processes: the agents, which aren't
    /// servers, and this server's socket. `None` without a socket.
    fn servers_to_tell_apart(&self) -> Option<(HashSet<u32>, String)> {
        let socket = self.agent_control.as_ref()?.socket.to_string_lossy();
        // An agent handed over from an older server is no longer the server's child, and
        // agents listen on ports of their own (Claude Agent's for its tools).
        let agents = self
            .agents()
            .filter_map(|thread| thread.agent_pid())
            .collect();
        Some((agents, socket.into_owned()))
    }

    /// Stops a server a thread started, answering once it's gone, and reads them again.
    pub(super) fn stop_local_server(&mut self, client: ClientId, id: u64, pid: u32) {
        let told_apart = self.servers_to_tell_apart();
        self.spawn_then(
            async move {
                let (agents, socket) = told_apart.context("This server is no longer running.")?;
                local_servers::stop(pid, std::process::id(), agents, socket).await
            },
            move |server, result| {
                let result = result
                    .map(|()| Response::Ok)
                    .map_err(|error| ErrorResponse {
                        message: format!("{error:#}"),
                    });
                server.send(client, ServerMessage::Response { id, result });
                server.scan_local_servers();
            },
        );
    }
}
