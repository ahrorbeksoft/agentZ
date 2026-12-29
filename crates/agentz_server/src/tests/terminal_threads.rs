//! Terminal threads: where they are and what runs there, their screens, their agents'
//! state and checkpointed turns.

use super::*;

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[tokio::test(flavor = "multi_thread")]
async fn terminal_threads_show_where_they_are_and_what_runs() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let thread_id = match client
        .ok(Request::CreateTerminalThread {
            project_id,
            command: TerminalCommand { command: None },
            workspace: Default::default(),
        })
        .await
    {
        Response::ThreadCreated(thread_id) => thread_id,
        response => panic!("unexpected response: {response:?}"),
    };
    let snapshot = |client: &TestClient| client.projects.clone().expect("projects");
    let last_activity = move |client: &TestClient| {
        snapshot(client)
            .threads
            .iter()
            .find(|thread| thread.id == thread_id)
            .and_then(|thread| thread.last_activity_at)
    };
    let command = move |client: &TestClient| {
        snapshot(client)
            .terminal_commands
            .iter()
            .find(|(id, _)| *id == thread_id)
            .map(|(_, command)| command.clone())
    };
    let created_activity = last_activity(&client);
    assert!(created_activity.is_some());

    // The shell's output counts as the thread's activity.
    let key = TerminalKey::Thread(thread_id);
    client.subscribe_terminal(key.clone()).await;
    client
        .wait_until(move |client| last_activity(client) > created_activity)
        .await;
    assert_eq!(command(&client), None);

    // A shell is named after the folder it's in, and follows `cd`.
    let title = move |client: &TestClient| {
        snapshot(client)
            .threads
            .iter()
            .find(|thread| thread.id == thread_id)
            .map(|thread| thread.title.clone())
    };
    let project_name = dunce::canonicalize(server.project_dir.path())
        .expect("project folder")
        .file_name()
        .expect("a name")
        .to_string_lossy()
        .into_owned();
    client
        .wait_until(move |client| title(client).as_deref() == Some(project_name.as_str()))
        .await;
    // A repository of its own, so its branch shows the shell follows the folder.
    let inner = server.project_dir.path().join("inner");
    std::fs::create_dir(&inner).expect("folder");
    crate::git::git(
        &inner,
        &["init", "--quiet", "--initial-branch", "elsewhere"],
        &[],
    )
    .await
    .expect("git");
    client.type_into(&key, "cd inner\n").await;
    client
        .wait_until(move |client| title(client).as_deref() == Some("inner"))
        .await;
    let folder = move |client: &TestClient| {
        snapshot(client)
            .terminal_folders
            .iter()
            .find(|(id, _)| *id == thread_id)
            .map(|(_, folder)| folder.clone())
    };
    client
        .wait_until(move |client| {
            folder(client).is_some_and(|folder| {
                folder.path.ends_with("inner")
                    && folder.is_repository
                    && folder.branch.as_deref() == Some("elsewhere")
            })
        })
        .await;

    // A program in front of the shell is running there, until it ends.
    client.type_into(&key, "sleep 30\n").await;
    client
        .wait_until(move |client| command(client).as_deref() == Some("sleep"))
        .await;
    client.type_into(&key, "\x03").await;
    client
        .wait_until(move |client| command(client).is_none())
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn terminal_threads_stream_their_screens_to_watchers() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    assert!(
        client
            .welcome
            .capabilities
            .iter()
            .any(|capability| capability == agentz_protocol::CAPABILITY_TERMINALS)
    );
    client.ok(Request::SubscribeSession).await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let thread_id = match client
        .ok(Request::CreateTerminalThread {
            project_id,
            command: TerminalCommand {
                command: Some("printf 'ready in %s\\n' \"$PWD\"; PS1='$ ' exec /bin/sh".into()),
            },
            workspace: Default::default(),
        })
        .await
    {
        Response::ThreadCreated(thread_id) => thread_id,
        response => panic!("unexpected response: {response:?}"),
    };
    let thread = client
        .projects
        .as_ref()
        .and_then(|projects| {
            projects
                .threads
                .iter()
                .find(|thread| thread.id == thread_id)
        })
        .expect("the thread")
        .clone();
    assert_eq!(thread.agent_id, None);
    assert!(thread.terminal.is_some());

    // The terminal started with the thread, so its first output is already on the screen.
    let key = TerminalKey::Thread(thread_id);
    client.subscribe_terminal(key.clone()).await;
    let folder = dunce::canonicalize(server.project_dir.path()).expect("canonical path");
    client
        .wait_for_screen(&key, &format!("ready in {}", folder.display()))
        .await;
    client.type_into(&key, "echo sum=$((40 + 2))\n").await;
    client.wait_for_screen(&key, "sum=42").await;

    client
        .ok(Request::TerminalInput {
            terminal: key.clone(),
            input: TerminalInput::Resize {
                columns: 50,
                screen_lines: 12,
                cell_width: 8,
                cell_height: 16,
            },
        })
        .await;
    client.type_into(&key, "stty size\n").await;
    client.wait_for_screen(&key, "12 50").await;
    assert_eq!(client.terminals[&key].columns, 50);

    // A second client starts from a full frame of the same screen.
    let mut watcher = server.connect().await;
    watcher.subscribe_terminal(key.clone()).await;
    assert!(watcher.screen(&key).contains("sum=42"));

    client.type_into(&key, "echo selected-word\n").await;
    client.wait_for_screen(&key, "\nselected-word").await;
    let row = client.terminals[&key]
        .lines
        .iter()
        .find(|(_, line)| line.text() == "selected-word")
        .map(|(row, _)| *row)
        .expect("the output row");
    client
        .ok(Request::TerminalInput {
            terminal: key.clone(),
            input: TerminalInput::Select(Some(TerminalSelectionUpdate {
                point: TerminalPoint {
                    line: row as i32,
                    column: 3,
                },
                right_half: false,
                start: Some(TerminalSelectionKind::Semantic),
            })),
        })
        .await;
    assert_eq!(
        client.ok(Request::TerminalSelectionText(key.clone())).await,
        Response::Message("selected-word".into())
    );

    // Finding sees the command and its output. A capital letter makes case count.
    let find = |query: &str| Request::FindInTerminal {
        terminal: key.clone(),
        query: query.to_string(),
    };
    let found = match client.ok(find("Selected-")).await {
        Response::TerminalMatches(found) => found,
        response => panic!("unexpected response: {response:?}"),
    };
    assert_eq!(found.total, 0);
    let found = match client.ok(find("selected-")).await {
        Response::TerminalMatches(found) => found,
        response => panic!("unexpected response: {response:?}"),
    };
    assert_eq!(found.total, 2);
    let output = found.matches[1];
    assert_eq!(
        (output.start, output.end),
        (
            TerminalPoint {
                line: row as i32,
                column: 0
            },
            TerminalPoint {
                line: row as i32,
                column: 8
            }
        )
    );
    // Showing a match selects it.
    client
        .ok(Request::TerminalInput {
            terminal: key.clone(),
            input: TerminalInput::ShowMatch(output),
        })
        .await;
    assert_eq!(
        client.ok(Request::TerminalSelectionText(key.clone())).await,
        Response::Message("selected-".into())
    );

    // Clearing keeps only the prompt's line.
    client
        .ok(Request::TerminalInput {
            terminal: key.clone(),
            input: TerminalInput::Clear,
        })
        .await;
    client
        .wait_until(|client| !client.screen(&key).contains("selected-word"))
        .await;
    assert_eq!(client.screen(&key).trim(), "$");

    // The drawer under a thread is a shell in the thread's folder.
    let drawer = TerminalKey::Drawer(thread_id);
    client.subscribe_terminal(drawer.clone()).await;
    client.type_into(&drawer, "echo in-$PWD\n").await;
    client
        .wait_for_screen(&drawer, &format!("in-{}", folder.display()))
        .await;
    client.ok(Request::CloseTerminal(drawer.clone())).await;
    client
        .wait_until(|client| !client.terminals.contains_key(&drawer))
        .await;

    // Exiting leaves the screen, marked; restarting runs the command again.
    client.type_into(&key, "exit 7\n").await;
    client
        .wait_until(|client| {
            client.terminals[&key]
                .exited
                .as_ref()
                .is_some_and(|exit| exit.code == Some(7))
        })
        .await;
    client.ok(Request::RestartTerminal(key.clone())).await;
    client
        .wait_until(|client| client.terminals[&key].exited.is_none())
        .await;
    client.wait_for_screen(&key, "ready in").await;

    // Deleting the thread closes its terminal for everyone watching.
    client.ok(Request::DeleteThread(thread_id)).await;
    client
        .wait_until(|client| !client.terminals.contains_key(&key))
        .await;
    watcher
        .wait_until(|watcher| !watcher.terminals.contains_key(&key))
        .await;
    assert!(
        client
            .request(Request::SubscribeTerminal(key.clone()))
            .await
            .is_err()
    );
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[tokio::test(flavor = "multi_thread")]
async fn terminal_threads_show_their_agents_state() {
    let Some(server) = TestServer::start() else {
        return;
    };
    // Named like an agent CLI, so the thread's foreground process reads as Codex. It sets
    // the terminal's title to each line it reads, as Codex shows its state in the title.
    let bin = tempfile::tempdir().expect("temp dir");
    let codex = bin.path().join("codex");
    std::fs::write(
        &codex,
        "#!/bin/sh\necho codex ready\nwhile read line; do printf '\\033]0;%s\\007' \"$line\"; done\n",
    )
    .expect("script");
    std::fs::set_permissions(&codex, std::os::unix::fs::PermissionsExt::from_mode(0o755))
        .expect("permissions");

    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let thread_id = match client
        .ok(Request::CreateTerminalThread {
            project_id,
            command: TerminalCommand {
                // dash, Linux's `/bin/sh`, waits on a `-c` command rather than becoming it, and
                // the agent must lead the group to be seen.
                command: Some(format!("exec {}", codex.display())),
            },
            workspace: Default::default(),
        })
        .await
    {
        Response::ThreadCreated(thread_id) => thread_id,
        response => panic!("unexpected response: {response:?}"),
    };
    let key = TerminalKey::Thread(thread_id);
    client.subscribe_terminal(key.clone()).await;
    client.wait_for_screen(&key, "codex ready").await;

    let snapshot = |client: &TestClient| client.projects.clone().expect("projects");
    let is_working =
        move |client: &TestClient| snapshot(client).working_threads.contains(&thread_id);
    let is_blocked =
        move |client: &TestClient| snapshot(client).blocked_threads.contains(&thread_id);
    let completed_at = move |client: &TestClient| {
        snapshot(client)
            .threads
            .iter()
            .find(|thread| thread.id == thread_id)
            .and_then(|thread| thread.completed_at)
    };

    // After the agent's startup grace, its title spinner says it's working.
    let terminal_agent = move |client: &TestClient| {
        snapshot(client)
            .terminal_agents
            .iter()
            .find(|(id, _)| *id == thread_id)
            .map(|(_, agent)| agent.clone())
    };
    client.type_into(&key, "⠋ project\n").await;
    client.wait_until(is_working).await;
    assert!(!is_blocked(&client));
    // Running an agent CLI makes it a thread rather than a shell.
    assert_eq!(terminal_agent(&client).as_deref(), Some("Codex"));

    client.type_into(&key, "Action Required\n").await;
    client.wait_until(is_blocked).await;
    assert!(is_working(&client));

    client.type_into(&key, "project\n").await;
    client.wait_until(move |client| !is_working(client)).await;
    assert!(!is_blocked(&client));
    let first_completion = completed_at(&client).expect("a completion");

    // Exiting while working completes the thread too.
    client.type_into(&key, "⠙ project\n").await;
    client.wait_until(is_working).await;
    client.type_into(&key, "\x04").await;
    client.wait_until(move |client| !is_working(client)).await;
    assert!(completed_at(&client).expect("a completion") > first_completion);
    // With the agent gone, it's a shell again.
    client
        .wait_until(move |client| terminal_agent(client).is_none())
        .await;
}

impl TestClient {
    /// A terminal thread with the agent CLI `codex` in it, once it's ready.
    async fn start_agent_in_terminal(
        &mut self,
        project_id: ProjectId,
        codex: &std::path::Path,
    ) -> ThreadId {
        let thread_id = match self
            .ok(Request::CreateTerminalThread {
                project_id,
                command: TerminalCommand {
                    // dash, Linux's `/bin/sh`, waits on a `-c` command rather than becoming it,
                    // and the agent must lead the group to be seen.
                    command: Some(format!("exec {}", codex.display())),
                },
                workspace: Default::default(),
            })
            .await
        {
            Response::ThreadCreated(thread_id) => thread_id,
            response => panic!("unexpected response: {response:?}"),
        };
        let key = TerminalKey::Thread(thread_id);
        self.subscribe_terminal(key.clone()).await;
        self.wait_for_screen(&key, "codex ready").await;
        thread_id
    }
}

/// An agent CLI in a terminal thread gets checkpoints as an ACP agent's turns do, with its
/// turns read from the screen, and waits for no other thread's.
#[cfg(any(target_os = "macos", target_os = "linux"))]
#[tokio::test(flavor = "multi_thread")]
async fn terminal_agents_turns_are_checkpointed() {
    if child_process::output(tokio::process::Command::new("git").arg("--version"))
        .await
        .is_err()
    {
        return;
    }
    let Some(server) = TestServer::start() else {
        return;
    };
    let repository = server.project_dir.path();
    git(repository, &["init", "-q", "-b", "main"]).await;
    git(repository, &["config", "user.name", "Test"]).await;
    git(repository, &["config", "user.email", "test@example.com"]).await;
    std::fs::write(repository.join("README.md"), "one\n").expect("a file");
    git(repository, &["add", "."]).await;
    git(repository, &["commit", "-q", "-m", "first"]).await;
    // Codex shows its state in the terminal's title; "write <file>" edits as a turn would.
    let bin = tempfile::tempdir().expect("temp dir");
    let codex = bin.path().join("codex");
    std::fs::write(
        &codex,
        "#!/bin/sh\necho codex ready\nwhile read line; do case \"$line\" in \
         write\\ *) echo hello > \"${line#write }\" ;; \
         *) printf '\\033]0;%s\\007' \"$line\" ;; esac; done\n",
    )
    .expect("script");
    std::fs::set_permissions(&codex, std::os::unix::fs::PermissionsExt::from_mode(0o755))
        .expect("permissions");

    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    // An agent in a folder whose checkpoint never ends, which nothing here waits for.
    let endless = tempfile::tempdir().expect("temp dir");
    git(endless.path(), &["init", "-q", "-b", "main"]).await;
    let stuck = endless.path().join(".git/stuck");
    let filter = format!(
        "touch '{0}'; while [ -e '{0}' ]; do sleep 0.1; done",
        stuck.display()
    );
    git(endless.path(), &["config", "filter.endless.clean", &filter]).await;
    std::fs::write(
        endless.path().join(".gitattributes"),
        "*.md filter=endless\n",
    )
    .expect("a file");
    std::fs::write(endless.path().join("README.md"), "one\n").expect("a file");
    let endless_project = client.add_project(endless.path()).await;
    client
        .start_agent_in_terminal(endless_project, &codex)
        .await;
    let deadline = Instant::now() + TIMEOUT;
    while !stuck.exists() {
        assert!(Instant::now() < deadline, "its baseline was never taken");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    let project_id = client.add_project(repository).await;
    let thread_id = client.start_agent_in_terminal(project_id, &codex).await;
    let key = TerminalKey::Thread(thread_id);
    let is_working = move |client: &TestClient| {
        client
            .projects
            .as_ref()
            .is_some_and(|projects| projects.working_threads.contains(&thread_id))
    };

    // The baseline is taken once the agent is seen.
    client
        .wait_until(move |client| {
            client.projects.as_ref().is_some_and(|projects| {
                projects
                    .terminal_agents
                    .iter()
                    .any(|(id, _)| *id == thread_id)
            })
        })
        .await;
    client.type_into(&key, "⠋ project\n").await;
    client.wait_until(is_working).await;
    client.type_into(&key, "write a.txt\n").await;
    client.type_into(&key, "project\n").await;
    // Done only once the turn's checkpoint is there.
    client.wait_until(move |client| !is_working(client)).await;
    let diff = client.thread_diff(thread_id, DiffScope::All).await;
    assert_eq!((diff.status.clone(), diff.turns), (DiffStatus::Ready, 1));
    assert_eq!(diff_files(&diff), vec![("a.txt", FileChange::Added, 1, 0)]);

    client.type_into(&key, "⠙ project\n").await;
    client.wait_until(is_working).await;
    client.type_into(&key, "write README.md\n").await;
    client.type_into(&key, "project\n").await;
    client.wait_until(move |client| !is_working(client)).await;
    let latest = client.thread_diff(thread_id, DiffScope::LatestTurn).await;
    assert_eq!(latest.turns, 2);
    assert_eq!(
        diff_files(&latest),
        vec![("README.md", FileChange::Modified, 1, 1)]
    );
}

/// An agent typed at a shell's prompt is found, and gone once the shell is back.
#[cfg(any(target_os = "macos", target_os = "linux", windows))]
#[tokio::test(flavor = "multi_thread")]
async fn agents_started_from_a_shell_are_found() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let bin = tempfile::tempdir().expect("temp dir");
    let codex = bin.path().join("codex");
    #[cfg(unix)]
    let (start, end) = {
        std::fs::write(
            &codex,
            "#!/bin/sh\necho codex ready\nwhile read line; do :; done\n",
        )
        .expect("script");
        std::fs::set_permissions(&codex, std::os::unix::fs::PermissionsExt::from_mode(0o755))
            .expect("permissions");
        (format!("{}\n", codex.display()), "\x04")
    };
    // Typed at PowerShell's prompt, run by Python as `python <path>`, as an npm agent is by
    // `node`; Enter is a carriage return there, and Ctrl+D no end of input.
    #[cfg(windows)]
    let (start, end) = {
        std::fs::write(
            &codex,
            "import sys\nprint('codex ready', flush=True)\n\
             for line in sys.stdin:\n    if line.strip() == 'exit':\n        break\n",
        )
        .expect("script");
        (format!("python '{}'\r", codex.display()), "exit\r")
    };

    // On macOS the terminal's own process is `login`, which can't be inspected.
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let Response::ThreadCreated(thread_id) = client
        .ok(Request::CreateTerminalThread {
            project_id,
            command: TerminalCommand { command: None },
            workspace: Default::default(),
        })
        .await
    else {
        panic!("expected a thread");
    };
    let key = TerminalKey::Thread(thread_id);
    client.subscribe_terminal(key.clone()).await;
    let agent = move |client: &TestClient| {
        client
            .projects
            .iter()
            .flat_map(|projects| projects.terminal_agents.clone())
            .find(|(id, _)| *id == thread_id)
            .map(|(_, agent)| agent)
    };
    client.type_into(&key, &start).await;
    client.wait_for_screen(&key, "codex ready").await;
    client.wait_until(|client| agent(client).is_some()).await;
    assert_eq!(agent(&client).as_deref(), Some("Codex"));

    // Back at the shell, the agent is gone.
    client.type_into(&key, end).await;
    client.wait_until(|client| agent(client).is_none()).await;
}

/// The folders terminal threads are in are read in git every 5 seconds: only while an app
/// shows them, one read at a time, and each folder once however many threads are in it.
#[cfg(any(target_os = "macos", target_os = "linux"))]
#[tokio::test(flavor = "multi_thread")]
async fn terminals_folders_are_read_once_and_only_while_shown() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let folder = dunce::canonicalize(server.project_dir.path()).expect("canonical path");
    git(&folder, &["init", "--quiet", "--initial-branch", "main"]).await;
    // Not the project's own folder, which the server reads for more than its terminals.
    let inner = folder.join("inner");
    std::fs::create_dir(&inner).expect("folder");
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let project_id = client.add_project(&folder).await;
    for _ in 0..3 {
        client
            .ok(Request::CreateTerminalThread {
                project_id,
                command: TerminalCommand { command: None },
                workspace: WorkspaceChoice::Existing(inner.clone()),
            })
            .await;
    }
    client
        .wait_until(|client| {
            client.projects.as_ref().is_some_and(|projects| {
                projects
                    .terminal_folders
                    .iter()
                    .filter(|(_, folder)| folder.branch.as_deref() == Some("main"))
                    .count()
                    == 3
            })
        })
        .await;

    // Asked for twice at once, as a client subscribing between two timers' ticks does.
    let read = async || {
        let is_reading = || {
            server
                .handle
                .on_server(|server| server.is_reading_terminal_folders())
        };
        while is_reading().await {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let before = crate::git::commands_in(&inner);
        server
            .handle
            .on_server(|server| {
                server.refresh_terminal_folders();
                server.refresh_terminal_folders();
            })
            .await;
        while is_reading().await {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        crate::git::commands_in(&inner) - before
    };
    // Two commands a read. The server's own timer can fit one more read in.
    let commands = read().await;
    assert!([2, 4].contains(&commands), "{commands} git commands");

    // Nobody shows them.
    drop(client);
    while server
        .handle
        .on_server(|server| server.has_session_subscribers())
        .await
    {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(read().await, 0);
}
