//! Finds the local servers threads started ([`crate::local_servers`]) every few seconds while
//! an app is open, as t3code polls while a client watches, and stops one on request. An idle
//! agent about to be stopped has them read too: one whose server listens is kept for it.

use std::time::{Duration, Instant};

use agentz_protocol::{ErrorResponse, Response, ServerMessage};
use projects::ThreadId;
use util::ResultExt as _;

use super::{ClientId, Server};
use crate::local_servers;

/// How often the listeners are read (t3code's `POLL_INTERVAL`).
pub(super) const SCAN_INTERVAL: Duration = Duration::from_secs(3);

/// How long what a read found holds for stopping an idle agent.
const READ_HOLDS: Duration = Duration::from_secs(10);

impl Server {
    /// Reads which servers listen now, unless no app is open to show them or a read is
    /// already running.
    pub(super) fn scan_local_servers(&mut self) {
        if self
            .clients
            .values()
            .any(|client| client.subscribed_to_session)
        {
            self.read_local_servers();
        }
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
        let Some(control) = &self.agent_control else {
            return;
        };
        if self.scanning_local_servers {
            return;
        }
        self.scanning_local_servers = true;
        let socket = control.socket.to_string_lossy().into_owned();
        // An agent handed over from an older server is no longer the server's child, and
        // agents listen on ports of their own (Claude Agent's for its tools).
        let agents = self
            .threads
            .values()
            .chain(self.login_sessions.values().map(|session| &session.thread))
            .filter_map(|thread| thread.agent_pid())
            .collect();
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

    /// Stops a server a thread started, answering once it's gone, and reads them again.
    pub(super) fn stop_local_server(&mut self, client: ClientId, id: u64, pid: u32) {
        self.spawn_then(
            local_servers::stop(pid, std::process::id()),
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
