//! Storage: measuring and freeing it, and cleaning workspaces up by their rules.

use super::*;

impl TestClient {
    /// What the server last said it keeps.
    fn storage(&self) -> Option<&agentz_protocol::storage::Storage> {
        self.events.iter().rev().find_map(|event| match event {
            Event::Storage(storage) => Some(storage),
            _ => None,
        })
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn storage_is_measured_and_freed() {
    use agentz_protocol::storage::StorageCache;

    let Some(server) = TestServer::start() else {
        return;
    };
    let data_dir = server.data_dir.path();
    let log = data_dir.join("logs").join("server.log");
    std::fs::create_dir_all(log.parent().expect("a folder")).expect("folder");
    std::fs::write(&log, "started\n").expect("log");
    // A pasture its project no longer keeps, whose commits origin has.
    let origin = server.project_dir.path();
    git(origin, &["init", "-q", "-b", "main"]).await;
    std::fs::write(origin.join("README.md"), "hello\n").expect("write");
    git(origin, &["add", "-A"]).await;
    git(
        origin,
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.com",
            "commit",
            "-q",
            "-m",
            "Start",
        ],
    )
    .await;
    let pastures = data_dir.join("pastures").join("storefront");
    std::fs::create_dir_all(&pastures).expect("folder");
    git(
        &pastures,
        &["clone", "-q", &origin.to_string_lossy(), "old-search"],
    )
    .await;
    let pasture = dunce::canonicalize(pastures.join("old-search")).expect("resolved");

    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    assert!(!session.storage.measured);
    // Nothing is measured until Settings › Storage shows this machine.
    tokio::time::sleep(Duration::from_millis(500)).await;
    client.ok(Request::WatchStorage(false)).await;
    assert!(client.storage().is_none_or(|storage| !storage.measured));
    client.ok(Request::WatchStorage(true)).await;
    client
        .wait_until(|client| client.storage().is_some_and(|storage| storage.measured))
        .await;
    let storage = client.storage().expect("measured").clone();
    assert_eq!(storage.server_log, 8);
    let left = storage
        .checkouts
        .iter()
        .find(|checkout| checkout.path == pasture)
        .expect("the pasture");
    assert_eq!(
        (left.kind, left.project_id, left.repository.as_str()),
        (WorkspaceKind::Pasture, None, "storefront")
    );
    assert!(!left.has_changes() && left.bytes > 0);

    // A thread's conversation counts once it has one.
    let thread_id = client.create_thread(&server).await;
    client
        .subscribe_thread(ConnectionId::Thread(thread_id))
        .await;
    client.prompt_and_wait(thread_id, "hello").await;
    client
        .wait_until(|client| {
            client
                .storage()
                .and_then(|storage| storage.thread(thread_id))
                .is_some_and(|thread| thread.bytes > 0)
        })
        .await;
    client.ok(Request::DeleteThread(thread_id)).await;
    assert!(
        client
            .storage()
            .is_some_and(|storage| storage.thread(thread_id).is_none())
    );

    client
        .ok(Request::ClearStorage(StorageCache::ServerLog))
        .await;
    assert_eq!(std::fs::metadata(&log).expect("the log").len(), 0);
    assert_eq!(client.storage().map(|storage| storage.server_log), Some(0));
    // Nothing was downloaded, so there's nothing to delete.
    client.ok(Request::ClearStorage(StorageCache::Node)).await;

    let Response::WorkspaceRemoval(removal) = client
        .ok(Request::RemoveWorkspace {
            path: pasture.clone(),
            force: false,
        })
        .await
    else {
        panic!("expected a removal");
    };
    assert_eq!(removal, WorkspaceRemoval::Removed);
    assert!(!pasture.exists());
    assert!(client.storage().is_some_and(|storage| {
        storage
            .checkouts
            .iter()
            .all(|checkout| checkout.path != pasture)
    }));
}

// For the cleanup test below, which runs on Unix only.
#[cfg(unix)]
impl TestClient {
    /// A thread whose first message made it a worktree from origin/main, and the worktree.
    async fn thread_in_new_worktree(&mut self, project_id: ProjectId) -> (ThreadId, PathBuf) {
        let Response::ThreadCreated(thread_id) = self
            .ok(Request::CreateThread {
                project_id,
                agent_id: AgentId::new("mock"),
                workspace: WorkspaceChoice::New {
                    kind: WorkspaceKind::Worktree,
                    base: Some("origin/main".into()),
                    branch: None,
                },
                account: Default::default(),

                config_options: Vec::new(),
            })
            .await
        else {
            panic!("expected a thread");
        };
        let connection = ConnectionId::Thread(thread_id);
        self.wait_until_ready(thread_id).await;
        self.ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("hello"),
            message_id: None,
        })
        .await;
        self.wait_until(|client| {
            client.user_messages(thread_id).len() == 1
                && !client.thread(connection).is_working()
                && client.thread(connection).workspace_setup().is_none()
        })
        .await;
        let path = self
            .project_thread(thread_id)
            .and_then(|thread| thread.workspace.clone())
            .expect("the thread works in a worktree");
        (thread_id, path)
    }

    /// The project's workspace at `path`, if it still keeps one there.
    fn project_workspace(&self, path: &Path) -> Option<&projects::Workspace> {
        self.projects
            .as_ref()?
            .projects
            .iter()
            .flat_map(|project| &project.workspaces)
            .find(|workspace| workspace.path == path)
    }

    /// What the last cleanup run did with the folder.
    fn cleanup_entry(&self, path: &Path) -> Option<&agentz_protocol::storage::CleanupEntry> {
        self.storage()?
            .cleanup
            .last_run
            .as_ref()?
            .entries
            .iter()
            .find(|entry| entry.path == path)
    }
}

/// The cleanup rules remove an archived thread's worktree but keep one with changes, and the
/// thread's next message makes it again on its branch. A deleted thread's worktree goes with
/// it, and so does a merged one.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn workspaces_are_cleaned_up_by_their_rules() {
    use agentz_protocol::storage::{ArchivedCleanup, CleanupOutcome, CleanupRules};

    let Some(server) = TestServer::start() else {
        return;
    };
    // The project is a clone of origin, so its worktrees' commits are pushed.
    let remotes = tempfile::tempdir().expect("temp dir");
    let upstream = remotes.path().join("upstream");
    let origin = remotes.path().join("origin.git");
    std::fs::create_dir_all(&upstream).expect("a folder");
    make_repository(&upstream, &[("README.md", "one\n")]).await;
    let origin_path = origin.to_string_lossy().into_owned();
    git(
        remotes.path(),
        &[
            "clone",
            "-q",
            "--bare",
            &upstream.to_string_lossy(),
            &origin_path,
        ],
    )
    .await;
    let repository = dunce::canonicalize(server.project_dir.path()).expect("a resolved path");
    git(&repository, &["clone", "-q", &origin_path, "."]).await;

    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let project_id = client.add_project(&repository).await;
    let (archived, archived_path) = client.thread_in_new_worktree(project_id).await;
    let (changed, changed_path) = client.thread_in_new_worktree(project_id).await;
    std::fs::write(changed_path.join("NOTES.md"), "mine\n").expect("a file");
    let (deleted, deleted_path) = client.thread_in_new_worktree(project_id).await;
    // Its agent went on on a branch of its own.
    git(&archived_path, &["checkout", "-q", "-b", "feature/real"]).await;
    // An open thread's workspace stays.
    for thread_id in [archived, changed, deleted] {
        client
            .ok(Request::UnsubscribeThread(ConnectionId::Thread(thread_id)))
            .await;
    }

    let refused = client
        .request(Request::CleanUpNow)
        .await
        .expect_err("every rule is off");
    assert_eq!(refused.message, "turn on a cleanup rule first");

    client.ok(Request::ArchiveThread(archived)).await;
    client.ok(Request::ArchiveThread(changed)).await;
    client
        .ok(Request::SetCleanupRules(CleanupRules {
            archived: ArchivedCleanup::RightAway,
            ..CleanupRules::default()
        }))
        .await;
    // Turning a rule on runs it.
    client
        .wait_until(|client| {
            client.cleanup_entry(&archived_path).is_some()
                && client.cleanup_entry(&changed_path).is_some()
        })
        .await;
    let removed = client
        .cleanup_entry(&archived_path)
        .expect("listed")
        .clone();
    assert_eq!(
        (removed.outcome, removed.reason.as_str()),
        (CleanupOutcome::Removed, "Archived")
    );
    assert!(removed.bytes > 0);
    assert!(!archived_path.exists());
    let kept = client.cleanup_entry(&changed_path).expect("listed");
    assert_eq!(
        (kept.outcome, kept.reason.as_str()),
        (CleanupOutcome::Kept, "Has uncommitted changes (1 file)")
    );
    assert!(changed_path.exists());
    // Its thread stays in it, to make it again, but marked removed so pickers hide it.
    assert!(
        client
            .project_workspace(&archived_path)
            .is_some_and(|workspace| workspace.removed)
    );
    let deleted_entry = client.cleanup_entry(&deleted_path).expect("listed");
    assert_eq!(
        (deleted_entry.outcome, deleted_entry.reason.as_str()),
        (CleanupOutcome::Kept, "Not archived")
    );

    // Its next message brings it back, and makes the worktree again first, on the branch it
    // was on.
    let connection = ConnectionId::Thread(archived);
    client.subscribe_thread(connection).await;
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("again"),
            message_id: None,
        })
        .await;
    client
        .wait_until(|client| {
            client
                .user_messages(archived)
                .contains(&"again".to_string())
                && !client.thread(connection).is_working()
                && client.thread(connection).workspace_setup().is_none()
        })
        .await;
    assert!(archived_path.exists());
    assert!(
        client
            .project_thread(archived)
            .is_some_and(|thread| thread.archived_at.is_none())
    );
    assert!(
        client
            .project_workspace(&archived_path)
            .is_some_and(|workspace| !workspace.removed)
    );
    assert_eq!(
        git(&archived_path, &["branch", "--show-current"])
            .await
            .trim(),
        "feature/real"
    );
    client
        .wait_until(|client| {
            client
                .project_workspace(&archived_path)
                .is_some_and(|workspace| workspace.branch.as_deref() == Some("feature/real"))
        })
        .await;
    client.ok(Request::UnsubscribeThread(connection)).await;

    // With the deleted rule, deleting a thread removes its worktree, which the project forgets.
    client
        .ok(Request::SetCleanupRules(CleanupRules {
            deleted: true,
            ..CleanupRules::default()
        }))
        .await;
    client.ok(Request::DeleteThread(deleted)).await;
    client
        .wait_until(|client| {
            client.cleanup_entry(&deleted_path).is_some()
                && client.project_workspace(&deleted_path).is_none()
        })
        .await;
    let removed = client.cleanup_entry(&deleted_path).expect("listed");
    assert_eq!(
        (removed.outcome, removed.reason.as_str()),
        (CleanupOutcome::Removed, "Its thread was deleted")
    );
    assert!(!deleted_path.exists());

    // A worktree with nothing beyond origin's main is merged.
    client
        .ok(Request::SetCleanupRules(CleanupRules {
            merged: true,
            ..CleanupRules::default()
        }))
        .await;
    client
        .wait_until(|client| {
            client
                .cleanup_entry(&archived_path)
                .is_some_and(|entry| entry.reason == "Merged into main")
        })
        .await;
    assert!(!archived_path.exists());
    let kept = client.cleanup_entry(&changed_path).expect("listed");
    assert_eq!(kept.reason, "Has uncommitted changes (1 file)");
    let kept_bytes = kept.bytes;
    assert!(kept_bytes > 0);

    // Clean Up Now answers once its run ends, which reports what's left. One that stays isn't
    // measured again for that.
    std::fs::write(changed_path.join("NOTES.md"), [0; 1_000_000]).expect("a file");
    client.ok(Request::CleanUpNow).await;
    client
        .wait_until(|client| {
            client.cleanup_entry(&archived_path).is_none()
                && client.cleanup_entry(&changed_path).is_some()
        })
        .await;
    let kept = client.cleanup_entry(&changed_path).expect("listed");
    assert_eq!(kept.bytes, kept_bytes);

    // A workspace deleted outside cleanup is forgotten even when its thread still references it.
    std::fs::remove_dir_all(&changed_path).expect("removes externally");
    client.ok(Request::CleanUpNow).await;
    client
        .wait_until(|client| client.project_workspace(&changed_path).is_none())
        .await;

    // Deleted, a thread takes its checkpoints along though its worktree went before it: they're
    // in the project's repository. So does each of a removed project's, with its conversation.
    let checkpoints = async |thread_id: ThreadId| {
        let name = format!("/{}/", thread_id.0);
        git(
            &repository,
            &["for-each-ref", "--format=%(refname)", "refs/agentz"],
        )
        .await
        .lines()
        .filter(|reference| reference.contains(&name))
        .count()
    };
    let transcript = |thread_id: ThreadId| {
        server
            .data_dir
            .path()
            .join(format!("transcripts/{}.json", thread_id.0))
    };
    for thread_id in [archived, changed] {
        assert_ne!(checkpoints(thread_id).await, 0);
        assert!(transcript(thread_id).exists());
        client
            .ok(if thread_id == archived {
                Request::DeleteThread(thread_id)
            } else {
                Request::RemoveProject(project_id)
            })
            .await;
        let deadline = Instant::now() + TIMEOUT;
        while checkpoints(thread_id).await != 0 || transcript(thread_id).exists() {
            assert!(Instant::now() < deadline, "the thread left something");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }
}
