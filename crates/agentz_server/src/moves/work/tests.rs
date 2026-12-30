//! Work sent between two clones of one repository, with no way to reach its remote.

mod back;

use std::path::{Path, PathBuf};

use agent_thread::TurnPoint;
use agentz_protocol::diff::{DiffScope, DiffStatus};
use agentz_protocol::thread_move::{BranchTaken, MoveId, MoveNote, MovedFrom, MovedMachine};
use projects::{ThreadId, WorkspaceKind};

use super::*;
use crate::checkpoints::Checkpoints;
use crate::workspaces;

const TITLE_BRANCH: &str = "agentz/rename-cart-lines";
const HERE: &str = "machine-here";
const THERE: &str = "machine-there";
const THREAD_HERE: ThreadId = ThreadId(3);
const THREAD_THERE: ThreadId = ThreadId(8);

async fn run(cwd: &Path, args: &[&str]) -> String {
    let env = [
        ("GIT_AUTHOR_NAME", "test"),
        ("GIT_AUTHOR_EMAIL", "test@example.com"),
        ("GIT_COMMITTER_NAME", "test"),
        ("GIT_COMMITTER_EMAIL", "test@example.com"),
    ];
    git(cwd, args, &env).await.expect("git runs")
}

fn write(folder: &Path, file: &str, text: &str) {
    let path = folder.join(file);
    std::fs::create_dir_all(path.parent().expect("a folder")).expect("folders");
    std::fs::write(path, text).expect("a file");
}

fn read(folder: &Path, file: &str) -> Option<String> {
    std::fs::read_to_string(folder.join(file)).ok()
}

async fn status(folder: &Path) -> String {
    run(folder, &["status", "--porcelain", "--untracked-files=all"]).await
}

/// Two machines' clones of a repository whose remote is gone since.
struct Clones {
    root: tempfile::TempDir,
    here: PathBuf,
    there: PathBuf,
    data_there: PathBuf,
}

impl Clones {
    async fn new() -> Self {
        let root = tempfile::tempdir().expect("temp dir");
        let folder = dunce::canonicalize(root.path()).expect("resolves");
        let origin = folder.join("origin");
        std::fs::create_dir_all(&origin).expect("create");
        run(&origin, &["init", "-q", "-b", "main"]).await;
        write(&origin, ".gitignore", ".env\nnode_modules/\n*.log\n");
        write(&origin, "src/cart.ts", "export const lines = 1\n");
        write(&origin, "src/old.ts", "old\n");
        write(&origin, "src/renamed.ts", "one\ntwo\nthree\nfour\nfive\n");
        write(&origin, "web/app.ts", "app\n");
        run(&origin, &["add", "-A"]).await;
        run(&origin, &["commit", "-q", "-m", "Start"]).await;
        let (here, there) = (folder.join("here/shop"), folder.join("there/shop"));
        for clone in [&here, &there] {
            std::fs::create_dir_all(clone.parent().expect("a parent")).expect("create");
            let clone = clone.to_string_lossy().into_owned();
            run(&folder, &["clone", "-q", &origin.to_string_lossy(), &clone]).await;
            // A merge names who makes it before it finds a conflict.
            for (key, value) in [("user.name", "test"), ("user.email", "test@example.com")] {
                run(Path::new(&clone), &["config", key, value]).await;
            }
        }
        std::fs::remove_dir_all(&origin).expect("the remote goes");
        Self {
            data_there: folder.join("data"),
            root,
            here,
            there,
        }
    }

    fn bundle(&self) -> PathBuf {
        self.root.path().join("work.bundle")
    }

    async fn pack(&self, folder: &Path, kind: WorkspaceKind) -> Result<SentWork> {
        let have = has_commits(&self.there, &offered_commits(folder).await?).await?;
        pack(PackWork {
            id: &move_id(),
            folder,
            kind,
            checkpoints: &Checkpoints::new(folder.to_path_buf(), HERE, THREAD_HERE),
            have: &have,
            limit: MAX_MOVE_BYTES,
            bundle: self.bundle(),
        })
        .await
    }

    async fn apply(&self, sent: &SentWork, fail_at: Option<&'static str>) -> Result<Applied> {
        apply(ApplyWork {
            id: &move_id(),
            repo: &self.there,
            data_dir: &self.data_there,
            sent,
            bundle: &self.bundle(),
            title_branch: TITLE_BRANCH,
            not_again: &[],
            back: None,
            checkpoints: &|folder| Checkpoints::new(folder, THERE, THREAD_THERE),
            note_undo: &|_| Ok(()),
            fail_at,
            copies_in_full: true,
        })
        .await
    }

    async fn send(&self, folder: &Path) -> Applied {
        let sent = self
            .pack(folder, WorkspaceKind::Worktree)
            .await
            .expect("packs");
        self.apply(&sent, None).await.expect("applies")
    }

    /// Everything of the target's repository a failed move must leave alone.
    async fn target_state(&self) -> (String, String, String, Vec<PathBuf>) {
        let mut folders: Vec<PathBuf> = Vec::new();
        for kind in ["worktrees/shop", "pastures/shop"] {
            for entry in std::fs::read_dir(self.data_there.join(kind))
                .into_iter()
                .flatten()
                .flatten()
            {
                folders.push(entry.path());
            }
        }
        (
            run(&self.there, &["for-each-ref"]).await,
            run(&self.there, &["worktree", "list"]).await,
            status(&self.there).await,
            folders,
        )
    }
}

fn move_id() -> MoveId {
    MoveId("0123456789abcdef0123456789abcdef".into())
}

/// Commits nobody else has, and every kind of change on top of them.
async fn make_a_mess(folder: &Path) {
    write(folder, "src/pay.ts", "pay\n");
    run(folder, &["add", "-A"]).await;
    run(folder, &["commit", "-q", "-m", "Pay"]).await;
    write(folder, "src/pay.ts", "pay\nmore\n");
    run(folder, &["commit", "-q", "-am", "Pay more"]).await;
    write(folder, "src/cart.ts", "export const lines = 2\n");
    run(folder, &["add", "src/cart.ts"]).await;
    write(folder, "src/cart.ts", "export const lines = 3\n");
    write(folder, "src/staged.ts", "staged\n");
    run(folder, &["add", "src/staged.ts"]).await;
    run(folder, &["rm", "-q", "src/old.ts"]).await;
    run(folder, &["mv", "src/renamed.ts", "src/moved.ts"]).await;
    std::fs::remove_file(folder.join("web/app.ts")).expect("deletes");
    write(folder, "notes and more.md", "new, with spaces\r\n");
    write(folder, "forced.log", "forced\n");
    run(folder, &["add", "-f", "forced.log"]).await;
    write(folder, "ignored.log", "ignored\n");
    write(folder, ".env", "TOKEN=secret\n");
    write(folder, "node_modules/dep/index.js", "dep\n");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;

        write(folder, "run.sh", "#!/bin/sh\n");
        std::fs::set_permissions(
            folder.join("run.sh"),
            std::fs::Permissions::from_mode(0o755),
        )
        .expect("chmod");
        std::os::unix::fs::symlink("src/cart.ts", folder.join("link")).expect("a link");
    }
}

async fn turn(checkpoints: &Checkpoints, entry: usize, change: impl FnOnce()) {
    checkpoints
        .on_turn(TurnPoint::Starting {
            message: Some(entry),
        })
        .await;
    change();
    checkpoints.on_turn(TurnPoint::Ended).await;
}

#[tokio::test]
async fn a_messy_folder_arrives_as_it_was() {
    let clones = Clones::new().await;
    let here = &clones.here;
    run(here, &["switch", "-q", "-c", "cart"]).await;
    let checkpoints = Checkpoints::new(here.clone(), HERE, THREAD_HERE);
    turn(&checkpoints, 0, || write(here, "src/cart.ts", "turn 1\n")).await;
    turn(&checkpoints, 2, || write(here, "src/new.ts", "turn 2\n")).await;
    make_a_mess(here).await;
    let before = (status(here).await, run(here, &["for-each-ref"]).await);

    let Applied {
        workspace, note, ..
    } = clones.send(here).await;

    assert_eq!(note, None);
    assert_eq!(workspace.branch.as_deref(), Some("cart"));
    assert_eq!(workspace.kind, WorkspaceKind::Worktree);
    let there = &workspace.path;
    assert_eq!(status(there).await, status(here).await);
    assert_eq!(
        run(there, &["log", "--format=%H %s"]).await,
        run(here, &["log", "--format=%H %s"]).await
    );
    assert_eq!(
        read(there, "src/cart.ts").as_deref(),
        Some("export const lines = 3\n")
    );
    assert_eq!(
        read(there, "notes and more.md").as_deref(),
        Some("new, with spaces\r\n")
    );
    assert_eq!(read(there, "forced.log").as_deref(), Some("forced\n"));
    for stays in [".env", "ignored.log", "node_modules/dep/index.js"] {
        assert_eq!(read(there, stays), None, "{stays}");
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;

        let mode = std::fs::metadata(there.join("run.sh"))
            .expect("there")
            .permissions();
        assert_eq!(mode.mode() & 0o111, 0o111);
        assert_eq!(
            std::fs::read_link(there.join("link")).expect("a link"),
            Path::new("src/cart.ts")
        );
    }

    // Each turn's changes, under the thread it is there.
    let arrived = Checkpoints::new(there.clone(), THERE, THREAD_THERE);
    for scope in [DiffScope::Turn(1), DiffScope::Turn(2), DiffScope::All] {
        let (sent, came) = (
            checkpoints.diff(scope).await.expect("diffs"),
            arrived.diff(scope).await.expect("diffs"),
        );
        assert_eq!(came.status, DiffStatus::Ready);
        assert_eq!(came.patch, sent.patch);
        assert_eq!(came.finished_turns, sent.finished_turns);
    }
    assert_eq!(
        arrived.changed_since_message(2).await.expect("diffs"),
        checkpoints.changed_since_message(2).await.expect("diffs")
    );

    // Neither the folder it left nor the project there was touched.
    assert_eq!(
        (status(here).await, run(here, &["for-each-ref"]).await),
        before
    );
    assert_eq!(status(&clones.there).await, "");
    assert!(
        !run(&clones.there, &["for-each-ref"])
            .await
            .contains(MOVE_REF_ROOT)
    );
}

/// The branch keeps its name where it can, only ever moving forward, and the project's own
/// folder keeps its default branch.
#[tokio::test]
async fn the_branch_keeps_its_name_unless_it_is_taken() {
    let clones = Clones::new().await;
    let (here, there) = (&clones.here, &clones.there);
    let own_branch = |applied: &Applied| match &applied.note {
        Some(MoveNote::OwnBranch { branch, had, why }) => {
            assert_eq!(Some(branch), applied.workspace.branch.as_ref());
            (had.clone(), why.clone())
        }
        note => panic!("unexpected note: {note:?}"),
    };

    // Checked out in the project there, and then not, though it's still the default branch.
    let applied = clones.send(here).await;
    assert_eq!(applied.workspace.branch.as_deref(), Some(TITLE_BRANCH));
    assert_eq!(
        own_branch(&applied),
        (
            Some("main".into()),
            BranchTaken::CheckedOut {
                folder: there.clone()
            }
        )
    );
    run(there, &["switch", "-q", "-c", "elsewhere"]).await;
    let applied = clones.send(here).await;
    assert_eq!(
        applied.workspace.branch.as_deref(),
        Some("agentz/rename-cart-lines-2")
    );
    assert_eq!(
        own_branch(&applied),
        (Some("main".into()), BranchTaken::DefaultBranch)
    );

    // Behind: it moves on to the commit sent.
    run(there, &["branch", "cart", "main"]).await;
    run(here, &["switch", "-q", "-c", "cart"]).await;
    write(here, "src/cart.ts", "here\n");
    run(here, &["commit", "-q", "-am", "Here"]).await;
    let applied = clones.send(here).await;
    assert_eq!(applied.note, None);
    assert_eq!(
        run(there, &["rev-parse", "cart"]).await,
        run(here, &["rev-parse", "cart"]).await
    );
    run(
        there,
        &[
            "worktree",
            "remove",
            &applied.workspace.path.to_string_lossy(),
        ],
    )
    .await;

    // With commits of its own.
    let tree = run(there, &["rev-parse", "main^{tree}"]).await;
    let other = run(
        there,
        &["commit-tree", tree.trim(), "-p", "main", "-m", "There"],
    )
    .await;
    run(there, &["branch", "-f", "cart", other.trim()]).await;
    let applied = clones.send(here).await;
    assert_eq!(
        own_branch(&applied),
        (Some("cart".into()), BranchTaken::HasOtherCommits)
    );
    assert_eq!(run(there, &["rev-parse", "cart"]).await, other);

    run(here, &["switch", "-q", "--detach"]).await;
    let applied = clones.send(here).await;
    assert_eq!(own_branch(&applied), (None, BranchTaken::Detached));
    assert_eq!(
        run(&applied.workspace.path, &["rev-parse", "HEAD"]).await,
        run(here, &["rev-parse", "HEAD"]).await
    );
}

/// Whatever step fails, the repository there has the same refs, worktrees and folders after.
#[tokio::test]
async fn a_failure_at_any_step_leaves_nothing_behind() {
    let clones = Clones::new().await;
    run(&clones.there, &["branch", "cart", "main"]).await;
    run(&clones.here, &["switch", "-q", "-c", "cart"]).await;
    let checkpoints = Checkpoints::new(clones.here.clone(), HERE, THREAD_HERE);
    turn(&checkpoints, 0, || ()).await;
    make_a_mess(&clones.here).await;
    let kinds = [WorkspaceKind::Worktree, WorkspaceKind::Pasture];
    for kind in kinds {
        let sent = clones.pack(&clones.here, kind).await.expect("packs");
        let before = clones.target_state().await;
        for step in [
            "fetch",
            "branch",
            "folder",
            "files",
            "index",
            "submodules",
            "compare",
            "refs",
            "done",
        ] {
            let error = clones
                .apply(&sent, Some(step))
                .await
                .expect_err("fails at the step");
            assert_eq!(error.to_string(), format!("failed at {step}"));
            assert_eq!(clones.target_state().await, before, "after {step}");
        }
        let applied = clones.apply(&sent, None).await.expect("applies after all");
        assert_eq!(applied.workspace.kind, kind);
        workspaces_removed(&clones, &applied).await;
    }
}

async fn workspaces_removed(clones: &Clones, applied: &Applied) {
    let path = applied.workspace.path.to_string_lossy().into_owned();
    if applied.workspace.kind == WorkspaceKind::Worktree {
        run(&clones.there, &["worktree", "remove", "--force", &path]).await;
        run(&clones.there, &["branch", "-f", "cart", "main"]).await;
        let refs = Checkpoints::new(clones.there.clone(), THERE, THREAD_THERE);
        refs.delete().await.expect("forgets its checkpoints");
    }
}

/// Files that hold secrets stay, wherever they'd have gone along: a new `.env` git doesn't
/// ignore, staged or not, and a checkpoint from before one was ignored.
#[tokio::test]
async fn secrets_and_repositories_inside_stay() {
    let clones = Clones::new().await;
    let here = &clones.here;
    let checkpoints = Checkpoints::new(here.clone(), HERE, THREAD_HERE);
    turn(&checkpoints, 0, || {
        write(here, "keys.txt", "secret\n");
        write(here, "src/new.ts", "new\n");
    })
    .await;
    write(here, ".gitignore", ".env\nnode_modules/\n*.log\nkeys.txt\n");
    write(here, "web/.env.local", "TOKEN=secret\n");
    write(here, "web/.env.staged", "TOKEN=secret\n");
    write(here, "web/.env.example", "TOKEN=\n");
    run(here, &["add", "web/.env.staged"]).await;
    for (inner, has_commit) in [("vendor/kit", true), ("vendor/empty", false)] {
        let inner = here.join(inner);
        std::fs::create_dir_all(&inner).expect("create");
        run(&inner, &["init", "-q"]).await;
        write(&inner, "kit.ts", "kit\n");
        if has_commit {
            run(&inner, &["add", "-A"]).await;
            run(&inner, &["commit", "-q", "-m", "Kit"]).await;
        }
    }
    write(here, "src/cart.ts", "stashed\n");
    run(here, &["stash", "-q", "--", "src/cart.ts"]).await;
    run(here, &["update-index", "--skip-worktree", "web/app.ts"]).await;
    write(here, "web/app.ts", "overlooked\n");

    let mut stays = check(here).await.expect("checks").stays;
    stays.sort();
    assert_eq!(
        stays,
        [
            "1 stash",
            "vendor/empty, a repository of its own",
            "vendor/kit, a repository of its own",
            "your edits to web/app.ts, which git was told to overlook",
        ]
    );

    let there = clones.send(here).await.workspace.path;
    assert_eq!(read(&there, "web/.env.local"), None);
    assert_eq!(read(&there, "web/.env.staged"), None);
    assert_eq!(
        read(&there, "web/.env.example").as_deref(),
        Some("TOKEN=\n")
    );
    assert_eq!(read(&there, "vendor/kit/kit.ts"), None);
    assert_eq!(read(&there, "web/app.ts").as_deref(), Some("app\n"));
    let turn = Checkpoints::new(there.clone(), THERE, THREAD_THERE)
        .diff(DiffScope::Turn(1))
        .await
        .expect("diffs");
    assert!(turn.patch.contains("src/new.ts"), "{}", turn.patch);
    assert!(!turn.patch.contains("secret"), "{}", turn.patch);
    // Not even among the objects sent.
    let objects = run(
        &there,
        &[
            "cat-file",
            "--batch-all-objects",
            "--batch-check=%(objectname) %(objecttype)",
        ],
    )
    .await;
    for blob in objects
        .lines()
        .filter_map(|line| line.strip_suffix(" blob"))
    {
        let text = run(&there, &["cat-file", "blob", blob]).await;
        assert!(!text.contains("secret"), "{text}");
    }
}

#[tokio::test]
async fn a_project_in_a_subfolder_goes_with_its_repository() {
    let clones = Clones::new().await;
    let web = clones.here.join("web");
    write(&web, "app.ts", "changed\n");
    write(&clones.here, "outside.ts", "outside\n");
    let sent = clones
        .pack(&web, WorkspaceKind::Worktree)
        .await
        .expect("packs");
    assert_eq!(sent.subfolder, "web");
    let there = clones.apply(&sent, None).await.expect("applies");
    assert_eq!(
        status(&there.workspace.path).await,
        status(&clones.here).await
    );
}

#[tokio::test]
async fn work_git_alone_cant_carry_is_refused() {
    let clones = Clones::new().await;
    let here = &clones.here;
    let refusal = async |folder: &Path| check(folder).await.expect("checks").refusal;
    assert_eq!(refusal(here).await, None);

    let empty = clones.root.path().join("empty");
    std::fs::create_dir_all(&empty).expect("create");
    let not_there = Some("The folder isn't in a git repository with a commit.".to_string());
    assert_eq!(refusal(&empty).await, not_there);
    run(&empty, &["init", "-q"]).await;
    assert_eq!(refusal(&empty).await, not_there);

    run(here, &["switch", "-q", "-c", "other"]).await;
    write(here, "src/cart.ts", "other\n");
    run(here, &["commit", "-q", "-am", "Other"]).await;
    run(here, &["switch", "-q", "main"]).await;
    write(here, "src/cart.ts", "main\n");
    run(here, &["commit", "-q", "-am", "Main"]).await;
    git(here, &["merge", "other"], &[])
        .await
        .expect_err("conflicts");
    assert_eq!(
        refusal(here).await.as_deref(),
        Some("A merge is paused, so finish or stop it first.")
    );
    // The same for the pack, which looks again.
    let error = clones
        .pack(here, WorkspaceKind::Worktree)
        .await
        .expect_err("refused");
    assert!(error.to_string().starts_with("A merge is paused"));
    run(here, &["merge", "--abort"]).await;

    write(
        here,
        ".gitattributes",
        "*.psd filter=lfs diff=lfs merge=lfs\n",
    );
    write(here, "art.psd", "pixels\n");
    assert!(
        refusal(here)
            .await
            .is_some_and(|reason| reason.contains("Git LFS"))
    );
    std::fs::remove_file(here.join("art.psd")).expect("removes");
    assert_eq!(refusal(here).await, None);

    // As big as the limit without a byte on the disk.
    std::fs::File::create(here.join("dump.sql"))
        .and_then(|file| file.set_len(MAX_MOVE_BYTES + 1))
        .expect("a big file");
    let reason = refusal(here).await.expect("refused");
    assert!(reason.contains("dump.sql (501 MB)"), "{reason}");
    std::fs::remove_file(here.join("dump.sql")).expect("removes");

    run(here, &["config", "core.sparseCheckout", "true"]).await;
    assert!(
        refusal(here)
            .await
            .is_some_and(|reason| reason.contains("sparse"))
    );
}

#[tokio::test]
async fn a_submodule_goes_at_its_commit_and_only_when_it_was_pushed() {
    let clones = Clones::new().await;
    let here = &clones.here;
    let kit = clones.root.path().join("kit");
    std::fs::create_dir_all(&kit).expect("create");
    run(&kit, &["init", "-q", "-b", "main"]).await;
    write(&kit, "kit.ts", "kit\n");
    run(&kit, &["add", "-A"]).await;
    run(&kit, &["commit", "-q", "-m", "Kit"]).await;
    let kit_url = kit.to_string_lossy().into_owned();
    run(
        here,
        &[
            "-c",
            "protocol.file.allow=always",
            "submodule",
            "--quiet",
            "add",
            &kit_url,
            "vendor/kit",
        ],
    )
    .await;
    assert_eq!(check(here).await.expect("checks").refusal, None);
    write(here, "vendor/kit/kit.ts", "changed\n");
    let refused = async || {
        check(here)
            .await
            .expect("checks")
            .refusal
            .unwrap_or_default()
    };
    assert_eq!(
        refused().await,
        "The submodule vendor/kit has changes. Commit and push them first."
    );
    run(
        &here.join("vendor/kit"),
        &["commit", "-q", "-am", "Changed"],
    )
    .await;
    assert_eq!(
        refused().await,
        "The submodule vendor/kit has commits that aren't pushed. Push them first."
    );
    run(
        &here.join("vendor/kit"),
        &["reset", "-q", "--hard", "HEAD~1"],
    )
    .await;

    let there = clones.send(here).await.workspace.path;
    assert_eq!(status(&there).await, status(here).await);
    assert_eq!(
        run(&there, &["ls-files", "--stage", "vendor/kit"]).await,
        run(here, &["ls-files", "--stage", "vendor/kit"]).await
    );
}

/// The checkpoints go only while there's room for them.
#[tokio::test]
async fn checkpoints_that_are_too_big_are_left() {
    let clones = Clones::new().await;
    let here = &clones.here;
    let checkpoints = Checkpoints::new(here.clone(), HERE, THREAD_HERE);
    // Nothing git could make smaller.
    let noise: String = (0..40_000u64)
        .map(|n| format!("{:x}", n.wrapping_mul(0x9E37_79B9_7F4A_7C15)))
        .collect();
    turn(&checkpoints, 0, || write(here, "big.txt", &noise)).await;
    std::fs::remove_file(here.join("big.txt")).expect("removes");
    let have = has_commits(&clones.there, &offered_commits(here).await.expect("offers"))
        .await
        .expect("answers");
    let pack = |limit| PackWork {
        id: &MOVE,
        folder: here,
        kind: WorkspaceKind::Worktree,
        checkpoints: &checkpoints,
        have: &have,
        limit,
        bundle: clones.bundle(),
    };
    static MOVE: std::sync::LazyLock<MoveId> = std::sync::LazyLock::new(move_id);
    let sent = super::pack(pack(50_000)).await.expect("packs");
    assert!(sent.checkpoints_left);
    clones.apply(&sent, None).await.expect("applies");
    let sent = super::pack(pack(MAX_MOVE_BYTES)).await.expect("packs");
    assert!(!sent.checkpoints_left);
    let error = super::pack(pack(100)).await.expect_err("too big");
    assert!(error.to_string().contains("a move takes 500 MB at most"));
}

/// What changed in the folder after it was packed is named.
#[tokio::test]
async fn changes_made_meanwhile_are_named() {
    let clones = Clones::new().await;
    let here = &clones.here;
    let sent = clones
        .pack(here, WorkspaceKind::Worktree)
        .await
        .expect("packs");
    assert!(changed_since(here, &sent).await.expect("looks").is_empty());
    write(here, "src/cart.ts", "later\n");
    write(here, "src/later.ts", "later\n");
    write(here, "ignored.log", "later\n");
    assert_eq!(
        changed_since(here, &sent).await.expect("looks"),
        ["src/cart.ts", "src/later.ts"]
    );
    run(here, &["commit", "-q", "-am", "Mine"]).await;
    let commit = run(here, &["rev-parse", "--short", "HEAD"]).await;
    assert_eq!(
        changed_since(here, &sent).await.expect("looks").last(),
        Some(&format!("commit {} Mine", commit.trim()))
    );
}

/// What a machine ignores is its own affair: a new file only the other one's git would ignore
/// is there all the same. A `.env` git was only told of (`git add -N`) stays as any new one.
#[tokio::test]
async fn files_ignored_only_there_arrive() {
    let clones = Clones::new().await;
    let here = &clones.here;
    write(&clones.there, ".git/info/exclude", "*.scratch\n");
    write(here, "notes.scratch", "notes\n");
    run(here, &["config", "core.excludesFile", "/dev/null"]).await;
    std::fs::remove_file(here.join(".gitignore")).expect("deletes");
    write(here, ".env", "TOKEN=secret\n");
    run(here, &["add", "-N", ".env"]).await;
    let folder = clones.send(here).await.workspace.path;
    assert_eq!(read(&folder, "notes.scratch").as_deref(), Some("notes\n"));
    assert_eq!(read(&folder, ".env"), None);
}

/// The names another machine sends are git's arguments here: one that would do more is refused
/// before anything is made.
#[tokio::test]
async fn names_that_arent_names_are_refused() {
    let clones = Clones::new().await;
    let here = &clones.here;
    let sent = clones
        .pack(here, WorkspaceKind::Worktree)
        .await
        .expect("packs");
    let main = run(&clones.there, &["rev-parse", "main"]).await;
    let reference = |name: &str, commit: &str| SentRef {
        root: 0,
        name: name.into(),
        commit: commit.into(),
    };
    let another = format!("3 {}\nupdate refs/heads/victim", sent.head);
    let changes: [(&str, SentWork); 6] = [
        (
            "a second command in a ref's name",
            SentWork {
                refs: vec![reference(&another, main.trim())],
                ..sent.clone()
            },
        ),
        (
            "a commit that isn't one",
            SentWork {
                refs: vec![reference("3", "main")],
                ..sent.clone()
            },
        ),
        (
            "an option for a branch",
            SentWork {
                branch: Some("-f".into()),
                ..sent.clone()
            },
        ),
        (
            "an option for the commit",
            SentWork {
                head: "--all".into(),
                ..sent.clone()
            },
        ),
        (
            "an upstream that isn't one",
            SentWork {
                upstream: Some("origin/a b".into()),
                ..sent.clone()
            },
        ),
        (
            "a folder outside",
            SentWork {
                subfolder: "../other".into(),
                ..sent.clone()
            },
        ),
    ];
    let before = clones.target_state().await;
    for (what, sent) in changes {
        assert!(clones.apply(&sent, None).await.is_err(), "{what}");
        assert_eq!(clones.target_state().await, before, "{what}");
    }
    clones.apply(&sent, None).await.expect("as it was sent");
}

#[test]
fn env_files_are_told_from_their_examples() {
    for secret in [".env", "web/.env", ".env.local", "a/.ENV.production"] {
        assert!(is_env_file(secret.as_bytes()), "{secret}");
    }
    for shared in [
        ".env.example",
        "web/.env.sample",
        ".env.template",
        ".environment",
        "env",
        "src/config.env.ts",
        ".envrc",
    ] {
        assert!(!is_env_file(shared.as_bytes()), "{shared}");
    }
}

/// Beside a checkout with changes and new files of its own, a pasture has the thread's, and
/// keeps what git ignores in that machine's checkout.
#[tokio::test]
async fn a_pasture_has_the_threads_files_and_the_projects_ignored_ones() {
    let clones = Clones::new().await;
    let (here, there) = (&clones.here, &clones.there);
    run(here, &["switch", "-q", "-c", "cart"]).await;
    make_a_mess(here).await;
    write(there, "src/cart.ts", "somebody's\n");
    write(there, "somebodys.txt", "somebody's\n");
    write(there, "folder/of/somebodys.txt", "somebody's\n");
    run(there, &["add", "src/cart.ts"]).await;
    write(there, ".env", "THERE=1\n");
    write(there, "node_modules/dep/index.js", "there\n");
    let theirs = status(there).await;

    let sent = clones
        .pack(here, WorkspaceKind::Pasture)
        .await
        .expect("packs");
    let applied = clones.apply(&sent, None).await.expect("applies");
    assert_eq!(applied.workspace.kind, WorkspaceKind::Pasture);
    assert_eq!(applied.workspace.branch.as_deref(), Some("cart"));
    let path = &applied.workspace.path;
    assert_eq!(status(path).await, status(here).await);
    assert_eq!(status(there).await, theirs);
    assert_eq!(read(path, ".env").as_deref(), Some("THERE=1\n"));
    assert_eq!(read(path, "folder/of/somebodys.txt"), None);
    let there_refs = run(there, &["for-each-ref"]).await;
    assert!(!there_refs.contains(MOVE_REF_ROOT));
    assert!(!there_refs.contains("checkpoints"));

    // A project that's a linked worktree can't be copied, so it gets a worktree too.
    let linked = clones.root.path().join("linked");
    run(
        there,
        &[
            "worktree",
            "add",
            "-q",
            "--detach",
            &linked.to_string_lossy(),
        ],
    )
    .await;
    assert_eq!(
        workspaces::workspace_kind_for(&linked, &clones.data_there, WorkspaceKind::Pasture).await,
        WorkspaceKind::Worktree
    );
}

#[tokio::test]
async fn a_chats_files_go_without_its_secrets_and_repositories() {
    let root = tempfile::tempdir().expect("temp dir");
    let (here, there) = (root.path().join("here"), root.path().join("there"));
    write(&here, ".gitignore", "out/\n");
    write(&here, "notes.md", "notes\n");
    write(&here, "a/b/empty.txt", "");
    write(&here, "a/data é.bin", "\u{0}\u{1}");
    write(&here, "out/big.txt", "ignored\n");
    write(&here, ".env", "TOKEN=1\n");
    write(&here, "node_modules/dep.js", "dep\n");
    let inner = here.join("cloned");
    std::fs::create_dir_all(&inner).expect("create");
    run(&inner, &["init", "-q"]).await;
    write(&inner, "code.ts", "code\n");
    assert!(!repository_of_chat(&here).await);
    assert_eq!(
        chat_stays(here.clone()).await.expect("reads"),
        ["cloned, a repository of its own"]
    );
    let contents = root.path().join("files.bin");
    let sent = pack_chat(here.clone(), contents.clone(), MAX_MOVE_BYTES)
        .await
        .expect("packs");
    std::fs::create_dir_all(&there).expect("create");
    super::chat::write_chat(&sent, contents, &there)
        .await
        .expect("writes");
    let mut arrived: Vec<String> = ignore::WalkBuilder::new(&there)
        .standard_filters(false)
        .build()
        .flatten()
        .filter(|entry| entry.path().is_file())
        .map(|entry| {
            let inside = entry.path().strip_prefix(&there).expect("inside");
            inside.to_string_lossy().replace('\\', "/")
        })
        .collect();
    arrived.sort();
    assert_eq!(
        arrived,
        [".gitignore", "a/b/empty.txt", "a/data é.bin", "notes.md"]
    );
    assert_eq!(read(&there, "a/data é.bin").as_deref(), Some("\u{0}\u{1}"));

    let too_big = chat_refusal(here.clone(), 3).await.expect("reads");
    assert!(too_big.is_some_and(|reason| reason.contains("notes.md")));
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("/etc", here.join("link")).expect("a link");
        let refused = chat_refusal(here, MAX_MOVE_BYTES).await.expect("reads");
        assert!(refused.is_some_and(|reason| reason.starts_with("link in the chat's folder")));
    }
}

#[tokio::test]
async fn a_chat_that_is_a_repository_goes_as_one() {
    let root = tempfile::tempdir().expect("temp dir");
    let (here, there) = (root.path().join("here"), root.path().join("there"));
    for folder in [&here, &there] {
        std::fs::create_dir_all(folder).expect("create");
    }
    let here = dunce::canonicalize(&here).expect("resolves");
    run(&here, &["init", "-q", "-b", "trunk"]).await;
    write(&here, "a.txt", "one\n");
    run(&here, &["add", "-A"]).await;
    run(&here, &["commit", "-q", "-m", "One"]).await;
    write(&here, "a.txt", "two\n");
    write(&here, "new.txt", "new\n");
    assert!(repository_of_chat(&here).await);
    // A folder inside one isn't.
    std::fs::create_dir_all(here.join("inside")).expect("create");
    assert!(!repository_of_chat(&here.join("inside")).await);
    let (id, bundle) = (move_id(), root.path().join("work.bundle"));
    let sent = pack(PackWork {
        id: &id,
        folder: &here,
        kind: WorkspaceKind::Worktree,
        checkpoints: &Checkpoints::new(here.clone(), HERE, THREAD_HERE),
        have: &[],
        limit: MAX_MOVE_BYTES,
        bundle: bundle.clone(),
    })
    .await
    .expect("packs");
    apply_chat(&ApplyWork {
        id: &id,
        repo: &there,
        data_dir: root.path(),
        sent: &sent,
        bundle: &bundle,
        title_branch: TITLE_BRANCH,
        not_again: &[],
        back: None,
        checkpoints: &|folder| Checkpoints::new(folder, THERE, THREAD_THERE),
        note_undo: &|_| Ok(()),
        fail_at: None,
        copies_in_full: true,
    })
    .await
    .expect("applies");
    assert_eq!(status(&there).await, status(&here).await);
    assert_eq!(
        run(&there, &["log", "--format=%H", "trunk"]).await,
        run(&here, &["log", "--format=%H", "trunk"]).await
    );
    assert!(!run(&there, &["for-each-ref"]).await.contains(MOVE_REF_ROOT));
}
