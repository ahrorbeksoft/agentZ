//! Making a thread of what arrived: its folder, conversation, attachments and what its agent is
//! told. Off the server's loop, before the server's own state names the thread: until then
//! nothing of it counts, and [`undo`] takes it away, also after a crash, by what
//! [`ImportUndo`] noted before each thing was made.

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

use agent_thread::{Attachments, Transcript};
use agentz_protocol::artifacts::{Artifact, ArtifactId};
use agentz_protocol::thread::{
    MovedThread, QueuedMessage, ThreadView, handoff_budget, moved_handoff,
};
use agentz_protocol::thread_move::{MoveId, MoveNote, MovedFrom};
use anyhow::{Context as _, Result};
use projects::{Thread, ThreadId, Workspace, write_durably};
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
}

fn undo_path(incoming: &Path) -> PathBuf {
    incoming.join("undo.json")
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
    pub thread_id: ThreadId,
    pub changed: Vec<String>,
    /// The threads here that are copies of ones that went to another machine: their artifacts
    /// are taken up again.
    pub old_copies: Vec<ThreadId>,
}

/// A thread that's ready but for the server's state naming it.
pub(crate) struct Imported {
    pub thread: Thread,
    pub workspace: Option<Workspace>,
    pub queue: Vec<QueuedMessage>,
    /// Its artifacts, on disk already.
    pub artifacts: Vec<Artifact>,
}

/// Makes the thread, or nothing.
pub(crate) async fn import(import: &Import) -> Result<Imported> {
    let noted = Mutex::new(ImportUndo {
        thread_id: import.thread_id,
        work: None,
        chat_folder: None,
        artifacts: Vec::new(),
        replaced_artifacts: Vec::new(),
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
    note(import, noted, |_| {})?;
    let packed = {
        let incoming = import.incoming.clone();
        tokio::task::spawn_blocking(move || read_thread(&incoming))
            .await
            .context("reading the thread it was sent")??
    };
    let title_branch = workspaces::branch_for_title(&packed.thread.title);
    let checkpoints = |folder| Checkpoints::new(folder, &import.machine_id, import.thread_id);
    let note_undo = |work: &WorkUndo| {
        let work = work.clone();
        note(import, noted, |noted| noted.work = Some(work))
    };
    let work_file = packed_path(&import.incoming, 1);
    let mut notes = Vec::new();
    let mut workspace = None;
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
                checkpoints: &checkpoints,
                note_undo: &note_undo,
                #[cfg(test)]
                fail_at: None,
                #[cfg(test)]
                copies_in_full: false,
            })
            .await?;
            notes.extend(applied.note);
            let folder = applied.workspace.path.clone();
            workspace = Some(applied.workspace);
            folder
        }
        None => {
            let folder = crate::server::claim_chat_folder(
                &import.chats_folder,
                first_message(&packed.transcript).unwrap_or(&packed.thread.title),
                import.thread_id,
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
    let artifacts = artifacts_here(import, &packed.artifacts)?;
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
        thread_id: import.thread_id,
        destination: import.destination.clone(),
        changed: import.changed.clone(),
        folder,
        notes,
        branch: workspace
            .as_ref()
            .and_then(|workspace| workspace.branch.clone()),
    };
    let (thread, queue) = tokio::task::spawn_blocking(move || files.write(packed))
        .await
        .context("writing the conversation")??;
    Ok(Imported {
        thread,
        workspace,
        queue,
        artifacts,
    })
}

/// The thread's artifacts as they'll be here, in the order they came, each with the one here
/// that it takes the place of. They keep their ids, unless a thread that goes on here has one:
/// that was its copy before the user had it go on in both places.
fn artifacts_here(
    import: &Import,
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
                .is_some_and(|thread_id| import.old_copies.contains(&thread_id));
            let id = if is_old_copy || !folder.join(&artifact.id.0).exists() {
                artifact.id.clone()
            } else {
                artifact_files::free_id(&folder)
            };
            let artifact = Artifact {
                id,
                thread_id: Some(import.thread_id),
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

/// What's left once the thread's folder is there.
struct Files {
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
            session_id: None,
            session_login: None,
            other_sessions: Vec::new(),
            archived_at: None,
            failure: None,
            stopped_at_block: false,
            snoozed_until: None,
            snoozed_at: None,
            task: None,
            started_in: None,
            planned_workspace: None,
            terminal: None,
            forked_from: None,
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
        undo_files(&data_dir, &undo)?;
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
pub(crate) fn undo_files(data_dir: &Path, undo: &ImportUndo) -> Result<()> {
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
    transcripts::remove(data_dir, undo.thread_id)?;
    continuations::remove(data_dir, undo.thread_id)?;
    Attachments::for_thread(data_dir, undo.thread_id).remove_all()
}
