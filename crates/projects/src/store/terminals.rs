//! What terminal threads and drawer terminals are running, and where, and the local servers
//! threads started.

use std::collections::BTreeMap;

use crate::{LocalServer, ProjectId, ProjectStore, TerminalCommand, TerminalFolder, ThreadId};

impl ProjectStore {
    /// The thread the shell in Workspace mode's `pane` became, which may be deleted since.
    pub fn workspace_shell(&self, pane: u64) -> Option<ThreadId> {
        self.workspace_shells.get(&pane).copied()
    }

    /// Adds the terminal thread the shell in Workspace mode's `pane` becomes. Both are saved at
    /// once.
    pub fn add_workspace_shell(
        &mut self,
        pane: u64,
        project_id: ProjectId,
        command: TerminalCommand,
    ) -> Option<ThreadId> {
        let id = self.add_terminal_thread(project_id, command)?;
        self.workspace_shells.insert(pane, id);
        self.changed();
        Some(id)
    }

    /// The file Workspace mode's shells came from is gone.
    pub fn forget_workspace_shells(&mut self) {
        if !self.workspace_shells.is_empty() {
            self.workspace_shells.clear();
            self.changed();
        }
    }

    /// The agent CLI a terminal thread runs, if any.
    pub fn terminal_agent(&self, id: ThreadId) -> Option<&str> {
        self.terminal_agents.get(&id).map(String::as_str)
    }

    /// Records the agent CLI a terminal thread runs, or that it's back to a plain shell.
    pub fn set_terminal_agent(&mut self, id: ThreadId, agent: Option<String>) {
        let changed = match agent {
            Some(agent) if self.thread(id).is_some() => {
                self.terminal_agents.insert(id, agent.clone()) != Some(agent)
            }
            Some(_) => false,
            None => self.terminal_agents.remove(&id).is_some(),
        };
        if changed {
            self.runtime_changed();
        }
    }

    /// The program a terminal thread runs in front of its shell, if any.
    pub fn terminal_command(&self, id: ThreadId) -> Option<&str> {
        self.terminal_commands.get(&id).map(String::as_str)
    }

    /// Records the program a terminal thread runs in front of its shell, or that the shell is.
    pub fn set_terminal_command(&mut self, id: ThreadId, command: Option<String>) {
        let changed = match command {
            Some(command) if self.thread(id).is_some() => {
                self.terminal_commands.insert(id, command.clone()) != Some(command)
            }
            Some(_) => false,
            None => self.terminal_commands.remove(&id).is_some(),
        };
        if changed {
            self.runtime_changed();
        }
    }

    /// The thread's drawer terminals running now, by number, each with the program in front of
    /// its shell.
    pub fn drawer_terminals(&self, id: ThreadId) -> impl Iterator<Item = (u32, Option<&str>)> {
        self.drawer_terminals
            .range((id, 0)..=(id, u32::MAX))
            .map(|((_, number), command)| (*number, command.as_deref()))
    }

    /// Every thread's drawer terminals running now, by thread and number.
    pub fn all_drawer_terminals(&self) -> impl Iterator<Item = (ThreadId, u32)> {
        self.drawer_terminals.keys().copied()
    }

    /// The thread's drawer terminals running a program in front of their shell, by number.
    pub fn drawer_commands(&self, id: ThreadId) -> impl Iterator<Item = (u32, &str)> {
        self.drawer_terminals(id)
            .filter_map(|(number, command)| Some((number, command?)))
    }

    /// Records that a drawer terminal runs, its shell in front until
    /// [`Self::set_drawer_command`] says otherwise.
    pub fn add_drawer_terminal(&mut self, id: ThreadId, number: u32) {
        if self.thread(id).is_some() && self.drawer_terminals.insert((id, number), None).is_none() {
            self.runtime_changed();
        }
    }

    /// Records that a drawer terminal ended.
    pub fn remove_drawer_terminal(&mut self, id: ThreadId, number: u32) {
        if self.drawer_terminals.remove(&(id, number)).is_some() {
            self.runtime_changed();
        }
    }

    /// Records the program a drawer terminal runs in front of its shell, or that the shell is.
    pub fn set_drawer_command(&mut self, id: ThreadId, number: u32, command: Option<String>) {
        if let Some(current) = self.drawer_terminals.get_mut(&(id, number))
            && *current != command
        {
            *current = command;
            self.runtime_changed();
        }
    }

    /// The local servers the thread's agent and terminals started.
    pub fn local_servers(&self, id: ThreadId) -> &[LocalServer] {
        self.local_servers.get(&id).map_or(&[], Vec::as_slice)
    }

    /// Whether any thread has one.
    pub fn has_local_servers(&self) -> bool {
        !self.local_servers.is_empty()
    }

    /// Records the servers listening now, by thread, in place of those before. Those of
    /// threads that are gone are dropped.
    pub fn set_local_servers(&mut self, servers: BTreeMap<ThreadId, Vec<LocalServer>>) {
        let servers: BTreeMap<ThreadId, Vec<LocalServer>> = servers
            .into_iter()
            .filter(|(id, servers)| !servers.is_empty() && self.thread(*id).is_some())
            .collect();
        if servers != self.local_servers {
            self.local_servers = servers;
            self.runtime_changed();
        }
    }

    /// Where a terminal thread's foreground process is, if known.
    pub fn terminal_folder(&self, id: ThreadId) -> Option<&TerminalFolder> {
        self.terminal_folders.get(&id)
    }

    pub fn terminal_folders(&self) -> impl Iterator<Item = (ThreadId, &TerminalFolder)> {
        self.terminal_folders
            .iter()
            .map(|(id, folder)| (*id, folder))
    }

    pub fn set_terminal_folder(&mut self, id: ThreadId, folder: Option<TerminalFolder>) {
        let changed = match folder {
            Some(folder) if self.thread(id).is_some() => {
                self.terminal_folders.insert(id, folder.clone()) != Some(folder)
            }
            Some(_) => false,
            None => self.terminal_folders.remove(&id).is_some(),
        };
        if changed {
            self.runtime_changed();
        }
    }
}
