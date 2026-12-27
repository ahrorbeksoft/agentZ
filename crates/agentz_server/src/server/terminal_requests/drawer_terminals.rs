//! The terminals in threads' drawers: numbering new ones, listing them with their threads
//! ([`projects::ProjectsSnapshot::drawer_terminals`]).

use agentz_protocol::terminal::TerminalKey;
use anyhow::Result;
use projects::ThreadId;

use super::Server;

impl Server {
    /// Starts another terminal in the thread's drawer, numbered after those it has, and
    /// returns its number.
    pub(super) fn start_drawer_terminal(&mut self, thread_id: ThreadId) -> Result<u32> {
        let listed = self
            .projects
            .drawer_terminals(thread_id)
            .map(|(number, _)| number);
        let highest = self.terminals.highest_numbers.get(&thread_id).copied();
        let number = listed.chain(highest).max().unwrap_or(0) + 1;
        self.ensure_terminal(&TerminalKey::drawer(thread_id, number))?;
        Ok(number)
    }

    /// Lists a drawer terminal with its thread. Any other terminal isn't.
    pub(super) fn drawer_terminal_started(&mut self, key: &TerminalKey) {
        let Some((thread_id, number)) = key.drawer_terminal() else {
            return;
        };
        self.projects.add_drawer_terminal(thread_id, number);
        // Started again in place of the one before, whose program is gone.
        self.projects.set_drawer_command(thread_id, number, None);
        let highest = self.terminals.highest_numbers.entry(thread_id).or_default();
        *highest = number.max(*highest);
    }

    /// A drawer terminal closed or its shell exited: it's listed no more.
    pub(super) fn drawer_terminal_ended(&mut self, key: &TerminalKey) {
        let Some((thread_id, number)) = key.drawer_terminal() else {
            return;
        };
        self.projects.remove_drawer_terminal(thread_id, number);
        if self.projects.drawer_terminals(thread_id).next().is_none() {
            self.terminals.highest_numbers.remove(&thread_id);
        }
    }
}
