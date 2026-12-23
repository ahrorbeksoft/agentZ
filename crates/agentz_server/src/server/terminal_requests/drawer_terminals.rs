//! The terminals in threads' drawers: numbering new ones, listing them with their threads
//! ([`projects::ProjectsSnapshot::drawer_terminals`]), and the panes that show them.

use agentz_protocol::layout::PaneId;
use agentz_protocol::spaces::{PaneContent, PaneDrawerTerminal};
use agentz_protocol::terminal::TerminalKey;
use anyhow::Result;
use projects::ThreadId;
use util::ResultExt as _;

use super::Server;

impl Server {
    /// Starts another terminal in the thread's drawer, numbered after those it has, and
    /// returns its number.
    pub(super) fn start_drawer_terminal(&mut self, thread_id: ThreadId) -> Result<u32> {
        let listed = self
            .projects
            .drawer_terminals(thread_id)
            .map(|(number, _)| number);
        // A pane's comes back with its number once shown, when it isn't running.
        let in_panes = self
            .spaces
            .panes()
            .filter_map(|(_, pane)| match &pane.content {
                PaneContent::DrawerTerminal(terminal)
                    if terminal.machine.is_none() && terminal.thread == thread_id =>
                {
                    Some(terminal.number)
                }
                _ => None,
            });
        let highest = self.terminals.highest_numbers.get(&thread_id).copied();
        let number = listed.chain(in_panes).chain(highest).max().unwrap_or(0) + 1;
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

    /// A drawer terminal closed or its shell exited: it's listed no more, and the panes that
    /// showed it close.
    pub(super) fn drawer_terminal_ended(&mut self, key: &TerminalKey) {
        let Some((thread_id, number)) = key.drawer_terminal() else {
            return;
        };
        self.projects.remove_drawer_terminal(thread_id, number);
        if self.projects.drawer_terminals(thread_id).next().is_none() {
            self.terminals.highest_numbers.remove(&thread_id);
        }
        let shown = PaneContent::DrawerTerminal(PaneDrawerTerminal {
            machine: None,
            thread: thread_id,
            number,
        });
        let panes: Vec<PaneId> = self
            .spaces
            .panes()
            .filter(|(_, pane)| pane.content == shown)
            .map(|(_, pane)| pane.id)
            .collect();
        for pane in panes {
            self.close_space_pane(pane);
        }
    }

    /// Starts the drawer terminals shown in panes that aren't running, after a restart.
    pub(in crate::server) fn restore_drawer_terminals(&mut self) {
        let shown: Vec<TerminalKey> = self
            .spaces
            .panes()
            .filter_map(|(_, pane)| match &pane.content {
                PaneContent::DrawerTerminal(terminal) if terminal.machine.is_none() => {
                    Some(TerminalKey::drawer(terminal.thread, terminal.number))
                }
                _ => None,
            })
            .collect();
        for key in shown {
            self.ensure_terminal(&key).log_err();
        }
    }
}
