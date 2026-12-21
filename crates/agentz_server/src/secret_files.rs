//! The private files secrets go to (design/secrets topics 6, 9 and 11): one owner-only file a
//! value in `secrets/files/` of the data folder, which is `0700`, kept for 24 hours at most,
//! after t3code's `SecretRequests`. A thread's agent reads its file only inside the command
//! that needs it; nothing else of agentZ ever holds the value.
//!
//! `secrets/index.json` (no values) names each file's thread and request (or
//! [`MESSAGE_SECRETS`] for a secret the user added to a message), so archiving or
//! deleting a thread deletes its files, and a sweep at the server's start and every hour deletes
//! those whose time is up and any file it doesn't know.

use std::collections::HashSet;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use anyhow::{Context as _, Result};
use projects::ThreadId;
use serde::{Deserialize, Serialize};
use util::ResultExt as _;

/// How long a file is kept, at most (t3code's).
pub const SECRET_LIFETIME: Duration = Duration::from_secs(24 * 60 * 60);
/// How often overdue files are looked for.
pub const SWEEP_INTERVAL: Duration = Duration::from_secs(60 * 60);
/// The request the files of secrets the user added to messages are indexed under: no request
/// asked for them, and a thread's requests count from 1.
pub const MESSAGE_SECRETS: u64 = 0;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecretFile {
    pub path: PathBuf,
    pub thread_id: ThreadId,
    pub request: u64,
    /// The field it holds (`""` for a single value).
    pub field: String,
    pub deleted_at: SystemTime,
}

#[derive(Default, Serialize, Deserialize)]
struct Index {
    files: Vec<SecretFile>,
}

/// The files and their index, in memory as on disk.
pub struct SecretFiles {
    dir: PathBuf,
    files: Vec<SecretFile>,
}

impl SecretFiles {
    /// Reads the index, making the folders owner-only if they aren't.
    pub fn load(data_dir: &Path) -> Self {
        let dir = data_dir.join("secrets");
        let files = std::fs::read(dir.join("index.json"))
            .ok()
            .and_then(|json| serde_json::from_slice::<Index>(&json).log_err())
            .map(|index| index.files)
            .unwrap_or_default();
        let secret_files = Self { dir, files };
        if secret_files.dir.exists() {
            secret_files.make_folders().log_err();
        }
        secret_files
    }

    fn files_dir(&self) -> PathBuf {
        self.dir.join("files")
    }

    fn make_folders(&self) -> Result<()> {
        for dir in [&self.dir, &self.files_dir()] {
            std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
            #[cfg(unix)]
            std::fs::set_permissions(
                dir,
                <std::fs::Permissions as std::os::unix::fs::PermissionsExt>::from_mode(0o700),
            )?;
        }
        Ok(())
    }

    /// Writes each value to a new owner-only file of the thread's request, and returns the
    /// files by field, kept until the time returned. Nothing is left on failure.
    pub fn write(
        &mut self,
        thread_id: ThreadId,
        request: u64,
        values: &[(String, &str)],
        now: SystemTime,
    ) -> Result<(Vec<(String, PathBuf)>, SystemTime)> {
        self.make_folders()?;
        let deleted_at = now + SECRET_LIFETIME;
        let mut written = Vec::new();
        for (field, value) in values {
            match self.write_one(value) {
                Ok(path) => written.push((field.clone(), path)),
                Err(error) => {
                    for (_, path) in &written {
                        remove(path);
                    }
                    return Err(error);
                }
            }
        }
        self.files
            .extend(written.iter().map(|(field, path)| SecretFile {
                path: path.clone(),
                thread_id,
                request,
                field: field.clone(),
                deleted_at,
            }));
        // Only these files: a thread's message secrets share one request, and the ones
        // added before stay named in messages.
        if let Err(error) = self.save() {
            self.delete_where(|file| written.iter().any(|(_, path)| *path == file.path));
            return Err(error);
        }
        Ok((written, deleted_at))
    }

    /// One value's file, created exclusively with `0600` before anything is written, then
    /// renamed into place, so it's never readable by others nor half written.
    fn write_one(&self, value: &str) -> Result<PathBuf> {
        let name = random_name();
        let path = self.files_dir().join(&name);
        let partial = self.files_dir().join(format!("{name}.partial"));
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let written = options
            .open(&partial)
            .and_then(|mut file| {
                file.write_all(value.as_bytes())?;
                file.sync_all()
            })
            .and_then(|()| std::fs::rename(&partial, &path));
        if let Err(error) = written {
            remove(&partial);
            return Err(error).context("writing a secret's file");
        }
        Ok(path)
    }

    /// Deletes the files that match and drops them from the index, returning the requests
    /// whose files went, by thread.
    pub fn delete_where(&mut self, matches: impl Fn(&SecretFile) -> bool) -> Vec<(ThreadId, u64)> {
        let (gone, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut self.files)
            .into_iter()
            .partition(&matches);
        self.files = kept;
        if gone.is_empty() {
            return Vec::new();
        }
        for file in &gone {
            remove(&file.path);
        }
        self.save().log_err();
        let mut requests: Vec<(ThreadId, u64)> = gone
            .iter()
            .map(|file| (file.thread_id, file.request))
            .collect();
        requests.dedup();
        requests
    }

    /// Deletes the files whose time is up, and any in the folder the index doesn't know (a
    /// crash between writing and indexing, or an index that was lost).
    pub fn sweep(&mut self, now: SystemTime) -> Vec<(ThreadId, u64)> {
        let gone = self.delete_where(|file| file.deleted_at <= now || !file.path.exists());
        let known: HashSet<&Path> = self.files.iter().map(|file| file.path.as_path()).collect();
        if let Ok(entries) = std::fs::read_dir(self.files_dir()) {
            for entry in entries.flatten() {
                let path = entry.path();
                if !known.contains(path.as_path()) {
                    remove(&path);
                }
            }
        }
        gone
    }

    fn save(&self) -> Result<()> {
        let json = serde_json::to_vec_pretty(&Index {
            files: self.files.clone(),
        })?;
        let path = self.dir.join("index.json");
        projects::write_durably(&path, &path.with_extension("json.tmp"), |file| {
            file.write_all(&json)
        })
    }
}

/// 32 random hex digits, so a file's name says nothing and can't be guessed.
fn random_name() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}

fn remove(path: &Path) {
    match std::fs::remove_file(path) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => log::warn!("removing a secret's file: {error}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_are_private_and_go_when_their_time_is_up() {
        let data_dir = tempfile::tempdir().expect("temporary folder");
        let mut files = SecretFiles::load(data_dir.path());
        let now = SystemTime::now();
        let (written, deleted_at) = files
            .write(ThreadId(1), 1, &[("".into(), "hunter2")], now)
            .expect("written");
        let path = &written[0].1;
        assert_eq!(std::fs::read_to_string(path).expect("readable"), "hunter2");
        assert_eq!(deleted_at, now + SECRET_LIFETIME);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode =
                |path: &Path| std::fs::metadata(path).expect("there").permissions().mode() & 0o777;
            assert_eq!(mode(path), 0o600);
            assert_eq!(mode(&data_dir.path().join("secrets/files")), 0o700);
            assert_eq!(mode(&data_dir.path().join("secrets")), 0o700);
        }
        let index =
            std::fs::read_to_string(data_dir.path().join("secrets/index.json")).expect("indexed");
        assert!(!index.contains("hunter2"));
        let stray = data_dir.path().join("secrets/files/stray");
        std::fs::write(&stray, "x").expect("written");

        assert!(files.sweep(now).is_empty());
        assert!(path.exists());
        assert!(!stray.exists());
        assert_eq!(
            SecretFiles::load(data_dir.path()).sweep(now + SECRET_LIFETIME),
            [(ThreadId(1), 1)]
        );
        assert!(!path.exists());
    }
}
