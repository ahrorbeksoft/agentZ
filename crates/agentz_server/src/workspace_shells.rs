//! The shells of Workspace mode, which is gone (`design/december-26`, topic 5 A). A server from
//! before kept its workspaces' panes in `spaces.json`, and named the terminals in them by their
//! panes in what it hands over and in `terminal-agents.json`. Only what becomes a terminal
//! thread is read here; `server/workspace_shells.rs` makes the threads.

use std::path::{Path, PathBuf};

use agentz_protocol::terminal::TerminalKey;
use anyhow::Result;
use projects::ThreadId;
use serde::de::IgnoredAny;
use serde::{Deserialize, Serialize};

/// A terminal as the server before may have named it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub(crate) enum SavedTerminalKey {
    Terminal(TerminalKey),
    /// A pane's, by its id in `spaces.json`.
    Pane {
        #[serde(rename = "Pane")]
        pane: u64,
    },
}

/// What a shell that belonged to no thread starts again with.
#[derive(Debug, PartialEq)]
pub(crate) struct WorkspaceShell {
    pub pane: u64,
    /// The folder it was opened in, then its workspace's, for when that one is gone.
    pub folders: [PathBuf; 2],
    pub command: Option<String>,
    /// The user's name for its tab.
    pub name: Option<String>,
}

#[derive(Debug, Default, PartialEq)]
pub(crate) struct SavedShells {
    pub shells: Vec<WorkspaceShell>,
    /// Threads' own terminals that were open in panes, by the number each has in its thread.
    pub thread_terminals: Vec<TerminalKey>,
}

#[derive(Deserialize)]
struct SavedWorkspaces {
    spaces: Vec<SavedWorkspace>,
}

#[derive(Deserialize)]
struct SavedWorkspace {
    folder: PathBuf,
    tabs: Vec<SavedTab>,
}

#[derive(Deserialize)]
struct SavedTab {
    #[serde(default)]
    name: Option<String>,
    panes: Vec<SavedPane>,
}

#[derive(Deserialize)]
struct SavedPane {
    id: u64,
    content: SavedContent,
    #[serde(default)]
    name: Option<String>,
}

#[derive(Deserialize)]
enum SavedContent {
    Terminal {
        folder: PathBuf,
        #[serde(default)]
        command: Option<String>,
    },
    DrawerTerminal {
        /// Another machine's, which that machine's server keeps.
        #[serde(default)]
        machine: Option<String>,
        thread: ThreadId,
        number: u32,
    },
    /// A thread, a file, changes or nothing: there's no shell to keep.
    #[serde(untagged)]
    Other(IgnoredAny),
}

/// The shells `spaces.json` has, or `None` without the file.
pub(crate) fn load(path: &Path) -> Result<Option<SavedShells>> {
    let Some(saved) = projects::read_state::<SavedWorkspaces>(path)? else {
        return Ok(None);
    };
    let mut shells = SavedShells::default();
    for space in saved.spaces {
        for tab in space.tabs {
            for pane in tab.panes {
                match pane.content {
                    SavedContent::Terminal { folder, command } => {
                        shells.shells.push(WorkspaceShell {
                            pane: pane.id,
                            folders: [folder, space.folder.clone()],
                            command,
                            name: pane.name.or_else(|| tab.name.clone()),
                        });
                    }
                    SavedContent::DrawerTerminal {
                        machine: None,
                        thread,
                        number,
                    } => shells
                        .thread_terminals
                        .push(TerminalKey::drawer(thread, number)),
                    SavedContent::DrawerTerminal { .. } | SavedContent::Other(_) => {}
                }
            }
        }
    }
    Ok(Some(shells))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `spaces.json` as agentZ 0.7 wrote it.
    #[test]
    fn a_workspaces_shells_are_read_with_their_names() {
        let directory = tempfile::tempdir().expect("temp dir");
        let path = directory.path().join("spaces.json");
        assert_eq!(load(&path).expect("no file is no error"), None);
        std::fs::write(&path, include_str!("workspace_shells/spaces-0.7.json")).expect("a file");
        let shells = load(&path).expect("reads").expect("the file").shells;
        let shells: Vec<_> = shells
            .iter()
            .map(|shell| (shell.pane, shell.command.as_deref(), shell.name.as_deref()))
            .collect();
        assert_eq!(
            shells,
            [
                (3, Some("npm run dev"), Some("Servers")),
                (4, None, Some("Servers")),
                (10, None, None),
            ]
        );
    }
}
