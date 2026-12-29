//! Picking a thread up where this app left it (`Request::ResumeThread`): the server keeps a
//! copy of the thread as this app holds it, by an id, at a revision every update, page and
//! bodies answer raises. Holding that copy (still in memory after a reconnect, or from the
//! machine's local copy, `server_client/local_copy.rs`, as the app starts), the thread asks
//! for what changed since rather than a window: drawn at once, then brought up to date.
use std::sync::Arc;

use agentz_protocol::thread::ThreadView;
use gpui::Context;

use super::AgentThread;
use crate::server_client::local_copy::ThreadCopy;

/// The server's copy this thread matches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct ServerCopy {
    pub(super) id: u64,
    pub(super) revision: u64,
}

impl AgentThread {
    /// The server's copy is at `revision` now (an update, a page or bodies taken in).
    pub(super) fn note_revision(&mut self, revision: u64) {
        if let Some(copy) = &mut self.copy {
            copy.revision = copy.revision.max(revision);
        }
    }

    /// The server's copy to resume from, and its revision.
    pub(crate) fn resume_point(&self) -> Option<(u64, u64)> {
        self.copy.map(|copy| (copy.id, copy.revision))
    }

    /// The thread as the server's copy has it, to keep: without this app's own messages,
    /// and the queue as the server sent it.
    pub(crate) fn local_copy(&self) -> Option<ThreadCopy> {
        let copy = self.copy?;
        let ConnectionId::Thread(_) = self.connection? else {
            return None;
        };
        let server_entries = self.local.server_entries.min(self.view.entries.len());
        let mut view = ThreadView {
            state: self.view.state.clone(),
            entries: self.view.entries[..server_entries].to_vec(),
        };
        self.restore_server_queue(&mut view.state);
        if let Some(status) = &self.server_status {
            view.state.status = status.clone();
        }
        Some(ThreadCopy {
            connection: self.connection?,
            copy: copy.id,
            revision: copy.revision,
            view,
            first_loaded: self.held.first_loaded,
            elided: self.held.elided.values().cloned().collect(),
            outline: self.held.outline.clone(),
        })
    }

    /// Shows a copy kept from before, until the server brings it up to date.
    pub(super) fn restore_copy(&mut self, copy: Arc<ThreadCopy>) {
        let ThreadCopy {
            connection: _,
            copy: id,
            revision,
            view,
            first_loaded,
            elided,
            outline,
        } = Arc::unwrap_or_clone(copy);
        let count = view.entries.len();
        self.view = view;
        self.held.first_loaded = first_loaded.min(count);
        self.held.elided = elided.into_iter().map(|body| (body.entry, body)).collect();
        self.held.outline = outline;
        self.local.server_entries = count;
        self.copy = Some(ServerCopy { id, revision });
        self.entry_revisions.clear();
        self.note_changed(0..count);
    }

    /// The server kept the copy: the updates that bring it up to date came before this,
    /// and are applied now.
    pub(super) fn take_resumed(&mut self, copy: u64, cx: &mut Context<Self>) {
        self.strip_local();
        if let Some(server_copy) = &mut self.copy {
            server_copy.id = copy;
        }
        if let Some(status) = self.server_status.take() {
            self.view.state.status = status;
        }
        // Pages and bodies asked for while the connection was down failed with it.
        self.held.older_failed = false;
        self.held.outline_asked_for = false;
        self.held.loading_bodies.clear();
        let queued = self.queued_updates.take().unwrap_or_default();
        for update in queued {
            self.apply_server_update(update);
        }
        self.place_local();
        self.resend_cut_off(cx);
        self.save_unsent(cx);
        self.copy_changed(cx);
        cx.notify();
    }

    /// The machine's local copy keeps this thread as it is now, soon.
    pub(super) fn copy_changed(&self, cx: &mut Context<Self>) {
        let client = self.client.clone();
        client.update(cx, |client, cx| client.local_copy_changed(cx));
    }
}

use agentz_protocol::ConnectionId;
