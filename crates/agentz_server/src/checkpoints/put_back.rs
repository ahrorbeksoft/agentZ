//! Putting the folder back as a checkpoint has it: Revert, Undo Revert and Edit from Here.
//!
//! Only what differs between the folder now and the checkpoint is written or deleted, by
//! comparing their trees rather than with the user's index, where every uncommitted file would
//! count as changed, and only what the turns changed: files they left alone keep their dates and
//! line endings, and what was changed by hand after them or between them stays. What a
//! checkpoint doesn't hold isn't lost for that: a file git ignored when it was taken, one git
//! couldn't add to it, and a submodule's or other repository's uncommitted files all stay.
//! When a file can't be written, the ones already changed go back.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};
use util::ResultExt as _;

use super::{Checkpoints, INDEX_CONFIG, PrivateIndex, Snapshot};
use crate::git::{git, git_output, git_with_input};

/// A diff's mode for a side that doesn't have the file.
const NO_FILE: &str = "000000";
/// A diff's mode for another repository's commit: a submodule, or one nested in the folder.
const REPOSITORY: &str = "160000";

/// Compares two trees of the folder, by paths from it.
const DIFF_TREES: [&str; 5] = ["diff-tree", "-r", "--no-renames", "--relative", "-z"];

/// Why the files couldn't be put back.
pub(super) struct Failed {
    pub(super) error: anyhow::Error,
    /// Whether the files changed before that are as they were.
    pub(super) is_undone: bool,
}

/// What has to change for the folder to be as a checkpoint has it, by paths from the folder.
#[derive(Default)]
struct Changes {
    /// Files the checkpoint doesn't have.
    remove: Vec<Vec<u8>>,
    /// Files it has, and other repositories' folders.
    write: Vec<Vec<u8>>,
    /// Files among those to write, which would take the place of a folder's.
    files: Vec<Vec<u8>>,
}

impl Checkpoints {
    /// Puts the folder, which is as `now` has it, back as `target` does, or with `only` just
    /// those files. Nothing stays staged, and `HEAD` stays where it is.
    pub(super) async fn put_back(
        &self,
        now: &Snapshot,
        target: &Snapshot,
        only: Option<&HashSet<Vec<u8>>>,
    ) -> std::result::Result<(), Failed> {
        let Err(error) = self.change_files(now, target, only).await else {
            // The files are back whatever the index says of them.
            self.unstage().await.log_err();
            return Ok(());
        };
        let undone = async {
            let partly = self
                .snapshot(Some(&now.tree))
                .await?
                .context("the checkout became sparse")?;
            self.change_files(&partly, now, None).await
        };
        let is_undone = match undone.await {
            Ok(()) => true,
            Err(undoing) => {
                log::error!(
                    "failed to undo a revert that failed in {}: {undoing:#}",
                    self.cwd.display()
                );
                false
            }
        };
        Err(Failed { error, is_undone })
    }

    /// The files that differ between two trees of the folder.
    pub(super) async fn differing(&self, from: &str, to: &str) -> Result<HashSet<Vec<u8>>> {
        let mut args = Vec::from(DIFF_TREES);
        args.extend(["--name-only", from, to]);
        let names = git_with_input(&self.cwd, &args, &[], &[]).await?;
        Ok(names
            .split(|byte| *byte == 0)
            .filter(|name| !name.is_empty())
            .map(<[u8]>::to_vec)
            .collect())
    }

    /// The files [`Self::put_back`] would change, by name.
    pub(super) async fn to_put_back(
        &self,
        now: &Snapshot,
        target: &Snapshot,
        only: Option<&HashSet<Vec<u8>>>,
    ) -> Result<Vec<String>> {
        let changes = self.changes(now, target, only).await?;
        Ok(names(changes.remove.iter().chain(&changes.write)))
    }

    async fn change_files(
        &self,
        now: &Snapshot,
        target: &Snapshot,
        only: Option<&HashSet<Vec<u8>>>,
    ) -> Result<()> {
        let changes = self.changes(now, target, only).await?;
        let folder = self.cwd.clone();
        let Changes {
            remove,
            write,
            files,
        } = changes;
        tokio::task::spawn_blocking(move || make_room(&folder, &remove, &files))
            .await
            .context("removing files")??;
        if write.is_empty() {
            return Ok(());
        }
        let index = PrivateIndex::new(&self.repository().await?.common_dir);
        let env = index.env();
        let mut read_tree = Vec::from(INDEX_CONFIG);
        read_tree.extend(["read-tree", &target.tree]);
        git(&self.cwd, &read_tree, &env).await?;
        let mut checkout = Vec::from(INDEX_CONFIG);
        checkout.extend(["checkout-index", "--force", "-z", "--stdin"]);
        git_with_input(&self.cwd, &checkout, &env, &lines_of(&write)).await?;
        Ok(())
    }

    async fn changes(
        &self,
        now: &Snapshot,
        target: &Snapshot,
        only: Option<&HashSet<Vec<u8>>>,
    ) -> Result<Changes> {
        let mut args = Vec::from(DIFF_TREES);
        args.extend(["--raw", &now.tree, &target.tree]);
        let differing = git_with_input(&self.cwd, &args, &[], &[]).await?;
        let mut changes = Changes::default();
        let mut fields = differing.split(|byte| *byte == 0);
        while let (Some(modes), Some(path)) = (fields.next(), fields.next()) {
            let modes = String::from_utf8_lossy(modes);
            let (Some(before), Some(after)) = (modes.get(1..7), modes.get(8..14)) else {
                anyhow::bail!("git diff-tree printed {modes:?}");
            };
            // Neither side is sure of what's left out, so that stays as it is.
            if now.leaves_out(path)
                || target.leaves_out(path)
                || only.is_some_and(|only| !only.contains(path))
            {
                continue;
            }
            if after != NO_FILE {
                changes.write.push(path.to_vec());
                if after != REPOSITORY {
                    changes.files.push(path.to_vec());
                }
            } else if before != REPOSITORY {
                changes.remove.push(path.to_vec());
            }
        }
        let ignored = self.ignored_at(target, &changes.remove).await?;
        changes.remove.retain(|path| !ignored.contains(path));
        Ok(changes)
    }

    /// The files among `paths` that git ignored by the `.gitignore` files `target` has, those
    /// above the folder included: the checkpoint can't say what they held, or that they were
    /// there (t3code's `listIgnoredAtCheckpoint`). The user's own ignore settings count as they
    /// are now, as no checkpoint has them.
    async fn ignored_at(&self, target: &Snapshot, paths: &[Vec<u8>]) -> Result<HashSet<Vec<u8>>> {
        if paths.is_empty() {
            return Ok(HashSet::new());
        }
        let location = git(
            &self.cwd,
            &["rev-parse", "--absolute-git-dir", "--show-prefix"],
            &[],
        )
        .await?;
        let mut location = location.lines();
        let git_dir = location.next().context("git named no folder")?.to_string();
        let prefix = location.next().unwrap_or_default().to_string();

        // An empty working tree with the checkpoint's `.gitignore` files alone, which git
        // reads there.
        let rules = tempfile::tempdir().context("creating a folder for the ignore rules")?;
        let folders: BTreeSet<Vec<u8>> = paths
            .iter()
            .flat_map(|path| {
                let path = [prefix.as_bytes(), path].concat();
                let ends: Vec<usize> = (0..path.len()).filter(|at| path[*at] == b'/').collect();
                std::iter::once(Vec::new()).chain(
                    ends.into_iter()
                        .map(|end| path[..=end].to_vec())
                        .collect::<Vec<_>>(),
                )
            })
            // One request a line.
            .filter(|folder| !folder.contains(&b'\n'))
            .collect();
        let requests: Vec<u8> = folders
            .iter()
            .flat_map(|folder| [target.tree.as_bytes(), b":", folder, b".gitignore\n"].concat())
            .collect();
        let found = git_with_input(&self.cwd, &["cat-file", "--batch"], &[], &requests).await?;
        for (folder, text) in folders.iter().zip(batch_blobs(&found, folders.len())?) {
            let Some(text) = text else {
                continue;
            };
            let folder = rules.path().join(path_of(folder));
            std::fs::create_dir_all(&folder)?;
            std::fs::write(folder.join(".gitignore"), text)?;
        }

        // `./` keeps a name from being read as one of git's patterns.
        let named: BTreeMap<Vec<u8>, &Vec<u8>> = paths
            .iter()
            .map(|path| ([b"./", prefix.as_bytes(), path].concat(), path))
            .collect();
        let asked: Vec<Vec<u8>> = named.keys().cloned().collect();
        let work_tree = rules.path().to_string_lossy().into_owned();
        let output = git_output(
            rules.path(),
            &["check-ignore", "-z", "--stdin", "--no-index"],
            &[("GIT_DIR", &git_dir), ("GIT_WORK_TREE", &work_tree)],
            Some(&lines_of(&asked)),
        )
        .await?;
        // 1 says that none is.
        anyhow::ensure!(
            matches!(output.status.code(), Some(0 | 1)),
            "git check-ignore failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
        Ok(output
            .stdout
            .split(|byte| *byte == 0)
            .filter_map(|name| named.get(name).map(|path| path.to_vec()))
            .collect())
    }

    /// Takes everything out of the user's index that `HEAD` doesn't have, as the turns may have
    /// staged what's gone.
    async fn unstage(&self) -> Result<()> {
        let has_head = self.repository().await?.head.is_some();
        // A submodule's files are its own, whatever the user has git do with them.
        let mut args = vec!["-c", "submodule.recurse=false"];
        if has_head {
            args.extend(["reset", "--quiet", "--", "."]);
        } else {
            args.extend([
                "rm",
                "-r",
                "--force",
                "--quiet",
                "--cached",
                "--ignore-unmatch",
                "--",
                ".",
            ]);
        }
        git(&self.cwd, &args, &[]).await?;
        Ok(())
    }
}

/// Deletes `remove`, with the folders that leaves empty, and refuses to go on where one of
/// `files` would take the place of a folder that still holds something: what's ignored or
/// another repository's in there is in no checkpoint.
fn make_room(folder: &Path, remove: &[Vec<u8>], files: &[Vec<u8>]) -> Result<()> {
    let mut emptied = BTreeSet::new();
    for path in remove {
        let path = path_of(path);
        // Git for Windows takes what's behind a junction for the folder's own.
        if is_behind_a_link(folder, &path) {
            continue;
        }
        let file = folder.join(&path);
        match remove_file(&file) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                return Err(error).with_context(|| format!("removing {}", file.display()));
            }
            _ => {}
        }
        emptied.extend(
            path.ancestors()
                .skip(1)
                .filter(|parent| !parent.as_os_str().is_empty())
                .map(Path::to_path_buf),
        );
    }
    // The deepest first. One that isn't empty stays, as this fails.
    for parent in emptied.iter().rev() {
        std::fs::remove_dir(folder.join(parent)).ok();
    }
    for path in files {
        let path = path_of(path);
        let place = folder.join(&path);
        let is_folder = place
            .symlink_metadata()
            .is_ok_and(|metadata| metadata.is_dir());
        anyhow::ensure!(
            !is_folder || remove_empty_folders(&place).is_ok(),
            "{} is a folder now, with files no checkpoint has",
            path.display()
        );
    }
    Ok(())
}

/// Removes the folder with the empty ones in it, which no checkpoint tells of, and fails if it
/// holds anything else.
fn remove_empty_folders(folder: &Path) -> std::io::Result<()> {
    for entry in std::fs::read_dir(folder)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            remove_empty_folders(&entry.path())?;
        }
    }
    std::fs::remove_dir(folder)
}

fn remove_file(file: &Path) -> std::io::Result<()> {
    let removed = std::fs::remove_file(file);
    // Windows removes a link to a folder as a folder.
    if cfg!(windows)
        && removed.is_err()
        && file
            .symlink_metadata()
            .is_ok_and(|metadata| metadata.file_type().is_symlink())
    {
        return std::fs::remove_dir(file);
    }
    removed
}

/// Whether a folder on the way to `path` in `folder` is a link, or a junction on Windows.
pub(super) fn is_behind_a_link(folder: &Path, path: &Path) -> bool {
    path.ancestors()
        .skip(1)
        .filter(|parent| !parent.as_os_str().is_empty())
        .any(|parent| {
            folder
                .join(parent)
                .symlink_metadata()
                .is_ok_and(|metadata| metadata.file_type().is_symlink())
        })
}

/// The path as git prints it with `-z`: its bytes.
#[cfg(unix)]
pub(super) fn path_of(path: &[u8]) -> PathBuf {
    use std::os::unix::ffi::OsStrExt as _;

    PathBuf::from(std::ffi::OsStr::from_bytes(path))
}

/// The path as git prints it with `-z`: UTF-8 on Windows.
#[cfg(not(unix))]
pub(super) fn path_of(path: &[u8]) -> PathBuf {
    PathBuf::from(String::from_utf8_lossy(path).into_owned())
}

/// Paths to show, by name.
pub(super) fn names<'a>(paths: impl IntoIterator<Item = &'a Vec<u8>>) -> Vec<String> {
    let names: BTreeSet<String> = paths
        .into_iter()
        .map(|path| String::from_utf8_lossy(path).into_owned())
        .collect();
    names.into_iter().collect()
}

/// Paths as a git command reads them with `-z`, each ended by a zero byte.
pub(super) fn lines_of(paths: &[Vec<u8>]) -> Vec<u8> {
    paths
        .iter()
        .flat_map(|path| [path, &b"\0"[..]].concat())
        .collect()
}

/// What `git cat-file --batch` printed for `count` requests: each blob, or `None` for one the
/// tree doesn't have.
fn batch_blobs(mut output: &[u8], count: usize) -> Result<Vec<Option<&[u8]>>> {
    let mut blobs = Vec::new();
    while blobs.len() < count {
        let end = output
            .iter()
            .position(|byte| *byte == b'\n')
            .context("git cat-file ended early")?;
        let header = String::from_utf8_lossy(&output[..end]);
        output = &output[end + 1..];
        if header.ends_with(" missing") {
            blobs.push(None);
            continue;
        }
        let mut fields = header.rsplit(' ');
        let size: usize = fields.next().unwrap_or_default().parse()?;
        anyhow::ensure!(output.len() > size, "git cat-file ended early");
        blobs.push((fields.next() == Some("blob")).then_some(&output[..size]));
        output = &output[size + 1..];
    }
    Ok(blobs)
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};
    use std::time::{Duration, SystemTime};

    use agent_thread::TurnPoint;
    use agentz_protocol::diff::DiffScope;
    use projects::ThreadId;

    use super::super::Checkpoints;
    use super::super::tests::{repository, run};

    fn read(path: &Path) -> String {
        std::fs::read_to_string(path).unwrap_or_else(|error| format!("{}: {error}", path.display()))
    }

    fn write(path: PathBuf, text: &str) {
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("a folder");
        std::fs::write(path, text).expect("a file");
    }

    fn checkpoints(cwd: &Path) -> Checkpoints {
        Checkpoints::new(cwd.to_path_buf(), "mac", ThreadId(1))
    }

    /// Puts the files back both ways: Revert, and Edit from Here of the turn's message, the
    /// only one.
    async fn put_back(checkpoints: &Checkpoints, by_edit: bool) {
        if by_edit {
            checkpoints.restore_message(0).await.expect("puts back");
        } else {
            checkpoints
                .restore(DiffScope::LatestTurn)
                .await
                .expect("reverts");
        }
    }

    async fn start(checkpoints: &Checkpoints) {
        checkpoints
            .on_turn(TurnPoint::Starting { message: Some(0) })
            .await;
    }

    /// A file git ignored as the turn started isn't in its checkpoint, so nothing could bring it
    /// back: it stays however far the turn took it in, wherever the rule was.
    #[tokio::test]
    async fn files_ignored_at_the_checkpoint_stay() {
        #[derive(Clone, Copy, Debug, PartialEq)]
        enum Turn {
            DropsTheRule,
            Stages,
            Commits,
            CommitsPastTheRule,
        }
        for by_edit in [false, true] {
            for in_a_subfolder in [false, true] {
                for turn in [
                    Turn::DropsTheRule,
                    Turn::Stages,
                    Turn::Commits,
                    Turn::CommitsPastTheRule,
                ] {
                    let case = format!("edit {by_edit}, subfolder {in_a_subfolder}, {turn:?}");
                    let repository = repository().await;
                    let root = repository.path();
                    let cwd = if in_a_subfolder {
                        root.join("app")
                    } else {
                        root.to_path_buf()
                    };
                    write(cwd.join("main.rs"), "one\n");
                    write(root.join(".gitignore"), ".env\n/app/secrets/\n");
                    run(root, &["add", "."]).await;
                    run(root, &["commit", "-q", "-m", "second"]).await;
                    write(cwd.join(".env"), "KEY=1\n");
                    write(root.join("app/secrets/key"), "secret\n");

                    let checkpoints = checkpoints(&cwd);
                    start(&checkpoints).await;
                    write(cwd.join("new.rs"), "new\n");
                    if turn != Turn::CommitsPastTheRule {
                        write(root.join(".gitignore"), "\n");
                    }
                    match turn {
                        Turn::DropsTheRule => {}
                        Turn::Stages => {
                            run(root, &["add", "-A"]).await;
                        }
                        Turn::Commits | Turn::CommitsPastTheRule => {
                            run(root, &["add", "-A", "-f"]).await;
                            run(root, &["commit", "-q", "-m", "all of it"]).await;
                        }
                    }
                    checkpoints.on_turn(TurnPoint::Ended).await;

                    put_back(&checkpoints, by_edit).await;
                    assert_eq!(read(&cwd.join(".env")), "KEY=1\n", "{case}");
                    assert_eq!(read(&root.join("app/secrets/key")), "secret\n", "{case}");
                    assert!(!cwd.join("new.rs").exists(), "{case}");
                    assert_eq!(read(&cwd.join("main.rs")), "one\n", "{case}");
                    if !in_a_subfolder {
                        assert!(read(&root.join(".gitignore")).contains(".env"), "{case}");
                    }
                }
            }
        }
    }

    /// A file the turn made git ignore is in no checkpoint of what came after, so the undo
    /// keeps what it held.
    #[tokio::test]
    async fn undoing_brings_back_a_file_the_turn_had_git_ignore() {
        let repository = repository().await;
        let cwd = repository.path();
        write(cwd.join("notes.txt"), "before\n");
        let checkpoints = checkpoints(cwd);
        start(&checkpoints).await;
        write(cwd.join("notes.txt"), "after\n");
        write(cwd.join(".gitignore"), "notes.txt\n");
        checkpoints.on_turn(TurnPoint::Ended).await;
        put_back(&checkpoints, false).await;
        assert_eq!(read(&cwd.join("notes.txt")), "before\n");
        checkpoints.undo_restore(false).await.expect("undoes it");
        assert_eq!(read(&cwd.join("notes.txt")), "after\n");
        assert_eq!(read(&cwd.join(".gitignore")), "notes.txt\n");
    }

    /// A checkpoint holds a submodule's commit alone, so its uncommitted edits stay even where
    /// the user has git go into submodules.
    #[tokio::test]
    async fn a_submodules_edits_stay() {
        for by_edit in [false, true] {
            let library = repository().await;
            let repository = repository().await;
            let cwd = repository.path();
            let library = library.path().to_string_lossy().into_owned();
            let add = ["submodule", "--quiet", "add", library.as_str(), "library"];
            let mut args = vec!["-c", "protocol.file.allow=always"];
            args.extend(add);
            run(cwd, &args).await;
            run(cwd, &["commit", "-q", "-m", "library"]).await;
            run(cwd, &["config", "submodule.recurse", "true"]).await;
            write(cwd.join("library/README.md"), "mine\n");

            let checkpoints = checkpoints(cwd);
            start(&checkpoints).await;
            write(cwd.join("README.md"), "changed\n");
            checkpoints.on_turn(TurnPoint::Ended).await;
            put_back(&checkpoints, by_edit).await;
            assert_eq!(read(&cwd.join("README.md")), "one\ntwo\n");
            assert_eq!(read(&cwd.join("library/README.md")), "mine\n");
        }
    }

    /// Files the turn didn't touch aren't written again: a build would run again for them, and
    /// git's line-ending settings would change what they hold.
    #[tokio::test]
    async fn files_the_turn_left_alone_are_left_alone() {
        for by_edit in [false, true] {
            let repository = repository().await;
            let cwd = repository.path();
            run(cwd, &["config", "core.autocrlf", "input"]).await;
            let past = SystemTime::UNIX_EPOCH + Duration::from_secs(1_600_000_000);
            write(cwd.join("README.md"), "edited\n");
            write(cwd.join("windows.txt"), "one\r\ntwo\r\n");
            std::fs::create_dir(cwd.join("empty")).expect("a folder");
            for name in ["README.md", "windows.txt"] {
                std::fs::File::options()
                    .write(true)
                    .open(cwd.join(name))
                    .and_then(|file| file.set_modified(past))
                    .expect("dates it");
            }
            let checkpoints = checkpoints(cwd);
            start(&checkpoints).await;
            write(cwd.join("made/here/new.txt"), "new\n");
            checkpoints.on_turn(TurnPoint::Ended).await;
            put_back(&checkpoints, by_edit).await;
            for (name, text) in [("README.md", "edited\n"), ("windows.txt", "one\r\ntwo\r\n")] {
                assert_eq!(read(&cwd.join(name)), text);
                let modified = std::fs::metadata(cwd.join(name)).and_then(|file| file.modified());
                assert_eq!(modified.expect("a date"), past, "{name}");
            }
            assert!(!cwd.join("made").exists(), "with the folders it needed");
            assert!(cwd.join("empty").exists());
        }
    }

    /// A file that became a folder, a folder that became a file, and names git would read as
    /// patterns, which Windows takes for no file.
    #[cfg(unix)]
    #[tokio::test]
    async fn files_and_folders_trade_places_back() {
        let repository = repository().await;
        let cwd = repository.path();
        write(cwd.join("file"), "file\n");
        write(cwd.join("folder/inside"), "inside\n");
        write(cwd.join("odd :name*"), "odd\n");
        let checkpoints = checkpoints(cwd);
        start(&checkpoints).await;
        std::fs::remove_file(cwd.join("file")).expect("removed");
        write(cwd.join("file/inside"), "new\n");
        std::fs::create_dir_all(cwd.join("file/empty/too")).expect("folders");
        std::fs::remove_dir_all(cwd.join("folder")).expect("removed");
        write(cwd.join("folder"), "new\n");
        std::fs::remove_file(cwd.join("odd :name*")).expect("removed");
        write(cwd.join(":(top)new"), "new\n");
        checkpoints.on_turn(TurnPoint::Ended).await;
        put_back(&checkpoints, false).await;
        assert_eq!(read(&cwd.join("file")), "file\n");
        assert_eq!(read(&cwd.join("folder/inside")), "inside\n");
        assert_eq!(read(&cwd.join("odd :name*")), "odd\n");
        assert!(!cwd.join(":(top)new").exists());
        checkpoints.undo_restore(false).await.expect("undoes it");
        assert_eq!(read(&cwd.join("file/inside")), "new\n");
        assert_eq!(read(&cwd.join("folder")), "new\n");
        assert!(!cwd.join("odd :name*").exists());
    }

    /// One folder git can't add, a repository with no commit yet, costs the thread's turns
    /// nothing else, and what no checkpoint holds isn't deleted.
    #[tokio::test]
    async fn a_folder_git_cant_add_is_left_out_and_left_alone() {
        let repository = repository().await;
        let cwd = repository.path();
        write(cwd.join("nested/notes.txt"), "mine\n");
        run(&cwd.join("nested"), &["init", "-q"]).await;
        std::fs::create_dir(cwd.join("empty")).expect("a folder");
        let checkpoints = checkpoints(cwd);
        start(&checkpoints).await;
        write(cwd.join("new.txt"), "new\n");
        write(cwd.join("empty/new.txt"), "new\n");
        // Git can add its files now, which the checkpoint before doesn't have.
        std::fs::remove_dir_all(cwd.join("nested/.git")).expect("removed");
        checkpoints.on_turn(TurnPoint::Ended).await;
        assert_eq!(checkpoints.latest().await.expect("the turns"), Some(1));
        put_back(&checkpoints, false).await;
        assert!(!cwd.join("new.txt").exists());
        assert!(!cwd.join("empty/new.txt").exists(), "an empty folder isn't");
        assert_eq!(read(&cwd.join("nested/notes.txt")), "mine\n");
    }

    /// When git can't write one of the files, those already changed go back as they were.
    /// When they can't, what they held stays for Undo Revert.
    #[tokio::test]
    async fn a_revert_that_fails_halfway_loses_nothing() {
        let repository = repository().await;
        let cwd = repository.path();
        run(cwd, &["config", "filter.broken.required", "true"]).await;
        run(cwd, &["config", "filter.broken.clean", "cat"]).await;
        run(cwd, &["config", "filter.broken.smudge", "false"]).await;
        write(cwd.join(".gitattributes"), "*.asset filter=broken\n");
        write(cwd.join("gone.asset"), "asset\n");
        let checkpoints = checkpoints(cwd);
        start(&checkpoints).await;
        std::fs::remove_file(cwd.join("gone.asset")).expect("removed");
        write(cwd.join("README.md"), "changed\n");
        write(cwd.join("made.txt"), "made\n");
        checkpoints.on_turn(TurnPoint::Ended).await;

        assert!(checkpoints.restore(DiffScope::LatestTurn).await.is_err());
        assert_eq!(read(&cwd.join("README.md")), "changed\n");
        assert_eq!(read(&cwd.join("made.txt")), "made\n");
        assert_eq!(checkpoints.latest().await.expect("the turns"), Some(1));
        assert!(!undo_is_kept(&checkpoints).await);

        // One that must be written both ways can't come back while the filter is broken.
        for text in ["one\n", "two\n"] {
            checkpoints
                .on_turn(TurnPoint::Starting { message: None })
                .await;
            write(cwd.join("made.asset"), text);
            checkpoints.on_turn(TurnPoint::Ended).await;
        }
        assert!(checkpoints.restore(DiffScope::LatestTurn).await.is_err());
        assert!(undo_is_kept(&checkpoints).await);
        run(cwd, &["config", "filter.broken.smudge", "cat"]).await;
        checkpoints.undo_restore(false).await.expect("undoes it");
        assert_eq!(read(&cwd.join("made.asset")), "two\n");
        assert_eq!(checkpoints.latest().await.expect("the turns"), Some(3));
    }

    async fn undo_is_kept(checkpoints: &Checkpoints) -> bool {
        checkpoints
            .diff(DiffScope::LatestTurn)
            .await
            .expect("a diff")
            .undo_revert
    }
}
