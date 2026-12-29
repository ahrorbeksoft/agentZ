//! Continuing what a restart of the server cut short, as t3code does after an update, a crash
//! or a reboot (`RestartContinuation.ts`, `RestartBackgroundNote.ts`). Nothing tells an agent
//! its turn ended when the server stopped, so the server notes each thread's unfinished work
//! as it goes (`unfinished-work.json`, written as a turn starts: a crash saves nothing at that
//! moment), with the messages agents queued for threads. The next server loads each such
//! thread's session again and sends it t3code's message to go on, telling it what background
//! work the restart stopped, unless the user wouldn't want it to go on by itself. Turns the
//! live handoff carried over go on as they were.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use agent_client_protocol::v1::schema as acp;
use agent_thread::{AgentThread, Transcript};
use agentz_protocol::thread::{BackgroundTaskKind, ConnectionStatus, Entry};
use agentz_protocol::{ConnectionId, Event};
use anyhow::{Context as _, Result};
use projects::{Saver, ThreadCreator, ThreadId, TurnFailure, load_state};
use serde::{Deserialize, Serialize};
use util::ResultExt as _;

use super::{FollowUp, Server};
use crate::agent_settings::{read_json, write_json};

/// t3code's, word for word.
pub(crate) const CONTINUE_PROMPT: &str = "Continue where you left off. Your last turn was cut \
    short, so a command or other action it started may have finished or may still be running. \
    Before you repeat one that changes state, confirm it did not take effect and is not still \
    running; if you cannot tell, say so instead of repeating it.";
/// A turn that keeps crashing the server would otherwise be continued forever: after this many
/// continuations within [`CONTINUATION_WINDOW`], the thread waits for the user.
pub(crate) const MAX_CONTINUATIONS: usize = 3;
pub(crate) const CONTINUATION_WINDOW: Duration = Duration::from_secs(5 * 60);
/// The note names at most this many pieces of stopped work, to spare the agent's context.
const MAX_NOTE_ENTRIES: usize = 10;
const MAX_LABEL_CHARS: usize = 160;

fn setting_path(data_dir: &Path) -> PathBuf {
    data_dir.join("continue-after-restarts.json")
}

fn work_path(data_dir: &Path) -> PathBuf {
    data_dir.join("unfinished-work.json")
}

/// Settings › General › Continue threads after restarts, kept in `continue-after-restarts.json`.
pub(crate) fn load_setting(data_dir: &Path) -> Result<bool> {
    Ok(read_json::<bool>(&setting_path(data_dir))?.unwrap_or(true))
}

/// What the server before this one left unfinished.
pub(crate) fn load(data_dir: &Path) -> SavedWork {
    load_state(&work_path(data_dir)).state
}

/// A thread's work that a restart of the server would cut short, as the server last saw it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct UnfinishedWork {
    pub thread_id: ThreadId,
    /// A turn runs, rather than only work its agent left in the background.
    #[serde(default)]
    pub turn_running: bool,
    #[serde(default)]
    pub background: Vec<BackgroundWork>,
    /// The work earlier restarts stopped, which the continuation told the agent of: told
    /// again if the continuation is cut short too.
    #[serde(default)]
    pub lost: Vec<BackgroundWork>,
    /// Going no further without the user: a permission, a question or a login.
    #[serde(default)]
    pub waits_on_user: bool,
    /// The user, or the parent of the delegated task, asked the turn to stop.
    #[serde(default)]
    pub stop_requested: bool,
    /// The server's continuation is sent once the agent is ready, and its turn hasn't started.
    #[serde(default)]
    pub continuing: bool,
    /// When restarts continued this work, since the user last started a turn.
    #[serde(default)]
    pub continued_at: Vec<SystemTime>,
    /// The thread's last message is the server's continuation, which the agent hasn't
    /// answered: a restart now cut it short before the agent produced anything, and the next
    /// continuation goes as that message again rather than as another one.
    #[serde(default)]
    pub unanswered_continuation: bool,
    /// The turn's message still waits for the agent, which has none of it to continue: it's
    /// sent once the agent starts, as the thread keeps it.
    #[serde(default)]
    pub unsent: bool,
    /// A restart cut the turn short and nothing goes on with it, which the conversation says
    /// once the thread is opened.
    #[serde(default)]
    pub cut: bool,
    /// The turn only has the agent compact its context: going on with it would start work
    /// nobody asked for.
    #[serde(default)]
    pub compaction: Option<CutCompaction>,
}

/// A turn whose message is `/compact`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct CutCompaction {
    /// Sent again as it was.
    pub message: String,
    /// The context was compacted already, so nothing is.
    pub is_done: bool,
}

impl UnfinishedWork {
    pub(crate) fn new(thread_id: ThreadId) -> Self {
        Self {
            thread_id,
            turn_running: false,
            background: Vec::new(),
            lost: Vec::new(),
            waits_on_user: false,
            stop_requested: false,
            continuing: false,
            continued_at: Vec::new(),
            unanswered_continuation: false,
            unsent: false,
            cut: false,
            compaction: None,
        }
    }
}

impl UnfinishedWork {
    fn is_compacted(&self) -> bool {
        self.compaction
            .as_ref()
            .is_some_and(|compaction| compaction.is_done)
    }
}

/// Something the agent left running past its turn, or in it: a command, a subagent, a task.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct BackgroundWork {
    pub kind: BackgroundTaskKind,
    pub label: String,
    /// The agent waits for it (t3code's `isAwaitedWork`): a command it marked awaited or a
    /// timer, a subagent, other work. Its loss alone is worth waking the agent for.
    pub awaited: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct SavedWork {
    pub threads: Vec<UnfinishedWork>,
    /// Agents' messages waiting for threads' turns to end.
    pub follow_ups: Vec<(ThreadId, Vec<FollowUp>)>,
}

/// What a restart left to continue, sent once this server runs the machine: after a handoff,
/// once the server before has let go of its agents.
struct Pending {
    continuations: Vec<Continuation>,
    follow_ups: Vec<(ThreadId, Vec<FollowUp>)>,
}

struct Continuation {
    thread_id: ThreadId,
    text: String,
    work: UnfinishedWork,
    /// The thread shows the continuation already, unanswered ([`UnfinishedWork::unanswered_continuation`]).
    shown: bool,
}

pub(crate) struct Restarts {
    pub(super) enabled: bool,
    work: BTreeMap<ThreadId, UnfinishedWork>,
    pending: Option<Pending>,
    saver: Option<Saver<SavedWork>>,
    /// What was last saved, `None` until this server saves: the file holds the last one's.
    saved: Option<SavedWork>,
    /// This server owns the file: one taking over saves nothing until the one before let go.
    active: bool,
    /// Threads whose continuation, waiting to be sent, the thread shows already.
    shown_continuations: BTreeSet<ThreadId>,
    /// Threads whose turn a restart cut short for good, until their conversation says so
    /// ([`UnfinishedWork::cut`]), and whether the user had asked the turn to stop.
    cut_turns: BTreeMap<ThreadId, bool>,
    /// Threads to be continued whose last message may never have got to an agent
    /// ([`UnfinishedWork::unsent`]), until their conversation says.
    unsent: BTreeSet<ThreadId>,
    /// Threads whose agent had their last message as the server stopped, until their
    /// conversation is read: saved less often, it can say the message still waited.
    sent: BTreeSet<ThreadId>,
}

impl Restarts {
    pub(crate) fn new(data_dir: &Path, enabled: bool) -> Self {
        Self {
            enabled,
            work: BTreeMap::new(),
            pending: None,
            saver: Some(Saver::new(work_path(data_dir), "restarts-saver")),
            saved: None,
            active: false,
            shown_continuations: BTreeSet::new(),
            cut_turns: BTreeMap::new(),
            unsent: BTreeSet::new(),
            sent: BTreeSet::new(),
        }
    }

    /// Settles the conversation, as it was kept, with what the server before noted last. Whether
    /// that changed it.
    pub(super) fn settle_transcript(
        &mut self,
        thread_id: ThreadId,
        transcript: &mut Transcript,
    ) -> bool {
        let was_sent = self.sent.remove(&thread_id) && transcript.last_message.take().is_some();
        let cut_turn = self.cut_turns.remove(&thread_id);
        if let Some(stopped) = cut_turn {
            transcript.cut_last_turn(stopped);
        }
        was_sent || cut_turn.is_some()
    }

    /// The restart left the thread's work to continue, which it hasn't been yet.
    pub(super) fn will_continue(&self, thread_id: ThreadId) -> bool {
        self.pending.as_ref().is_some_and(|pending| {
            pending
                .continuations
                .iter()
                .any(|continuation| continuation.thread_id == thread_id)
        })
    }

    pub(super) fn flush(&self) {
        if let Some(saver) = &self.saver {
            saver.flush();
        }
    }

    /// The server took over now owns the file.
    #[cfg(unix)]
    pub(super) fn stop_saving(&mut self) {
        if let Some(saver) = self.saver.take() {
            saver.discard();
        }
    }

    fn save(&mut self, saved: SavedWork, now: bool) {
        if !self.active || self.saved.as_ref() == Some(&saved) {
            return;
        }
        if let Some(saver) = &self.saver {
            // Skip the debounce when a turn starts so a crash soon after still finds it on
            // disk, without blocking the event loop on fsync.
            if now {
                saver.save_now(saved.clone());
            } else {
                saver.save(saved.clone());
            }
        }
        self.saved = Some(saved);
    }
}

impl Server {
    /// Takes in what the server before left unfinished: the work of agents handed over goes on
    /// as it was, and the rest is continued once this server runs ([`Self::continue_after_restart`]).
    /// `handed_follow_ups` are those the server before handed over, in place of its file's.
    pub(super) fn plan_continuations(
        &mut self,
        saved: SavedWork,
        handed_follow_ups: Option<Vec<(ThreadId, Vec<FollowUp>)>>,
    ) {
        let now = SystemTime::now();
        let mut continuations = Vec::new();
        for work in saved.threads {
            let thread_id = work.thread_id;
            if self.threads.contains_key(&thread_id) {
                self.restarts.work.insert(thread_id, work);
                continue;
            }
            let continuation = self
                .restarts
                .enabled
                .then(|| self.continuation(&work, now))
                .flatten();
            let in_turn = work.turn_running || work.continuing || work.cut;
            // One whose message no agent got waits for Retry with it.
            if in_turn && !work.unsent {
                self.restarts.sent.insert(thread_id);
                if continuation.is_none() && !work.is_compacted() {
                    self.restarts
                        .cut_turns
                        .insert(thread_id, work.stop_requested);
                }
            }
            if let Some(text) = continuation {
                let mut lost = work.lost;
                for piece in work.background {
                    if !lost.contains(&piece) {
                        lost.push(piece);
                    }
                }
                let mut continued_at = recent_continuations(&work.continued_at, now);
                continued_at.push(now);
                continuations.push(Continuation {
                    thread_id,
                    text,
                    shown: work.unanswered_continuation || work.compaction.is_some(),
                    work: UnfinishedWork {
                        lost,
                        continuing: true,
                        unsent: work.unsent,
                        compaction: work.compaction,
                        continued_at,
                        ..UnfinishedWork::new(thread_id)
                    },
                });
            }
        }
        let mut follow_ups = Vec::new();
        for (thread_id, queue) in handed_follow_ups.unwrap_or(saved.follow_ups) {
            // A continuation that wasn't sent is made again, with the count of restarts. What
            // the user did about a call is from the server too, but nothing makes it again.
            let queue: Vec<FollowUp> = queue
                .into_iter()
                .filter(|follow_up| follow_up.from != ThreadCreator::Server || follow_up.mcp_notice)
                .collect();
            if self.threads.contains_key(&thread_id) {
                self.follow_ups.entry(thread_id).or_default().extend(queue);
                continue;
            }
            // Word of tasks' ends and questions is made again from the tasks.
            let queue: Vec<FollowUp> = queue
                .into_iter()
                .filter(|follow_up| follow_up.task.is_none() && follow_up.question.is_none())
                .collect();
            let takes_them = self.projects.thread(thread_id).is_some_and(|thread| {
                thread.archived_at.is_none()
                    && thread
                        .task
                        .as_ref()
                        .is_none_or(|task| task.outcome.is_none() && !task.is_agents_own())
            });
            if self.restarts.enabled && takes_them && !queue.is_empty() {
                follow_ups.push((thread_id, queue));
            }
        }
        self.restarts.pending = Some(Pending {
            continuations,
            follow_ups,
        });
    }

    /// The message that continues the work, unless it shouldn't go on by itself: the thread
    /// is archived or snoozed (and not left so by a message), the user (or the task's parent) stopped it, it waits on the
    /// user, or restarts keep cutting it short.
    fn continuation(&self, work: &UnfinishedWork, now: SystemTime) -> Option<String> {
        let thread_id = work.thread_id;
        let thread = self.projects.thread(thread_id)?;
        let skip = |reason: &str| {
            log::info!(
                "not continuing thread {} after the restart: {reason}",
                thread_id.0
            );
            None
        };
        if thread.archived_at.is_some() {
            return skip("it's archived");
        }
        if self.shut_by_move(thread_id).is_some() {
            return skip("it's moving to another machine, or went on there");
        }
        // One left snoozed over a message works on that message meanwhile.
        if self.projects.is_thread_snoozed(thread_id, now)
            && !self.projects.is_snooze_kept(thread_id, now)
        {
            return skip("it's snoozed");
        }
        if work.stop_requested {
            return skip("it was asked to stop");
        }
        if work.cut {
            return skip("an earlier restart cut its turn short");
        }
        if work.waits_on_user {
            return skip("it waits on the user");
        }
        if work.is_compacted() {
            return skip("its context was compacted already");
        }
        if thread.task.as_ref().is_some_and(|task| {
            task.outcome.is_some() || task.is_agents_own() || task.runs_on.is_some()
        }) {
            return skip("its task has ended");
        }
        let message = continuation_message(work)?;
        if recent_continuations(&work.continued_at, now).len() >= MAX_CONTINUATIONS {
            log::warn!(
                "not continuing thread {}: the server restarted {MAX_CONTINUATIONS} times in a \
                 row while it worked",
                thread_id.0
            );
            return None;
        }
        Some(message)
    }

    /// Sends what the restart left to continue, starting each thread's agent, which loads its
    /// session. From now on this server keeps the state files.
    pub(crate) fn continue_after_restart(&mut self) {
        self.finish_keeping_shells();
        self.take_over_workspace_setups();
        #[cfg(unix)]
        self.tell_of_unanswered_cards();
        self.restarts.active = true;
        // The thread's conversation says so only once it's opened.
        for (thread_id, stopped) in &self.restarts.cut_turns {
            if !stopped {
                self.projects
                    .set_thread_failure(*thread_id, Some(TurnFailure::AgentStopped));
            }
        }
        let Some(pending) = self.restarts.pending.take() else {
            return;
        };
        for Continuation {
            thread_id,
            text,
            work,
            shown,
        } in pending.continuations
        {
            log::info!("continuing thread {} after the restart", thread_id.0);
            if work.unsent {
                self.restarts.unsent.insert(thread_id);
            }
            self.restarts.work.insert(thread_id, work);
            if shown {
                self.restarts.shown_continuations.insert(thread_id);
            }
            self.follow_ups
                .entry(thread_id)
                .or_default()
                .push_front(FollowUp {
                    text,
                    from: ThreadCreator::Server,
                    task: None,
                    question: None,
                    mcp_notice: false,
                });
            self.update_thread(ConnectionId::Thread(thread_id), |_| {})
                .context("continuing after the restart")
                .log_err();
        }
        for (thread_id, queue) in pending.follow_ups {
            self.follow_ups.entry(thread_id).or_default().extend(queue);
            self.update_thread(ConnectionId::Thread(thread_id), |_| {})
                .context("sending agents' messages after the restart")
                .log_err();
        }
        self.note_unfinished_work();
    }

    /// The server's continuation waits for the thread's agent to be ready: the user's queued
    /// messages go after it.
    pub(super) fn has_pending_continuation(&self, thread_id: ThreadId) -> bool {
        self.follow_ups.get(&thread_id).is_some_and(|queue| {
            queue
                .iter()
                .any(|follow_up| follow_up.from == ThreadCreator::Server)
        })
    }

    /// The thread's conversation was read again. When it has the message no agent got before the
    /// restart, that goes in place of the continuation: there's nothing to go on with.
    pub(super) fn send_unsent_instead(&mut self, thread_id: ThreadId) {
        if !self.restarts.unsent.remove(&thread_id) {
            return;
        }
        let Some(thread) = self
            .threads
            .get_mut(&thread_id)
            .filter(|thread| thread.keeps_unsent_message())
        else {
            return;
        };
        thread.resend_kept_message();
        self.drop_continuation(thread_id);
    }

    /// The user or the task's parent stopped the thread's turn: a restart before it has
    /// stopped doesn't continue it, and a continuation not sent yet doesn't go. What the user
    /// did about a call still does, as nothing else tells the agent.
    pub(super) fn stop_requested(&mut self, thread_id: ThreadId) {
        if let Some(work) = self.restarts.work.get_mut(&thread_id) {
            work.stop_requested = true;
        }
        self.drop_continuation(thread_id);
    }

    /// Drops the continuation the thread hasn't been sent yet.
    fn drop_continuation(&mut self, thread_id: ThreadId) {
        if let Some(queue) = self.follow_ups.get_mut(&thread_id) {
            queue.retain(|follow_up| {
                follow_up.from != ThreadCreator::Server || follow_up.mcp_notice
            });
        }
        self.restarts.shown_continuations.remove(&thread_id);
    }

    /// Whether the continuation about to be sent to the thread is the message it shows last
    /// already, which goes to the agent again rather than showing twice.
    pub(super) fn take_shown_continuation(&mut self, thread_id: ThreadId) -> bool {
        self.restarts.shown_continuations.remove(&thread_id)
    }

    /// Notes each thread's unfinished work after every batch, saved at once when a turn
    /// starts.
    pub(super) fn note_unfinished_work(&mut self) {
        let mut work = BTreeMap::new();
        let mut started = false;
        for (thread_id, thread) in &self.threads {
            let thread_id = *thread_id;
            // The agent's own subagents end with it, and tasks elsewhere go on there.
            let Some(record) = self.projects.thread(thread_id) else {
                continue;
            };
            if record
                .task
                .as_ref()
                .is_some_and(|task| task.is_agents_own() || task.runs_on.is_some())
                || matches!(thread.status(), ConnectionStatus::Failed(_))
            {
                continue;
            }
            // While its workspace is made, or what its message mentions is read after that, no turn
            // runs: the message is kept to be sent then.
            let working = self.projects.is_thread_working(thread_id)
                && (thread.is_working() || !self.has_waiting_prompt(thread_id));
            let previous = self.restarts.work.get(&thread_id);
            let continuing = !working
                && previous.is_some_and(|work| work.continuing)
                && self.has_pending_continuation(thread_id);
            let background = if working || thread.has_background_work() {
                self.background_work(thread_id, thread)
            } else {
                Vec::new()
            };
            if !working && background.is_empty() && !continuing {
                continue;
            }
            let mut next = previous
                .cloned()
                .unwrap_or_else(|| UnfinishedWork::new(thread_id));
            if working && !next.turn_running {
                // The continuation's turn counts the restarts before it; the user's starts over.
                if !next.continuing {
                    next.continued_at.clear();
                    next.lost.clear();
                }
                next.stop_requested = false;
                started = true;
            }
            next.continuing = continuing;
            next.turn_running = working;
            // Noted a moment before the message goes, it's settled by the conversation as it's
            // read again ([`Self::send_unsent_instead`]).
            next.unsent = thread.has_unsent_message() || (continuing && next.unsent);
            next.unanswered_continuation = working && ends_with_continuation(thread);
            if working {
                next.compaction = running_compaction(thread);
            } else if !continuing {
                next.compaction = None;
            }
            next.background = background;
            next.waits_on_user = !thread.state.permission_requests.is_empty()
                || thread.is_held_by_input()
                || thread.state.authenticating.is_some()
                || *thread.status() == ConnectionStatus::AuthRequired;
            work.insert(thread_id, next);
        }
        let projects = &self.projects;
        self.restarts
            .cut_turns
            .retain(|thread_id, _| projects.thread(*thread_id).is_some());
        for (thread_id, stopped) in &self.restarts.cut_turns {
            work.entry(*thread_id).or_insert_with(|| UnfinishedWork {
                cut: true,
                stop_requested: *stopped,
                ..UnfinishedWork::new(*thread_id)
            });
        }
        self.restarts.work = work;
        let saved = SavedWork {
            threads: self.restarts.work.values().cloned().collect(),
            follow_ups: self
                .follow_ups
                .iter()
                .filter(|(_, queue)| !queue.is_empty())
                .map(|(thread_id, queue)| (*thread_id, queue.iter().cloned().collect()))
                .collect(),
        };
        self.restarts.save(saved, started);
    }

    /// What the thread's agent left running, as ACP v2 lists it, and its own subagents in
    /// sessions of their own.
    fn background_work(&self, thread_id: ThreadId, thread: &AgentThread) -> Vec<BackgroundWork> {
        let tasks = &thread.state.background_tasks;
        let mut work: Vec<BackgroundWork> = tasks
            .iter()
            .map(|task| BackgroundWork {
                kind: task.kind,
                label: compact_label(&task.name),
                awaited: task.holds_turn(),
            })
            .collect();
        for subthread in self.projects.subthreads(thread_id) {
            let Some(session) = subthread.task.as_ref().and_then(|task| {
                task.outcome
                    .is_none()
                    .then_some(task.agent_session.as_deref())
                    .flatten()
            }) else {
                continue;
            };
            if tasks.iter().any(|task| task.id.as_ref() == session) {
                continue;
            }
            work.push(BackgroundWork {
                kind: BackgroundTaskKind::Subagent,
                label: compact_label(&subthread.title),
                awaited: true,
            });
        }
        work
    }

    /// `Request::SetContinueAfterRestarts`.
    pub(super) fn set_continue_after_restarts(&mut self, enabled: bool) -> Result<()> {
        if enabled == self.restarts.enabled {
            return Ok(());
        }
        write_json(&setting_path(&self.data_dir), &enabled)?;
        self.restarts.enabled = enabled;
        self.broadcast(Event::ContinueAfterRestarts(enabled));
        Ok(())
    }
}

/// Whether the thread's last message is one the server sent, a continuation, with nothing
/// from the agent after it.
fn ends_with_continuation(thread: &AgentThread) -> bool {
    let entries = thread.entries();
    entries.len().checked_sub(1).is_some_and(|last| {
        matches!(entries[last], Entry::UserMessage(_))
            && thread.prompt_sender(last) == Some(ThreadCreator::Server)
    })
}

/// The running turn's compaction, when its message is `/compact`, with or without words on what
/// to keep. What the agent does on its own after one is work to go on with.
fn running_compaction(thread: &AgentThread) -> Option<CutCompaction> {
    if thread.works_on_its_own() {
        return None;
    }
    let entries = thread.entries();
    let index = entries
        .iter()
        .rposition(|entry| matches!(entry, Entry::UserMessage(_)))?;
    let Entry::UserMessage(message) = &entries[index] else {
        return None;
    };
    let rest = message.trim_start().strip_prefix("/compact")?;
    if !(rest.is_empty() || rest.starts_with(char::is_whitespace)) {
        return None;
    }
    Some(CutCompaction {
        message: message.clone(),
        is_done: entries[index..].iter().any(|entry| {
            matches!(entry, Entry::Compaction(compaction)
                if compaction.status != acp::CompactionStatus::InProgress)
        }),
    })
}

/// t3code's message, after the note of the background work the restart stopped. Work that
/// only ran in the background after the turn (most often a dev server) is told once the agent
/// waited for some of it.
fn continuation_message(work: &UnfinishedWork) -> Option<String> {
    let mut lost: Vec<&BackgroundWork> = Vec::new();
    for piece in work.lost.iter().chain(&work.background) {
        if !lost.contains(&piece) {
            lost.push(piece);
        }
    }
    let turn = work.turn_running || work.continuing;
    // With a note before it, it would be no command any more.
    if turn && let Some(compaction) = &work.compaction {
        return Some(compaction.message.clone());
    }
    if !turn && !lost.iter().any(|piece| piece.awaited) {
        return None;
    }
    Some(match (lost.is_empty(), turn) {
        (true, _) => CONTINUE_PROMPT.to_string(),
        (false, true) => format!("{}\n\n{CONTINUE_PROMPT}", background_note(&lost)),
        (false, false) => background_note(&lost),
    })
}

/// t3code's `restartCancelledBackgroundWorkNote`.
fn background_note(work: &[&BackgroundWork]) -> String {
    let mut lines = vec![
        "Note: the agentZ server restarted, and this background work was cancelled before it \
         finished. It will not report back on its own, so resume or restart what you still \
         need and wait for its result:"
            .to_string(),
    ];
    lines.extend(work.iter().take(MAX_NOTE_ENTRIES).map(|piece| {
        let kind = match piece.kind {
            BackgroundTaskKind::Shell => "shell",
            BackgroundTaskKind::Subagent => "subagent",
            BackgroundTaskKind::Task => "task",
        };
        format!("- {kind}: {}", piece.label)
    }));
    if work.len() > MAX_NOTE_ENTRIES {
        lines.push(format!("- and {} more", work.len() - MAX_NOTE_ENTRIES));
    }
    lines.join("\n")
}

/// The continuations within [`CONTINUATION_WINDOW`] of `now`.
fn recent_continuations(continued_at: &[SystemTime], now: SystemTime) -> Vec<SystemTime> {
    continued_at
        .iter()
        .copied()
        .filter(|at| {
            now.duration_since(*at)
                .map_or(true, |age| age < CONTINUATION_WINDOW)
        })
        .collect()
}

/// One line of at most [`MAX_LABEL_CHARS`].
fn compact_label(text: &str) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let text = if text.is_empty() {
        "background work".to_string()
    } else {
        text
    };
    if text.chars().count() <= MAX_LABEL_CHARS {
        return text;
    }
    let shortened: String = text.chars().take(MAX_LABEL_CHARS - 1).collect();
    format!("{}…", shortened.trim_end())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shell(label: &str, awaited: bool) -> BackgroundWork {
        BackgroundWork {
            kind: BackgroundTaskKind::Shell,
            label: label.into(),
            awaited,
        }
    }

    #[test]
    fn continues_a_turn_and_names_what_stopped() {
        let running = UnfinishedWork {
            turn_running: true,
            ..UnfinishedWork::new(ThreadId(1))
        };
        assert_eq!(
            continuation_message(&running).as_deref(),
            Some(CONTINUE_PROMPT)
        );
        let with_server = UnfinishedWork {
            background: vec![shell("npm run dev", false)],
            ..running
        };
        let message = continuation_message(&with_server).expect("continues");
        assert!(message.starts_with("Note: the agentZ server restarted"));
        assert!(message.contains("\n- shell: npm run dev\n\n"));
        assert!(message.ends_with(CONTINUE_PROMPT));
    }

    /// After its turn, only work the agent waits for wakes it, with the note alone.
    #[test]
    fn wakes_a_settled_thread_only_for_awaited_work() {
        let dev_server = UnfinishedWork {
            background: vec![shell("npm run dev", false)],
            ..UnfinishedWork::new(ThreadId(1))
        };
        assert_eq!(continuation_message(&dev_server), None);
        let timer = UnfinishedWork {
            background: vec![shell("sleep 30", true), shell("npm run dev", false)],
            ..UnfinishedWork::new(ThreadId(1))
        };
        let message = continuation_message(&timer).expect("wakes it");
        assert!(message.ends_with("- shell: sleep 30\n- shell: npm run dev"));
        assert!(!message.contains(CONTINUE_PROMPT));
    }

    #[test]
    fn names_at_most_ten() {
        let work: Vec<BackgroundWork> = (0..12).map(|n| shell(&format!("job {n}"), true)).collect();
        let note = background_note(&work.iter().collect::<Vec<_>>());
        assert!(note.contains("- shell: job 9\n- and 2 more"));
        assert!(!note.contains("job 10"));
    }

    #[test]
    fn counts_continuations_in_the_window() {
        let now = SystemTime::now();
        let old = now - CONTINUATION_WINDOW - Duration::from_secs(1);
        let recent = now - Duration::from_secs(60);
        assert_eq!(recent_continuations(&[old, recent], now), vec![recent]);
    }

    #[test]
    fn labels_fit_on_a_line() {
        assert_eq!(compact_label("  cargo\n test  "), "cargo test");
        let long = compact_label(&"a".repeat(400));
        assert_eq!(long.chars().count(), MAX_LABEL_CHARS);
        assert!(long.ends_with('…'));
    }
}
