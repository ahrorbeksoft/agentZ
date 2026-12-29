//! Titles written by a CLI ([`crate::title_generation`]) for every agent's threads, over any
//! title the agent gives: once each, after the thread's first turn, unless the user has named
//! it, and again whenever the user asks.

use agentz_protocol::Response;
use agentz_protocol::thread::{Entry, without_handoff};
use agentz_protocol::title_generation::TitleGeneration;
use anyhow::{Context as _, Result, anyhow};
use projects::ThreadId;

use super::{ClientId, Server, thread_title_from_prompt};
use crate::title_generation::{self, Speaker};
use crate::transcripts;

/// How often a thread's title may fail before the CLI isn't asked for it any more: one that's
/// logged out or uninstalled would otherwise run after every turn.
const MAX_TITLE_FAILURES: u32 = 2;

/// How generating a thread's title goes, until it has one.
#[derive(Default)]
pub(super) struct TitleTry {
    failures: u32,
    /// The CLI is writing it now.
    asking: bool,
    /// The title the agent gave meanwhile, which it sends once: shown if the CLI fails.
    agents_title: Option<String>,
}

impl Server {
    pub(super) fn set_title_generation(&mut self, settings: TitleGeneration) -> Result<Response> {
        title_generation::save(&self.data_dir, &settings)?;
        self.title_generation.settings = settings;
        // Another CLI, or this one put right, gets its tries.
        for title_try in self.title_tries.values_mut() {
            title_try.failures = 0;
        }
        // A CLI installed since the last look shows up as the user picks one.
        self.find_title_providers();
        Ok(Response::Ok)
    }

    pub(super) fn find_title_providers(&self) {
        let shell_environment_ready = self.shell_environment_ready.clone();
        let search_path = self.title_generation_path.clone();
        self.spawn_then(
            async move {
                shell_environment_ready.await;
                title_generation::find_providers(search_path).await
            },
            |server, providers| server.title_generation.providers = providers,
        );
    }

    /// Whether the agent's own `title` for the thread should show: not once one was generated.
    /// While one is being written it's kept, for a CLI that fails.
    pub(super) fn takes_agents_title(&mut self, thread_id: ThreadId, title: &str) -> bool {
        if !self.generated_titles.contains(&thread_id) {
            return true;
        }
        if let Some(title_try) = self.title_tries.get_mut(&thread_id)
            && title_try.asking
        {
            title_try.agents_title = Some(title.to_string());
        }
        false
    }

    /// Asks the chosen CLI for a title, from the thread's first message, once its first turn
    /// has ended.
    pub(super) fn title_after_first_turn(&mut self, thread_id: ThreadId) {
        let settings = self.title_generation.settings.clone();
        if !settings.enabled
            || self.generated_titles.contains(&thread_id)
            || self
                .title_tries
                .get(&thread_id)
                .is_some_and(|title_try| title_try.failures >= MAX_TITLE_FAILURES)
            || self
                .projects
                .thread(thread_id)
                .is_none_or(|thread| thread.has_custom_title)
        {
            return;
        }
        let Some(thread) = self.threads.get(&thread_id) else {
            return;
        };
        // A message sent while the first turn worked may be in already, joined to the turn or
        // sent as it ended.
        let Some(message) = thread
            .entries()
            .iter()
            .filter_map(|entry| match entry {
                Entry::UserMessage(text) => Some(without_handoff(text).trim()),
                _ => None,
            })
            .find(|message| !message.is_empty())
            .map(str::to_string)
        else {
            return;
        };
        self.generated_titles.insert(thread_id);
        self.title_tries.entry(thread_id).or_default().asking = true;
        let search_path = self.title_generation_path.clone();
        self.spawn_then(
            title_generation::generate(settings, title_generation::prompt(&message), search_path),
            move |server, result| match result {
                // The user had the thread titled again meanwhile, and that title stays.
                _ if !server.is_asking_for_title(thread_id) => {}
                Ok(title) => {
                    server.title_tries.remove(&thread_id);
                    // Kept as the automatic title, so it never replaces the user's own.
                    server.projects.rename_thread(thread_id, title);
                    server.name_branch_after_title(thread_id);
                }
                Err(error) => {
                    log::warn!(
                        "couldn't generate a title for thread {}: {error:#}",
                        thread_id.0
                    );
                    server.title_failed(thread_id);
                }
            },
        );
    }

    fn is_asking_for_title(&self, thread_id: ThreadId) -> bool {
        self.title_tries
            .get(&thread_id)
            .is_some_and(|title_try| title_try.asking)
    }

    /// The CLI gave no title: the agent's shows, now or when it gives one, and the CLI is asked
    /// again after the next turn unless it failed too often.
    fn title_failed(&mut self, thread_id: ThreadId) {
        self.generated_titles.remove(&thread_id);
        let title_try = self.title_tries.entry(thread_id).or_default();
        title_try.failures += 1;
        title_try.asking = false;
        if let Some(title) = title_try.agents_title.take() {
            self.projects
                .rename_thread(thread_id, thread_title_from_prompt(&title));
            self.name_branch_after_title(thread_id);
        }
    }

    /// Titles the thread again from its conversation so far (t3code's Regenerate title), over
    /// any title it has, and answers once it's set. A thread whose agent isn't running is
    /// read from its transcript.
    pub(super) fn regenerate_title(&mut self, client: ClientId, id: u64, thread_id: ThreadId) {
        let settings = self.title_generation.settings.clone();
        if !settings.enabled {
            return self.respond(client, id, Err(anyhow!("title generation is off")));
        }
        let Some(thread) = self.projects.thread(thread_id) else {
            return self.respond(client, id, Err(anyhow!("no such thread")));
        };
        let previous_title = thread.title.clone();
        let loaded = self
            .threads
            .get(&thread_id)
            .map(|thread| title_messages(thread.entries()));
        let data_dir = self.data_dir.clone();
        let transcript_saver = self.transcript_saver.handle();
        let search_path = self.title_generation_path.clone();
        self.spawn_then(
            async move {
                let messages = match loaded {
                    Some(messages) => messages,
                    None => {
                        let read = move || {
                            if let Some(saver) = transcript_saver {
                                saver.flush_thread(thread_id);
                            }
                            transcripts::load(&data_dir, thread_id)
                        };
                        tokio::task::spawn_blocking(read)
                            .await
                            .context("reading the transcript")??
                            .map(|transcript| title_messages(&transcript.entries))
                            .unwrap_or_default()
                    }
                };
                let contents = title_generation::thread_context(&messages);
                if contents.is_empty() {
                    return Err(anyhow!("the thread has no messages to title it by"));
                }
                let prompt = title_generation::regeneration_prompt(&previous_title, &contents);
                title_generation::generate(settings, prompt, search_path).await
            },
            move |server, result| {
                let result = result.map(|title| {
                    // It has its title now, whatever came of the one after its first turn.
                    server.generated_titles.insert(thread_id);
                    server.title_tries.remove(&thread_id);
                    server.projects.rename_thread(thread_id, title);
                    // Asked for, the new title shows even over a name the user gave.
                    if server
                        .projects
                        .thread(thread_id)
                        .is_some_and(|thread| thread.has_custom_title)
                    {
                        server.projects.set_custom_title(thread_id, String::new());
                    }
                    Response::Ok
                });
                if let Err(error) = &result {
                    log::warn!(
                        "couldn't regenerate the title of thread {}: {error:#}",
                        thread_id.0
                    );
                }
                server.respond(client, id, result);
            },
        );
    }
}

impl Server {
    /// Has the chosen CLI clean up a dictation (`Request::CleanUpDictation`), as it writes a
    /// title, and answers with the text it wrote.
    pub(super) fn clean_up_dictation(
        &mut self,
        client: ClientId,
        id: u64,
        text: String,
        instructions: String,
        generation: TitleGeneration,
    ) {
        let search_path = self.title_generation_path.clone();
        let shell_environment_ready = self.shell_environment_ready.clone();
        self.spawn_then(
            async move {
                shell_environment_ready.await;
                let prompt = title_generation::cleanup_prompt(&instructions, &text);
                title_generation::ask(&generation, &prompt, "text", search_path).await
            },
            move |server, result| {
                if let Err(error) = &result {
                    log::warn!("couldn't clean up a dictation: {error:#}");
                }
                server.respond(client, id, result.map(Response::CleanedUp));
            },
        );
    }
}

/// The user's messages and the agent's replies, in order, for [`title_generation::thread_context`].
fn title_messages(entries: &[Entry]) -> Vec<(Speaker, String)> {
    entries
        .iter()
        .filter_map(|entry| match entry {
            Entry::UserMessage(text) => Some((Speaker::User, without_handoff(text).to_string())),
            Entry::AgentMessage(text) => Some((Speaker::Agent, text.clone())),
            _ => None,
        })
        .collect()
}
