//! Finding a source's history files and reading JSON lines from where the last scan stopped
//! (t3code's `usageTranscriptReader.ts`).

use std::collections::HashSet;
use std::fs::{File, Metadata};
use std::io::{BufRead, BufReader, Read as _, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::scan::TitleRuns;
use super::{FNV_OFFSET, TITLE_RUN_MARKER};

/// What a file was when it was read: one with the same identity is read from the cache.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct FileIdentity {
    pub device: u64,
    pub inode: u64,
    pub size: u64,
    pub modified_ms: i64,
}

impl FileIdentity {
    pub fn of(metadata: &Metadata) -> Self {
        let modified_ms = metadata
            .modified()
            .ok()
            .and_then(|modified| modified.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |since| since.as_millis() as i64);
        let (device, inode) = device_and_inode(metadata);
        Self {
            device,
            inode,
            size: metadata.len(),
            modified_ms,
        }
    }

    /// The same file, though it may have grown.
    pub fn same_file(&self, other: &Self) -> bool {
        self.device == other.device && self.inode == other.inode
    }
}

#[cfg(unix)]
pub(super) fn device_and_inode(metadata: &Metadata) -> (u64, u64) {
    use std::os::unix::fs::MetadataExt as _;
    (metadata.dev(), metadata.ino())
}

#[cfg(not(unix))]
pub(super) fn device_and_inode(_metadata: &Metadata) -> (u64, u64) {
    (0, 0)
}

pub(super) struct Found {
    pub path: PathBuf,
    pub identity: FileIdentity,
}

/// What a walk of a source's folder found.
#[derive(Default)]
pub(super) struct Walked {
    pub files: Vec<Found>,
    /// Folders and files that couldn't be read.
    pub failures: u32,
}

/// The files under `root` that `accept` takes, changed since `since_ms` when `filter_mtime`. Symlinks aren't
/// followed, so a home that links some of the user's folders isn't read through them, and
/// the folders in `skip` (other sources' roots) are left to their own source.
pub(super) fn walk(
    root: &Path,
    since_ms: i64,
    skip: &HashSet<(u64, u64)>,
    title_runs: TitleRuns,
    accept: &dyn Fn(&str) -> bool,
    filter_mtime: bool,
) -> Walked {
    let mut walked = Walked::default();
    let mut folders = vec![(root.to_path_buf(), 0)];
    while let Some((folder, depth)) = folders.pop() {
        let entries = match std::fs::read_dir(&folder) {
            Ok(entries) => entries,
            Err(error) => {
                if error.kind() != std::io::ErrorKind::NotFound {
                    walked.failures += 1;
                }
                continue;
            }
        };
        for entry in entries {
            let Ok(entry) = entry else {
                walked.failures += 1;
                continue;
            };
            let Ok(file_type) = entry.file_type() else {
                walked.failures += 1;
                continue;
            };
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if file_type.is_dir() {
                // A session's folder at the top is named after the folder it worked in.
                if depth == 0 {
                    let title_run = name.contains(TITLE_RUN_MARKER);
                    match title_runs {
                        TitleRuns::Only if !title_run => continue,
                        TitleRuns::Skip if title_run => continue,
                        _ => {}
                    }
                }
                match entry.metadata() {
                    Ok(metadata) if !skip.contains(&device_and_inode(&metadata)) => {
                        folders.push((entry.path(), depth + 1));
                    }
                    Ok(_) => {}
                    Err(_) => walked.failures += 1,
                }
            } else if file_type.is_file()
                && (depth > 0 || title_runs != TitleRuns::Only)
                && accept(&name)
            {
                match entry.metadata() {
                    Ok(metadata) => {
                        let identity = FileIdentity::of(&metadata);
                        if !filter_mtime || identity.modified_ms >= since_ms {
                            walked.files.push(Found {
                                path: entry.path(),
                                identity,
                            });
                        }
                    }
                    Err(_) => walked.failures += 1,
                }
            }
        }
    }
    walked.files.sort_by(|a, b| a.path.cmp(&b.path));
    walked
}

/// Where the next read of a file goes on from: the end of its last complete line, as long as
/// the bytes before it are still those read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Resume {
    pub offset: u64,
    pub guard_len: u32,
    pub guard_hash: u64,
}

/// How many bytes before the resume point must match for a grown file to be read on from
/// it, as t3code's `GUARD_LENGTH`.
const GUARD_LENGTH: u64 = 64;

/// Whether a file read up to `resume` can be read on from there: it's the same file, it only
/// grew, and the bytes before that point are still those read.
pub(super) fn resumable(
    path: &Path,
    identity: &FileIdentity,
    read: &FileIdentity,
    resume: &Resume,
) -> std::io::Result<bool> {
    if !read.same_file(identity)
        || resume.offset == 0
        || resume.offset > identity.size
        || identity.size < read.size
        || is_compressed(path)
    {
        return Ok(false);
    }
    let mut file = File::open(path)?;
    Ok(guard(&mut file, resume.offset, resume.guard_len)? == Some(resume.guard_hash))
}

fn is_compressed(path: &Path) -> bool {
    path.extension().is_some_and(|extension| extension == "zst")
}

/// Reads the complete lines of `path` from `offset` that hold one of `markers`, and returns
/// where to go on from next time. A last line without its newline is still being written, so
/// it's left for the next read; a `.zst` file is finished, so it's read whole and never read
/// on from.
pub(super) fn read_lines(
    path: &Path,
    offset: u64,
    markers: &[&str],
    mut each: impl FnMut(&[u8]),
) -> std::io::Result<Resume> {
    let finders: Vec<_> = markers
        .iter()
        .map(|marker| memchr::memmem::Finder::new(marker.as_bytes()))
        .collect();
    let mut line_of_interest = |line: &[u8]| {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        if finders.iter().any(|finder| finder.find(line).is_some()) {
            each(line);
        }
    };
    let mut file = File::open(path)?;
    let mut line = Vec::new();
    if is_compressed(path) {
        let mut reader = BufReader::new(zstd::stream::read::Decoder::new(file)?);
        loop {
            line.clear();
            if reader.read_until(b'\n', &mut line)? == 0 {
                break;
            }
            let complete = line.strip_suffix(b"\n").unwrap_or(&line);
            line_of_interest(complete);
        }
        return Ok(Resume::default());
    }

    file.seek(SeekFrom::Start(offset))?;
    let mut reader = BufReader::with_capacity(256 * 1024, file);
    let mut offset = offset;
    loop {
        line.clear();
        let read = reader.read_until(b'\n', &mut line)?;
        if read == 0 {
            break;
        }
        let Some(complete) = line.strip_suffix(b"\n") else {
            break;
        };
        line_of_interest(complete);
        offset += read as u64;
    }
    let guard_len = offset.min(GUARD_LENGTH) as u32;
    let guard_hash = guard(reader.get_mut(), offset, guard_len)?.unwrap_or(0);
    Ok(Resume {
        offset,
        guard_len,
        guard_hash,
    })
}

/// A hash of the `length` bytes before `offset`, `None` if they aren't all there.
fn guard(file: &mut File, offset: u64, length: u32) -> std::io::Result<Option<u64>> {
    let length = u64::from(length);
    if length == 0 || length > offset {
        return Ok((length == 0).then_some(0));
    }
    file.seek(SeekFrom::Start(offset - length))?;
    let mut bytes = Vec::with_capacity(length as usize);
    file.take(length).read_to_end(&mut bytes)?;
    if bytes.len() as u64 != length {
        return Ok(None);
    }
    Ok(Some(super::fnv1a(&bytes, FNV_OFFSET)))
}
