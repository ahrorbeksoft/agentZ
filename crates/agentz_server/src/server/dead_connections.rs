//! Agents left on a dead connection. When the machine's internet address changes (another
//! Wi-Fi network, a VPN turned on or off), an idle agent only finds out with the next message:
//! it sends it over the connection it kept open, and waits minutes for an answer that can't
//! come. So as a message is about to go to an idle agent, the server looks whether the network
//! it connected from is still there, and otherwise starts the agent again first, in the
//! session it had, as t3code does (#62515, `dropIdleConnection`). Nothing is polled.
//!
//! An agent that would lose something by it is kept, and waits that once: one with work under
//! way, one that left anything running, whether or not it told of it, and one that can't go
//! on in its session.

use std::net::Ipv4Addr;

use agent_thread::AgentThread;
use agentz_protocol::ConnectionId;
use agentz_protocol::thread::ConnectionStatus;
use collections::HashMap;
use projects::ThreadId;
use util::ResultExt as _;

use super::Server;
use crate::network::addresses::InternetRoute;

/// Where the running agents connected from.
pub(crate) struct AgentConnections {
    opened: HashMap<ThreadId, OpenedConnection>,
    /// Reads the machine's route to the internet; a test's own in tests.
    pub(crate) read_route: Box<dyn Fn() -> InternetRoute + Send>,
}

struct OpenedConnection {
    /// The agent's process, by its id: started again, it has a new connection.
    agent: u32,
    /// The machine's internet address then; `None` when it was offline.
    address: Option<Ipv4Addr>,
}

impl Default for AgentConnections {
    fn default() -> Self {
        Self {
            opened: HashMap::default(),
            read_route: Box::new(InternetRoute::read),
        }
    }
}

impl AgentConnections {
    pub(super) fn retain(&mut self, keep: impl Fn(ThreadId) -> bool) {
        self.opened.retain(|thread_id, _| keep(*thread_id));
    }

    /// Lets the thread's next message go to its agent as it is.
    pub(super) fn forget(&mut self, thread_id: ThreadId) {
        self.opened.remove(&thread_id);
    }
}

impl Server {
    /// Notes where the thread's agent connects from, once it's started.
    pub(super) fn note_agent_connection(&mut self, thread_id: ThreadId) {
        let Some(agent) = self
            .threads
            .get(&thread_id)
            .and_then(AgentThread::agent_pid)
        else {
            return;
        };
        let connections = &mut self.agent_connections;
        if connections
            .opened
            .get(&thread_id)
            .is_some_and(|opened| opened.agent == agent)
        {
            return;
        }
        let address = (connections.read_route)().address;
        connections
            .opened
            .insert(thread_id, OpenedConnection { agent, address });
    }

    /// Starts the thread's idle agent again when its connection died with the network it was
    /// on. Call it as a message is about to go to the agent. Returns whether it starts again.
    pub(super) fn leave_dead_connection(&mut self, thread_id: ThreadId) -> bool {
        let agent = self
            .threads
            .get(&thread_id)
            .and_then(AgentThread::agent_pid);
        let connections = &mut self.agent_connections;
        let Some(opened) = connections
            .opened
            .get_mut(&thread_id)
            .filter(|opened| Some(opened.agent) == agent)
        else {
            return false;
        };
        let route = (connections.read_route)();
        let Some(now) = route.address else {
            return false;
        };
        // One started offline has connected since, from here as far as anyone knows.
        if !route.leaves_dead(*opened.address.get_or_insert(now)) {
            return false;
        }
        // One that's kept waits this once, and then has a new connection.
        opened.address = Some(now);
        if !self.loses_nothing_restarting(thread_id) {
            log::info!(
                "keeping the agent of thread {}, though the network it connected from is gone",
                thread_id.0
            );
            return false;
        }
        log::info!(
            "starting the agent of thread {} again: the network it connected from is gone",
            thread_id.0
        );
        self.update_thread(ConnectionId::Thread(thread_id), AgentThread::reload)
            .log_err()
            .is_some()
    }

    /// Whether the thread's agent is idle, left nothing running and goes on in its session
    /// when it's started again.
    fn loses_nothing_restarting(&self, thread_id: ThreadId) -> bool {
        let Some(thread) = self.threads.get(&thread_id) else {
            return false;
        };
        let is_idle = *thread.status() == ConnectionStatus::Ready
            && !thread.is_working()
            && !thread.is_waiting()
            && !thread.is_pending_approval()
            && !thread.is_awaiting_input()
            && !thread.is_paused()
            && !self.handing_off
            && !self.moving_threads.contains_key(&thread_id);
        is_idle
            && thread.resumes_session()
            && !thread.has_background_work()
            // On ACP v1 only what it sends shows that it goes on by itself.
            && thread.unprompted_work_due_until().is_none()
            && !self.has_running_agent_terminal(thread_id)
            && !thread.left_commands_running()
    }
}
