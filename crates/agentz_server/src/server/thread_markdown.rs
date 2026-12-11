//! A thread's conversation as Markdown ([`agentz_protocol::Request::ThreadMarkdown`]), for
//! the app's Copy as Markdown and Open as Markdown (Zed's Open Thread as Markdown).

use agentz_protocol::Response;
use agentz_protocol::terminal::TerminalKey;
use agentz_protocol::thread::{Entry, thread_markdown};
use anyhow::{Result, anyhow};
use projects::ThreadId;

use super::{ClientId, Server};
use crate::transcripts;

impl Server {
    /// Answers with the thread's conversation as Markdown: from its agent's thread while that
    /// runs with its transcript in, otherwise from the transcript kept on disk, read off the
    /// event loop. A thread whose agent isn't running stays so.
    pub(super) fn read_thread_markdown(&mut self, client: ClientId, id: u64, thread_id: ThreadId) {
        let is_agent_thread = self
            .projects
            .thread(thread_id)
            .is_some_and(|thread| thread.terminal.is_none());
        if !is_agent_thread {
            return self.respond(client, id, Err(anyhow!("the thread is gone")));
        }
        if let Some(thread) = self
            .threads
            .get(&thread_id)
            .filter(|thread| !thread.is_transcript_pending())
        {
            let markdown = self.markdown_of(thread_id, &thread.entries);
            return self.respond(client, id, Ok(Response::ThreadMarkdown(markdown)));
        }
        let data_dir = self.data_dir.clone();
        let saver = self.transcript_saver.handle();
        self.spawn_then(
            async move {
                tokio::task::spawn_blocking(move || {
                    if let Some(saver) = saver {
                        saver.flush_thread(thread_id);
                    }
                    transcripts::load(&data_dir, thread_id)
                })
                .await
                .map_err(|error| anyhow!("reading the transcript: {error}"))
                .and_then(|read| read)
            },
            move |server, read: Result<Option<agent_thread::Transcript>>| {
                let result = read.map(|transcript| {
                    let entries = transcript.map(|transcript| transcript.entries);
                    let markdown = server.markdown_of(thread_id, entries.as_deref().unwrap_or(&[]));
                    Response::ThreadMarkdown(markdown)
                });
                server.respond(client, id, result);
            },
        );
    }

    /// `entries` as Markdown, with what the agent's terminals still show.
    fn markdown_of(&self, thread_id: ThreadId, entries: &[Entry]) -> String {
        thread_markdown(entries, &|terminal_id| {
            let key = TerminalKey::Agent {
                thread_id,
                terminal_id: terminal_id.to_string(),
            };
            Some(self.terminals.running.get(&key)?.terminal.text())
        })
    }
}
