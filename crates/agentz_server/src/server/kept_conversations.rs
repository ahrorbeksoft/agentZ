//! Threads' conversations read off the event loop from what's kept on disk ([`transcripts`]):
//! a thread whose agent isn't running is read without starting it, which takes seconds and
//! leaves an agent running for half an hour that nobody asked anything.

use agent_thread::{AgentThread, Transcript};
use agentz_protocol::thread::{ConnectionStatus, ThreadState, ThreadView};
use anyhow::{Context as _, Result};
use projects::ThreadId;
use util::ResultExt as _;

use super::Server;
use crate::transcripts;

impl Server {
    /// The thread's transcript, once any save of it on its way has landed.
    pub(super) fn read_transcript(
        &self,
        thread_id: ThreadId,
    ) -> impl Future<Output = Result<Option<Transcript>>> + Send + use<> {
        let data_dir = self.data_dir.clone();
        let saver = self.transcript_saver.handle();
        async move {
            tokio::task::spawn_blocking(move || {
                if let Some(saver) = saver {
                    saver.flush_thread(thread_id);
                }
                transcripts::load(&data_dir, thread_id)
            })
            .await
            .context("reading the transcript")?
        }
    }

    /// The conversation of a thread whose agent isn't running, as it was kept: what reading
    /// it gives is `None` when there's nothing in it after all. `None` for a thread nothing
    /// was kept of, whose conversation, if it has one, is only its agent's: one imported and
    /// never opened, or from before conversations were kept.
    pub(super) fn read_kept_conversation(
        &self,
        thread_id: ThreadId,
    ) -> Option<impl Future<Output = Option<ThreadView>> + Send + use<>> {
        // An agent that just stopped may have its first save on its way still.
        if !self.transcript_saver.is_pending(thread_id)
            && !transcripts::path(&self.data_dir, thread_id).exists()
        {
            return None;
        }
        let transcript = self.read_transcript(thread_id);
        Some(async move {
            let transcript = transcript.await.log_err().flatten()?;
            // With all that's told of the entries: who sent them, and which agent answered and
            // how its turn ended, as a mention says (`mentioned_thread`).
            (!transcript.entries.is_empty()).then(|| ThreadView {
                entries: transcript.entries,
                state: ThreadState {
                    plan: transcript.plan,
                    finished_turns: transcript.finished_turns,
                    prompts_from_agents: transcript.prompts_from_agents,
                    task_notices: transcript.task_notices,
                    handoffs: transcript.handoffs,
                    ..ThreadState::default()
                },
            })
        })
    }
}

/// Whether the running thread's conversation is still on its way: from its transcript, or
/// without one, from its agent.
pub(super) fn is_loading(thread: &AgentThread) -> bool {
    thread.is_transcript_pending()
        || (*thread.status() == ConnectionStatus::Connecting
            && thread.session_restore().is_none()
            && thread.conversation_revision().is_none())
}
