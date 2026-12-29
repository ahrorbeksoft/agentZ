//! Server terminals: agents running commands and driving terminals, and ending
//! what a terminal thread started.

use super::*;

#[tokio::test(flavor = "multi_thread")]
async fn agents_run_commands_in_server_terminals() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let thread_id = client.create_thread(&server).await;
    let connection = ConnectionId::Thread(thread_id);
    client.subscribe_thread(connection).await;
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("terminal printf 'built %s\\n' \"$PAGER-$GIT_PAGER\"; exit 4"),
            message_id: None,
        })
        .await;
    client
        .wait_until(|client| agent_text(client.thread(connection)).starts_with("Terminal"))
        .await;
    assert_eq!(
        agent_text(client.thread(connection)),
        "Terminal 4: built -cat"
    );

    // The tool call names its terminal, which the user can still open after the agent
    // released it.
    let terminal_id = client
        .thread(connection)
        .entries()
        .iter()
        .find_map(|entry| match entry {
            Entry::ToolCall(tool_call) => tool_call.terminals.first().cloned(),
            _ => None,
        })
        .expect("a tool call with a terminal");
    let key = TerminalKey::Agent {
        thread_id,
        terminal_id,
    };
    client.subscribe_terminal(key.clone()).await;
    assert!(client.screen(&key).contains("built -cat"));
    assert_eq!(
        client.terminals[&key]
            .exited
            .as_ref()
            .and_then(|exit| exit.code),
        Some(4)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn agents_drive_terminals_through_tools() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let thread_id = client.create_thread(&server).await;

    // A terminal thread the agent starts, which the user sees in the project.
    let started = client
        .tool(thread_id, "agentz_terminal_start", json!({}))
        .await;
    assert_eq!(started["kind"], "terminal_thread");
    assert_eq!(started["status"], "running");
    let terminal = ThreadId(started["threadId"].as_u64().expect("a thread id"));
    client
        .wait_until(|client| {
            client
                .project_thread(terminal)
                .is_some_and(|thread| thread.terminal.is_some())
        })
        .await;

    client
        .tool(
            thread_id,
            "agentz_terminal_send",
            json!({"threadId": terminal.0, "text": "echo sum-$((40+2))", "submit": true}),
        )
        .await;
    let waited = client
        .tool(
            thread_id,
            "agentz_terminal_wait",
            json!({"threadId": terminal.0, "match": "sum-42", "timeoutMs": 10_000}),
        )
        .await;
    assert_eq!(waited["matched"], true, "{waited}");
    let read = client
        .tool(
            thread_id,
            "agentz_terminal_read",
            json!({"threadId": terminal.0, "source": "visible"}),
        )
        .await;
    assert!(
        read["text"]
            .as_str()
            .is_some_and(|text| text.contains("sum-42"))
    );
    assert_eq!(
        read["lines"].as_u64(),
        read["text"]
            .as_str()
            .map(|text| text.trim_end().lines().count() as u64)
    );

    assert_eq!(
        client
            .tool_failure(
                ToolCaller::Thread(thread_id),
                "agentz_terminal_send",
                json!({"threadId": terminal.0, "keys": ["hyper-x"]}),
            )
            .await,
        "invalid_request"
    );

    // Keys end the shell; a wait without a match returns once it has exited.
    client
        .tool(
            thread_id,
            "agentz_terminal_send",
            json!({"threadId": terminal.0, "text": "exit 3", "keys": ["enter"]}),
        )
        .await;
    let waited = client
        .tool(
            thread_id,
            "agentz_terminal_wait",
            json!({"threadId": terminal.0, "timeoutMs": 10_000}),
        )
        .await;
    assert_eq!(waited["status"], "exited", "{waited}");
    assert_eq!(waited["exitCode"], 3);
    assert_eq!(
        client
            .tool_failure(
                ToolCaller::Thread(thread_id),
                "agentz_terminal_send",
                json!({"threadId": terminal.0, "keys": ["enter"]}),
            )
            .await,
        "terminal_exited"
    );

    // Without a thread id, an agent thread's own drawer.
    client
        .tool(
            thread_id,
            "agentz_terminal_send",
            json!({"text": "echo drawer-ok", "submit": true}),
        )
        .await;
    let waited = client
        .tool(
            thread_id,
            "agentz_terminal_wait",
            json!({"match": "drawer-ok\n", "timeoutMs": 10_000}),
        )
        .await;
    assert_eq!(waited["kind"], "drawer");
    assert_eq!(waited["matched"], true, "{waited}");

    let listed = client
        .tool(thread_id, "agentz_terminal_list", json!({}))
        .await;
    let kinds: Vec<&str> = listed["terminals"]
        .as_array()
        .expect("terminals")
        .iter()
        .filter_map(|terminal| terminal["kind"].as_str())
        .collect();
    assert_eq!(kinds, ["drawer", "terminal_thread"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn agents_run_one_off_commands() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let thread_id = client.create_thread(&server).await;
    let mut run = async |arguments: Value| {
        client
            .tool(thread_id, "agentz_command_run", arguments)
            .await
    };

    // In the thread's folder, with stdout and stderr in the order they were written.
    let ran = run(json!({"command": "pwd -P; echo oops >&2; echo done; exit 3"})).await;
    let folder = dunce::canonicalize(server.project_dir.path()).expect("the project's folder");
    assert_eq!(
        ran["output"],
        json!(format!("{}\noops\ndone\n", folder.display()))
    );
    assert_eq!(ran["exitCode"], json!(3));
    assert_eq!(ran["signal"], json!(null));
    assert_eq!(ran["timedOut"], json!(false));
    assert_eq!(ran["outputTruncated"], json!(false));
    let elsewhere = tempfile::tempdir().expect("a folder");
    let ran = run(json!({"command": "pwd -P", "folder": elsewhere.path()})).await;
    let elsewhere_canonical = dunce::canonicalize(elsewhere.path()).expect("the folder");
    assert_eq!(
        ran["output"],
        json!(format!("{}\n", elsewhere_canonical.display()))
    );

    // Once time is up, it's stopped along with what it started.
    let ran = run(json!({"command": "sleep 30 & echo $!; wait", "timeoutMs": 500})).await;
    assert_eq!(ran["timedOut"], json!(true), "{ran}");
    assert_eq!(ran["exitCode"], json!(null));
    assert_eq!(ran["signal"], json!("SIGKILL"));
    let sleeping: libc::pid_t = ran["output"]
        .as_str()
        .and_then(|output| output.trim().parse().ok())
        .expect("the background command's pid");
    // SAFETY: signal 0 only checks the process exists.
    let is_alive = move || unsafe { libc::kill(sleeping, 0) == 0 };
    let deadline = Instant::now() + Duration::from_secs(5);
    while is_alive() && Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(!is_alive());

    // What it leaves running doesn't hold the call up.
    let started = Instant::now();
    let ran = run(json!({"command": "(sleep 5; echo late) & echo left"})).await;
    assert_eq!(ran["output"], json!("left\n"));
    assert_eq!(ran["exitCode"], json!(0));
    assert!(started.elapsed() < Duration::from_secs(4));

    // A long output keeps its end.
    let ran = run(json!({"command": "yes 0123456789 | head -n 20000; echo end"})).await;
    assert_eq!(ran["outputTruncated"], json!(true));
    let output = ran["output"].as_str().expect("the output");
    assert!(output.ends_with("0123456789\nend\n"), "{output}");
    assert!(output.len() <= 50_000);

    for arguments in [
        json!({}),
        json!({"command": " "}),
        json!({"command": "true", "folder": "/no/such/folder"}),
        json!({"command": "true", "folder": "relative"}),
    ] {
        assert_eq!(
            client
                .tool_failure(
                    ToolCaller::Thread(thread_id),
                    "agentz_command_run",
                    arguments
                )
                .await,
            "invalid_request"
        );
    }
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn deleting_a_terminal_thread_ends_everything_it_started() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let thread_id = match client
        .ok(Request::CreateTerminalThread {
            project_id,
            command: TerminalCommand::default(),
            workspace: Default::default(),
        })
        .await
    {
        Response::ThreadCreated(thread_id) => thread_id,
        response => panic!("unexpected response: {response:?}"),
    };
    let key = TerminalKey::Thread(thread_id);
    client.subscribe_terminal(key.clone()).await;
    // Ignores the hangup the closing terminal sends. The quotes keep the typed command from
    // showing `started=` before the shell prints it with the pid.
    client
        .type_into(
            &key,
            "nohup sleep 300 >/dev/null 2>&1 & echo start\"\"ed=$!\n",
        )
        .await;
    client.wait_for_screen(&key, "started=").await;
    let screen = client.screen(&key);
    let pid: libc::pid_t = screen
        .split("started=")
        .filter_map(|rest| {
            rest.chars()
                .take_while(char::is_ascii_digit)
                .collect::<String>()
                .parse()
                .ok()
        })
        .last()
        .expect("the pid");
    // SAFETY: signal 0 only checks the process exists.
    let is_alive = move || unsafe { libc::kill(pid, 0) == 0 };
    assert!(is_alive());

    client.ok(Request::DeleteThread(thread_id)).await;
    let ended = tokio::time::timeout(TIMEOUT, async {
        while is_alive() {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await;
    assert!(ended.is_ok(), "process {pid} outlived its terminal");
}

/// A client that can't keep up with a terminal's output gets its newest screen once it has
/// taken the ones on their way, not every one since.
#[tokio::test(flavor = "multi_thread")]
async fn a_slow_client_gets_the_newest_screen() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = TestClient::connect_through(&server.handle, 1024).await;
    let thread_id = client.create_thread(&server).await;
    let key = TerminalKey::Drawer(thread_id);
    client.subscribe_terminal(key.clone()).await;
    // The screen changes about a hundred times while the client reads nothing.
    client
        .type_into(
            &key,
            "for i in $(seq 100); do seq $i 300; sleep 0.02; done; echo it''s-all; touch printed\n",
        )
        .await;
    client.events.clear();
    let printed = server.project_dir.path().join("printed");
    let deadline = Instant::now() + TIMEOUT;
    while !printed.exists() {
        assert!(Instant::now() < deadline, "the command never ended");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    client.wait_for_screen(&key, "its-all").await;
    let screens = client
        .events
        .iter()
        .filter(|event| matches!(event, Event::TerminalFrame { .. }))
        .count();
    assert!(screens < 10, "{screens} screens for one that was read");
}

/// Subscribing answers with the whole screen, and every change since comes after it. One that
/// came before was lost: the client had no screen to put it on, and the server doesn't send
/// the same lines again, so a terminal opened as its shell started stayed blank.
#[tokio::test(flavor = "multi_thread")]
async fn a_screens_changes_come_after_the_screen() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let Response::ThreadCreated(thread_id) = client
        .ok(Request::CreateTerminalThread {
            project_id,
            command: TerminalCommand {
                command: Some("i=0; while :; do i=$((i+1)); echo $i; done".into()),
            },
            workspace: Default::default(),
        })
        .await
    else {
        panic!("expected a thread");
    };
    let key = TerminalKey::Thread(thread_id);
    client.subscribe_terminal(key.clone()).await;
    for _ in 0..500 {
        client.ok(Request::UnsubscribeTerminal(key.clone())).await;
        client.terminals.remove(&key);
        client.events.clear();
        client.subscribe_terminal(key.clone()).await;
        let is_early = client.events.iter().any(
            |event| matches!(event, Event::TerminalFrame { terminal, .. } if *terminal == key),
        );
        assert!(!is_early, "a change came before the screen");
    }
    client.ok(Request::CloseTerminal(key)).await;
}
