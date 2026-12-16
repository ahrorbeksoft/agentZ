//! Pastures' cleanup: the merged rule removing pastures, and deleting their build output by
//! hand or once their threads are idle, skipping a pasture whose thread works.

use super::*;
use agentz_protocol::storage::{CleanupOutcome, CleanupRules, IdleCleanup};

impl TestClient {
    /// A thread whose first message made it a pasture from origin/main, and the pasture.
    async fn thread_in_new_pasture(&mut self, project_id: ProjectId) -> (ThreadId, PathBuf) {
        let Response::ThreadCreated(thread_id) = self
            .ok(Request::CreateThread {
                project_id,
                agent_id: AgentId::new("mock"),
                workspace: WorkspaceChoice::New {
                    kind: WorkspaceKind::Pasture,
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
            .expect("the thread works in a pasture");
        (thread_id, path)
    }

    fn last_cleanup(&self) -> Option<&agentz_protocol::storage::CleanupReport> {
        self.events.iter().rev().find_map(|event| match event {
            Event::Storage(storage) => storage.cleanup.last_run.as_ref(),
            _ => None,
        })
    }
}

/// A project cloned from a bare origin, with one commit on main.
async fn project_with_origin(server: &TestServer) -> (tempfile::TempDir, PathBuf, String) {
    let remotes = tempfile::tempdir().expect("temp dir");
    let upstream = remotes.path().join("upstream");
    let origin = remotes
        .path()
        .join("origin.git")
        .to_string_lossy()
        .into_owned();
    std::fs::create_dir_all(&upstream).expect("a folder");
    git(&upstream, &["init", "-q", "-b", "main"]).await;
    std::fs::write(upstream.join("README.md"), "one\n").expect("a file");
    git(&upstream, &["add", "."]).await;
    commit(&upstream, "first").await;
    let upstream_path = upstream.to_string_lossy().into_owned();
    git(
        remotes.path(),
        &["clone", "-q", "--bare", &upstream_path, &origin],
    )
    .await;
    let repository = dunce::canonicalize(server.project_dir.path()).expect("a resolved path");
    git(&repository, &["clone", "-q", &origin, "."]).await;
    (remotes, repository, origin)
}

async fn commit(folder: &Path, message: &str) {
    git(
        folder,
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.com",
            "commit",
            "-q",
            "-m",
            message,
        ],
    )
    .await;
}

fn write(path: &Path, bytes: usize) {
    std::fs::create_dir_all(path.parent().expect("a folder")).expect("a folder");
    std::fs::write(path, vec![b'x'; bytes]).expect("a file");
}

/// The merged rule removes a pasture whose commit is in origin's main, though it was pushed
/// from the project, so the pasture's own remote branches never saw it; one whose branch is
/// pushed but not merged stays.
#[cfg(target_os = "macos")]
#[tokio::test(flavor = "multi_thread")]
async fn merged_pastures_are_removed() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let (_remotes, repository, _origin) = project_with_origin(&server).await;
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let project_id = client.add_project(&repository).await;
    let (merged, merged_path) = client.thread_in_new_pasture(project_id).await;
    let (unmerged, unmerged_path) = client.thread_in_new_pasture(project_id).await;
    for thread_id in [merged, unmerged] {
        client
            .ok(Request::UnsubscribeThread(ConnectionId::Thread(thread_id)))
            .await;
    }
    for (path, file) in [(&merged_path, "merged.md"), (&unmerged_path, "unmerged.md")] {
        std::fs::write(path.join(file), "work\n").expect("a file");
        git(path, &["add", "."]).await;
        commit(path, file).await;
    }
    // Merged from the project, as a branch brought back and pushed from there is.
    let merged_arg = merged_path.to_string_lossy();
    git(&repository, &["fetch", "-q", &merged_arg, "HEAD"]).await;
    git(&repository, &["push", "-q", "origin", "FETCH_HEAD:main"]).await;
    // As last fetched, before the merge: the cleanup fetches it first.
    git(
        &repository,
        &["update-ref", "refs/remotes/origin/main", "HEAD"],
    )
    .await;
    git(&unmerged_path, &["push", "-q", "origin", "HEAD:feature"]).await;

    client
        .ok(Request::SetCleanupRules(CleanupRules {
            merged: true,
            ..CleanupRules::default()
        }))
        .await;
    client
        .wait_until(|client| {
            client
                .last_cleanup()
                .is_some_and(|report| report.entries.len() == 2)
        })
        .await;
    let report = client.last_cleanup().expect("a run").clone();
    let outcome = |path: &Path| {
        report
            .entries
            .iter()
            .find(|entry| entry.path == path)
            .map(|entry| (entry.outcome, entry.reason.clone()))
            .expect("listed")
    };
    assert_eq!(
        outcome(&merged_path),
        (CleanupOutcome::Removed, "Merged into main".to_string())
    );
    assert!(!merged_path.exists());
    assert_eq!(
        outcome(&unmerged_path),
        (CleanupOutcome::Kept, "Not merged into main".to_string())
    );
    assert!(unmerged_path.exists());
}

/// Clean build output deletes `target`, `.build`, `DerivedData` and `.turbo` at a pasture's
/// top, nothing else and not what a link points at, and skips a pasture whose thread works,
/// refusing to clean that one by name. The idle rule cleans a pasture whose threads have been
/// idle that long, and leaves a recent one.
#[cfg(target_os = "macos")]
#[tokio::test(flavor = "multi_thread")]
async fn build_output_is_cleaned() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let (remotes, repository, _origin) = project_with_origin(&server).await;
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    client.ok(Request::WatchStorage(true)).await;
    let project_id = client.add_project(&repository).await;
    let (idle, idle_path) = client.thread_in_new_pasture(project_id).await;
    let (working, working_path) = client.thread_in_new_pasture(project_id).await;
    let outside = remotes.path().join("outside");
    write(&outside.join("kept.bin"), 1_000);
    for path in [&idle_path, &working_path] {
        write(&path.join("target/debug/app"), 300_000);
        write(&path.join("DerivedData/index"), 100_000);
        write(&path.join("src/target/kept"), 1_000);
    }
    std::os::unix::fs::symlink(&outside, idle_path.join(".build")).expect("a link");

    let working_connection = ConnectionId::Thread(working);
    client
        .ok(Request::Prompt {
            connection: working_connection,
            prompt: PromptPart::text("running"),
            message_id: None,
        })
        .await;
    client
        .wait_until(|client| client.thread(working_connection).is_working())
        .await;
    let refused = client
        .request(Request::CleanBuildOutput(Some(working_path.clone())))
        .await
        .expect_err("its thread works");
    assert_eq!(refused.message, "its thread is working");

    let Response::BuildOutputCleaned(freed) = client.ok(Request::CleanBuildOutput(None)).await
    else {
        panic!("expected what was freed");
    };
    assert!((400_000..500_000).contains(&freed), "{freed}");
    for gone in ["target", "DerivedData"] {
        assert!(!idle_path.join(gone).exists(), "{gone}");
        assert!(working_path.join(gone).exists(), "{gone}");
    }
    assert!(idle_path.join("README.md").exists());
    assert!(idle_path.join("src/target/kept").exists());
    assert!(idle_path.join(".build").is_symlink());
    assert!(outside.join("kept.bin").exists());
    client
        .wait_until(|client| {
            client
                .storage_of(&idle_path)
                .is_some_and(|checkout| checkout.build_bytes == 0)
        })
        .await;

    client.ok(Request::Cancel(working_connection)).await;
    client
        .wait_until(|client| !client.thread(working_connection).is_working())
        .await;
    let Response::BuildOutputCleaned(freed) = client
        .ok(Request::CleanBuildOutput(Some(working_path.clone())))
        .await
    else {
        panic!("expected what was freed");
    };
    assert!((400_000..500_000).contains(&freed), "{freed}");
    assert!(!working_path.join("target").exists());

    // Ten days without activity in the idle one's thread.
    for path in [&idle_path, &working_path] {
        write(&path.join("target/debug/app"), 300_000);
    }
    client.ok(Request::Shutdown).await;
    tokio::time::timeout(TIMEOUT, server.handle.stopped())
        .await
        .expect("the server stops");
    drop(client);
    let state_path = server.data_dir.path().join("state.json");
    let mut state: Value =
        serde_json::from_slice(&std::fs::read(&state_path).expect("the state")).expect("JSON");
    let long_ago =
        serde_json::to_value(SystemTime::now() - Duration::from_secs(10 * 86_400)).expect("a time");
    let thread = state["threads"]
        .as_array_mut()
        .expect("threads")
        .iter_mut()
        .find(|thread| thread["id"] == json!(idle.0))
        .expect("the idle thread");
    thread["last_activity_at"] = long_ago.clone();
    thread["created_at"] = long_ago;
    std::fs::write(&state_path, serde_json::to_vec(&state).expect("JSON")).expect("the state");
    let Some(server) = TestServer::start_with(server.data_dir, server.project_dir) else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    client
        .ok(Request::SetCleanupRules(CleanupRules {
            idle_build_output: IdleCleanup::AfterWeek,
            ..CleanupRules::default()
        }))
        .await;
    client
        .wait_until(|client| client.last_cleanup().is_some())
        .await;
    assert!(!idle_path.join("target").exists());
    assert!(idle_path.exists());
    assert!(working_path.join("target/debug/app").exists());
    drop(remotes);
}

impl TestClient {
    fn storage_of(&self, path: &Path) -> Option<&agentz_protocol::storage::CheckoutStorage> {
        self.events.iter().rev().find_map(|event| match event {
            Event::Storage(storage) => storage
                .checkouts
                .iter()
                .find(|checkout| checkout.path == path),
            _ => None,
        })
    }
}
