//! Keeping agents and threads tidy between requests: empty drafts removed, idle agents
//! stopped, changed conversations saved, and the machine kept awake while agents work.

use std::time::{Duration, Instant};

use agent_thread::AgentThread;
use agentz_protocol::ConnectionId;
use collections::HashSet;
use projects::ThreadId;
use util::ResultExt as _;

use super::{ClientId, Server};

/// How long a draft with nothing typed may go unwatched, once the user leaves it, before it's
/// removed: long enough for a view to be rebuilt.
const LEAVE_GRACE: Duration = Duration::from_secs(3);
/// The same, for one just made or found at start: the client opening it may be far away.
pub(super) const OPEN_GRACE: Duration = Duration::from_secs(60);
/// The same, for one its client had open as its connection ended: a computer asleep or a
/// network gone rather than the user leaving, and what they type in it meanwhile is only there.
/// Quitting looks the same, and its agent runs meanwhile, so not for long: an app that comes
/// back later makes such a draft again itself.
const DROPPED_GRACE: Duration = Duration::from_secs(10 * 60);
/// How long a thread's agent keeps running with nothing to do and no client watching it
/// (t3code's idle timeout). An archived thread's stops after [`LEAVE_GRACE`], which lets a view
/// be rebuilt.
const AGENT_IDLE_TIMEOUT: Duration = Duration::from_secs(30 * 60);
/// How soon a changed conversation is saved: what a crash of the server can lose of it.
const TRANSCRIPT_SAVE_DELAY: Duration = Duration::from_secs(2);
/// The same, for what a turn adds to the longest conversations while it runs
/// ([`turn_save_delay`]).
const LONGEST_TRANSCRIPT_SAVE_DELAY: Duration = Duration::from_secs(30);

/// A running thread's next save of its conversation.
#[derive(Default)]
pub(super) struct TranscriptSave {
    /// When what changed is saved; `None` while nothing did.
    due: Option<Instant>,
    /// How long the last save was, in bytes.
    length: usize,
}

/// How long what a turn adds may wait to be saved. Each save writes the whole conversation, so
/// every 2 seconds one of 10 MB cost the disk 5 MB a second for as long as the agent worked:
/// a longer one waits longer, and the cost stays about 1 MB a second.
fn turn_save_delay(length: usize) -> Duration {
    const MEGABYTE: usize = 1024 * 1024;
    let seconds = u64::try_from(length * 2 / MEGABYTE).unwrap_or(u64::MAX);
    Duration::from_secs(seconds).clamp(TRANSCRIPT_SAVE_DELAY, LONGEST_TRANSCRIPT_SAVE_DELAY)
}

impl Server {
    /// Gives the empty drafts `client` had open time for it to come back. [`Self::sweep_drafts`]
    /// drops the threads here that aren't left empty.
    pub(super) fn keep_dropped_drafts(&mut self, client: ClientId) {
        let Some(client) = self.clients.get(&client) else {
            return;
        };
        let due = Instant::now() + DROPPED_GRACE;
        for connection in client.threads.keys() {
            if let ConnectionId::Thread(thread_id) = connection
                && !client.unwatched.contains(connection)
            {
                self.draft_due.insert(*thread_id, due);
            }
        }
    }

    /// A draft made to take another's place is opened only once its attachments are copied to
    /// it, so each one kept gives it that time again.
    pub(super) fn attachment_kept_for_draft(&mut self, thread_id: ThreadId) {
        if let Some(due) = self.draft_due.get_mut(&thread_id) {
            *due = (*due).max(Instant::now() + OPEN_GRACE);
        }
    }

    /// A thread the user starts is a draft until its first message, and is removed once they
    /// leave it with nothing typed, as t3code drops an empty draft: when no client has had it
    /// open for a moment. Typed text keeps it, as a draft in the sidebar.
    pub(super) fn sweep_drafts(&mut self) {
        let now = Instant::now();
        let watched = self.watched_threads();
        let left_empty: Vec<ThreadId> = self
            .projects
            .threads()
            .iter()
            .filter(|thread| {
                thread.is_draft && thread.unsent_text.is_none() && !watched.contains(&thread.id)
            })
            .map(|thread| thread.id)
            .collect();
        self.draft_due
            .retain(|thread_id, _| left_empty.contains(thread_id));
        let mut expired = Vec::new();
        let mut next_due: Option<Instant> = None;
        for thread_id in left_empty {
            let due = *self.draft_due.entry(thread_id).or_insert(now + LEAVE_GRACE);
            if due <= now {
                expired.push(thread_id);
            } else {
                next_due = Some(next_due.map_or(due, |next| next.min(due)));
            }
        }
        for thread_id in expired {
            log::info!("removing draft thread {} that was left empty", thread_id.0);
            self.delete_thread(thread_id);
        }
        if let Some(due) = next_due
            && self.draft_sweep_at.is_none_or(|scheduled| scheduled > due)
        {
            self.draft_sweep_at = Some(due);
            self.spawn_then(
                tokio::time::sleep(due.saturating_duration_since(now)),
                |server, ()| {
                    server.draft_sweep_at = None;
                    server.sweep_drafts();
                },
            );
        }
    }

    /// The threads some client has open: subscribed to, and not only kept
    /// ([`agentz_protocol::Request::UnwatchThread`]).
    pub(super) fn watched_threads(&self) -> HashSet<ThreadId> {
        self.clients
            .values()
            .flat_map(|client| {
                client
                    .threads
                    .keys()
                    .filter(|connection| !client.unwatched.contains(connection))
            })
            .filter_map(|connection| match connection {
                ConnectionId::Thread(thread_id) => Some(*thread_id),
                ConnectionId::LoginSession(_) => None,
            })
            .collect()
    }

    /// Stops the thread's agent, keeping its conversation first: starting again, the thread
    /// opens with it. The agent's credentials end with it: the next one gets its own, and with
    /// two for one thread a handoff could bring the dead one.
    pub(super) fn stop_agent(&mut self, thread_id: ThreadId) {
        self.save_transcript(thread_id);
        self.saved_transcripts.remove(&thread_id);
        self.threads.remove(&thread_id);
        self.tool_sessions
            .retain(|_, session_thread| *session_thread != thread_id);
        self.mcp_proxy.remove_thread(thread_id);
    }

    /// Saves the conversations that changed, within [`TRANSCRIPT_SAVE_DELAY`] of a message of
    /// the user's or a turn's end, and as a turn goes on at most every [`turn_save_delay`].
    pub(super) fn schedule_transcript_saves(&mut self) {
        let now = Instant::now();
        let soon = now + TRANSCRIPT_SAVE_DELAY;
        let mut next_due: Option<Instant> = None;
        for (thread_id, thread) in &self.threads {
            let saved = self.saved_transcripts.get(thread_id).copied();
            let revision = thread.conversation_revision();
            if revision.is_none() || revision == saved {
                continue;
            }
            let save = self.transcript_saves.entry(*thread_id).or_default();
            let due = save.due.get_or_insert(now + turn_save_delay(save.length));
            if *due > soon && thread.saves_soon(saved) {
                *due = soon;
            }
            next_due = Some(next_due.map_or(*due, |next| next.min(*due)));
        }
        if let Some(due) = next_due
            && self
                .transcript_save_at
                .is_none_or(|scheduled| scheduled > due)
        {
            self.transcript_save_at = Some(due);
            self.spawn_then(
                tokio::time::sleep(due.saturating_duration_since(now)),
                |server, ()| {
                    server.transcript_save_at = None;
                    server.save_due_transcripts();
                },
            );
        }
    }

    fn save_due_transcripts(&mut self) {
        let now = Instant::now();
        let due: Vec<ThreadId> = self
            .transcript_saves
            .iter()
            .filter(|(_, save)| save.due.is_some_and(|due| due <= now))
            .map(|(thread_id, _)| *thread_id)
            .collect();
        for thread_id in due {
            self.save_transcript(thread_id);
        }
    }

    pub(super) fn save_transcripts(&mut self) {
        let threads: Vec<ThreadId> = self.threads.keys().copied().collect();
        for thread_id in threads {
            self.save_transcript(thread_id);
        }
    }

    /// Keeps the thread's conversation in its transcript, if it changed since.
    pub(super) fn save_transcript(&mut self, thread_id: ThreadId) {
        let save = self.transcript_saves.entry(thread_id).or_default();
        save.due = None;
        let Some(thread) = self.threads.get(&thread_id) else {
            return;
        };
        let Some(revision) = thread.conversation_revision() else {
            return;
        };
        // A thread deleted in this batch of inputs is still running until its end.
        if self.saved_transcripts.get(&thread_id) == Some(&revision)
            || self.projects.thread(thread_id).is_none()
        {
            return;
        }
        let Some(transcript) = thread.transcript() else {
            return;
        };
        // An edit of the first message leaves no entries, only what it replaced.
        if !(transcript.entries.is_empty() && transcript.edits.is_empty()) {
            let Some(length) = self.transcript_saver.save(thread_id, transcript).log_err() else {
                return;
            };
            save.length = length;
        }
        self.saved_transcripts.insert(thread_id, revision);
    }

    /// Stops the agents of threads that have had nothing to do, sent nothing, and no client
    /// watching them for [`AGENT_IDLE_TIMEOUT`], or for a moment once archived, as t3code
    /// releases idle provider sessions. Opening the thread again starts its agent and loads its
    /// session. An agent whose dev server listens is kept, as in t3code: what an agent left
    /// running ends with it. An archived thread's isn't.
    pub(super) fn stop_idle_agents(&mut self) {
        let now = Instant::now();
        let watched = self.watched_threads();
        let idle: Vec<ThreadId> = self
            .threads
            .keys()
            .copied()
            .filter(|thread_id| !watched.contains(thread_id) && !self.needs_agent(*thread_id))
            .collect();
        self.agents_idle_since
            .retain(|thread_id, _| idle.contains(thread_id));
        let knows_servers = self.knows_local_servers();
        let mut waits_for_servers = false;
        let mut stopping = Vec::new();
        let mut next_due: Option<Instant> = None;
        for thread_id in idle {
            let is_archived = self
                .projects
                .thread(thread_id)
                .is_some_and(|thread| thread.archived_at.is_some());
            let timeout = if is_archived {
                LEAVE_GRACE
            } else {
                AGENT_IDLE_TIMEOUT
            };
            let mut due = *self.agents_idle_since.entry(thread_id).or_insert(now) + timeout;
            if due <= now && !is_archived {
                if !knows_servers {
                    // Decided once they're read, which comes back here.
                    waits_for_servers = true;
                    continue;
                }
                if self.agents_server_listens(thread_id) {
                    log::info!(
                        "keeping the idle agent of thread {}, whose server listens",
                        thread_id.0
                    );
                    self.agents_idle_since.insert(thread_id, now);
                    due = now + timeout;
                }
            }
            if due <= now {
                stopping.push((thread_id, is_archived));
            } else {
                next_due = Some(next_due.map_or(due, |next| next.min(due)));
            }
        }
        if waits_for_servers {
            self.read_local_servers();
        }
        for (thread_id, is_archived) in stopping {
            if is_archived {
                log::info!("stopping the agent of archived thread {}", thread_id.0);
            } else {
                log::info!(
                    "stopping the agent of thread {}, idle for {} minutes",
                    thread_id.0,
                    AGENT_IDLE_TIMEOUT.as_secs() / 60
                );
            }
            self.agents_idle_since.remove(&thread_id);
            self.stop_agent(thread_id);
        }
        if let Some(due) = next_due
            && self.agent_sweep_at.is_none_or(|scheduled| scheduled > due)
        {
            self.agent_sweep_at = Some(due);
            self.spawn_then(
                tokio::time::sleep(due.saturating_duration_since(now)),
                |server, ()| {
                    server.agent_sweep_at = None;
                    server.stop_idle_agents();
                },
            );
        }
    }

    /// Has the thread's agent idle as if it had been for `ago` (tests).
    #[cfg(all(test, target_os = "linux"))]
    pub(crate) fn idle_for(&mut self, thread_id: ThreadId, ago: Duration) {
        self.agents_idle_since
            .insert(thread_id, Instant::now() - ago);
    }

    /// How long the thread's agent has been idle, as far as its timeout goes (tests).
    #[cfg(all(test, target_os = "linux"))]
    pub(crate) fn idle_time(&self, thread_id: ThreadId) -> Option<Duration> {
        self.agents_idle_since
            .get(&thread_id)
            .map(|since| since.elapsed())
    }

    /// The process of the thread's agent, while it runs (tests).
    #[cfg(test)]
    pub(crate) fn agent_pid(&self, thread_id: ThreadId) -> Option<u32> {
        self.threads
            .get(&thread_id)
            .and_then(AgentThread::agent_pid)
    }

    /// Whether a thread's agent has something to do or to finish: a turn, a question or login
    /// waiting on the user, messages to send, a task to report, a command in its terminal or
    /// in the background.
    pub(super) fn needs_agent(&self, thread_id: ThreadId) -> bool {
        // Whether its agent runs or not, a thread on its way to another machine is in use.
        if self
            .projects
            .thread(thread_id)
            .is_some_and(|thread| thread.is_moving())
        {
            return true;
        }
        let Some(thread) = self.threads.get(&thread_id) else {
            return false;
        };
        let is_unfinished_task = self
            .projects
            .thread(thread_id)
            .and_then(|thread| thread.task.as_ref())
            .is_some_and(|task| task.outcome.is_none());
        self.is_busy(thread_id)
            || *thread.status() == agentz_protocol::thread::ConnectionStatus::Connecting
            || thread.is_paused()
            || thread.state.authenticating.is_some()
            || is_unfinished_task
            || self.has_unannounced_tasks(thread_id)
            || self.moving_threads.contains_key(&thread_id)
            || self.has_waiting_prompt(thread_id)
            || self.has_running_agent_terminal(thread_id)
            || thread.has_background_work()
    }

    /// The thread's work goes on after its turn: in its agent's background, where the agent
    /// waits for it, or in its subthreads until it has heard of the last one's end. It
    /// completes once that's over, so it's done (and its sound plays) once, not with each
    /// piece.
    pub(super) fn is_waiting(&self, thread_id: ThreadId) -> bool {
        self.threads
            .get(&thread_id)
            .is_some_and(AgentThread::is_waiting)
            || self.has_unannounced_tasks(thread_id)
    }

    /// Holds the machine awake while agents work, and lets it sleep once they're done.
    pub(super) fn keep_awake(&mut self) {
        let working = self.agents_work();
        if let Some((id, hold)) = self.keep_awake.update(working) {
            self.spawn_then(hold, move |server, result| {
                server.keep_awake.ended(id, result)
            });
        }
    }

    /// Whether any of this machine's agents works: in a turn, unless it waits on the user (as
    /// Zed lets the machine sleep while a thread waits for a permission or an answer), in the
    /// background work it waits for, or as an agent CLI in a terminal. A task on another machine keeps that one
    /// awake.
    fn agents_work(&self) -> bool {
        let threads_work = self.threads.iter().any(|(thread_id, thread)| {
            let waits_on_user =
                !thread.state.permission_requests.is_empty() || thread.is_held_by_input();
            ((thread.is_working() && !waits_on_user) || thread.is_waiting())
                && self
                    .projects
                    .thread(*thread_id)
                    .is_none_or(|thread| thread.runs_on().is_none())
        });
        threads_work || self.terminal_agents_work()
    }
}
