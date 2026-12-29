//! A thread that comes back to the worktree or pasture it left.

use std::sync::Mutex;

use agentz_protocol::thread_move::LeftFolder;

use super::super::back::{Back, settle};
use super::*;

impl Clones {
    async fn come_back(
        &self,
        sent: &SentWork,
        back: &Back,
        fail_at: Option<&'static str>,
    ) -> (Result<Applied>, Option<WorkUndo>) {
        let undo = Mutex::new(None);
        let applied = apply(ApplyWork {
            id: &move_id(),
            repo: &self.there,
            data_dir: &self.data_there,
            sent,
            bundle: &self.bundle(),
            title_branch: TITLE_BRANCH,
            not_again: &[],
            back: Some(back),
            checkpoints: &|folder| Checkpoints::new(folder, THERE, THREAD_THERE),
            note_undo: &|noted| {
                *undo.lock().expect("unlocked") = Some(noted.clone());
                Ok(())
            },
            fail_at,
            copies_in_full: true,
        })
        .await;
        (applied, undo.into_inner().expect("unlocked"))
    }

    /// A thread that went to the other clone, as it left there again.
    async fn left_there(&self, kind: WorkspaceKind) -> (PathBuf, Back) {
        let sent = self.pack(&self.here, kind).await.expect("packs");
        let applied = self.apply(&sent, None).await.expect("applies");
        assert!(!applied.went_back);
        let folder = applied.workspace.path.clone();
        write(&folder, ".env", "its own\n");
        write(&folder, "node_modules/dep/index.js", "installed\n");
        let now = snapshot(&folder).await.expect("a snapshot");
        let back = Back {
            left: LeftFolder {
                path: folder.clone(),
                branch: now.branch,
                head: now.head,
                index_tree: now.index_tree,
                tree: now.tree,
            },
            branch_there: "cart".into(),
            workspace: applied.workspace,
        };
        (folder, back)
    }
}

async fn state(folder: &Path) -> (Snapshot, String, String, Option<String>) {
    (
        snapshot(folder).await.expect("a snapshot"),
        status(folder).await,
        run(folder, &["for-each-ref"]).await,
        read(folder, ".env"),
    )
}

/// It goes on in the same folder, with what git ignores there, and a failure at any step has
/// the folder as it was.
#[tokio::test]
async fn it_goes_back_into_the_folder_it_left() {
    for kind in [WorkspaceKind::Worktree, WorkspaceKind::Pasture] {
        let clones = Clones::new().await;
        let here = &clones.here;
        run(here, &["switch", "-q", "-c", "cart"]).await;
        let checkpoints = Checkpoints::new(here.clone(), HERE, THREAD_HERE);
        turn(&checkpoints, 0, || write(here, "src/cart.ts", "turn 1\n")).await;
        make_a_mess(here).await;
        write(here, "plain", "a file\n");
        let (folder, back) = clones.left_there(kind).await;

        write(here, "src/later.ts", "later\n");
        run(here, &["commit", "-q", "-am", "Later"]).await;
        std::fs::remove_file(here.join("notes and more.md")).expect("deletes");
        write(here, "docs/deep/new.md", "new\n");
        // A file of its own that became a folder.
        std::fs::remove_file(here.join("plain")).expect("deletes");
        write(here, "plain/inside.md", "a folder\n");
        turn(&checkpoints, 2, || write(here, "src/cart.ts", "turn 2\n")).await;
        let sent = clones.pack(here, kind).await.expect("packs");
        let before = state(&folder).await;
        let target = clones.target_state().await;
        for step in [
            "back: fetch",
            "back: folder",
            "files",
            "index",
            "submodules",
            "compare",
            "refs",
            "back: done",
        ] {
            let (applied, _) = clones.come_back(&sent, &back, Some(step)).await;
            let error = applied.expect_err("fails at the step");
            assert_eq!(error.to_string(), format!("failed at {step}"));
            assert_eq!(state(&folder).await, before, "after {step}");
            assert_eq!(clones.target_state().await, target, "after {step}");
            assert!(!folder.join("docs").exists());
        }

        let (applied, undo) = clones.come_back(&sent, &back, None).await;
        let applied = applied.expect("applies after all");
        assert!(applied.went_back);
        assert_eq!(applied.workspace, back.workspace);
        assert_eq!(status(&folder).await, status(here).await);
        assert_eq!(read(&folder, "src/cart.ts").as_deref(), Some("turn 2\n"));
        assert_eq!(read(&folder, "notes and more.md"), None);
        assert_eq!(read(&folder, ".env").as_deref(), Some("its own\n"));
        assert!(folder.join("node_modules/dep/index.js").exists());
        let diff = Checkpoints::new(folder.clone(), THERE, THREAD_THERE)
            .diff(DiffScope::Turn(2))
            .await
            .expect("the second turn's changes");
        assert_eq!(diff.status, DiffStatus::Ready);
        let refs = ["for-each-ref", "refs/agentz/moves"];
        assert_ne!(run(&folder, &refs).await, "", "until it's on disk");
        settle(&undo.expect("noted")).await.expect("settles");
        assert_eq!(run(&folder, &refs).await, "");
    }
}

/// Anything that isn't as it was left makes it a new worktree, and the folder stays untouched.
#[tokio::test]
async fn a_changed_folder_stays_as_it_is() {
    let changes = [
        "a new file",
        "a change",
        "staged",
        "a commit",
        "another branch",
        "in the way",
        "a file in a folder's way",
        "an edit git overlooks",
        "another branch there",
        "gone",
    ];
    for change in changes {
        let clones = Clones::new().await;
        let here = &clones.here;
        run(here, &["switch", "-q", "-c", "cart"]).await;
        write(here, "src/new.ts", "new\n");
        let (folder, back) = clones.left_there(WorkspaceKind::Worktree).await;
        match change {
            "a new file" => write(&folder, "mine.txt", "mine\n"),
            "a change" => write(&folder, "src/cart.ts", "mine\n"),
            "staged" => {
                run(&folder, &["add", "src/new.ts"]).await;
            }
            "a commit" => {
                run(&folder, &["commit", "-q", "--allow-empty", "-m", "Mine"]).await;
            }
            "another branch" => {
                run(&folder, &["switch", "-q", "-c", "mine"]).await;
            }
            // Ignored there, and in git by the time the thread comes back.
            "in the way" => {
                write(&folder, "build.log", "mine\n");
                write(here, "build.log", "tracked\n");
                run(here, &["add", "-f", "build.log"]).await;
            }
            "a file in a folder's way" => {
                write(&folder, "data.log", "mine\n");
                write(here, "data.log/x", "tracked\n");
                run(here, &["add", "-f", "data.log/x"]).await;
            }
            "an edit git overlooks" => {
                run(
                    &folder,
                    &["update-index", "--assume-unchanged", "src/old.ts"],
                )
                .await;
                write(&folder, "src/old.ts", "mine\n");
            }
            "another branch there" => {
                run(here, &["switch", "-q", "-c", "other"]).await;
            }
            "gone" => std::fs::remove_dir_all(&folder).expect("removes"),
            change => panic!("unknown: {change}"),
        }
        let sent = clones
            .pack(here, WorkspaceKind::Worktree)
            .await
            .expect("packs");
        let is_there = folder.exists();
        let before = match is_there {
            true => Some(state(&folder).await),
            false => None,
        };
        let (applied, _) = clones.come_back(&sent, &back, None).await;
        let applied = applied.expect("applies");
        assert!(!applied.went_back, "{change}");
        assert_ne!(applied.workspace.path, folder);
        assert_eq!(
            status(&applied.workspace.path).await,
            status(here).await,
            "{change}"
        );
        if let Some((now, short, _, env)) = before {
            let after = state(&folder).await;
            assert_eq!((after.0, after.1, after.3), (now, short, env), "{change}");
        }
        if change == "in the way" {
            assert_eq!(read(&folder, "build.log").as_deref(), Some("mine\n"));
        }
        if change == "a file in a folder's way" {
            assert_eq!(read(&folder, "data.log").as_deref(), Some("mine\n"));
        }
        if change == "an edit git overlooks" {
            assert_eq!(read(&folder, "src/old.ts").as_deref(), Some("mine\n"));
        }
    }
}

/// The branch is known by the names it got on the way.
#[test]
fn a_branch_is_followed_through_its_names() {
    let moved = |notes| MovedFrom {
        id: move_id(),
        from: MovedMachine {
            id: "mac".into(),
            label: "mac".into(),
            host: "mac".into(),
        },
        thread_id: THREAD_HERE,
        entries: 0,
        at: std::time::SystemTime::UNIX_EPOCH,
        notes,
    };
    let own = |branch: &str, had: &str| MoveNote::OwnBranch {
        branch: branch.into(),
        had: Some(had.into()),
        why: BranchTaken::HasOtherCommits,
    };
    let kept = moved(vec![MoveNote::NoCheckpoints]);
    let renamed = moved(vec![own("cart-2", "cart")]);
    let other = moved(vec![own("x", "y")]);
    assert_eq!(
        branch_since(Some("cart"), &[kept, renamed.clone()]).as_deref(),
        Some("cart-2")
    );
    assert_eq!(branch_since(Some("cart"), &[renamed, other]), None);
    assert_eq!(branch_since(None, &[]), None);
}
