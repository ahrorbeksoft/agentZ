//! Threads' conversations ([`agent_thread::Transcript`]), kept in
//! `transcripts/<thread id>.json` so a thread opens with all of its conversation, whatever its
//! agent replays.

use std::collections::{BTreeMap, HashMap};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};

use agent_thread::{Transcript, TranscriptRef};
use anyhow::{Context as _, Result};
use projects::ThreadId;
use util::ResultExt as _;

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
        serde_json::to_writer(&mut writer, &transcript)?;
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
/// operations in order and coalescing back-to-back saves without blocking the server's loop.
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
    FlushThread {
        thread_id: ThreadId,
        done: mpsc::Sender<()>,
    },
    Flush(mpsc::Sender<()>),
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

    /// Waits until every queued save and removal has landed on disk.
    pub(crate) fn flush(&self) {
        let Some(sender) = &self.sender else {
            return;
        };
        let (done, written) = mpsc::channel();
        if sender
            .send(TranscriptMessage::Flush(done))
            .log_err()
            .is_some()
        {
            written.recv().log_err();
        }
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
    /// Waits only if `thread_id` has a queued write or removal not yet on disk.
    pub(crate) fn flush_thread(&self, thread_id: ThreadId) {
        let (done, written) = mpsc::channel();
        // Check and send under the lock saves are marked and sent under: a flush of a pending
        // thread is behind its write in the saver's channel.
        let sent = {
            let pending = self
                .pending
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if !pending.contains_key(&thread_id) {
                return;
            }
            self.sender
                .send(TranscriptMessage::FlushThread { thread_id, done })
                .log_err()
                .is_some()
        };
        if sent {
            written.recv().log_err();
        }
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

fn run_saver(
    data_dir: PathBuf,
    receiver: mpsc::Receiver<TranscriptMessage>,
    pending_generations: Arc<Mutex<HashMap<ThreadId, u64>>>,
) {
    let mut queued: BTreeMap<ThreadId, (u64, Vec<u8>)> = BTreeMap::new();
    let write_one = |thread_id: ThreadId, generation: u64, json: Vec<u8>| {
        save_bytes(&data_dir, thread_id, &json).log_err();
        clear_pending(&pending_generations, thread_id, generation);
    };
    let handle_message =
        |message: TranscriptMessage, queued: &mut BTreeMap<ThreadId, (u64, Vec<u8>)>| -> bool {
            match message {
                TranscriptMessage::Save {
                    thread_id,
                    generation,
                    json,
                } => {
                    queued.insert(thread_id, (generation, json));
                }
                TranscriptMessage::Remove {
                    thread_id,
                    generation,
                } => {
                    queued.remove(&thread_id);
                    remove(&data_dir, thread_id).log_err();
                    clear_pending(&pending_generations, thread_id, generation);
                }
                TranscriptMessage::FlushThread { thread_id, done } => {
                    if let Some((generation, json)) = queued.remove(&thread_id) {
                        write_one(thread_id, generation, json);
                    }
                    done.send(()).ok();
                }
                TranscriptMessage::Flush(done) => {
                    while let Some((thread_id, (generation, json))) = queued.pop_first() {
                        write_one(thread_id, generation, json);
                    }
                    done.send(()).ok();
                }
                #[cfg(unix)]
                TranscriptMessage::Discard => return false,
            }
            true
        };

    loop {
        if queued.is_empty() {
            let Ok(message) = receiver.recv() else {
                break;
            };
            if !handle_message(message, &mut queued) {
                return;
            }
        }
        // Coalesce any newer saves or removals already in the channel before writing.
        loop {
            match receiver.try_recv() {
                Ok(message) => {
                    if !handle_message(message, &mut queued) {
                        return;
                    }
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    while let Some((thread_id, (generation, json))) = queued.pop_first() {
                        write_one(thread_id, generation, json);
                    }
                    return;
                }
            }
        }
        if let Some((thread_id, (generation, json))) = queued.pop_first() {
            write_one(thread_id, generation, json);
        }
    }
    while let Some((thread_id, (generation, json))) = queued.pop_first() {
        write_one(thread_id, generation, json);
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

pub(crate) fn remove(data_dir: &Path, thread_id: ThreadId) -> Result<()> {
    let path = path(data_dir, thread_id);
    match std::fs::remove_file(&path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error).with_context(|| format!("removing {}", path.display())),
    }
}

/// The threads that have a transcript kept.
pub(crate) fn list(data_dir: &Path) -> Vec<ThreadId> {
    let Ok(entries) = std::fs::read_dir(data_dir.join("transcripts")) else {
        return Vec::new();
    };
    entries
        .filter_map(|entry| {
            let name = entry.ok()?.file_name();
            let id = name.to_str()?.strip_suffix(".json")?.parse().ok()?;
            Some(ThreadId(id))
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
        assert_eq!(list(data_dir.path()), [thread_id]);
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
