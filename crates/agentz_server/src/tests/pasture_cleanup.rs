//! Pastures' cleanup: the merged rule removing pastures, what else they alone hold keeping them,
//! and deleting their build output by hand or once their threads are idle, skipping a pasture
//! whose thread works.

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

    /// Waits for a cleanup run to say this of the folder.
    async fn wait_for_reason(&mut self, path: &Path, reason: &str) {
        self.wait_until(|client| {
            client.last_cleanup().is_some_and(|report| {
                report
                    .entries
                    .iter()
                    .any(|entry| entry.path == path && entry.reason == reason)
            })
        })
        .await;
    }

    async fn prompt_in_pasture(&mut self, thread_id: ThreadId, text: &str) {
        let connection = ConnectionId::Thread(thread_id);
        self.subscribe_thread(connection).await;
        self.ok(Request::Prompt {
            connection,
            prompt: PromptPart::text(text),
            message_id: None,
        })
        .await;
        self.wait_until(|client| {
            client.user_messages(thread_id).contains(&text.to_string())
                && !client.thread(connection).is_working()
                && client.thread(connection).workspace_setup().is_none()
        })
        .await;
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

/// An archived thread's pasture stays for what a clean status and a pushed `HEAD` don't tell, a
/// paused rebase and a commit on another branch, and while its project's folder is missing.
/// With neither it goes, and comes back with the commit only origin had.
#[tokio::test(flavor = "multi_thread")]
async fn a_pasture_stays_for_what_only_it_holds() {
    use agentz_protocol::storage::ArchivedCleanup;

    let Some(server) = TestServer::start() else {
        return;
    };
    let (_remotes, repository, _origin) = project_with_origin(&server).await;
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let project_id = client.add_project(&repository).await;
    let (thread, path) = client.thread_in_new_pasture(project_id).await;
    client
        .ok(Request::UnsubscribeThread(ConnectionId::Thread(thread)))
        .await;
    std::fs::write(path.join("work.md"), "work\n").expect("a file");
    git(&path, &["add", "."]).await;
    commit(&path, "work").await;
    git(&path, &["push", "-q", "origin", "HEAD:work"]).await;
    git(&path, &["branch", "spike"]).await;
    git(
        &path,
        &[
            "-c",
            "sequence.editor=echo break >",
            "rebase",
            "-q",
            "-i",
            "HEAD",
        ],
    )
    .await;
    client.ok(Request::ArchiveThread(thread)).await;
    client
        .ok(Request::SetCleanupRules(CleanupRules {
            archived: ArchivedCleanup::RightAway,
            ..CleanupRules::default()
        }))
        .await;
    client.wait_for_reason(&path, "A rebase is paused").await;
    git(&path, &["rebase", "--abort"]).await;

    git(&path, &["checkout", "-q", "spike"]).await;
    std::fs::write(path.join("spike.md"), "spike\n").expect("a file");
    git(&path, &["add", "."]).await;
    commit(&path, "spike").await;
    git(&path, &["checkout", "-q", "-"]).await;
    client.ok(Request::CleanUpNow).await;
    client
        .wait_for_reason(&path, "Has commits on spike the project doesn't have")
        .await;
    git(&path, &["push", "-q", "origin", "spike"]).await;

    let moved = repository.with_file_name("moved");
    std::fs::rename(&repository, &moved).expect("moves the project");
    client.ok(Request::CleanUpNow).await;
    client
        .wait_for_reason(&path, "Its project's folder is missing")
        .await;
    std::fs::rename(&moved, &repository).expect("moves it back");
    assert!(path.exists());

    client.ok(Request::CleanUpNow).await;
    client.wait_for_reason(&path, "Archived").await;
    assert!(!path.exists());
    client.ok(Request::UnarchiveThread(thread)).await;
    client.prompt_in_pasture(thread, "again").await;
    assert!(path.join("work.md").exists());
}

/// A turn that starts while a removal by hand still reads the checkout has work the removal
/// didn't look at, so the folder stays.
#[tokio::test(flavor = "multi_thread")]
async fn a_turn_begun_while_a_removal_looks_keeps_its_pasture() {
    use std::os::unix::fs::PermissionsExt as _;

    let Some(server) = TestServer::start() else {
        return;
    };
    let (remotes, repository, _origin) = project_with_origin(&server).await;
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let project_id = client.add_project(&repository).await;
    let (thread, path) = client.thread_in_new_pasture(project_id).await;
    // git asks this what changed as it reads the status, which holds the removal there.
    let (asked, answer) = (remotes.path().join("asked"), remotes.path().join("answer"));
    let monitor = remotes.path().join("fsmonitor");
    let script = format!(
        "#!/bin/sh\ntouch '{}'\ntries=0\nwhile [ ! -e '{}' ] && [ $tries -lt 300 ]; do\n  \
         sleep 0.1\n  tries=$((tries + 1))\ndone\nexit 1\n",
        asked.display(),
        answer.display()
    );
    std::fs::write(&monitor, script).expect("a script");
    std::fs::set_permissions(&monitor, std::fs::Permissions::from_mode(0o755)).expect("a script");
    let monitor = monitor.to_string_lossy();
    git(&path, &["config", "core.fsmonitor", &monitor]).await;

    let mut other = server.connect().await;
    let removing = tokio::spawn({
        let path = path.clone();
        async move {
            other
                .request(Request::RemoveWorkspace { path, force: false })
                .await
        }
    });
    tokio::time::timeout(TIMEOUT, async {
        while !asked.exists() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("it reads the status");
    let connection = ConnectionId::Thread(thread);
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("running"),
            message_id: None,
        })
        .await;
    client
        .wait_until(|client| client.thread(connection).is_working())
        .await;
    std::fs::write(&answer, "").expect("a file");
    let refused = removing
        .await
        .expect("it ends")
        .expect_err("a thread works there now");
    assert_eq!(
        refused.message,
        "a thread is working there; stop it before removing it"
    );
    assert!(path.join("README.md").exists());
    client.ok(Request::Cancel(connection)).await;
}

/// Pastures kept on another drive, whose folder is gone while it isn't connected: the project
/// still has them, a message to one's thread says so instead of making another, and once the
/// drive is back all is as it was.
#[tokio::test(flavor = "multi_thread")]
async fn a_pasture_on_a_drive_that_isnt_connected_is_kept() {
    let drives = tempfile::tempdir().expect("temp dir");
    let drives = dunce::canonicalize(drives.path()).expect("a resolved path");
    let drive = drives.join("Work");
    std::fs::create_dir_all(drive.join("pastures")).expect("a folder");
    let data_dir = tempfile::tempdir().expect("temp dir");
    std::os::unix::fs::symlink(drive.join("pastures"), data_dir.path().join("pastures"))
        .expect("a link");
    let project_dir = tempfile::tempdir().expect("temp dir");
    let Some(server) = TestServer::start_with(data_dir, project_dir) else {
        return;
    };
    let (_remotes, repository, _origin) = project_with_origin(&server).await;
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let project_id = client.add_project(&repository).await;
    let (thread, path) = client.thread_in_new_pasture(project_id).await;
    assert!(path.starts_with(&drive), "{}", path.display());
    std::fs::write(path.join("work.md"), "the only copy\n").expect("a file");
    client.ok(Request::Shutdown).await;
    tokio::time::timeout(TIMEOUT, server.handle.stopped())
        .await
        .expect("the server stops");
    drop(client);

    // A starting server forgets workspaces that were deleted.
    let unplugged = drives.join("unplugged");
    std::fs::rename(&drive, &unplugged).expect("disconnects the drive");
    let Some(server) = TestServer::start_with(server.data_dir, server.project_dir) else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let connection = ConnectionId::Thread(thread);
    client.subscribe_thread(connection).await;
    client.ok(Request::ArchiveThread(thread)).await;
    let refused = client
        .request(Request::Prompt {
            connection,
            prompt: PromptPart::text("hello?"),
            message_id: None,
        })
        .await
        .expect_err("its folder is away");
    client.ok(Request::SubscribeSession).await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    client.projects = Some(session.projects);
    assert!(
        client
            .project_thread(thread)
            .is_some_and(|thread| thread.archived_at.is_some()),
        "a message refused brings nothing back"
    );
    assert!(
        refused.message.contains("on a drive that isn't connected"),
        "{}",
        refused.message
    );
    let removal = client
        .ok(Request::RemoveWorkspace {
            path: path.clone(),
            force: false,
        })
        .await;
    assert!(
        matches!(
            removal,
            Response::WorkspaceRemoval(WorkspaceRemoval::NeedsConfirmation(_))
        ),
        "{removal:?}"
    );

    std::fs::rename(&unplugged, &drive).expect("connects the drive");
    client.prompt_in_pasture(thread, "again").await;
    assert_eq!(
        std::fs::read_to_string(path.join("work.md")).expect("the file"),
        "the only copy\n"
    );
}

/// Clean build output deletes `target`, `.build`, `DerivedData` and `.turbo` at a pasture's
/// top, nothing else and not what a link points at, and skips a pasture whose thread works,
/// refusing to clean that one by name, or where a command runs in a terminal. The idle rule
/// cleans a pasture whose threads have been idle that long, and leaves a recent one.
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
    // A dev server in the thread's own terminal uses it as much; its shell alone doesn't.
    let terminal = TerminalKey::Drawer(working);
    client.subscribe_terminal(terminal.clone()).await;
    client
        .type_into(&terminal, "echo serv''ing; sleep 300; echo end''ed\n")
        .await;
    client.wait_for_screen(&terminal, "serving").await;
    let deadline = Instant::now() + TIMEOUT;
    let refused = loop {
        assert!(Instant::now() < deadline, "the running command isn't seen");
        match client
            .request(Request::CleanBuildOutput(Some(working_path.clone())))
            .await
        {
            // `sleep` is in front a moment after the words.
            Ok(_) => write(&working_path.join("target/debug/app"), 300_000),
            Err(refused) => break refused,
        }
    };
    assert_eq!(refused.message, "a command runs in a terminal there");
    client.type_into(&terminal, "\x03").await;
    client.type_into(&terminal, "echo ba''ck\n").await;
    client.wait_for_screen(&terminal, "back").await;
    write(&working_path.join("target/debug/app"), 300_000);
    write(&working_path.join("DerivedData/index"), 100_000);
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

/// A server that ends while a removed pasture made again runs its setup commands leaves its
/// folder there, where other threads can work until Retry: what they wrote stays. The message,
/// which came from the queue, waits with the pasture alone, and goes once.
#[tokio::test(flavor = "multi_thread")]
async fn retry_keeps_a_pasture_another_thread_works_in_by_then() {
    use agentz_protocol::workspace::{SetupStepKind, SetupStepState, WorkspaceSetup};

    let Some(server) = TestServer::start() else {
        return;
    };
    let (remotes, repository, _origin) = project_with_origin(&server).await;
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let project_id = client.add_project(&repository).await;
    let (thread_id, pasture) = client.thread_in_new_pasture(project_id).await;
    let connection = ConnectionId::Thread(thread_id);
    client.ok(Request::UnsubscribeThread(connection)).await;
    std::fs::write(pasture.join("merged.md"), "work\n").expect("a file");
    git(&pasture, &["add", "."]).await;
    commit(&pasture, "merged").await;
    git(&pasture, &["push", "-q", "origin", "HEAD:main"]).await;
    client
        .ok(Request::SetCleanupRules(CleanupRules {
            merged: true,
            ..CleanupRules::default()
        }))
        .await;
    client.wait_for_reason(&pasture, "Merged into main").await;
    assert!(!pasture.exists());
    client
        .ok(Request::SetCleanupRules(CleanupRules::default()))
        .await;

    let gate = remotes.path().join("gate");
    let held = format!("while [ ! -e '{}' ]; do sleep 0.02; done", gate.display());
    std::fs::write(
        repository.join(".cow.json"),
        json!({"post_clone": {"run": [held]}}).to_string(),
    )
    .expect("a file");
    client.subscribe_thread(connection).await;
    client
        .ok(Request::QueueMessage {
            connection,
            prompt: PromptPart::text("go on"),
            message_id: None,
        })
        .await;
    let setup = |client: &TestClient| client.thread(connection).workspace_setup().cloned();
    client
        .wait_until(|client| {
            setup(client).is_some_and(|setup| {
                setup.steps.iter().any(|step| {
                    matches!(step.kind, SetupStepKind::Command(_))
                        && step.state == SetupStepState::Running
                })
            })
        })
        .await;

    let server = super::workspace_setups::restart(server, client).await;
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    client.subscribe_thread(connection).await;
    client
        .wait_until(|client| setup(client).is_some_and(|setup| WorkspaceSetup::is_failed(&setup)))
        .await;
    client
        .ok(Request::CreateThread {
            project_id,
            agent_id: AgentId::new("mock"),
            workspace: WorkspaceChoice::Existing(pasture.clone()),
            account: Default::default(),
            config_options: Vec::new(),
        })
        .await;
    let written = pasture.join("written-since.md");
    std::fs::write(&written, "another thread's\n").expect("a file");
    std::fs::write(&gate, "").expect("a file");
    client.ok(Request::RetryWorkspaceSetup(thread_id)).await;
    client
        .wait_until(|client| {
            client
                .user_messages(thread_id)
                .contains(&"go on".to_string())
                && !client.thread(connection).is_working()
                && setup(client).is_none()
        })
        .await;
    assert!(written.exists());
    assert_eq!(client.user_messages(thread_id), ["hello", "go on"]);
    assert!(client.queued_texts(thread_id).is_empty());
}
