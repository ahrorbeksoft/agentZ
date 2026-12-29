//! A thread packed for another machine: its first file ([`PackedThread`]) is the record, the
//! conversation and what the other files hold, each named by its number.

use std::io::{BufWriter, Read as _, Write as _};
use std::path::{Component, Path, PathBuf};

use agent_thread::{Attachments, Transcript};
use agentz_protocol::PromptPart;
use agentz_protocol::artifacts::Artifact;
use agentz_protocol::thread::{HandoffSource, PendingHandoff, QueuedMessage};
use agentz_protocol::thread_move::{LeftFolder, MoveId, MovedMachine, PackedFile};
use anyhow::{Context as _, Result, bail, ensure};
use projects::{Thread, WorkspaceKind};
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

use super::work::{self, MAX_MOVE_BYTES, PackWork, SentChat, SentWork};
use super::{outgoing_folder, packed_path, remove_folder};
use crate::checkpoints::Checkpoints;
use crate::transcripts;

/// The most files a move brings.
pub(crate) const MAX_FILES: usize = 20_000;

/// The first file of a move.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct PackedThread {
    pub from: MovedMachine,
    /// As it was there, its ids too.
    pub thread: Thread,
    pub transcript: Transcript,
    pub agent_name: String,
    /// What waited to go with its next message from a fork of it, as text.
    pub merges: Vec<String>,
    pub queue: Vec<QueuedMessage>,
    pub had_secrets: bool,
    /// Its subthreads, as its agent is told of them.
    pub subthreads: Vec<String>,
    /// The top folder of what it worked in, and where its attachments were.
    pub folder: String,
    pub attachments: String,
    pub is_windows: bool,
    pub work: PackedWork,
    pub artifacts: Vec<Artifact>,
    /// What the files after this one are, in order.
    pub contents: Vec<Contents>,
}

#[derive(Debug, Serialize, Deserialize)]
pub(crate) enum PackedWork {
    /// A project's, or a chat's whose folder is a repository.
    Git(SentWork),
    Chat(SentChat),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) enum Contents {
    /// The bundle of its commits, or a chat's files.
    Work,
    /// A file in the thread's attachments folder, with `/`.
    Attachment(String),
    /// A file in the artifacts folder, with `/`: `1a2b3c4d/pages/1.md`.
    Artifact(String),
}

/// What packing a thread starts from, as the server has it once the agent has paused.
pub(crate) struct Packing {
    pub id: MoveId,
    pub data_dir: PathBuf,
    pub from: MovedMachine,
    pub thread: Thread,
    /// `None` to read what the server kept.
    pub transcript: Option<Transcript>,
    pub saver: Option<transcripts::TranscriptSaverHandle>,
    pub agent_name: String,
    pub handoffs: Vec<PendingHandoff>,
    pub queue: Vec<QueuedMessage>,
    pub subthreads: Vec<String>,
    pub folder: PathBuf,
    pub kind: WorkspaceKind,
    pub checkpoints: Checkpoints,
    pub attachments: Attachments,
    pub artifacts: Vec<Artifact>,
    pub have: Vec<String>,
}

pub(crate) struct Packed {
    pub files: Vec<PackedFile>,
    /// What was sent of the folder, for a project's thread or a chat that's a repository.
    pub sent: Option<SentWork>,
    pub left: Option<LeftFolder>,
}

/// Writes the package into the data folder. Everything the thread has stays as it is; what
/// was written is removed when it can't be packed.
pub(crate) async fn pack(packing: Packing) -> Result<Packed> {
    let out = outgoing_folder(&packing.data_dir, &packing.id);
    let packed = pack_into(packing, &out).await;
    if packed.is_err() {
        remove_folder(&out).unwrap_or_else(|error| log::error!("{error:#}"));
    }
    packed
}

async fn pack_into(packing: Packing, out: &Path) -> Result<Packed> {
    let mut thread = {
        let out = out.to_path_buf();
        let Packing {
            data_dir,
            saver,
            transcript,
            attachments,
            artifacts,
            ..
        } = &packing;
        let (data_dir, saver, attachments) = (data_dir.clone(), saver.clone(), attachments.clone());
        let (transcript, artifacts) = (transcript.clone(), artifacts.clone());
        let thread_id = packing.thread.id;
        tokio::task::spawn_blocking(move || {
            remove_folder(&out)?;
            std::fs::create_dir_all(&out).with_context(|| format!("creating {}", out.display()))?;
            let transcript = match transcript {
                Some(transcript) => transcript,
                None => {
                    if let Some(saver) = saver {
                        saver.flush_thread(thread_id);
                    }
                    transcripts::load(&data_dir, thread_id)?
                        .context("The thread is still loading its conversation. Try again.")?
                }
            };
            attachments.flush_writes();
            let mut contents = vec![Contents::Work];
            copy_attachments(attachments.directory(), &out, &mut contents)?;
            copy_artifacts(&data_dir.join("artifacts"), &artifacts, &out, &mut contents)?;
            anyhow::Ok((transcript, contents, attachments.directory().to_path_buf()))
        })
        .await
        .context("packing the thread")?
        .map(|(transcript, contents, attachments)| PackedThread {
            from: packing.from,
            had_secrets: !transcript.secret_requests.is_empty(),
            transcript,
            agent_name: packing.agent_name,
            merges: packing
                .handoffs
                .into_iter()
                .filter(|handoff| matches!(handoff.source, HandoffSource::Merge { .. }))
                .map(|handoff| handoff.text)
                .collect(),
            queue: packing.queue,
            subthreads: packing.subthreads,
            folder: String::new(),
            attachments: attachments.to_string_lossy().into_owned(),
            is_windows: cfg!(windows),
            work: PackedWork::Chat(SentChat::default()),
            artifacts: packing.artifacts,
            contents,
            thread: packing.thread,
        })?
    };
    // No file here names a secret's own.
    thread.transcript.secret_requests.clear();
    let from = thread.from.label.clone();
    for message in &mut thread.queue {
        for part in &mut message.prompt {
            if let PromptPart::Secret { name, .. } = part {
                *part = PromptPart::Text(format!(
                    "{name} (a secret that stayed on {from}; ask for it again)"
                ));
            }
        }
    }

    // The work gets the room the rest leaves.
    let rest = write_thread(&thread, out).await? + size_of_files(out, 2..=thread.contents.len());
    ensure!(
        rest < MAX_MOVE_BYTES,
        "Its images, files and artifacts are {} MB, and a move takes {} MB at most.",
        rest / (1024 * 1024),
        MAX_MOVE_BYTES / (1024 * 1024)
    );
    let limit = MAX_MOVE_BYTES - rest;
    let work_file = packed_path(out, 1);
    let folder = dunce::canonicalize(&packing.folder).unwrap_or(packing.folder);
    if thread.thread.is_chat() && !work::repository_of_chat(&folder).await {
        let sent = work::pack_chat(folder.clone(), work_file, limit).await?;
        thread.folder = folder.to_string_lossy().into_owned();
        thread.work = PackedWork::Chat(sent);
    } else {
        let sent = work::pack(PackWork {
            id: &packing.id,
            folder: &folder,
            kind: packing.kind,
            checkpoints: &packing.checkpoints,
            have: &packing.have,
            limit,
            bundle: work_file,
        })
        .await?;
        let (top, _) = work::checkout_of(&folder).await?;
        thread.folder = top.to_string_lossy().into_owned();
        thread.work = PackedWork::Git(sent);
    }
    write_thread(&thread, out).await?;

    let out = out.to_path_buf();
    let count = thread.contents.len() + 1;
    let files = tokio::task::spawn_blocking(move || {
        (0..count)
            .map(|file| hashed(&packed_path(&out, file)))
            .collect::<Result<Vec<_>>>()
    })
    .await
    .context("packing the thread")??;
    let sent = match thread.work {
        PackedWork::Git(sent) => Some(sent),
        PackedWork::Chat(_) => None,
    };
    let left = sent.as_ref().map(|sent| LeftFolder {
        path: folder,
        branch: sent.branch.clone(),
        head: sent.head.clone(),
        index_tree: sent.index_tree.clone(),
        tree: sent.tree.clone(),
    });
    Ok(Packed { files, sent, left })
}

async fn write_thread(thread: &PackedThread, out: &Path) -> Result<u64> {
    let json = serde_json::to_vec(thread).context("encoding the thread")?;
    let size = json.len() as u64;
    tokio::fs::write(packed_path(out, 0), json)
        .await
        .context("packing the conversation")?;
    Ok(size)
}

fn size_of_files(out: &Path, files: impl Iterator<Item = usize>) -> u64 {
    files
        .filter_map(|file| std::fs::metadata(packed_path(out, file)).ok())
        .map(|metadata| metadata.len())
        .sum()
}

/// The thread's images and uploaded files, without the thumbnails, which are made again.
fn copy_attachments(directory: &Path, out: &Path, contents: &mut Vec<Contents>) -> Result<()> {
    let mut pending = vec![(directory.to_path_buf(), String::new())];
    while let Some((folder, prefix)) = pending.pop() {
        let entries = match std::fs::read_dir(&folder) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => {
                return Err(error).with_context(|| format!("reading {}", folder.display()));
            }
        };
        for entry in entries {
            let entry = entry?;
            let Some(name) = entry.file_name().to_str().map(str::to_string) else {
                continue;
            };
            let kind = entry.file_type()?;
            if kind.is_dir() {
                if !(prefix.is_empty() && name == "thumbnails") {
                    pending.push((entry.path(), format!("{prefix}{name}/")));
                }
            } else if kind.is_file() && !name.ends_with(".tmp") {
                copy(
                    &entry.path(),
                    out,
                    Contents::Attachment(format!("{prefix}{name}")),
                    contents,
                )?;
            }
        }
    }
    Ok(())
}

/// Every version of the artifacts, with its files and the picks.
fn copy_artifacts(
    folder: &Path,
    artifacts: &[Artifact],
    out: &Path,
    contents: &mut Vec<Contents>,
) -> Result<()> {
    for artifact in artifacts {
        let id = &artifact.id.0;
        let mut pending = vec![
            format!("{id}/pages"),
            format!("{id}/files"),
            format!("{id}/picks"),
        ];
        while let Some(inside) = pending.pop() {
            let entries = match std::fs::read_dir(folder.join(&inside)) {
                Ok(entries) => entries,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                Err(error) => return Err(error).context("reading an artifact"),
            };
            for entry in entries {
                let entry = entry?;
                let Some(name) = entry.file_name().to_str().map(str::to_string) else {
                    continue;
                };
                let inside = format!("{inside}/{name}");
                if entry.file_type()?.is_dir() {
                    pending.push(inside);
                } else {
                    copy(&entry.path(), out, Contents::Artifact(inside), contents)?;
                }
            }
        }
    }
    Ok(())
}

fn copy(path: &Path, out: &Path, what: Contents, contents: &mut Vec<Contents>) -> Result<()> {
    contents.push(what);
    ensure!(
        contents.len() < MAX_FILES,
        "The thread has over {MAX_FILES} files."
    );
    std::fs::copy(path, packed_path(out, contents.len()))
        .with_context(|| format!("copying {}", path.display()))?;
    Ok(())
}

fn hashed(path: &Path) -> Result<PackedFile> {
    let mut file =
        std::fs::File::open(path).with_context(|| format!("reading {}", path.display()))?;
    let mut hash = Sha256::new();
    let mut buffer = vec![0; 1 << 16];
    let mut bytes = 0;
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hash.update(&buffer[..read]);
        bytes += read as u64;
    }
    Ok(PackedFile {
        bytes,
        sha256: hex(&hash.finalize()),
    })
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The first file, on the machine it came to.
pub(crate) fn read_thread(folder: &Path) -> Result<PackedThread> {
    let json = std::fs::read(packed_path(folder, 0)).context("reading the thread it was sent")?;
    serde_json::from_slice(&json).context("reading the thread it was sent")
}

/// Puts a file that came with a thread where its name says, inside `folder`.
pub(crate) fn place(incoming: &Path, file: usize, folder: &Path, name: &str) -> Result<()> {
    let inside = Path::new(name);
    let is_inside = !name.is_empty()
        && inside
            .components()
            .all(|component| matches!(component, Component::Normal(_)));
    if !is_inside {
        bail!("{name} isn't a name for a file");
    }
    let path = folder.join(inside);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("creating {}", parent.display()))?;
    }
    let mut from =
        std::fs::File::open(packed_path(incoming, file)).context("reading a file it was sent")?;
    let mut to = BufWriter::new(
        std::fs::File::create(&path).with_context(|| format!("writing {}", path.display()))?,
    );
    std::io::copy(&mut from, &mut to)
        .and_then(|_| to.flush())
        .and_then(|()| to.get_ref().sync_all())
        .with_context(|| format!("writing {}", path.display()))?;
    Ok(())
}
