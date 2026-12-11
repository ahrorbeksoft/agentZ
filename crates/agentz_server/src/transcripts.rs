//! Threads' conversations ([`agent_thread::Transcript`]), kept in
//! `transcripts/<thread id>.json` so a thread opens with all of its conversation, whatever its
//! agent replays.

use std::io::Write as _;
use std::path::{Path, PathBuf};

use agent_thread::{Transcript, TranscriptRef};
use anyhow::{Context as _, Result};
use projects::ThreadId;

pub(crate) fn path(data_dir: &Path, thread_id: ThreadId) -> PathBuf {
    data_dir
        .join("transcripts")
        .join(format!("{}.json", thread_id.0))
}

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
            choices: transcript.choices.as_ref(),
            usage: transcript.usage,
            edits: &transcript.edits,
            instructions: transcript.instructions.as_ref(),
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
