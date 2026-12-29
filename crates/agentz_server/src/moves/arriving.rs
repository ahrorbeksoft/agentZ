//! What arrives of a thread: its files written as their parts come, each checked against the
//! hash it was sent with as it ends. One writer a move, off the server's loop, so parts are
//! written in the order they came.

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::mpsc;

use agentz_protocol::accounts::AccountId;
use agentz_protocol::agents::AgentId;
use agentz_protocol::thread_move::PackedFile;
use anyhow::{Context as _, Result, ensure};
use base64::Engine as _;
use projects::ProjectId;
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

use super::package::{MAX_FILES, hex};
use super::work::MAX_MOVE_BYTES;
use super::{packed_path, remove_folder};

/// The conversation's own file isn't counted by the machine that packs until it's written.
const ROOM_FOR_THE_REST: u64 = 16 * 1024 * 1024;

/// Where the thread goes, kept beside its files once they're all here.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Destination {
    /// `None` for a chat.
    pub project_id: Option<ProjectId>,
    pub agent_id: AgentId,
    pub account: AccountId,
    pub same_login: bool,
}

/// The mark that everything arrived.
fn destination_path(folder: &Path) -> PathBuf {
    folder.join("destination.json")
}

/// Where a thread that arrived whole goes; `None` for one that didn't.
pub(crate) fn destination(folder: &Path) -> Result<Option<Destination>> {
    projects::read_state(&destination_path(folder))
}

/// A part and what hears how it went: with all of it here, whether everything is.
pub(crate) struct Part {
    pub file: usize,
    pub offset: u64,
    pub data: String,
    pub done: Box<dyn FnOnce(Result<Progress>) + Send>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Progress {
    pub received: u64,
    pub is_complete: bool,
}

/// Makes the folder and starts writing what's sent into it, until the sender is dropped. The
/// folder is the writer's until its thread ends.
pub(crate) fn start(
    folder: PathBuf,
    destination: Destination,
    files: Vec<PackedFile>,
) -> Result<(mpsc::Sender<Part>, std::thread::JoinHandle<()>)> {
    let total = files
        .iter()
        .try_fold(0_u64, |total, file| total.checked_add(file.bytes))
        .unwrap_or(u64::MAX);
    ensure!(
        files.len() >= 2 && files.len() <= MAX_FILES + 1,
        "a thread doesn't come as {} files",
        files.len()
    );
    ensure!(
        total <= MAX_MOVE_BYTES + ROOM_FOR_THE_REST,
        "a move takes {} MB at most",
        MAX_MOVE_BYTES / (1024 * 1024)
    );
    let (sender, parts) = mpsc::channel::<Part>();
    let writer = std::thread::Builder::new()
        .name("thread-arriving".into())
        .spawn(move || {
            let mut writer = Writer {
                folder,
                destination,
                files,
                open: None,
                next: 0,
                received: 0,
            };
            let mut failed = writer.start().err();
            for part in parts {
                let result = match failed.take() {
                    Some(error) => Err(error),
                    None => writer.write(part.file, part.offset, &part.data),
                };
                if let Err(error) = &result {
                    failed = Some(anyhow::anyhow!("{error:#}"));
                }
                (part.done)(result);
            }
        })
        .context("starting to write what arrives")?;
    Ok((sender, writer))
}

struct Writer {
    folder: PathBuf,
    destination: Destination,
    files: Vec<PackedFile>,
    open: Option<(std::fs::File, Sha256, u64)>,
    /// The file being written.
    next: usize,
    received: u64,
}

impl Writer {
    fn start(&mut self) -> Result<()> {
        remove_folder(&self.folder)?;
        std::fs::create_dir_all(&self.folder)
            .with_context(|| format!("creating {}", self.folder.display()))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;

            // A conversation is its owner's to read.
            std::fs::set_permissions(&self.folder, std::fs::Permissions::from_mode(0o700))?;
        }
        self.skip_empty()
    }

    /// Files with nothing in them have no parts.
    fn skip_empty(&mut self) -> Result<()> {
        while self
            .files
            .get(self.next)
            .is_some_and(|file| file.bytes == 0)
        {
            std::fs::File::create(packed_path(&self.folder, self.next))
                .context("writing what arrived")?;
            self.next += 1;
        }
        Ok(())
    }

    fn write(&mut self, file: usize, offset: u64, data: &str) -> Result<Progress> {
        let expected = self.files.get(file).context("there's no such file")?;
        ensure!(file == self.next, "the files came out of order");
        let data = base64::engine::general_purpose::STANDARD
            .decode(data)
            .context("reading what arrived")?;
        let (target, hash, written) = match &mut self.open {
            Some(open) => open,
            None => {
                let target = std::fs::File::create(packed_path(&self.folder, file))
                    .context("writing what arrived")?;
                self.open.insert((target, Sha256::new(), 0))
            }
        };
        ensure!(offset == *written, "the parts came out of order");
        ensure!(
            !data.is_empty() && *written + data.len() as u64 <= expected.bytes,
            "more arrived than was sent"
        );
        target.write_all(&data).context("writing what arrived")?;
        hash.update(&data);
        *written += data.len() as u64;
        self.received += data.len() as u64;
        if *written == expected.bytes {
            target.sync_all().context("writing what arrived")?;
            let arrived = hex(&hash.clone().finalize());
            ensure!(arrived == expected.sha256, "a file arrived changed");
            self.open = None;
            self.next += 1;
            self.skip_empty()?;
        }
        let is_complete = self.next == self.files.len();
        if is_complete {
            let json = serde_json::to_vec(&self.destination).context("encoding")?;
            let path = destination_path(&self.folder);
            projects::write_durably(&path, &path.with_extension("json.tmp"), |file| {
                file.write_all(&json)
            })?;
        }
        Ok(Progress {
            received: self.received,
            is_complete,
        })
    }
}
