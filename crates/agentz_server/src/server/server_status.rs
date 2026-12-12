//! [`agentz_protocol::Request::ServerStatus`]: since when the server runs and what runs in it,
//! for `agentz-server status`.

use agentz_protocol::server_status::ServerStatus;

use super::Server;

impl Server {
    pub(super) fn server_status(&self) -> ServerStatus {
        let turns = self
            .threads
            .keys()
            .filter(|thread_id| {
                matches!(
                    self.thread_status(**thread_id),
                    "running" | "waiting_for_approval" | "waiting_for_input"
                )
            })
            .count();
        // A subagent runs in its parent's process.
        let agents = self
            .threads
            .values()
            .filter(|thread| !thread.runs_in_parent())
            .count()
            + self.login_sessions.len();
        let terminals = self
            .terminals
            .running
            .values()
            .filter(|running| running.terminal.exit().is_none())
            .count();
        let clients = self
            .clients
            .values()
            .filter_map(|client| client.hello.clone())
            .collect();
        ServerStatus {
            started_at: self.started_at,
            turns,
            terminals,
            agents,
            clients,
        }
    }
}

/// Now, in milliseconds since the Unix epoch.
pub(super) fn now_millis() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .and_then(|since_epoch| u64::try_from(since_epoch.as_millis()).ok())
        .unwrap_or_default()
}
