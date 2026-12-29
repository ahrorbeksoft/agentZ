//! Edit from Here (`design/planned-ui`, topics 7 to 10, t3code's "Edit from here"): the user's
//! message is replaced, and the conversation from it on. ACP can't cut an agent's
//! conversation, so the thread goes on in a new session of the same agent and account, whose
//! first message, the edited one, brings the conversation before it, as a fork's does
//! ([`edit_handoff`]). What was replaced stays in the transcript for its divider, and the
//! files can go back to the checkpoint the message's turn started from.

use agentz_protocol::agents::AgentId;
use agentz_protocol::thread::{
    HandoffSource, PendingHandoff, ThreadState, ThreadView, edit_handoff, handoff_budget,
};
use agentz_protocol::{ConnectionId, PromptPart, Response};
use anyhow::{Context as _, Result, anyhow};
use projects::{ThreadCreator, ThreadId};
use util::ResultExt as _;

use crate::continuations;
use crate::transcripts;

use super::workspace_requests::new_session_window;
use super::{ClientId, Server};

impl Server {
    /// [`agentz_protocol::Request::EditMessage`]: with `put_files_back`, the files go back
    /// first, and the edit is made once they have. `from` is the agent that wrote the new
    /// message, when not the user: it's marked as that agent's, like any message it sends.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn edit_message(
        &mut self,
        client: ClientId,
        id: u64,
        thread_id: ThreadId,
        entry: usize,
        prompt: Vec<PromptPart>,
        put_files_back: bool,
        from: Option<ThreadCreator>,
    ) {
        if let Err(error) = self.check_edit(thread_id, entry, from) {
            return self.respond(client, id, Err(error));
        }
        if !put_files_back {
            return self.start_edit_from(client, id, thread_id, entry, prompt, from);
        }
        let checkpoints = match self.restorable_checkpoints(thread_id) {
            Ok(checkpoints) => checkpoints,
            Err(error) => return self.respond(client, id, Err(error)),
        };
        self.spawn_then(
            async move { checkpoints.restore_message(entry).await },
            move |server, restored| match restored {
                Ok(()) => server.start_edit_from(client, id, thread_id, entry, prompt, from),
                Err(error) => server.respond(client, id, Err(error)),
            },
        );
    }

    /// [`agentz_protocol::Request::ChangesSinceMessage`]: none where the files can't go back.
    pub(super) fn changes_since_message(
        &mut self,
        client: ClientId,
        id: u64,
        thread_id: ThreadId,
        entry: usize,
    ) {
        let Ok(checkpoints) = self.restorable_checkpoints(thread_id) else {
            return self.respond(client, id, Ok(Response::ChangedFiles(Vec::new())));
        };
        self.spawn_then(
            async move { checkpoints.changed_since_message(entry).await },
            move |server, files| server.respond(client, id, files.map(Response::ChangedFiles)),
        );
    }

    /// [`agentz_protocol::Request::ReplacedEntries`], from the running thread, or its
    /// transcript read off the event loop.
    pub(super) fn replaced_entries(
        &mut self,
        client: ClientId,
        id: u64,
        thread_id: ThreadId,
        made_at: std::time::SystemTime,
    ) {
        if let Some(thread) = self.threads.get(&thread_id)
            && let Some(entries) = thread.replaced_entries(made_at)
        {
            return self.respond(client, id, Ok(Response::Entries(entries.to_vec())));
        }
        let data_dir = self.data_dir.clone();
        let saver = self.transcript_saver.handle();
        self.spawn_then(
            async move {
                let read = tokio::task::spawn_blocking(move || {
                    if let Some(saver) = saver {
                        saver.flush_thread(thread_id);
                    }
                    transcripts::load(&data_dir, thread_id)
                })
                .await;
                match read {
                    Err(error) => Err(anyhow::Error::from(error).context("reading the transcript")),
                    Ok(Err(error)) => Err(error),
                    Ok(Ok(None)) => Err(anyhow!("the thread has no saved conversation")),
                    Ok(Ok(Some(transcript))) => transcript
                        .edits
                        .into_iter()
                        .find(|part| part.mark.made_at == made_at)
                        .map(|part| Response::Entries(part.entries))
                        .context("no such edit"),
                }
            },
            move |server, result| server.respond(client, id, result),
        );
    }

    /// Whether the message at `entry` can be edited now by the user, or by the agent `from`,
    /// which can't edit one an agent wrote: Fork's rules (not a
    /// subthread's or subchat's), and between turns.
    fn check_edit(
        &mut self,
        thread_id: ThreadId,
        entry: usize,
        from: Option<ThreadCreator>,
    ) -> Result<()> {
        let thread = self.projects.thread(thread_id).context("no such thread")?;
        anyhow::ensure!(
            thread.terminal.is_none(),
            "a terminal thread has no conversation to edit"
        );
        anyhow::ensure!(thread.agent_id.is_some(), "the thread has no agent");
        anyhow::ensure!(
            thread.parent().is_none() && thread.remote_parent().is_none(),
            "a subthread's or subchat's messages can't be edited"
        );
        self.ensure_takes_messages(thread_id)?;
        self.refuse_during_setup(thread_id)?;
        if !self.threads.contains_key(&thread_id) {
            self.update_thread(ConnectionId::Thread(thread_id), |_| {})?;
        }
        let running = self.threads.get(&thread_id).context("no such thread")?;
        anyhow::ensure!(
            running.conversation_revision().is_some(),
            "the thread is still loading its conversation"
        );
        anyhow::ensure!(
            !running.is_working() && !self.has_waiting_prompt(thread_id),
            "the thread is working; stop it or wait for it to finish first"
        );
        anyhow::ensure!(
            running.is_users_to_edit(entry)
                && (from.is_none() || running.prompt_sender(entry).is_none()),
            "only your own messages can be edited"
        );
        Ok(())
    }

    /// The thread's checkpoints, where its files may go back to one.
    fn restorable_checkpoints(
        &self,
        thread_id: ThreadId,
    ) -> Result<crate::checkpoints::Checkpoints> {
        if let agentz_protocol::diff::RestoreAvailability::Unavailable(reason) =
            self.restore_availability(thread_id)
        {
            return Err(anyhow!(reason));
        }
        self.checkpoints(thread_id).context("no such thread")
    }

    /// When the live session advertised a rewind cursor before `entry`, rewinds that same
    /// session (`session/rewind`) and sends `prompt` once `session_rewound` and the response
    /// arrive; if the agent refuses, leaves the conversation intact for the client to keep its
    /// draft. Otherwise falls back to starting a new session with a handoff.
    fn start_edit_from(
        &mut self,
        client: ClientId,
        id: u64,
        thread_id: ThreadId,
        entry: usize,
        prompt: Vec<PromptPart>,
        from: Option<ThreadCreator>,
    ) {
        if let Err(error) = self.check_edit(thread_id, entry, from) {
            return self.respond(client, id, Err(error));
        }
        let cursor = self
            .threads
            .get(&thread_id)
            .and_then(|thread| thread.rewind_cursor(entry));
        if let Some(cursor_id) = cursor {
            let connection = ConnectionId::Thread(thread_id);
            let rewind =
                match self.update_thread(connection, |thread| thread.rewind_to(cursor_id, entry)) {
                    Ok(Some(rewind)) => rewind,
                    Ok(None) => {
                        return self.respond(
                            client,
                            id,
                            Err(anyhow!("the session cannot be rewound right now")),
                        );
                    }
                    Err(error) => return self.respond(client, id, Err(error)),
                };
            self.spawn_then(rewind, move |server, result| {
                let answer =
                    result.and_then(|()| server.finish_rewind_edit(thread_id, entry, prompt, from));
                server.respond(client, id, answer);
            });
            return;
        }
        let result = self.replace_from(thread_id, entry, prompt, from);
        self.respond(client, id, result);
    }

    fn finish_rewind_edit(
        &mut self,
        thread_id: ThreadId,
        entry: usize,
        prompt: Vec<PromptPart>,
        from: Option<ThreadCreator>,
    ) -> Result<Response> {
        let forked_from = self
            .projects
            .thread(thread_id)
            .context("no such thread")?
            .forked_from;
        if let Some(mut fork_point) = forked_from
            && fork_point.entries > entry
        {
            fork_point.entries = entry;
            self.projects.set_forked_from(thread_id, fork_point);
        }
        if let Some(checkpoints) = self.checkpoints(thread_id) {
            self.runtime.spawn(async move {
                checkpoints.forget_messages_from(entry + 1).await.log_err();
            });
        }
        self.note_agents_edit(thread_id, entry, from)?;
        // Started again, the agent could load the session as it was before the rewind.
        self.agent_connections.forget(thread_id);
        self.prompt_from(ConnectionId::Thread(thread_id), prompt, None, None, from)
    }

    fn note_agents_edit(
        &mut self,
        thread_id: ThreadId,
        entry: usize,
        from: Option<ThreadCreator>,
    ) -> Result<()> {
        if from.is_some() {
            self.update_thread(ConnectionId::Thread(thread_id), |thread| {
                thread.mark_edited_by_agent(entry)
            })?;
        }
        Ok(())
    }

    /// Cuts the conversation before the message at `entry`, opens a new session told what
    /// came before it, and sends `prompt` there.
    fn replace_from(
        &mut self,
        thread_id: ThreadId,
        entry: usize,
        prompt: Vec<PromptPart>,
        from: Option<ThreadCreator>,
    ) -> Result<Response> {
        // The files went back meanwhile, but a turn may have started since.
        self.check_edit(thread_id, entry, from)?;
        let thread = self
            .projects
            .thread(thread_id)
            .context("no such thread")?
            .clone();
        let running = self.threads.get(&thread_id).context("no such thread")?;
        let agent_name = thread
            .agent_id
            .clone()
            .map(|agent_id| self.agent_name(&AgentId::new(agent_id)).to_string())
            .unwrap_or_else(|| running.agent_name().to_string());
        let state = &running.state;
        let before = ThreadView {
            entries: running.entries[..entry].to_vec(),
            state: ThreadState {
                plan: state.plan.clone(),
                finished_turns: state
                    .finished_turns
                    .iter()
                    .filter(|turn| turn.entries_end <= entry)
                    .cloned()
                    .collect(),
                handoffs: state
                    .handoffs
                    .iter()
                    .filter(|mark| mark.entry < entry)
                    .cloned()
                    .collect(),
                ..ThreadState::default()
            },
        };
        // The same agent's session, with nothing in it yet.
        let budget = handoff_budget(new_session_window(state.usage), 0);
        // Forks merged back still go; whatever else waited told the conversation that's
        // replaced.
        let mut handoffs: Vec<PendingHandoff> = state
            .pending_handoffs
            .iter()
            .filter(|handoff| matches!(handoff.source, HandoffSource::Merge { .. }))
            .cloned()
            .collect();
        handoffs.splice(
            0..0,
            edit_handoff(&before, thread_id, &thread.title, &agent_name, budget),
        );
        let connection = ConnectionId::Thread(thread_id);
        self.update_thread(connection, |thread| thread.replace_from(entry))?
            .context("only your own messages can be edited")?;
        self.note_agents_edit(thread_id, entry, from)?;
        // Saves the cut conversation, which the new agent starts with.
        self.stop_agent(thread_id);
        self.tool_sessions
            .retain(|_, session_thread| *session_thread != thread_id);
        self.mcp_proxy.remove_thread(thread_id);
        // Every session the thread had knows what's replaced.
        self.projects.forget_thread_session(thread_id);
        continuations::save(&self.data_dir, thread_id, &handoffs).log_err();
        if let Some(mut fork_point) = thread.forked_from
            && fork_point.entries > entry
        {
            fork_point.entries = entry;
            self.projects.set_forked_from(thread_id, fork_point);
        }
        // The edited message marks its own as its turn starts.
        if let Some(checkpoints) = self.checkpoints(thread_id) {
            self.runtime.spawn(async move {
                checkpoints.forget_messages_from(entry + 1).await.log_err();
            });
        }
        // Starts the agent in a new session, which takes the handoff from its file.
        self.prompt_from(connection, prompt, None, None, from)
    }
}
