//! Making a thread of what arrived: its folder, conversation, attachments and what its agent is
//! told. Off the server's loop, before the server's own state names the thread: until then
//! nothing of it counts, and [`undo`] takes it away, also after a crash, by what
//! [`ImportUndo`] noted before each thing was made.

use std::collections::HashMap;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

use agent_client_protocol::v1::schema as acp;
use agent_thread::{Attachments, Transcript};
use agentz_protocol::artifacts::{Artifact, ArtifactId};
use agentz_protocol::thread::{
    Entry, MovedThread, QueuedMessage, ThreadView, handoff_budget, moved_handoff,
};
use agentz_protocol::thread_move::{MoveId, MoveNote, MovedFrom};
use anyhow::{Context as _, Result};
use projects::{AgentSession, Thread, ThreadId, Workspace, write_durably};
use serde::{Deserialize, Serialize};
use util::ResultExt as _;

use super::arriving::Destination;
use super::names::{Names, creator_here, first_message};
use super::package::{Contents, PackedThread, PackedWork, place, read_thread};
use super::work::{self, ApplyWork, WorkUndo};
use super::{packed_path, remove_folder};
use crate::artifacts::moves as artifact_files;
use crate::checkpoints::Checkpoints;
use crate::{continuations, transcripts, workspaces};

/// What to take away again if the import doesn't end.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct ImportUndo {
    pub thread_id: ThreadId,
    work: Option<WorkUndo>,
    /// The folder made for a chat.
    chat_folder: Option<PathBuf>,
    /// The artifacts made.
    #[serde(default)]
    artifacts: Vec<ArtifactId>,
    /// The ones written over, as they were: an old copy's, which comes back.
    #[serde(default)]
    replaced_artifacts: Vec<Artifact>,
    /// The thread takes up the copy that stayed of it, whose own files are kept beside what
    /// arrived ([`OLD_FILES`]).
    #[serde(default)]
    takes_up: bool,
    /// What that copy had queued.
    #[serde(default)]
    pub old_queue: Vec<QueuedMessage>,
}

/// Where a copy's files are kept while the thread that takes it up is made.
const OLD_FILES: &str = "old";

/// A thread that went to another machine from here: the copy that stayed.
#[derive(Clone)]
pub(crate) struct OldCopy {
    pub thread: Thread,
    /// The worktree or pasture it left, with nobody else working there.
    pub workspace: Option<Workspace>,
    pub queue: Vec<QueuedMessage>,
}

fn undo_path(incoming: &Path) -> PathBuf {
    incoming.join("undo.json")
}

fn cut_short_path(incoming: &Path) -> PathBuf {
    incoming.join("cut-short.json")
}

/// Keeps the folder an import that was cut short had begun from being used for the next try.
pub(crate) fn note_cut_short(incoming: &Path, undo: &ImportUndo) -> Result<()> {
    let Some(folder) = undo.work.as_ref().and_then(WorkUndo::folder) else {
        return Ok(());
    };
    let mut folders = cut_short(incoming)?;
    folders.push(folder.to_path_buf());
    projects::write_state(&cut_short_path(incoming), &folders)
}

/// The folders earlier tries had begun when their server died.
fn cut_short(incoming: &Path) -> Result<Vec<PathBuf>> {
    Ok(projects::read_state(&cut_short_path(incoming))?.unwrap_or_default())
}

/// What an import that was cut short had made.
pub(crate) fn unfinished(incoming: &Path) -> Result<Option<ImportUndo>> {
    projects::read_state(&undo_path(incoming))
}

pub(crate) struct Import {
    pub id: MoveId,
    pub data_dir: PathBuf,
    /// What arrived.
    pub incoming: PathBuf,
    pub destination: Destination,
    /// The project's folder, or `None` for a chat.
    pub project: Option<PathBuf>,
    pub chats_folder: PathBuf,
    pub machine_id: String,
    /// The id it gets, unless it comes back.
    pub new_thread_id: ThreadId,
    pub changed: Vec<String>,
    /// The threads here that are copies of ones that went to another machine: one that comes
    /// back is taken up again.
    pub old_copies: Vec<OldCopy>,
}

/// A thread that's ready but for the server's state naming it.
pub(crate) struct Imported {
    pub thread: Thread,
    pub workspace: Option<Workspace>,
    pub queue: Vec<QueuedMessage>,
    /// Its artifacts, on disk already.
    pub artifacts: Vec<Artifact>,
    /// It takes the place of the copy that stayed of it, with the same id.
    pub takes_up: bool,
    /// What its agent goes on with, which the user accepted.
    pub prompt: Option<String>,
}

/// Makes the thread, or nothing.
pub(crate) async fn import(import: &Import) -> Result<Imported> {
    let noted = Mutex::new(ImportUndo {
        thread_id: import.new_thread_id,
        work: None,
        chat_folder: None,
        artifacts: Vec::new(),
        replaced_artifacts: Vec::new(),
        takes_up: false,
        old_queue: Vec::new(),
    });
    let made = make(import, &noted).await;
    if made.is_err() {
        let noted = noted
            .into_inner()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        undo(&import.data_dir, &import.incoming, &noted)
            .await
            .log_err();
    }
    made
}

fn note(
    import: &Import,
    noted: &Mutex<ImportUndo>,
    change: impl FnOnce(&mut ImportUndo),
) -> Result<()> {
    let json = {
        let mut noted = noted
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        change(&mut noted);
        serde_json::to_vec(&*noted).context("encoding what an import makes")?
    };
    let path = undo_path(&import.incoming);
    write_durably(&path, &path.with_extension("json.tmp"), |file| {
        file.write_all(&json)
    })
}

async fn make(import: &Import, noted: &Mutex<ImportUndo>) -> Result<Imported> {
    let packed = {
        let incoming = import.incoming.clone();
        tokio::task::spawn_blocking(move || read_thread(&incoming))
            .await
            .context("reading the thread it was sent")??
    };
    // The latest of its moves from here whose copy is still one.
    let came_back = packed
        .thread
        .moves
        .iter()
        .enumerate()
        .rev()
        .find_map(|(index, moved)| {
            let copy = import.old_copies.iter().find(|copy| {
                let moving_to = copy.thread.moving_to.as_ref();
                moving_to.is_some_and(|moving| moving.id == moved.id)
            })?;
            Some((copy, index))
        });
    let thread_id = came_back.map_or(import.new_thread_id, |(copy, _)| copy.thread.id);
    note(import, noted, |noted| {
        noted.thread_id = thread_id;
        if let Some((copy, _)) = came_back {
            noted.takes_up = true;
            noted.old_queue = copy.queue.clone();
        }
    })?;
    let back = came_back.and_then(|(copy, index)| {
        let left = copy.thread.moving_to.as_ref()?.left.clone()?;
        Some(work::Back {
            branch_there: work::branch_since(
                left.branch.as_deref(),
                &packed.thread.moves[index..],
            )?,
            workspace: copy
                .workspace
                .clone()
                .filter(|_| import.destination.project_id == Some(copy.thread.project_id))?,
            left,
        })
    });
    let title_branch = workspaces::branch_for_title(&packed.thread.title);
    let checkpoints = |folder| Checkpoints::new(folder, &import.machine_id, thread_id);
    let note_undo = |work: &WorkUndo| {
        let work = work.clone();
        note(import, noted, |noted| noted.work = Some(work))
    };
    let work_file = packed_path(&import.incoming, 1);
    let not_again = cut_short(&import.incoming)?;
    let mut notes = Vec::new();
    let mut workspace = None;
    let mut went_back = false;
    let folder = match &import.project {
        Some(project) => {
            let PackedWork::Git(sent) = &packed.work else {
                anyhow::bail!("the thread came without its repository's work");
            };
            let applied = work::apply(ApplyWork {
                id: &import.id,
                repo: project,
                data_dir: &import.data_dir,
                sent,
                bundle: &work_file,
                title_branch: &title_branch,
                not_again: &not_again,
                back: back.as_ref(),
                checkpoints: &checkpoints,
                note_undo: &note_undo,
                #[cfg(test)]
                fail_at: None,
                #[cfg(test)]
                copies_in_full: false,
            })
            .await?;
            went_back = applied.went_back;
            notes.extend(applied.note);
            let folder = applied.workspace.path.clone();
            workspace = Some(applied.workspace);
            folder
        }
        None => {
            let folder = crate::server::claim_chat_folder(
                &import.chats_folder,
                first_message(&packed.transcript).unwrap_or(&packed.thread.title),
                thread_id,
            )?;
            note(import, noted, |noted| {
                noted.chat_folder = Some(folder.clone())
            })?;
            match &packed.work {
                PackedWork::Chat(sent) => work::write_chat(sent, work_file, &folder).await?,
                PackedWork::Git(sent) => {
                    work::apply_chat(&ApplyWork {
                        id: &import.id,
                        repo: &folder,
                        data_dir: &import.data_dir,
                        sent,
                        bundle: &work_file,
                        title_branch: &title_branch,
                        not_again: &not_again,
                        back: None,
                        checkpoints: &checkpoints,
                        note_undo: &|_| Ok(()),
                        #[cfg(test)]
                        fail_at: None,
                        #[cfg(test)]
                        copies_in_full: false,
                    })
                    .await?
                }
            }
            folder
        }
    };
    if !import.changed.is_empty() {
        notes.push(MoveNote::ChangedMeanwhile {
            files: import.changed.clone(),
        });
    }
    if matches!(&packed.work, PackedWork::Git(sent) if sent.checkpoints_left) {
        notes.push(MoveNote::NoCheckpoints);
    }
    let artifacts = artifacts_here(import, thread_id, &packed.artifacts)?;
    note(import, noted, |noted| {
        for (artifact, replaced) in &artifacts {
            match replaced {
                Some(replaced) => noted.replaced_artifacts.push(replaced.clone()),
                None => noted.artifacts.push(artifact.id.clone()),
            }
        }
    })?;
    let artifacts: Vec<Artifact> = artifacts
        .into_iter()
        .map(|(artifact, _)| artifact)
        .collect();
    let files = Files {
        artifacts: artifacts.clone(),
        id: import.id.clone(),
        data_dir: import.data_dir.clone(),
        incoming: import.incoming.clone(),
        thread_id,
        copy: came_back.map(|(copy, index)| Copy {
            thread: copy.thread.clone(),
            left_at: packed.thread.moves[index].at,
            seen: packed.thread.moves[index].entries,
            went_back,
        }),
        destination: import.destination.clone(),
        changed: import.changed.clone(),
        folder,
        notes,
        branch: workspace
            .as_ref()
            .and_then(|workspace| workspace.branch.clone()),
    };
    let prompt = packed
        .thread
        .moving_to
        .as_ref()
        .and_then(|moving| moving.asked.as_ref())
        .and_then(|asked| asked.prompt.clone());
    let (thread, queue) = tokio::task::spawn_blocking(move || files.write(packed))
        .await
        .context("writing the conversation")??;
    Ok(Imported {
        thread,
        workspace,
        queue,
        artifacts,
        takes_up: came_back.is_some(),
        prompt,
    })
}

/// The thread's artifacts as they'll be here, in the order they came, each with the one here
/// that it takes the place of. They keep their ids, unless a thread that goes on here has one:
/// that was its copy before the user had it go on in both places.
fn artifacts_here(
    import: &Import,
    thread_id: ThreadId,
    artifacts: &[Artifact],
) -> Result<Vec<(Artifact, Option<Artifact>)>> {
    let folder = artifact_files::folder(&import.data_dir);
    artifacts
        .iter()
        .map(|artifact| {
            artifact_files::ensure_id(&artifact.id)?;
            let there = artifact_files::read_meta(&folder, &artifact.id)?;
            let is_old_copy = there
                .as_ref()
                .and_then(|there| there.thread_id)
                .is_some_and(|there| import.old_copies.iter().any(|copy| copy.thread.id == there));
            let id = if is_old_copy || !folder.join(&artifact.id.0).exists() {
                artifact.id.clone()
            } else {
                artifact_files::free_id(&folder)
            };
            let artifact = Artifact {
                id,
                thread_id: Some(thread_id),
                project_id: Some(
                    import
                        .destination
                        .project_id
                        .unwrap_or(projects::ProjectId::CHATS),
                ),
                ..artifact.clone()
            };
            Ok((artifact, there.filter(|_| is_old_copy)))
        })
        .collect()
}

/// The copy a thread that came back takes up.
struct Copy {
    thread: Thread,
    /// When it arrived on the machine it went to, by that one's clock, and how many entries it
    /// had.
    left_at: SystemTime,
    seen: usize,
    /// It's in the folder it left.
    went_back: bool,
}

/// What's left once the thread's folder is there.
struct Files {
    copy: Option<Copy>,
    artifacts: Vec<Artifact>,
    id: MoveId,
    data_dir: PathBuf,
    incoming: PathBuf,
    thread_id: ThreadId,
    destination: Destination,
    changed: Vec<String>,
    folder: PathBuf,
    notes: Vec<MoveNote>,
    branch: Option<String>,
}

impl Files {
    fn write(self, packed: PackedThread) -> Result<(Thread, Vec<QueuedMessage>)> {
        if let Some(copy) = &self.copy {
            keep_old_files(&self.data_dir, &self.incoming, copy.thread.id)?;
        }
        let attachments = Attachments::for_thread(&self.data_dir, self.thread_id);
        let names = Names::new(
            vec![
                (
                    packed.attachments.clone(),
                    attachments.directory().to_path_buf(),
                ),
                (packed.folder.clone(), self.folder.clone()),
            ],
            packed.is_windows,
        )
        .with_own_thread(packed.thread.id, self.thread_id)
        .with_artifacts(
            packed
                .artifacts
                .iter()
                .zip(&self.artifacts)
                .filter(|(there, here)| there.id != here.id)
                .map(|(there, here)| (there.id.0.clone(), here.id.0.clone()))
                .collect(),
        );
        let artifacts = artifact_files::folder(&self.data_dir);
        for (index, contents) in packed.contents.iter().enumerate() {
            match contents {
                Contents::Work => {}
                Contents::Attachment(name) => {
                    place(&self.incoming, index + 1, attachments.directory(), name)?;
                }
                Contents::Artifact(name) => {
                    let (id, inside) = name.split_once('/').context("an artifact has no name")?;
                    let here = packed
                        .artifacts
                        .iter()
                        .zip(&self.artifacts)
                        .find(|(there, _)| there.id.0 == id)
                        .map(|(_, here)| artifacts.join(&here.id.0))
                        .context("a file came for no artifact")?;
                    place(&self.incoming, index + 1, &here, inside)?;
                }
            }
        }
        // Last, as an artifact without it isn't one.
        for artifact in &self.artifacts {
            artifact_files::write_meta(&artifacts, artifact)?;
        }
        let PackedThread {
            thread: there,
            mut transcript,
            mut queue,
            ..
        } = packed;
        names.transcript(&mut transcript);
        let same_agent = there.agent_id.as_deref() == Some(&*self.destination.agent_id.0);
        if !same_agent {
            transcript.choices = None;
        }
        let subfolder = match &packed.work {
            PackedWork::Git(sent) => sent.subfolder.as_str(),
            PackedWork::Chat(_) => "",
        };
        let inner_repositories = match &packed.work {
            PackedWork::Git(sent) => &sent.inner_repositories,
            PackedWork::Chat(sent) => &sent.inner_repositories,
        };
        let sessions = match &self.copy {
            Some(copy) => {
                let old = transcripts::load(&old_files(&self.incoming), copy.thread.id)?;
                if let Some(old) = &old {
                    link_subthreads(&mut transcript, old);
                }
                Sessions::of(copy, &transcript, &self.destination)
            }
            None => Sessions::default(),
        };
        let new_branch = self
            .notes
            .iter()
            .any(|note| matches!(note, MoveNote::OwnBranch { .. }))
            .then_some(self.branch.as_deref())
            .flatten();
        let separator = if packed.is_windows { "\\" } else { "/" };
        let old_folder = match subfolder {
            "" => packed.folder.clone(),
            subfolder => format!(
                "{}{separator}{}",
                packed.folder,
                subfolder.replace('/', separator)
            ),
        };
        let new_folder = subfolder
            .split('/')
            .filter(|name| !name.is_empty())
            .fold(self.folder.clone(), |folder, name| folder.join(name));
        let mut handoff = moved_handoff(
            &view_of(&transcript),
            self.thread_id,
            &there.title,
            &packed.agent_name,
            &MovedThread {
                machine: &packed.from.label,
                folder: &new_folder.to_string_lossy(),
                old_folder: &old_folder,
                new_branch,
                had_secrets: packed.had_secrets,
                repositories: inner_repositories,
                subthreads: &packed.subthreads,
                changed: &self.changed,
                since: sessions.since,
            },
            handoff_budget(None, 0),
        );
        for merge in &packed.merges {
            handoff.text.push_str("\n\n");
            handoff.text.push_str(&names.text(merge));
        }
        transcripts::write(&self.data_dir, self.thread_id, &transcript)?;
        continuations::save(&self.data_dir, self.thread_id, &[handoff])?;
        for message in &mut queue {
            names.queued(message);
        }

        let mut unsent_mentions = there.unsent_mentions.clone();
        names.unsent(&mut unsent_mentions);
        let mut moves = there.moves.clone();
        moves.push(MovedFrom {
            id: self.id,
            from: packed.from,
            thread_id: there.id,
            entries: transcript.entries.len(),
            at: SystemTime::now(),
            notes: self.notes,
        });
        let thread = Thread {
            id: self.thread_id,
            project_id: self
                .destination
                .project_id
                .unwrap_or(projects::ProjectId::CHATS),
            agent_id: Some(self.destination.agent_id.0.to_string()),
            account: Some(self.destination.account),
            model: there.model.clone().filter(|_| same_agent),
            workspace: Some(self.folder),
            created_by: there.created_by.map(creator_here),
            // It arrives read, and Auto-archive counts from now.
            completed_at: None,
            woke_at: Some(SystemTime::now()),
            continues_at: there
                .continues_at
                .filter(|_| self.destination.same_login && same_agent),
            session_id: sessions.current.as_ref().map(|it| it.session_id.clone()),
            session_login: sessions.current.and_then(|it| it.session_login),
            other_sessions: sessions.others,
            archived_at: None,
            failure: None,
            stopped_at_block: false,
            snoozed_until: None,
            snoozed_at: None,
            snooze_kept: false,
            // Its title stays, generated or the agent's there: the next agent has its own.
            has_generated_title: true,
            task: None,
            started_in: None,
            planned_workspace: None,
            terminal: None,
            forked_from: self.copy.and_then(|copy| copy.thread.forked_from),
            subchat: None,
            is_draft: false,
            next_agent: None,
            moving_to: None,
            unsent_mentions,
            moves,
            ..there
        };
        Ok((thread, queue))
    }
}

/// The sessions a thread that came back had here.
#[derive(Default)]
struct Sessions {
    /// The one it goes on in, when its folder and agent are the same.
    current: Option<AgentSession>,
    /// How many entries that one saw.
    since: Option<usize>,
    others: Vec<AgentSession>,
}

impl Sessions {
    fn of(copy: &Copy, transcript: &Transcript, destination: &Destination) -> Self {
        let mut sessions = copy.thread.other_sessions.clone();
        if let (Some(agent_id), Some(session_id)) = (&copy.thread.agent_id, &copy.thread.session_id)
        {
            sessions.push(AgentSession {
                agent_id: agent_id.clone(),
                account: copy.thread.account,
                session_id: session_id.clone(),
                session_login: copy.thread.session_login.clone(),
                seen: copy.seen,
                retired: false,
            });
        }
        // An agent keeps its sessions by the folder they're in, and only hears of what's new:
        // not that something it knows was taken back, or that the rest was summed up since.
        for session in &mut sessions {
            let was_edited = transcript
                .edits
                .iter()
                .any(|edit| edit.mark.made_at > copy.left_at && edit.mark.entry < session.seen);
            let was_compacted = transcript.entries.iter().skip(session.seen).any(|entry| {
                matches!(entry, Entry::Compaction(compaction)
                    if compaction.status == acp::CompactionStatus::Completed)
            });
            session.retired |= !copy.went_back
                || was_edited
                || was_compacted
                || session.seen > transcript.entries.len();
        }
        let current = sessions
            .iter()
            .position(|session| {
                !session.retired
                    && session.agent_id == *destination.agent_id.0
                    && session.account == Some(destination.account)
            })
            .map(|index| sessions.remove(index));
        Self {
            since: current.as_ref().map(|session| session.seen),
            current,
            others: sessions,
        }
    }
}

/// The subthreads that stayed here are the thread's again, under the calls that started them.
fn link_subthreads(transcript: &mut Transcript, old: &Transcript) {
    let subthreads: HashMap<_, _> = old
        .entries
        .iter()
        .filter_map(|entry| match entry {
            Entry::ToolCall(call) => Some((call.id.clone(), call.subthread?)),
            _ => None,
        })
        .collect();
    for entry in &mut transcript.entries {
        if let Entry::ToolCall(call) = entry
            && let Some(subthread) = subthreads.get(&call.id)
        {
            call.subthread = Some(*subthread);
        }
    }
}

/// A data folder in small, of a copy's own files.
fn old_files(incoming: &Path) -> PathBuf {
    incoming.join(OLD_FILES)
}

/// What the server keeps under a thread's id.
fn files_of(data_dir: &Path, thread_id: ThreadId) -> [PathBuf; 3] {
    [
        transcripts::path(data_dir, thread_id),
        continuations::path(data_dir, thread_id),
        Attachments::for_thread(data_dir, thread_id)
            .directory()
            .to_path_buf(),
    ]
}

/// The mark that there was none of a file.
fn absent(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".absent");
    name.into()
}

/// Puts the copy's files aside for the thread's own.
fn keep_old_files(data_dir: &Path, incoming: &Path, thread_id: ThreadId) -> Result<()> {
    let old = files_of(&old_files(incoming), thread_id);
    for (path, kept) in files_of(data_dir, thread_id).iter().zip(&old) {
        if let Some(parent) = kept.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("creating {}", parent.display()))?;
        }
        if path.exists() {
            std::fs::rename(path, kept)
                .with_context(|| format!("putting {} aside", path.display()))?;
        } else {
            std::fs::write(absent(kept), "").context("noting what wasn't there")?;
        }
    }
    Ok(())
}

/// Puts back what [`keep_old_files`] had put aside until it stopped.
fn put_old_files_back(data_dir: &Path, incoming: &Path, thread_id: ThreadId) -> Result<()> {
    let old = files_of(&old_files(incoming), thread_id);
    for (path, kept) in files_of(data_dir, thread_id).iter().zip(&old) {
        if !kept.exists() && !absent(kept).exists() {
            continue;
        }
        if path.is_dir() {
            remove_folder(path)?;
        } else if path.exists() {
            std::fs::remove_file(path).with_context(|| format!("removing {}", path.display()))?;
        }
        if kept.exists() {
            std::fs::rename(kept, path)
                .with_context(|| format!("putting {} back", path.display()))?;
        }
    }
    Ok(())
}

/// The thread is on disk: what an import that came back kept of before isn't needed.
pub(crate) async fn settle(incoming: &Path) -> Result<()> {
    let undo = unfinished(incoming)?;
    match undo.and_then(|undo| undo.work) {
        Some(work) => work::settle(&work).await,
        None => Ok(()),
    }
}

fn view_of(transcript: &Transcript) -> ThreadView {
    let mut view = ThreadView {
        entries: transcript.entries.clone(),
        ..ThreadView::default()
    };
    view.state.plan = transcript.plan.clone();
    view.state.plans = transcript.plans.clone();
    view.state.finished_turns = transcript.finished_turns.clone();
    view.state.handoffs = transcript.handoffs.clone();
    view
}

/// Takes away what an import made, but not what arrived, so it can be tried again.
pub(crate) async fn undo(data_dir: &Path, incoming: &Path, undo: &ImportUndo) -> Result<()> {
    if let Some(work) = &undo.work {
        work::undo(work).await?;
    }
    let (data_dir, incoming, undo) = (data_dir.to_path_buf(), incoming.to_path_buf(), undo.clone());
    tokio::task::spawn_blocking(move || {
        undo_files(&data_dir, &incoming, &undo)?;
        match std::fs::remove_file(undo_path(&incoming)) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error).context("forgetting what an import made"),
        }
    })
    .await
    .context("undoing an import")?
}

/// The files kept under the thread's id: another thread that got it would open with them.
pub(crate) fn undo_files(data_dir: &Path, incoming: &Path, undo: &ImportUndo) -> Result<()> {
    if let Some(folder) = &undo.chat_folder {
        remove_folder(folder)?;
    }
    let artifacts = artifact_files::folder(data_dir);
    for id in &undo.artifacts {
        remove_folder(&artifacts.join(&id.0))?;
    }
    for artifact in &undo.replaced_artifacts {
        artifact_files::write_meta(&artifacts, artifact)?;
    }
    if undo.takes_up {
        return put_old_files_back(data_dir, incoming, undo.thread_id);
    }
    transcripts::remove(data_dir, undo.thread_id)?;
    continuations::remove(data_dir, undo.thread_id)?;
    Attachments::for_thread(data_dir, undo.thread_id).remove_all()
}
