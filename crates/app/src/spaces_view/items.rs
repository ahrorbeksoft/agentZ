//! What a pane holds, as this window names it: servers name each other's machines by their ids
//! (`agentz_protocol::spaces::PaneContent`), and here each is one of the window's machines, so
//! the same thread or file is the same item whichever machine's workspace it's in.

use std::path::PathBuf;

use agentz_protocol::spaces::{
    PaneChanges, PaneContent, PaneDrawerTerminal, PaneFile, PaneTerminal, RemotePaneThread,
};
use gpui::App;
use projects::ThreadId;

use crate::machines::{MachineId, Machines, ThreadKey};
use crate::thread_terminals::ThreadTerminalKey;

/// Something to open in a pane, or open in one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum PaneItem {
    Thread(ThreadKey),
    File {
        machine: MachineId,
        /// The thread it was opened from, on the same machine.
        thread: Option<ThreadId>,
        path: PathBuf,
    },
    /// A thread's changes.
    Changes(ThreadKey),
    /// One of a thread's terminals, the same shell its drawer has.
    ThreadTerminal(ThreadTerminalKey),
    /// A shell in the workspace's folder.
    Terminal,
    /// Links to what a pane could show.
    Empty,
}

impl PaneItem {
    pub fn file(machine: MachineId, thread: Option<ThreadId>, path: &std::path::Path) -> Self {
        // As a panel's file tab is named, so one file is one item however a link spells it.
        let path = if cfg!(windows) {
            path.to_path_buf()
        } else {
            path.components().collect()
        };
        Self::File {
            machine,
            thread,
            path,
        }
    }

    /// The thread it is, or the one it belongs to.
    pub fn thread(&self) -> Option<ThreadKey> {
        match self {
            Self::Thread(key) | Self::Changes(key) => Some(*key),
            Self::ThreadTerminal(terminal) => Some(terminal.thread),
            Self::File {
                machine, thread, ..
            } => thread.map(|thread| ThreadKey {
                machine: *machine,
                thread,
            }),
            Self::Terminal | Self::Empty => None,
        }
    }

    /// The machine it's on, `None` for what's on its workspace's.
    pub fn machine(&self) -> Option<MachineId> {
        match self {
            Self::Thread(key) | Self::Changes(key) => Some(key.machine),
            Self::ThreadTerminal(terminal) => Some(terminal.thread.machine),
            Self::File { machine, .. } => Some(*machine),
            Self::Terminal | Self::Empty => None,
        }
    }

    /// Whether the two are one thing to go to: a file is, whichever thread it was opened from.
    /// Two shells of workspaces never are.
    pub fn is_same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Thread(a), Self::Thread(b)) | (Self::Changes(a), Self::Changes(b)) => a == b,
            (Self::ThreadTerminal(a), Self::ThreadTerminal(b)) => a == b,
            (
                Self::File { machine, path, .. },
                Self::File {
                    machine: other_machine,
                    path: other_path,
                    ..
                },
            ) => machine == other_machine && path == other_path,
            _ => false,
        }
    }
}

impl Machines {
    /// What a pane of a workspace on `machine` holds. `None` for a thread, a file or changes
    /// on a machine this window doesn't have, and for what only a newer version knows.
    pub(crate) fn pane_item(
        &self,
        machine: MachineId,
        content: &PaneContent,
        cx: &App,
    ) -> Option<PaneItem> {
        let on = |id: &Option<String>| match id {
            Some(id) => self.machine_with_id(id, cx),
            None => Some(machine),
        };
        Some(match content {
            PaneContent::Thread(thread) => PaneItem::Thread(ThreadKey {
                machine,
                thread: *thread,
            }),
            PaneContent::RemoteThread(remote) => PaneItem::Thread(ThreadKey {
                machine: self.machine_with_id(&remote.machine, cx)?,
                thread: remote.thread,
            }),
            PaneContent::File(file) => PaneItem::File {
                machine: on(&file.machine)?,
                thread: file.thread,
                path: file.path.clone(),
            },
            PaneContent::Changes(changes) => PaneItem::Changes(ThreadKey {
                machine: on(&changes.machine)?,
                thread: changes.thread,
            }),
            PaneContent::DrawerTerminal(terminal) => PaneItem::ThreadTerminal(ThreadTerminalKey {
                thread: ThreadKey {
                    machine: on(&terminal.machine)?,
                    thread: terminal.thread,
                },
                number: terminal.number,
            }),
            PaneContent::Terminal(_) => PaneItem::Terminal,
            PaneContent::Empty => PaneItem::Empty,
            PaneContent::Unknown(_) => return None,
        })
    }

    /// `item` for a pane of a workspace on `machine`. `None` for something on another machine
    /// whose id isn't known, as it never connected.
    pub(crate) fn pane_content(
        &self,
        machine: MachineId,
        item: &PaneItem,
        cx: &App,
    ) -> Option<PaneContent> {
        let other = match item.machine().filter(|item| *item != machine) {
            Some(other) => Some(self.client(other, cx)?.read(cx).machine_id()?),
            None => None,
        };
        Some(match item {
            PaneItem::Thread(key) => match other {
                Some(machine) => PaneContent::RemoteThread(RemotePaneThread {
                    machine,
                    thread: key.thread,
                }),
                None => PaneContent::Thread(key.thread),
            },
            PaneItem::File { thread, path, .. } => PaneContent::File(PaneFile {
                machine: other,
                thread: *thread,
                path: path.clone(),
            }),
            PaneItem::Changes(key) => PaneContent::Changes(PaneChanges {
                machine: other,
                thread: key.thread,
            }),
            PaneItem::ThreadTerminal(terminal) => PaneContent::DrawerTerminal(PaneDrawerTerminal {
                machine: other,
                thread: terminal.thread.thread,
                number: terminal.number,
            }),
            // The server fills in the folder.
            PaneItem::Terminal => PaneContent::Terminal(PaneTerminal {
                folder: PathBuf::new(),
                command: None,
            }),
            PaneItem::Empty => PaneContent::Empty,
        })
    }
}
