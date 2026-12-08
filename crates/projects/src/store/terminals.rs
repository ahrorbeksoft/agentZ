//! What terminal threads and drawer terminals are running, and where.

use crate::{ProjectStore, TerminalFolder, ThreadId};

impl ProjectStore {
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
            self.changed();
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
            self.changed();
        }
    }

    /// The thread's drawer terminals running a program in front of their shell, by number.
    pub fn drawer_commands(&self, id: ThreadId) -> impl Iterator<Item = (u32, &str)> {
        self.drawer_commands
            .range((id, 0)..=(id, u32::MAX))
            .map(|((_, number), command)| (*number, command.as_str()))
    }

    /// Records the program a drawer terminal runs in front of its shell, or that the shell is.
    pub fn set_drawer_command(&mut self, id: ThreadId, number: u32, command: Option<String>) {
        let changed = match command {
            Some(command) if self.thread(id).is_some() => {
                self.drawer_commands.insert((id, number), command.clone()) != Some(command)
            }
            Some(_) => false,
            None => self.drawer_commands.remove(&(id, number)).is_some(),
        };
        if changed {
            self.changed();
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
            self.changed();
        }
    }
}
