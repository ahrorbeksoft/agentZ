//! A thread that moves between two real servers, the one it goes to killed in the middle of
//! making it.

// A checkout is held open by a filter that's a shell script.
#![cfg(unix)]
#![allow(
    clippy::disallowed_methods,
    reason = "starts the servers as the app does, before anything else runs"
)]

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use agentz_client::Connection;
use agentz_client::thread_move::{MoveOutcome, MovePlan, boxed, drive, settle};
use agentz_protocol::accounts::{AccountChoice, AccountId};
use agentz_protocol::agents::AgentId;
use agentz_protocol::thread_move::{MoveId, MoveState, MovedMachine};
use agentz_protocol::workspace::WorkspaceChoice;
use agentz_protocol::{ClientKind, ConnectionId, PromptPart, Request, Response};
use projects::{ProjectId, ThreadId, WorkspaceKind};

#[path = "support/processes.rs"]
mod processes;

const TIMEOUT: Duration = Duration::from_secs(30);

struct Machine {
    data_dir: tempfile::TempDir,
    project_dir: tempfile::TempDir,
}

impl Machine {
    fn new(python: &Path) -> Self {
        // `server.sock`'s path must fit in `SUN_LEN`.
        let data_dir = tempfile::Builder::new()
            .prefix("az")
            .tempdir_in("/tmp")
            .expect("temp dir");
        let script = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../agent_thread/test_support/mock_agent.py");
        let agents = data_dir.path().join("agents");
        std::fs::create_dir_all(&agents).expect("agents dir");
        std::fs::write(
            agents.join("custom.json"),
            serde_json::json!({"mock": {"name": "Mock", "command": {
                "path": python, "args": [script], "env": {}},
                "accounts": {"home_variables": {"MOCK_HOME": ""}}}})
            .to_string(),
        )
        .expect("custom agents");
        std::fs::write(
            agents.join("accounts.json"),
            serde_json::json!({"mock": {"accounts": [{"id": 1}], "last_id": 1}}).to_string(),
        )
        .expect("the mock's account");
        Self {
            data_dir,
            project_dir: tempfile::tempdir().expect("temp dir"),
        }
    }

    fn command(&self, argument: &str) {
        let status = std::process::Command::new(env!("CARGO_BIN_EXE_agentz-server"))
            .arg(argument)
            .env("AGENTZ_DATA_DIR", self.data_dir.path())
            .env_remove("AGENTZ_SOCKET")
            .env(agentz_client::tailscale::TAILSCALE_ENV_VAR, "")
            .status()
            .expect("runs");
        assert!(status.success(), "{argument} failed");
    }

    async fn connect(&self) -> Connection {
        let (connection, mut events) = agentz_client::connect_local(
            &tokio::runtime::Handle::current(),
            &paths::server_socket_in(self.data_dir.path()),
            ClientKind::App,
            "0.0.0-test".into(),
        )
        .await
        .expect("connects");
        tokio::spawn(async move { while events.next().await.is_some() {} });
        connection
    }
}

impl Drop for Machine {
    fn drop(&mut self) {
        self.command("stop");
    }
}

fn git(folder: &Path, arguments: &[&str]) -> String {
    let output = std::process::Command::new("git")
        .args(arguments)
        .current_dir(folder)
        .output()
        .expect("git runs");
    assert!(output.status.success(), "git {arguments:?} failed");
    String::from_utf8_lossy(&output.stdout).into_owned()
}

async fn ask(connection: &Connection, request: Request) -> Response {
    let description = format!("{request:?}");
    tokio::time::timeout(TIMEOUT, connection.request(request))
        .await
        .unwrap_or_else(|_| panic!("no answer to {description}"))
        .unwrap_or_else(|error| panic!("{description} failed: {error:#}"))
}

async fn threads(connection: &Connection) -> Vec<projects::Thread> {
    match ask(connection, Request::SubscribeSession).await {
        Response::Session(session) => session.projects.threads,
        response => panic!("expected the session: {response:?}"),
    }
}

async fn entries(connection: &Connection, thread_id: ThreadId) -> usize {
    let thread = ConnectionId::Thread(thread_id);
    match ask(connection, Request::SubscribeThread(thread)).await {
        Response::Thread(window) => window.into_view().entries().len(),
        response => panic!("expected the thread: {response:?}"),
    }
}

async fn until(what: &str, mut done: impl AsyncFnMut() -> bool) {
    let deadline = Instant::now() + TIMEOUT;
    while !done().await {
        assert!(Instant::now() < deadline, "timed out waiting until {what}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

async fn new_thread(connection: &Connection, project_id: ProjectId) -> ThreadId {
    let request = Request::CreateThread {
        project_id,
        agent_id: AgentId::new("mock"),
        workspace: WorkspaceChoice::New {
            kind: WorkspaceKind::Worktree,
            base: None,
            branch: Some("feature".into()),
        },
        account: Default::default(),
        config_options: Vec::new(),
    };
    match ask(connection, request).await {
        Response::ThreadCreated(thread_id) => thread_id,
        response => panic!("expected a thread: {response:?}"),
    }
}

async fn add_project(connection: &Connection, path: &Path) -> ProjectId {
    let path = path.to_path_buf();
    match ask(connection, Request::AddProject { path }).await {
        Response::ProjectAdded(project_id) => project_id,
        response => panic!("expected a project: {response:?}"),
    }
}

fn over(connection: &Connection) -> impl agentz_client::thread_move::Machine + use<> {
    let connection = connection.clone();
    move |request| {
        let answer = connection.request(Request::MoveThread(request));
        boxed(async move {
            match answer.await? {
                Response::MoveThread(answer) => Ok(answer),
                answer => anyhow::bail!("unexpected answer: {answer:?}"),
            }
        })
    }
}

fn machine(name: &str) -> MovedMachine {
    MovedMachine {
        id: format!("{name}-id"),
        label: name.into(),
        host: format!("{name}.local"),
    }
}

/// Killed while it checks the thread's files out, the server it goes to takes away what it had
/// made as it starts again, and no new thread gets any of it. Asked again, it makes the thread.
#[tokio::test(flavor = "multi_thread")]
async fn a_server_killed_in_an_import_starts_it_over() {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let Some(python) = std::env::split_paths(&path)
        .map(|dir| dir.join("python3"))
        .find(|candidate| candidate.is_file())
    else {
        eprintln!("skipping: python3 not found");
        return;
    };
    let (here, there) = (Machine::new(&python), Machine::new(&python));
    let project = here.project_dir.path();
    git(project, &["init", "--quiet", "--initial-branch", "main"]);
    for folder in [project, there.project_dir.path()] {
        if folder != project {
            let from = project.to_string_lossy();
            git(folder, &["clone", "--quiet", &from, "."]);
        }
        git(folder, &["config", "user.name", "Test"]);
        git(folder, &["config", "user.email", "test@example.com"]);
        if folder == project {
            std::fs::write(folder.join(".gitattributes"), "held.txt filter=held\n").expect("write");
            std::fs::write(folder.join("held.txt"), "held\n").expect("write");
            git(folder, &["add", "."]);
            git(folder, &["commit", "--quiet", "--message", "Start"]);
        }
    }
    // Checking `held.txt` out waits there until the test lets it go.
    let gate = tempfile::tempdir().expect("temp dir");
    let (reached, open) = (gate.path().join("reached"), gate.path().join("open"));
    let filter = format!(
        "touch {}; while [ ! -e {} ]; do sleep 0.05; done; cat",
        reached.display(),
        open.display()
    );
    git(
        there.project_dir.path(),
        &["config", "filter.held.smudge", &filter],
    );

    here.command("start");
    there.command("start");
    let (source, target) = (here.connect().await, there.connect().await);
    let from = add_project(&source, project).await;
    let to = add_project(&target, there.project_dir.path()).await;
    let thread_id = new_thread(&source, from).await;
    ask(
        &source,
        Request::Prompt {
            connection: ConnectionId::Thread(thread_id),
            prompt: PromptPart::text("write work.txt unsaved"),
            message_id: None,
        },
    )
    .await;
    until("the turn ends", async || {
        threads(&source)
            .await
            .iter()
            .any(|thread| thread.id == thread_id && thread.completed_at.is_some())
    })
    .await;

    let id = MoveId(format!("{:032x}", 1));
    let plan = MovePlan {
        id: id.clone(),
        thread_id,
        from: machine("mac"),
        to: machine("devbox1"),
        project_id: Some(to),
        agent_id: AgentId::new("mock"),
        account: AccountChoice::Account(AccountId(1)),
        same_login: false,
        commits: Vec::new(),
    };
    let old_pid = target.welcome().pid.to_string();
    let moving = tokio::spawn({
        let (source, target) = (over(&source), over(&target));
        async move { drive(&source, &target, plan, |_| {}).await }
    });
    until("the files are checked out", async || reached.exists()).await;
    processes::kill(&old_pid);
    until("the server died", async || !processes::is_running(&old_pid)).await;
    assert_eq!(moving.await.expect("ends"), MoveOutcome::Unknown);

    there.command("start");
    let target = there.connect().await;
    until("what it had made is gone", async || {
        git(there.project_dir.path(), &["worktree", "list"])
            .lines()
            .count()
            == 1
    })
    .await;
    assert!(threads(&target).await.is_empty());
    let other = new_thread(&target, to).await;
    assert_eq!(entries(&target, other).await, 0);
    let there_branches = git(there.project_dir.path(), &["branch", "--list", "feature"]);
    assert_eq!(there_branches, "");

    std::fs::write(&open, "").expect("let it go");
    let changed = match &threads(&source).await[0].moving_to {
        Some(moving) => match &moving.state {
            MoveState::Confirming { changed } => changed.clone(),
            state => panic!("it doesn't wait: {state:?}"),
        },
        None => panic!("it goes on here"),
    };
    let outcome = settle(&over(&source), &over(&target), id, changed).await;
    let MoveOutcome::Moved(moved) = outcome else {
        panic!("it didn't move: {outcome:?}");
    };
    assert!(entries(&target, moved).await > 0);
    let folder = threads(&target)
        .await
        .into_iter()
        .find(|thread| thread.id == moved)
        .and_then(|thread| thread.workspace)
        .expect("its folder");
    assert_eq!(
        std::fs::read_to_string(folder.join("work.txt")).expect("the work"),
        "unsaved\n"
    );
    assert!(threads(&source).await[0].has_moved());
}
