//! A thread that moves between two real servers: the one it goes to killed in the middle of
//! making it, and either of them updated on the way.

// A checkout is held open by a filter that's a shell script.
#![cfg(unix)]
#![allow(
    clippy::disallowed_methods,
    reason = "starts the servers as the app does, before anything else runs"
)]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use agentz_client::Connection;
use agentz_client::thread_move::{MoveOutcome, MovePlan, boxed, drive, settle};
use agentz_protocol::accounts::{AccountChoice, AccountId};
use agentz_protocol::agents::AgentId;
use agentz_protocol::thread::SetupKind;
use agentz_protocol::thread_move::{MoveId, MoveRequest, MoveState, MovedMachine};
use agentz_protocol::workspace::WorkspaceChoice;
use agentz_protocol::{
    ClientKind, ConnectionId, PeerMachine, Peers, PromptPart, Request, Response,
};
use projects::{ProjectId, ThreadId, WorkspaceKind};
use tokio::sync::Notify;

#[path = "support/processes.rs"]
mod processes;

const TIMEOUT: Duration = Duration::from_secs(30);

struct Machine {
    data_dir: tempfile::TempDir,
    project_dir: tempfile::TempDir,
}

impl Machine {
    /// `None`, with a word, where the mock can't run.
    fn new() -> Option<Self> {
        let path = std::env::var_os("PATH").unwrap_or_default();
        let Some(python) = std::env::split_paths(&path)
            .map(|dir| dir.join("python3"))
            .find(|candidate| candidate.is_file())
        else {
            eprintln!("skipping: python3 not found");
            return None;
        };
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
                "path": python, "args": [script], "env": {"MOCK_MCP_ACP": "1"}},
                "accounts": {"home_variables": {"MOCK_HOME": ""}}}})
            .to_string(),
        )
        .expect("custom agents");
        std::fs::write(
            agents.join("accounts.json"),
            serde_json::json!({"mock": {"accounts": [{"id": 1}], "last_id": 1}}).to_string(),
        )
        .expect("the mock's account");
        Some(Self {
            data_dir,
            project_dir: tempfile::tempdir().expect("temp dir"),
        })
    }

    fn command(&self, argument: &str) {
        self.command_with(argument, &std::env::var_os("PATH").unwrap_or_default());
    }

    fn command_with(&self, argument: &str, path: &std::ffi::OsStr) {
        let status = std::process::Command::new(env!("CARGO_BIN_EXE_agentz-server"))
            .arg(argument)
            .env("PATH", path)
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

    /// Hands the server off to a new one, whatever it's in the middle of, and connects to that
    /// one. `asks_about` are the threads it won't stop without being told to.
    async fn update(&self, connection: &Connection, asks_about: &[String]) -> Connection {
        let old_pid = connection.welcome().pid;
        let hand_off = |stop_running_turns| Request::HandOff {
            stop_running_turns,
            executable: None,
        };
        if !asks_about.is_empty() {
            let answer = ask(connection, hand_off(false)).await;
            assert_eq!(answer, Response::TurnsRunning(asks_about.to_vec()));
        }
        let answer = ask(connection, hand_off(!asks_about.is_empty())).await;
        assert_eq!(answer, Response::Ok);
        until("the old server is gone", async || {
            !processes::is_running(&old_pid.to_string())
        })
        .await;
        let connection = self.connect().await;
        assert_ne!(connection.welcome().pid, old_pid);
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

async fn new_thread(connection: &Connection, project_id: ProjectId, branch: &str) -> ThreadId {
    let request = Request::CreateThread {
        project_id,
        agent_id: AgentId::new("mock"),
        workspace: WorkspaceChoice::New {
            kind: WorkspaceKind::Worktree,
            base: None,
            branch: Some(branch.into()),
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

/// The machine, whose first request of that name isn't sent before the test lets it go.
struct Held {
    step: &'static str,
    reached: Arc<Notify>,
    go: Arc<Notify>,
}

impl Held {
    fn at(step: &'static str) -> Self {
        Self {
            step,
            reached: Default::default(),
            go: Default::default(),
        }
    }

    fn over(&self, connection: &Connection) -> impl agentz_client::thread_move::Machine + use<> {
        let machine = Arc::new(over(connection));
        let (step, reached, go) = (self.step, self.reached.clone(), self.go.clone());
        let was_held = AtomicBool::new(false);
        move |request: MoveRequest| {
            let is_held =
                format!("{request:?}").starts_with(step) && !was_held.swap(true, Ordering::Relaxed);
            if !is_held {
                return machine(request);
            }
            let (machine, reached, go) = (machine.clone(), reached.clone(), go.clone());
            boxed(async move {
                reached.notify_one();
                go.notified().await;
                machine(request).await
            })
        }
    }
}

fn machine(name: &str) -> MovedMachine {
    MovedMachine {
        id: format!("{name}-id"),
        label: name.into(),
        host: format!("{name}.local"),
    }
}

/// A project with a commit.
fn make_project(machine: &Machine) {
    let folder = machine.project_dir.path();
    git(folder, &["init", "--quiet", "--initial-branch", "main"]);
    name_the_author(folder);
    std::fs::write(folder.join(".gitattributes"), "held.txt filter=held\n").expect("write");
    std::fs::write(folder.join("held.txt"), "held\n").expect("write");
    git(folder, &["add", "."]);
    git(folder, &["commit", "--quiet", "--message", "Start"]);
}

fn name_the_author(folder: &Path) {
    git(folder, &["config", "user.name", "Test"]);
    git(folder, &["config", "user.email", "test@example.com"]);
}

/// A `PATH` whose git takes a while to unlock a worktree, the first thing an undone import does.
fn slow_git(folder: &Path) -> std::ffi::OsString {
    use std::os::unix::fs::PermissionsExt as _;

    let path = std::env::var_os("PATH").unwrap_or_default();
    let git = std::env::split_paths(&path)
        .map(|dir| dir.join("git"))
        .find(|candidate| candidate.is_file())
        .expect("git");
    let script = folder.join("git");
    let text = format!(
        "#!/bin/sh\ncase \"$*\" in *'worktree unlock'*) sleep 2;; esac\nexec '{}' \"$@\"\n",
        git.display()
    );
    std::fs::write(&script, text).expect("write");
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).expect("runs");
    let folders = std::iter::once(folder.to_path_buf()).chain(std::env::split_paths(&path));
    std::env::join_paths(folders).expect("a path")
}

/// The project on both machines, the second a clone of the first.
fn make_checkouts(here: &Machine, there: &Machine) {
    make_project(here);
    let from = here.project_dir.path().to_string_lossy();
    let folder = there.project_dir.path();
    git(folder, &["clone", "--quiet", &from, "."]);
    name_the_author(folder);
}

/// A thread in its own worktree, with work in it that isn't committed.
async fn thread_with_work(source: &Connection, project_id: ProjectId, branch: &str) -> ThreadId {
    let thread_id = new_thread(source, project_id, branch).await;
    prompt_and_wait(source, thread_id, "write work.txt unsaved").await;
    thread_id
}

async fn prompt_and_wait(connection: &Connection, thread_id: ThreadId, text: &str) {
    let before = find(&threads(connection).await, thread_id).completed_at;
    ask(
        connection,
        Request::Prompt {
            connection: ConnectionId::Thread(thread_id),
            prompt: PromptPart::text(text),
            message_id: None,
        },
    )
    .await;
    until("the turn ends", async || {
        find(&threads(connection).await, thread_id).completed_at != before
    })
    .await;
}

fn find(threads: &[projects::Thread], thread_id: ThreadId) -> &projects::Thread {
    threads
        .iter()
        .find(|thread| thread.id == thread_id)
        .expect("the thread")
}

fn plan(number: u8, thread_id: ThreadId, to: ProjectId) -> MovePlan {
    MovePlan {
        id: MoveId(format!("{number:032x}")),
        thread_id,
        from: machine("mac"),
        to: machine("devbox1"),
        project_id: Some(to),
        agent_id: AgentId::new("mock"),
        account: AccountChoice::Account(AccountId(1)),
        same_login: false,
        commits: Vec::new(),
    }
}

/// Killed while it checks the thread's files out, the server it goes to takes away what it had
/// made as it starts again, and no new thread gets any of it. Asked again, it makes the thread.
/// An update asked for meanwhile waits for that alone.
#[tokio::test(flavor = "multi_thread")]
async fn a_server_killed_in_an_import_starts_it_over() {
    let (Some(here), Some(there)) = (Machine::new(), Machine::new()) else {
        return;
    };
    make_checkouts(&here, &there);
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
    let from = add_project(&source, here.project_dir.path()).await;
    let to = add_project(&target, there.project_dir.path()).await;
    let thread_id = thread_with_work(&source, from, "feature").await;

    let plan = plan(1, thread_id, to);
    let id = plan.id.clone();
    let old_pid = target.welcome().pid.to_string();
    let moving = tokio::spawn({
        let (source, target) = (over(&source), over(&target));
        async move { drive(&source, &target, plan, |_| {}).await }
    });
    until("the files are checked out", async || reached.exists()).await;
    processes::kill(&old_pid);
    until("the server died", async || !processes::is_running(&old_pid)).await;
    assert_eq!(moving.await.expect("ends"), MoveOutcome::Unknown);

    let slow = tempfile::tempdir().expect("temp dir");
    there.command_with("start", &slow_git(slow.path()));
    let target = there.connect().await;
    let target = there.update(&target, &[]).await;
    until("what it had made is gone", async || {
        git(there.project_dir.path(), &["worktree", "list"])
            .lines()
            .count()
            == 1
    })
    .await;
    assert!(threads(&target).await.is_empty());
    let other = new_thread(&target, to, "feature").await;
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

/// Either server updated in the middle of a move: before the other machine is asked to take the
/// thread, it goes on where it was, and after that only the other machine's answer counts, which
/// the new servers still give. There's one of it throughout, with its work.
#[tokio::test(flavor = "multi_thread")]
async fn a_server_updated_during_a_move_leaves_one_thread() {
    let (Some(here), Some(there)) = (Machine::new(), Machine::new()) else {
        return;
    };
    make_checkouts(&here, &there);
    here.command("start");
    there.command("start");
    let (mut source, mut target) = (here.connect().await, there.connect().await);
    let from = add_project(&source, here.project_dir.path()).await;
    let to = add_project(&target, there.project_dir.path()).await;
    let mut thread_id = thread_with_work(&source, from, "feature").await;
    let title = find(&threads(&source).await, thread_id).title.to_string();
    let entries_here = entries(&source, thread_id).await;

    let updates = [
        ("WritePart", false),
        ("WritePart", true),
        ("Import", false),
        ("Import", true),
    ];
    let mut arrived = Vec::new();
    for (number, (step, is_source)) in (1..).zip(updates) {
        let context = format!("{step}, the source updated: {is_source}");
        if find(&threads(&source).await, thread_id).has_moved() {
            thread_id = thread_with_work(&source, from, "other").await;
        }
        let plan = plan(number, thread_id, to);
        let id = plan.id.clone();
        let held = Held::at(step);
        let moving = tokio::spawn({
            let (source, target) = (over(&source), held.over(&target));
            async move { drive(&source, &target, plan, |_| {}).await }
        });
        tokio::time::timeout(TIMEOUT, held.reached.notified())
            .await
            .unwrap_or_else(|_| panic!("{context}: never got there"));
        if is_source {
            source = here.update(&source, std::slice::from_ref(&title)).await;
        } else {
            target = there.update(&target, &[]).await;
        }
        held.go.notify_one();
        let mut outcome = tokio::time::timeout(TIMEOUT, moving)
            .await
            .unwrap_or_else(|_| panic!("{context}: never ended"))
            .expect("ends");
        if step == "Import" {
            // The thread stays shut until it's known where it is.
            let threads = threads(&source).await;
            let state = find(&threads, thread_id)
                .moving_to
                .as_ref()
                .map(|moving| moving.state.clone());
            if let Some(MoveState::Confirming { changed }) = state {
                let refused = source
                    .request(Request::Prompt {
                        connection: ConnectionId::Thread(thread_id),
                        prompt: PromptPart::text("hello"),
                        message_id: None,
                    })
                    .await;
                assert!(refused.is_err(), "{context}: it took a message");
                outcome = settle(&over(&source), &over(&target), id, changed).await;
            }
        }
        let threads_here = threads(&source).await;
        let thread = find(&threads_here, thread_id);
        match outcome {
            MoveOutcome::Moved(there) => {
                assert!(thread.has_moved(), "{context}: it's in both");
                assert_eq!(step, "Import", "{context}");
                arrived.push(there);
            }
            MoveOutcome::Stayed(_) => {
                assert_eq!(step, "WritePart", "{context}");
                assert!(thread.could_not_move(), "{context}: {:?}", thread.moving_to);
                assert_eq!(threads(&target).await.len(), arrived.len(), "{context}");
                assert_eq!(entries(&source, thread_id).await, entries_here, "{context}");
                let folder = thread.workspace.as_ref().expect("its folder");
                let work = std::fs::read_to_string(folder.join("work.txt")).expect("the work");
                assert_eq!(work, "unsaved\n", "{context}");
            }
            MoveOutcome::Unknown => panic!("{context}: nobody knows where it is"),
        }
    }

    let threads_there = threads(&target).await;
    assert_eq!(threads_there.len(), arrived.len());
    for moved in arrived {
        let folder = find(&threads_there, moved).workspace.as_ref();
        let work = std::fs::read_to_string(folder.expect("its folder").join("work.txt"));
        assert_eq!(work.expect("the work"), "unsaved\n");
        assert!(entries(&target, moved).await >= entries_here);
        prompt_and_wait(&target, moved, "hello").await;
    }
}

/// The card of an agent that asked to move its thread, open as the server is updated, folds and
/// can't be accepted any more. The thread goes on here, and no turn is spent on telling it.
#[tokio::test(flavor = "multi_thread")]
async fn a_move_asked_for_folds_as_the_server_is_updated() {
    let Some(here) = Machine::new() else {
        return;
    };
    make_project(&here);
    here.command("start");
    let source = here.connect().await;
    let project_id = add_project(&source, here.project_dir.path()).await;
    let thread_id = new_thread(&source, project_id, "feature").await;
    let devbox = machine("devbox1");
    let peers = Peers {
        this_machine: "mac".into(),
        is_remote: false,
        machines: vec![PeerMachine {
            name: devbox.label.clone(),
            id: Some(devbox.id.clone()),
            host: Some(devbox.host.clone()),
            online: true,
        }],
        checkouts: Vec::new(),
    };
    ask(&source, Request::SetPeers(peers.clone())).await;
    let request = r#"mcp agentz_thread_move {"machine": "devbox1", "prompt": "hello"}"#;
    prompt_and_wait(&source, thread_id, request).await;
    let cards = async |connection: &Connection| {
        let thread = ConnectionId::Thread(thread_id);
        match ask(connection, Request::SubscribeThread(thread)).await {
            Response::Thread(window) => window.into_view().state.setup_cards,
            response => panic!("expected the thread: {response:?}"),
        }
    };
    let open = cards(&source).await;
    let [card] = open.as_slice() else {
        panic!("expected its card: {open:?}");
    };
    assert!(matches!(card.kind, SetupKind::Move { .. }));
    assert_eq!(card.outcome, None);
    let entries_before = entries(&source, thread_id).await;

    let source = here.update(&source, &[]).await;
    let folded = cards(&source).await;
    assert_eq!(folded.len(), 1);
    assert_eq!(folded[0].outcome.as_deref(), Some("Not answered"));
    let accepted = source
        .request(Request::MoveThread(MoveRequest::Accept {
            id: MoveId(format!("{:032x}", 1)),
            thread_id,
            card: card.id,
            to: devbox,
        }))
        .await;
    assert!(accepted.is_err(), "{accepted:?}");
    assert_eq!(find(&threads(&source).await, thread_id).moving_to, None);
    assert_eq!(entries(&source, thread_id).await, entries_before);
    // Asked again, the card is a new one.
    ask(&source, Request::SetPeers(peers)).await;
    prompt_and_wait(&source, thread_id, request).await;
    let again = cards(&source).await;
    let open: Vec<u64> = again
        .iter()
        .filter(|card| card.outcome.is_none())
        .map(|card| card.id)
        .collect();
    assert_eq!(open.len(), 1);
    assert_ne!(open[0], card.id);
}
