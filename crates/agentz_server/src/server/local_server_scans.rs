//! Finds the local servers threads started ([`crate::local_servers`]) every few seconds while
//! an app is open, as t3code polls while a client watches, and stops one on request.

use std::time::Duration;

use agentz_protocol::{ErrorResponse, Response, ServerMessage};
use util::ResultExt as _;

use super::{ClientId, Server};
use crate::local_servers;

/// How often the listeners are read (t3code's `POLL_INTERVAL`).
pub(super) const SCAN_INTERVAL: Duration = Duration::from_secs(3);

impl Server {
    /// Reads which servers listen now, unless no app is open to show them or a read is
    /// already running.
    pub(super) fn scan_local_servers(&mut self) {
        let Some(control) = &self.agent_control else {
            return;
        };
        if self.scanning_local_servers
            || !self
                .clients
                .values()
                .any(|client| client.subscribed_to_session)
        {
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
