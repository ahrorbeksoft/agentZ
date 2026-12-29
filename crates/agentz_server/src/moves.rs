//! What a thread takes to another machine and how it's made there: its folder's work
//! ([`work`]), the package it goes in ([`package`]), the names in its conversation that would
//! mean something else there ([`names`]), making the thread of it ([`import`]) and the
//! decisions about that ([`answers`]). The server's side of a move, with its states and
//! requests, is in `server/thread_moves.rs`.
//!
//! In the data folder: `moves/out/<id>/` holds a thread's packed files while they're sent,
//! `moves/in/<id>/` what arrives, and `moves/answers.json` what was decided of each.

pub(crate) mod answers;
pub(crate) mod arriving;
pub(crate) mod import;
pub(crate) mod names;
pub(crate) mod package;
pub(crate) mod work;

use std::path::{Path, PathBuf};

use agentz_protocol::thread_move::MoveId;
use anyhow::{Context as _, Result};

fn outgoing_root(data_dir: &Path) -> PathBuf {
    data_dir.join("moves").join("out")
}

fn incoming_root(data_dir: &Path) -> PathBuf {
    data_dir.join("moves").join("in")
}

/// The packed files of a thread that leaves. `id` is valid ([`MoveId::is_valid`]).
pub(crate) fn outgoing_folder(data_dir: &Path, id: &MoveId) -> PathBuf {
    outgoing_root(data_dir).join(&id.0)
}

/// What arrives of a thread.
pub(crate) fn incoming_folder(data_dir: &Path, id: &MoveId) -> PathBuf {
    incoming_root(data_dir).join(&id.0)
}

/// Where a packed file is, on either side.
pub(crate) fn packed_path(folder: &Path, file: usize) -> PathBuf {
    folder.join(file.to_string())
}

pub(crate) fn remove_folder(folder: &Path) -> Result<()> {
    match std::fs::remove_dir_all(folder) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error).with_context(|| format!("removing {}", folder.display())),
    }
}

/// What was being sent when the server stopped: nothing asks for it any more.
pub(crate) fn forget_outgoing(data_dir: &Path) -> Result<()> {
    remove_folder(&outgoing_root(data_dir))
}

/// The moves with a folder of what arrived.
pub(crate) fn arrived(data_dir: &Path) -> Vec<MoveId> {
    std::fs::read_dir(incoming_root(data_dir))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| Some(MoveId(entry.file_name().to_str()?.to_string())))
        .filter(MoveId::is_valid)
        .collect()
}
