//! The user's messages that didn't get through, or are still on their way, kept on this
//! device (`unsent-messages/<machine>-<thread>.json`): the composer emptied as they were sent
//! and the server doesn't have them, so once the thread closed or the app quit nothing else
//! would. They come back with the thread as "Not sent · Retry", unless the server did take
//! them: one it shows, or the same words sent since.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use agentz_protocol::thread::Entry;
use agentz_protocol::{ConnectionId, PromptPart};
use anyhow::Result;
use gpui::{App, Context};
use serde::{Deserialize, Serialize};
use util::ResultExt as _;

use super::AgentThread;
use super::pending::PendingMessage;
use crate::machines::MachineId;
use crate::server_client::ServerClient;

/// How far the machine's clock may be behind this one's when their times are compared.
const CLOCK_DIFFERENCE: Duration = Duration::from_secs(5 * 60);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct UnsentMessage {
    pub(super) id: u64,
    pub(super) prompt: Vec<PromptPart>,
    /// As the conversation shows it.
    pub(super) text: String,
    #[serde(default)]
    pub(super) queued: bool,
    pub(super) sent_at: SystemTime,
}

#[derive(Default, Serialize, Deserialize)]
struct Saved {
    /// The machine's own id, since a machine added later can get the number of one removed.
    #[serde(default)]
    machine_id: Option<String>,
    #[serde(default)]
    messages: Vec<UnsentMessage>,
}

/// Where they're kept. `None` in a test, whose messages aren't the user's.
pub(crate) fn folder() -> Option<PathBuf> {
    (!cfg!(test)).then(|| paths::data_dir().join("unsent-messages"))
}

/// Where the thread's are kept. `None` for a test that keeps none.
fn path(client: &ServerClient, connection: ConnectionId) -> Option<PathBuf> {
    let ConnectionId::Thread(thread_id) = connection else {
        return None;
    };
    let name = format!("{}-{}.json", client.machine().slug(), thread_id.0);
    Some(client.unsent_messages_folder()?.join(name))
}

/// The thread was deleted: what wasn't sent in it goes too.
pub(crate) fn forget(client: &ServerClient, connection: ConnectionId) {
    if let Some(path) = path(client, connection) {
        crate::storage::remove(&path).log_err();
    }
}

/// The user removed the machine: what wasn't sent to it goes too, and only then. Settings that
/// couldn't be read whole may have lost a machine, or its id, without anyone removing it, and
/// nothing else has these messages.
pub(crate) fn forget_machine(machine: MachineId) {
    if let Some(folder) = folder() {
        forget_machine_in(&folder, machine).log_err();
    }
}

fn forget_machine_in(folder: &Path, machine: MachineId) -> Result<()> {
    let prefix = format!("{}-", machine.slug());
    for path in crate::storage::files_in(folder)? {
        let name = path.file_name().and_then(|name| name.to_str());
        if name.is_some_and(|name| name.starts_with(&prefix)) {
            crate::storage::remove(&path)?;
        }
    }
    Ok(())
}

/// Written at once, on the UI thread: it's a few hundred bytes, and quitting right after
/// sending must not lose them.
fn write(client: &ServerClient, connection: ConnectionId, messages: Vec<UnsentMessage>) {
    let Some(path) = path(client, connection) else {
        return;
    };
    if messages.is_empty() {
        crate::storage::remove(&path).log_err();
        return;
    }
    let saved = Saved {
        machine_id: client.machine_id(),
        messages,
    };
    serde_json::to_vec(&saved)
        .map_err(anyhow::Error::from)
        .and_then(|json| crate::storage::write_quickly(&path, &json))
        .log_err();
}

impl AgentThread {
    /// Shows the messages kept for the thread, as it opens.
    pub(super) fn restore_unsent(&mut self, cx: &App) {
        let client = self.client.read(cx);
        let Some(path) = self
            .connection
            .and_then(|connection| path(client, connection))
        else {
            return;
        };
        let saved: Saved = crate::storage::load_state(&path).state;
        if saved.messages.is_empty() {
            return;
        }
        if let (Some(saved), Some(machine_id)) = (&saved.machine_id, client.machine_id())
            && *saved != machine_id
        {
            crate::storage::remove(&path).log_err();
            return;
        }
        self.strip_local();
        self.local
            .messages
            .extend(saved.messages.iter().cloned().map(PendingMessage::restored));
        self.local.saved_unsent = saved.messages;
        self.place_local();
    }

    /// Keeps what isn't sent as it is now.
    pub(super) fn save_unsent(&mut self, cx: &mut Context<Self>) {
        let unsent: Vec<UnsentMessage> = self
            .local
            .messages
            .iter()
            .filter_map(PendingMessage::unsent)
            .collect();
        if unsent == self.local.saved_unsent {
            return;
        }
        self.local.saved_unsent = unsent.clone();
        let Some(connection) = self.connection else {
            return;
        };
        // Deferred: an update of the thread comes from its client, which is being updated.
        let client = self.client.clone();
        cx.defer(move |cx| write(client.read(cx), connection, unsent));
    }

    /// Takes a message that didn't get through out of the thread, for the composer to have it
    /// back.
    pub fn take_back_unsent(&mut self, id: u64, cx: &mut Context<Self>) -> Option<Vec<PromptPart>> {
        let index = self
            .local
            .messages
            .iter()
            .position(|message| message.id == id)?;
        self.strip_local();
        let message = self.local.messages.remove(index);
        self.place_local();
        self.save_unsent(cx);
        cx.notify();
        Some(message.prompt)
    }

    /// Whether the thread has the message's words, sent since: the server took it before the
    /// connection dropped, though it no longer knows its id, or the user sent it again.
    pub(super) fn shows_since(&self, message: &PendingMessage) -> bool {
        let earliest = message
            .sent_at
            .checked_sub(CLOCK_DIFFERENCE)
            .unwrap_or(message.sent_at);
        self.view.entries[..self.local.server_entries]
            .iter()
            .enumerate()
            .rev()
            .any(|(index, entry)| {
                matches!(entry, Entry::UserMessage(text) if *text == message.text)
                    && self
                        .view
                        .sent_time(index)
                        .is_some_and(|sent_at| sent_at >= earliest)
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A removed machine's go, one set aside too, and no other's: neither one whose number
    /// starts the same, nor this computer's.
    #[test]
    fn a_removed_machines_go() {
        let folder = tempfile::tempdir().expect("a folder");
        let files = [
            "remote-7-12.json",
            "remote-7-13.json.unreadable",
            "remote-70-12.json",
            "local-7.json",
        ];
        for file in files {
            std::fs::write(folder.path().join(file), "{}").expect("a file");
        }
        forget_machine_in(folder.path(), MachineId::Remote(7)).expect("deleted");
        let left = files.map(|file| folder.path().join(file).exists());
        assert_eq!(left, [false, false, true, true]);
    }
}
