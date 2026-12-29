//! Threads' conversations ([`agent_thread::Transcript`]), kept in
//! `transcripts/<thread id>.json` so a thread opens with all of its conversation, whatever its
//! agent replays.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use agent_thread::{Entry, Transcript, TranscriptRef};
use anyhow::{Context as _, Result};
use projects::{ThreadId, Unreadable};
use serde_json::Value;
use util::ResultExt as _;

/// How long a conversation that couldn't be written, as on a full disk, waits for the next try.
const RETRY_AFTER: Duration = if cfg!(test) {
    Duration::from_millis(100)
} else {
    Duration::from_secs(10)
};

pub(crate) fn path(data_dir: &Path, thread_id: ThreadId) -> PathBuf {
    data_dir
        .join("transcripts")
        .join(format!("{}.json", thread_id.0))
}

#[cfg(test)]
pub(crate) fn save(
    data_dir: &Path,
    thread_id: ThreadId,
    transcript: TranscriptRef<'_>,
) -> Result<()> {
    write(data_dir, thread_id, &transcript)
}

/// Writes a transcript now, a [`Transcript`] or one borrowed from its thread: for a thread the
/// saver doesn't have yet.
pub(crate) fn write(
    data_dir: &Path,
    thread_id: ThreadId,
    transcript: &impl serde::Serialize,
) -> Result<()> {
    let path = path(data_dir, thread_id);
    if let Some(directory) = path.parent() {
        std::fs::create_dir_all(directory)
            .with_context(|| format!("creating {}", directory.display()))?;
    }
    // Written beside it first, so a crash doesn't leave half a conversation.
    projects::write_durably(&path, &path.with_extension("json.tmp"), |file| {
        // Encoded into the file as it goes rather than whole in memory first, for the same
        // reason as `TranscriptRef`.
        let mut writer = std::io::BufWriter::new(file);
        serde_json::to_writer(&mut writer, transcript)?;
        writer.flush()
    })
}

fn save_bytes(data_dir: &Path, thread_id: ThreadId, json: &[u8]) -> Result<()> {
    let path = path(data_dir, thread_id);
    if let Some(directory) = path.parent() {
        std::fs::create_dir_all(directory)
            .with_context(|| format!("creating {}", directory.display()))?;
    }
    projects::write_durably(&path, &path.with_extension("json.tmp"), |file| {
        file.write_all(json)
    })
}

/// Writes and removes threads' transcripts on one background thread, keeping each thread's
/// operations in order and coalescing back-to-back saves without blocking the server's loop. A
/// conversation that couldn't be written is kept, and tried again every [`RETRY_AFTER`].
pub(crate) struct TranscriptSaver {
    sender: Option<mpsc::Sender<TranscriptMessage>>,
    pending: Arc<Mutex<HashMap<ThreadId, u64>>>,
    next_generation: AtomicU64,
    thread: Option<std::thread::JoinHandle<()>>,
}

/// Lets a blocking reader wait for any in-flight save of one thread before reading its file.
#[derive(Clone)]
pub(crate) struct TranscriptSaverHandle {
    sender: mpsc::Sender<TranscriptMessage>,
    pending: Arc<Mutex<HashMap<ThreadId, u64>>>,
}

enum TranscriptMessage {
    Save {
        thread_id: ThreadId,
        generation: u64,
        json: Vec<u8>,
    },
    Remove {
        thread_id: ThreadId,
        generation: u64,
    },
    /// Write the thread's now, and answer with its JSON when it couldn't be.
    FlushThread {
        thread_id: ThreadId,
        done: mpsc::Sender<Option<Vec<u8>>>,
    },
    /// The thread's file couldn't be read, nor set aside: it's set aside before its next write.
    SetAside(ThreadId),
    /// Write every thread's now, and answer whether they're all on disk.
    Flush(mpsc::Sender<bool>),
    #[cfg(unix)]
    Discard,
}

impl TranscriptSaver {
    pub(crate) fn new(data_dir: PathBuf) -> Self {
        let (sender, receiver) = mpsc::channel::<TranscriptMessage>();
        let pending: Arc<Mutex<HashMap<ThreadId, u64>>> = Arc::new(Mutex::new(HashMap::new()));
        let worker_pending = pending.clone();
        let thread = std::thread::Builder::new()
            .name("transcripts-saver".into())
            .spawn(move || run_saver(data_dir, receiver, worker_pending))
            .log_err();
        Self {
            sender: thread.is_some().then_some(sender),
            pending,
            next_generation: AtomicU64::new(1),
            thread,
        }
    }

    pub(crate) fn handle(&self) -> Option<TranscriptSaverHandle> {
        Some(TranscriptSaverHandle {
            sender: self.sender.clone()?,
            pending: self.pending.clone(),
        })
    }

    /// Whether a save or removal of the thread's transcript hasn't landed yet, so its file, or
    /// that it has none, says nothing.
    pub(crate) fn is_pending(&self, thread_id: ThreadId) -> bool {
        self.pending
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .contains_key(&thread_id)
    }

    /// Serializes `transcript` and queues its durable write on the background thread. Returns
    /// how long it is.
    pub(crate) fn save(&self, thread_id: ThreadId, transcript: TranscriptRef<'_>) -> Result<usize> {
        let json = serde_json::to_vec(&transcript).context("encoding a transcript")?;
        let length = json.len();
        let Some(sender) = &self.sender else {
            return Ok(length);
        };
        let generation = self.next_generation.fetch_add(1, Ordering::Relaxed);
        // Mark and send under the same lock a reader checks and sends under, so its flush
        // can't pass the write that made the thread pending.
        let sent = {
            let mut pending = self
                .pending
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            pending.insert(thread_id, generation);
            sender
                .send(TranscriptMessage::Save {
                    thread_id,
                    generation,
                    json,
                })
                .log_err()
                .is_some()
        };
        if !sent {
            clear_pending(&self.pending, thread_id, generation);
        }
        Ok(length)
    }

    /// Drops any unsent save for `thread_id` and removes its file on the background thread.
    pub(crate) fn remove(&self, thread_id: ThreadId) {
        let Some(sender) = &self.sender else {
            return;
        };
        let generation = self.next_generation.fetch_add(1, Ordering::Relaxed);
        let sent = {
            let mut pending = self
                .pending
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            pending.insert(thread_id, generation);
            sender
                .send(TranscriptMessage::Remove {
                    thread_id,
                    generation,
                })
                .log_err()
                .is_some()
        };
        if !sent {
            clear_pending(&self.pending, thread_id, generation);
        }
    }

    /// Waits until every queued save and removal has landed on disk, or failed to once more:
    /// whether every save has.
    pub(crate) fn flush(&self) -> bool {
        let Some(sender) = &self.sender else {
            return false;
        };
        let (done, written) = mpsc::channel();
        sender
            .send(TranscriptMessage::Flush(done))
            .log_err()
            .is_some()
            && written.recv().log_err().unwrap_or_default()
    }

    /// Stops writing, dropping what's pending: a newer server owns the files now.
    #[cfg(unix)]
    pub(crate) fn stop_saving(&mut self) {
        if let Some(sender) = self.sender.take() {
            sender.send(TranscriptMessage::Discard).log_err();
        }
        self.pending
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clear();
    }
}

impl TranscriptSaverHandle {
    /// Waits only if `thread_id` has a queued write or removal not yet on disk. The JSON that
    /// still couldn't be written is answered: the file is older than it.
    pub(crate) fn flush_thread(&self, thread_id: ThreadId) -> Option<Vec<u8>> {
        let (done, written) = mpsc::channel();
        // Check and send under the lock saves are marked and sent under: a flush of a pending
        // thread is behind its write in the saver's channel.
        {
            let pending = self
                .pending
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if !pending.contains_key(&thread_id) {
                return None;
            }
            self.sender
                .send(TranscriptMessage::FlushThread { thread_id, done })
                .log_err()?;
        }
        written.recv().log_err()?
    }

    fn set_aside(&self, thread_id: ThreadId) {
        self.sender
            .send(TranscriptMessage::SetAside(thread_id))
            .log_err();
    }
}

impl Drop for TranscriptSaver {
    fn drop(&mut self) {
        self.sender.take();
        if let Some(thread) = self.thread.take()
            && thread.join().is_err()
        {
            log::error!("the transcripts saver thread panicked");
        }
    }
}

fn clear_pending(pending: &Mutex<HashMap<ThreadId, u64>>, thread_id: ThreadId, generation: u64) {
    let mut map = pending
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if map.get(&thread_id) == Some(&generation) {
        map.remove(&thread_id);
    }
}

/// A conversation to write.
struct Queued {
    generation: u64,
    json: Vec<u8>,
    /// When to try again, after the last write failed.
    retry_at: Option<Instant>,
}

/// The saver's state, on its thread.
struct Writer {
    data_dir: PathBuf,
    pending: Arc<Mutex<HashMap<ThreadId, u64>>>,
    queued: BTreeMap<ThreadId, Queued>,
    /// The threads whose files are set aside before they're written over
    /// ([`TranscriptMessage::SetAside`]).
    unreadable: HashSet<ThreadId>,
}

impl Writer {
    /// Whether the saver goes on after `message`.
    fn handle(&mut self, message: TranscriptMessage) -> bool {
        match message {
            TranscriptMessage::Save {
                thread_id,
                generation,
                json,
            } => {
                // One that can't be written gives way to the newer one, and its wait stays.
                let retry_at = self
                    .queued
                    .remove(&thread_id)
                    .and_then(|queued| queued.retry_at);
                self.queued.insert(
                    thread_id,
                    Queued {
                        generation,
                        json,
                        retry_at,
                    },
                );
            }
            TranscriptMessage::Remove {
                thread_id,
                generation,
            } => {
                self.queued.remove(&thread_id);
                self.unreadable.remove(&thread_id);
                remove(&self.data_dir, thread_id).log_err();
                clear_pending(&self.pending, thread_id, generation);
            }
            TranscriptMessage::FlushThread { thread_id, done } => {
                self.write(thread_id);
                let unwritten = self.queued.get(&thread_id);
                done.send(unwritten.map(|queued| queued.json.clone())).ok();
            }
            TranscriptMessage::SetAside(thread_id) => {
                self.unreadable.insert(thread_id);
            }
            TranscriptMessage::Flush(done) => {
                self.write_all();
                done.send(self.queued.is_empty()).ok();
            }
            #[cfg(unix)]
            TranscriptMessage::Discard => return false,
        }
        true
    }

    /// Tries to write the thread's conversation, whatever the wait, and keeps it if it can't.
    fn write(&mut self, thread_id: ThreadId) {
        let Some(queued) = self.queued.get_mut(&thread_id) else {
            return;
        };
        // Unless someone took the file away meanwhile: there's nothing left to keep then.
        let written =
            if self.unreadable.contains(&thread_id) && path(&self.data_dir, thread_id).exists() {
                set_aside(&self.data_dir, thread_id).map(drop)
            } else {
                Ok(())
            }
            .and_then(|()| {
                self.unreadable.remove(&thread_id);
                save_bytes(&self.data_dir, thread_id, &queued.json)
            });
        match written {
            Ok(()) => {
                clear_pending(&self.pending, thread_id, queued.generation);
                self.queued.remove(&thread_id);
            }
            Err(error) => {
                // Said once for as long as it fails, not at every try.
                if queued.retry_at.is_none() {
                    log::error!("saving a conversation, which is tried again: {error:#}");
                }
                queued.retry_at = Some(Instant::now() + RETRY_AFTER);
            }
        }
    }

    fn write_all(&mut self) {
        let threads: Vec<ThreadId> = self.queued.keys().copied().collect();
        for thread_id in threads {
            self.write(thread_id);
        }
    }

    /// The thread to write next, and when: at once, unless its last write failed.
    fn next_due(&self) -> Option<(ThreadId, Option<Instant>)> {
        self.queued
            .iter()
            .map(|(thread_id, queued)| (*thread_id, queued.retry_at))
            .min_by_key(|(_, retry_at)| *retry_at)
    }
}

fn run_saver(
    data_dir: PathBuf,
    receiver: mpsc::Receiver<TranscriptMessage>,
    pending: Arc<Mutex<HashMap<ThreadId, u64>>>,
) {
    let mut writer = Writer {
        data_dir,
        pending,
        queued: BTreeMap::new(),
        unreadable: HashSet::new(),
    };
    loop {
        // Coalesces any newer saves or removals already in the channel before writing.
        let message = match writer.next_due() {
            None => receiver
                .recv()
                .map_err(|_| mpsc::RecvTimeoutError::Disconnected),
            Some((_, retry_at)) => {
                receiver.recv_timeout(retry_at.map_or(Duration::ZERO, |retry_at| {
                    retry_at.saturating_duration_since(Instant::now())
                }))
            }
        };
        match message {
            Ok(message) => {
                if !writer.handle(message) {
                    return;
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if let Some((thread_id, _)) = writer.next_due() {
                    writer.write(thread_id);
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                writer.write_all();
                return;
            }
        }
    }
}

/// What the server kept of a thread's conversation, as the thread opens.
pub(crate) struct Kept {
    /// `None` when there's none, or nothing of it could be read.
    pub(crate) transcript: Option<Transcript>,
    /// The file couldn't be read whole.
    pub(crate) unreadable: Option<UnreadableTranscript>,
}

pub(crate) struct UnreadableTranscript {
    /// Where it's kept as it was, or still is when it couldn't be set aside.
    pub(crate) file: PathBuf,
    pub(crate) rest_was_read: bool,
}

/// Reads the thread's conversation as it opens, once what's still queued is written. The
/// thread's next save replaces the file, so one that can't be read is set aside first.
pub(crate) fn open(
    data_dir: &Path,
    saver: Option<&TranscriptSaverHandle>,
    thread_id: ThreadId,
) -> Kept {
    if let Some(json) = saver.and_then(|saver| saver.flush_thread(thread_id)) {
        return Kept {
            transcript: serde_json::from_slice(&json).log_err(),
            unreadable: None,
        };
    }
    let path = path(data_dir, thread_id);
    let (transcript, unreadable) = match projects::read_file(&path) {
        Ok(None) => (None, None),
        Ok(Some(json)) => parse(&json),
        Err(error) => (None, Some(Unreadable::Whole(error.to_string()))),
    };
    let unreadable = unreadable.map(|unreadable| {
        log::error!("{} can't be read: {unreadable}", path.display());
        let file = match set_aside(data_dir, thread_id) {
            Ok(kept_as) => kept_as,
            Err(error) => {
                log::error!("{error:#}");
                if let Some(saver) = saver {
                    saver.set_aside(thread_id);
                }
                path
            }
        };
        UnreadableTranscript {
            file,
            rest_was_read: transcript.is_some(),
        }
    });
    Kept {
        transcript,
        unreadable,
    }
}

/// Stands in the conversation for a part of it that couldn't be read.
const UNREADABLE_ENTRY: &str = "*This part of the conversation couldn't be read.*";

/// The transcript in `json`, or what of it can be read. An entry that can't be keeps its
/// place, since turns, times and the rest are kept by where they are in the conversation.
fn parse(json: &[u8]) -> (Option<Transcript>, Option<Unreadable>) {
    if let Ok(transcript) = serde_json::from_slice(json) {
        return (Some(transcript), None);
    }
    let mut value: Value = match serde_json::from_slice(json) {
        Ok(value) => value,
        Err(error) => return (None, Some(Unreadable::Whole(error.to_string()))),
    };
    // Each by itself: a field that changed would have every tool call of a long conversation
    // read it all once more.
    let mut left_out = 0;
    let entries = match value.get_mut("entries").map(Value::take) {
        Some(Value::Array(entries)) => entries
            .into_iter()
            .map(|entry| {
                let (entry, parts) = projects::salvage(entry).unwrap_or_else(|| {
                    let stand_in = Entry::AgentMessage(UNREADABLE_ENTRY.to_string());
                    (stand_in, vec!["entry".to_string()])
                });
                left_out += usize::from(!parts.is_empty());
                entry
            })
            .collect(),
        _ => Vec::new(),
    };
    if let Some(value) = value.get_mut("entries") {
        *value = Value::Array(Vec::new());
    }
    let (mut transcript, mut parts) = projects::salvage::<Transcript>(value).unwrap_or_default();
    transcript.entries = entries;
    if left_out > 0 {
        parts.push(format!("{left_out} entries"));
    }
    let transcript = Some(transcript)
        .filter(|transcript| !transcript.entries.is_empty() || !transcript.edits.is_empty());
    (transcript, Some(Unreadable::Parts(parts)))
}

fn set_aside(data_dir: &Path, thread_id: ThreadId) -> Result<PathBuf> {
    projects::set_aside(&path(data_dir, thread_id))
}

/// The thread's conversation as last saved, whether or not it's on disk yet.
pub(crate) fn load_saved(
    data_dir: &Path,
    saver: Option<&TranscriptSaverHandle>,
    thread_id: ThreadId,
) -> Result<Option<Transcript>> {
    match saver.and_then(|saver| saver.flush_thread(thread_id)) {
        Some(json) => serde_json::from_slice(&json)
            .map(Some)
            .context("reading a conversation that isn't on disk yet"),
        None => load(data_dir, thread_id),
    }
}

pub(crate) fn load(data_dir: &Path, thread_id: ThreadId) -> Result<Option<Transcript>> {
    let path = path(data_dir, thread_id);
    match std::fs::read(&path) {
        Ok(json) => serde_json::from_slice(&json)
            .map(Some)
            .with_context(|| format!("reading {}", path.display())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error).with_context(|| format!("reading {}", path.display())),
    }
}

/// Removes the thread's transcript, and the one that was set aside if any.
pub(crate) fn remove(data_dir: &Path, thread_id: ThreadId) -> Result<()> {
    let path = path(data_dir, thread_id);
    for path in [&path, &projects::unreadable_path(&path)] {
        match std::fs::remove_file(path) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                return Err(error).with_context(|| format!("removing {}", path.display()));
            }
            _ => {}
        }
    }
    Ok(())
}

/// The threads that have a transcript kept, or one that was set aside.
pub(crate) fn list(data_dir: &Path) -> BTreeSet<ThreadId> {
    let Ok(entries) = std::fs::read_dir(data_dir.join("transcripts")) else {
        return BTreeSet::new();
    };
    entries
        .filter_map(|entry| {
            let name = entry.ok()?.file_name();
            let name = name.to_str()?;
            let name = name.strip_suffix(".unreadable").unwrap_or(name);
            Some(ThreadId(name.strip_suffix(".json")?.parse().ok()?))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transcripts_are_kept_until_removed() {
        let data_dir = tempfile::tempdir().expect("temp dir");
        let thread_id = ThreadId(4);
        assert!(
            load(data_dir.path(), thread_id)
                .expect("readable")
                .is_none()
        );
        let transcript = Transcript {
            entries: vec![agent_thread::Entry::UserMessage("hello".into())],
            finished_turns: vec![agent_thread::TurnTime {
                entries_start: 1,
                entries_end: 1,
                duration: std::time::Duration::from_secs(2),
                agent: None,
                model: Some("Sonnet".into()),
                effort: None,
                model_changes: Vec::new(),
                outcome: agent_thread::TurnOutcome::Stopped,
                ended_at: None,
                failure: None,
            }],
            sent_times: vec![(0, std::time::SystemTime::UNIX_EPOCH)],
            edits: vec![agentz_protocol::thread::ReplacedPart {
                mark: agentz_protocol::thread::EditMark {
                    entry: 0,
                    messages: 1,
                    made_at: std::time::SystemTime::UNIX_EPOCH,
                    by_agent: false,
                },
                entries: vec![agent_thread::Entry::UserMessage("helo".into())],
            }],
            ..Transcript::default()
        };
        let saved = TranscriptRef {
            entries: &transcript.entries,
            plan: &transcript.plan,
            plans: &transcript.plans,
            finished_turns: &transcript.finished_turns,
            prompts_from_agents: &transcript.prompts_from_agents,
            task_notices: &transcript.task_notices,
            announced_tasks: &transcript.announced_tasks,
            sent_times: &transcript.sent_times,
            handoffs: &transcript.handoffs,
            agent_updates: &transcript.agent_updates,
            mcp_sign_in_cards: &transcript.mcp_sign_in_cards,
            choices: transcript.choices.as_ref(),
            usage: transcript.usage,
            edits: &transcript.edits,
            instructions: transcript.instructions.as_ref(),
            secret_requests: &transcript.secret_requests,
        };
        save(data_dir.path(), thread_id, saved).expect("saved");
        assert_eq!(
            load(data_dir.path(), thread_id).expect("readable"),
            Some(transcript)
        );
        assert_eq!(list(data_dir.path()), BTreeSet::from([thread_id]));
        remove(data_dir.path(), thread_id).expect("removed");
        assert!(list(data_dir.path()).is_empty());
    }

    fn transcript_ref(transcript: &Transcript) -> TranscriptRef<'_> {
        TranscriptRef {
            entries: &transcript.entries,
            plan: &transcript.plan,
            plans: &transcript.plans,
            finished_turns: &transcript.finished_turns,
            prompts_from_agents: &transcript.prompts_from_agents,
            task_notices: &transcript.task_notices,
            announced_tasks: &transcript.announced_tasks,
            sent_times: &transcript.sent_times,
            handoffs: &transcript.handoffs,
            agent_updates: &transcript.agent_updates,
            mcp_sign_in_cards: &transcript.mcp_sign_in_cards,
            choices: transcript.choices.as_ref(),
            usage: transcript.usage,
            edits: &transcript.edits,
            instructions: transcript.instructions.as_ref(),
            secret_requests: &transcript.secret_requests,
        }
    }

    fn conversation(text: &str) -> Transcript {
        Transcript {
            entries: vec![agent_thread::Entry::UserMessage(text.into())],
            ..Transcript::default()
        }
    }

    #[test]
    fn the_saver_writes_and_removes_in_order() {
        let data_dir = tempfile::tempdir().expect("temp dir");
        let thread_id = ThreadId(6);
        let saver = TranscriptSaver::new(data_dir.path().to_path_buf());
        let first = conversation("first");
        let second = conversation("second");
        saver
            .save(thread_id, transcript_ref(&first))
            .expect("queued");
        saver
            .save(thread_id, transcript_ref(&second))
            .expect("queued");
        saver.handle().expect("a writer").flush_thread(thread_id);
        assert_eq!(
            load(data_dir.path(), thread_id).expect("readable"),
            Some(second)
        );

        // A removal drops a save queued before it; one after it is written.
        let third = conversation("third");
        saver
            .save(thread_id, transcript_ref(&third))
            .expect("queued");
        saver.remove(thread_id);
        saver
            .save(thread_id, transcript_ref(&first))
            .expect("queued");
        saver.flush();
        assert_eq!(
            load(data_dir.path(), thread_id).expect("readable"),
            Some(first)
        );
        saver.remove(thread_id);
        saver.flush();
        assert!(
            load(data_dir.path(), thread_id)
                .expect("readable")
                .is_none()
        );
    }

    /// A conversation that couldn't be written, as on a full disk, is written once it can be:
    /// it isn't lost when nothing more is said, and until then the thread opens with it rather
    /// than the older one on disk.
    #[test]
    fn a_conversation_that_could_not_be_written_is_tried_again() {
        let data_dir = tempfile::tempdir().expect("temp dir");
        let folder = data_dir.path().join("transcripts");
        let older = data_dir.path().join("older");
        let thread_id = ThreadId(6);
        let on_disk = || load(data_dir.path(), thread_id).expect("readable");
        let saver = TranscriptSaver::new(data_dir.path().to_path_buf());
        let handle = saver.handle().expect("a writer");
        let save = |text: &str| {
            let conversation = conversation(text);
            saver
                .save(thread_id, transcript_ref(&conversation))
                .expect("queued");
            conversation
        };
        let first = save("first");
        assert_eq!(handle.flush_thread(thread_id), None);
        assert_eq!(on_disk(), Some(first));

        // Nothing can be written: a file is where the folder was.
        std::fs::rename(&folder, &older).expect("renames");
        std::fs::write(&folder, "").expect("writes");
        save("second");
        assert!(!saver.flush(), "it says so");
        let newest = save("third");
        let kept = open(data_dir.path(), Some(&handle), thread_id);
        assert_eq!(kept.transcript.as_ref(), Some(&newest));
        assert!(kept.unreadable.is_none());

        std::fs::remove_file(&folder).expect("removes");
        std::fs::rename(&older, &folder).expect("renames");
        let deadline = Instant::now() + Duration::from_secs(10);
        while on_disk().as_ref() != Some(&newest) {
            assert!(Instant::now() < deadline, "tried again by itself");
            std::thread::sleep(RETRY_AFTER);
        }
        assert!(saver.flush());

        // A deleted thread's conversation doesn't come back.
        std::fs::rename(&folder, &older).expect("renames");
        std::fs::write(&folder, "").expect("writes");
        save("fourth");
        saver.flush();
        saver.remove(thread_id);
        std::fs::remove_file(&folder).expect("removes");
        // The saver ends once nothing can send to it.
        drop(handle);
        drop(saver);
        assert_eq!(on_disk(), None);
    }

    /// A transcript that can't be read whole opens with what can be, an entry that can't
    /// keeping its place, and the file is set aside before the thread saves over it.
    #[test]
    fn an_unreadable_transcript_is_set_aside() {
        let data_dir = tempfile::tempdir().expect("temp dir");
        let thread_id = ThreadId(5);
        let file = path(data_dir.path(), thread_id);
        let kept_as = projects::unreadable_path(&file);
        std::fs::create_dir_all(file.parent().expect("a folder")).expect("creates");
        let open = || open(data_dir.path(), None, thread_id);

        let kept = open();
        assert!(kept.transcript.is_none() && kept.unreadable.is_none());

        let bytes = br#"{
            "entries": [{"UserMessage": "hello"}, {"Hologram": 1}, {"AgentMessage": "hi"}],
            "sent_times": [[0, "yesterday"]],
            "task_notices": [2]
        }"#;
        std::fs::write(&file, bytes).expect("writes");
        let kept = open();
        let transcript = kept.transcript.expect("the rest");
        assert_eq!(
            transcript.entries,
            [
                agent_thread::Entry::UserMessage("hello".into()),
                agent_thread::Entry::AgentMessage(UNREADABLE_ENTRY.into()),
                agent_thread::Entry::AgentMessage("hi".into()),
            ]
        );
        assert_eq!(transcript.task_notices, [2]);
        assert!(transcript.sent_times.is_empty());
        let unreadable = kept.unreadable.expect("told");
        assert!(unreadable.rest_was_read);
        assert_eq!(unreadable.file, kept_as);
        assert_eq!(std::fs::read(&kept_as).expect("kept"), bytes);
        assert!(!file.exists());

        // Cut off, as by a disk that failed.
        std::fs::write(&file, &bytes[..40]).expect("writes");
        let kept = open();
        assert!(kept.transcript.is_none());
        assert!(!kept.unreadable.expect("told").rest_was_read);
        assert_eq!(std::fs::read(&kept_as).expect("kept"), &bytes[..40]);

        // Deleting the thread takes it along, found by itself too.
        assert_eq!(list(data_dir.path()), BTreeSet::from([thread_id]));
        remove(data_dir.path(), thread_id).expect("removes");
        assert!(list(data_dir.path()).is_empty());
    }

    /// Where the file can't even be set aside, the thread's next save does it first, rather
    /// than write over it.
    #[test]
    fn a_save_never_replaces_an_unreadable_transcript() {
        let data_dir = tempfile::tempdir().expect("temp dir");
        let thread_id = ThreadId(5);
        let file = path(data_dir.path(), thread_id);
        let kept_as = projects::unreadable_path(&file);
        std::fs::create_dir_all(file.parent().expect("a folder")).expect("creates");
        std::fs::write(&file, "{").expect("writes");
        // A folder that isn't empty can't be renamed over.
        std::fs::create_dir_all(kept_as.join("in the way")).expect("creates");

        let saver = TranscriptSaver::new(data_dir.path().to_path_buf());
        let handle = saver.handle().expect("a writer");
        let kept = open(data_dir.path(), Some(&handle), thread_id);
        assert_eq!(kept.unreadable.expect("told").file, file);
        let newer = conversation("newer");
        saver
            .save(thread_id, transcript_ref(&newer))
            .expect("queued");
        assert!(handle.flush_thread(thread_id).is_some());
        assert_eq!(std::fs::read(&file).expect("still there"), b"{");

        std::fs::remove_dir_all(&kept_as).expect("removes");
        assert_eq!(handle.flush_thread(thread_id), None);
        assert_eq!(std::fs::read(&kept_as).expect("kept"), b"{");
        assert_eq!(
            load(data_dir.path(), thread_id).expect("readable"),
            Some(newer)
        );

        // Moved away by hand instead, as the thread says where it is, nothing's in the way.
        std::fs::write(&file, "{").expect("writes");
        std::fs::remove_file(&kept_as).expect("removes");
        std::fs::create_dir_all(kept_as.join("in the way")).expect("creates");
        open(data_dir.path(), Some(&handle), thread_id);
        std::fs::remove_file(&file).expect("removes");
        let newest = conversation("newest");
        saver
            .save(thread_id, transcript_ref(&newest))
            .expect("queued");
        assert_eq!(handle.flush_thread(thread_id), None);
        assert_eq!(
            load(data_dir.path(), thread_id).expect("readable"),
            Some(newest)
        );
    }

    /// One saved before edits were kept loads with none.
    #[test]
    fn transcripts_from_before_edits_load() {
        let data_dir = tempfile::tempdir().expect("temp dir");
        let thread_id = ThreadId(5);
        let file = path(data_dir.path(), thread_id);
        std::fs::create_dir_all(file.parent().expect("a folder")).expect("created");
        std::fs::write(
            &file,
            r#"{"entries":[{"UserMessage":"hello"}],"sent_times":[]}"#,
        )
        .expect("written");
        let transcript = load(data_dir.path(), thread_id)
            .expect("readable")
            .expect("a transcript");
        assert_eq!(
            transcript.entries,
            [agent_thread::Entry::UserMessage("hello".into())]
        );
        assert!(transcript.edits.is_empty());
    }
}
