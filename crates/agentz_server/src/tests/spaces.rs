//! Spaces: saving, restoring and streaming them, layouts, and the agents found in their
//! panes.

use super::*;

impl TestClient {
    pub(super) async fn space_pane(&mut self, request: SpaceRequest) -> PaneLocation {
        match self.ok(Request::Spaces(request)).await {
            Response::SpacePane(location) => location,
            response => panic!("unexpected response: {response:?}"),
        }
    }

    pub(super) fn space_snapshot(&self) -> SpacesSnapshot {
        self.events
            .iter()
            .rev()
            .find_map(|event| match event {
                Event::Spaces(spaces) => Some(spaces.clone()),
                _ => None,
            })
            .unwrap_or_default()
    }
}

fn shell_in(folder: &std::path::Path) -> PaneContent {
    PaneContent::Terminal(PaneTerminal {
        folder: folder.to_path_buf(),
        command: None,
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn spaces_are_saved_restored_and_streamed() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let folder = dunce::canonicalize(server.project_dir.path()).expect("canonical path");
    let mut client = server.connect().await;
    assert!(
        client
            .welcome
            .capabilities
            .iter()
            .any(|capability| capability == agentz_protocol::CAPABILITY_SPACES)
    );
    client.ok(Request::SubscribeSession).await;
    let project_id = client.add_project(&folder).await;
    let thread_id = client.create_thread_in(project_id).await;

    // A space opens with one terminal pane in its folder.
    let first = client
        .space_pane(SpaceRequest::CreateSpace {
            folder: folder.clone(),
            project_id: Some(project_id),
            content: shell_in(std::path::Path::new("")),
        })
        .await;
    let key = TerminalKey::Pane(first.pane);
    client.subscribe_terminal(key.clone()).await;
    client.type_into(&key, "echo in-$PWD\n").await;
    client
        .wait_for_screen(&key, &format!("in-{}", folder.display()))
        .await;

    // Split right with a shell, and down with the thread.
    let second = client
        .space_pane(SpaceRequest::OpenPane {
            content: shell_in(&folder),
            at: PanePlace::Beside {
                target: first.pane,
                edge: NavDirection::Right,
            },
        })
        .await;
    let third = client
        .space_pane(SpaceRequest::OpenPane {
            content: PaneContent::Thread(thread_id),
            at: PanePlace::Beside {
                target: second.pane,
                edge: NavDirection::Down,
            },
        })
        .await;
    assert_eq!((second.tab, third.tab), (first.tab, first.tab));
    client
        .ok(Request::Spaces(SpaceRequest::SetSplitRatio {
            tab: first.tab,
            path: vec![],
            ratio: 0.25,
        }))
        .await;
    client
        .ok(Request::Spaces(SpaceRequest::RenameSpace {
            space: first.space,
            name: Some("Work".into()),
        }))
        .await;
    let tab = client
        .space_pane(SpaceRequest::OpenPane {
            content: shell_in(&folder),
            at: PanePlace::Tab {
                space: first.space,
                index: None,
            },
        })
        .await;
    client
        .wait_until(|client| {
            client
                .space_snapshot()
                .space(first.space)
                .is_some_and(|space| space.tabs.len() == 2 && space.name.is_some())
        })
        .await;
    let spaces = client.space_snapshot();
    let (space, tab_one) = spaces.tab(first.tab).expect("the tab");
    assert_eq!(space.label(), "Work");
    assert_eq!(tab_one.panes.len(), 3);
    assert!(matches!(
        tab_one.root,
        Node::Split { direction: Direction::Horizontal, ratio, .. } if (ratio - 0.25).abs() < 1e-6
    ));

    // A pane whose shell exits closes, as in herdr.
    let second_key = TerminalKey::Pane(second.pane);
    client.subscribe_terminal(second_key.clone()).await;
    client.type_into(&second_key, "exit\n").await;
    client
        .wait_until(|client| {
            client
                .space_snapshot()
                .tab(first.tab)
                .is_some_and(|(_, tab)| tab.pane(second.pane).is_none())
        })
        .await;
    assert!(!client.terminals.contains_key(&second_key));

    // Closing the tab's last pane closes the tab.
    client
        .ok(Request::Spaces(SpaceRequest::ClosePane(tab.pane)))
        .await;
    client
        .wait_until(|client| client.space_snapshot().tab(tab.tab).is_none())
        .await;

    client.ok(Request::Shutdown).await;
    tokio::time::timeout(TIMEOUT, server.handle.stopped())
        .await
        .expect("the server stops");
    drop(client);

    // After a restart, the layout is back, terminal panes as new shells in their folders,
    // and thread panes on their threads.
    let Some(server) = TestServer::start_with(server.data_dir, server.project_dir) else {
        return;
    };
    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    let (space, tab) = session.spaces.tab(first.tab).expect("the tab is back");
    assert_eq!(space.name.as_deref(), Some("Work"));
    assert_eq!(space.tabs.len(), 1);
    assert_eq!(tab.panes.len(), 2);
    assert_eq!(
        tab.pane(third.pane).map(|pane| &pane.content),
        Some(&PaneContent::Thread(thread_id))
    );
    client.subscribe_terminal(key.clone()).await;
    client.type_into(&key, "echo back-in-$PWD\n").await;
    client
        .wait_for_screen(&key, &format!("back-in-{}", folder.display()))
        .await;

    // Deleting the thread closes its pane; closing the space ends its terminals.
    client.ok(Request::DeleteThread(thread_id)).await;
    client
        .wait_until(|client| {
            client
                .space_snapshot()
                .tab(first.tab)
                .is_some_and(|(_, tab)| tab.panes.len() == 1)
        })
        .await;
    client
        .ok(Request::Spaces(SpaceRequest::CloseSpace(first.space)))
        .await;
    client
        .wait_until(|client| !client.terminals.contains_key(&key))
        .await;
    assert!(client.space_snapshot().spaces.is_empty());
}

/// A saved layout opens as a tab of its splits in the workspace's folder, running its
/// commands; what runs in a pane is read back as a command line to save.
#[cfg(any(target_os = "macos", target_os = "linux"))]
#[tokio::test(flavor = "multi_thread")]
async fn a_layout_opens_as_a_tab_running_its_commands() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let folder = dunce::canonicalize(server.project_dir.path()).expect("canonical path");
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let first = client
        .space_pane(SpaceRequest::CreateSpace {
            folder: folder.clone(),
            project_id: None,
            content: shell_in(&folder),
        })
        .await;
    let pane = |command: Option<&str>| {
        Box::new(LayoutNode::Pane {
            command: command.map(str::to_string),
        })
    };
    let layout = LayoutNode::Split {
        direction: Direction::Horizontal,
        ratio: 0.7,
        first: pane(Some("echo from-$PWD; sleep 30")),
        second: Box::new(LayoutNode::Split {
            direction: Direction::Vertical,
            ratio: 0.5,
            first: pane(None),
            second: pane(Some(" ")),
        }),
    };
    let location = client
        .space_pane(SpaceRequest::CreateTabFromLayout {
            space: first.space,
            layout,
        })
        .await;
    assert_eq!(location.space, first.space);
    client
        .wait_until(|client| client.space_snapshot().tab(location.tab).is_some())
        .await;
    let spaces = client.space_snapshot();
    let (_, tab) = spaces.tab(location.tab).expect("the tab");
    assert_eq!(tab.root.first_pane(), location.pane);
    assert!(matches!(
        tab.root,
        Node::Split { direction: Direction::Horizontal, ratio, .. } if (ratio - 0.7).abs() < 1e-6
    ));
    let commands: Vec<Option<String>> = tab
        .panes
        .iter()
        .map(|pane| match &pane.content {
            PaneContent::Terminal(terminal) => {
                assert_eq!(terminal.folder, folder);
                terminal.command.clone()
            }
            content => panic!("unexpected content: {content:?}"),
        })
        .collect();
    assert_eq!(
        commands,
        [Some("echo from-$PWD; sleep 30".to_string()), None, None]
    );
    let key = TerminalKey::Pane(location.pane);
    client.subscribe_terminal(key.clone()).await;
    client
        .wait_for_screen(&key, &format!("from-{}", folder.display()))
        .await;

    let shell = tab.panes[1].id;
    let shell_key = TerminalKey::Pane(shell);
    client.subscribe_terminal(shell_key.clone()).await;
    client.type_into(&shell_key, "cat - 'a b'\n").await;
    client
        .wait_until(|client| {
            client
                .space_snapshot()
                .pane(shell)
                .is_some_and(|(_, _, pane)| pane.command_line.as_deref() == Some("cat - 'a b'"))
        })
        .await;
}

/// A workspace is named after the folder most of its tabs are in, and describes that folder.
#[cfg(any(target_os = "macos", target_os = "linux"))]
#[tokio::test(flavor = "multi_thread")]
async fn a_space_follows_the_folder_most_tabs_are_in() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let folder = dunce::canonicalize(server.project_dir.path()).expect("canonical path");
    let inner = folder.join("inner");
    std::fs::create_dir(&inner).expect("an inner folder");
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let first = client
        .space_pane(SpaceRequest::CreateSpace {
            folder: folder.clone(),
            project_id: None,
            content: shell_in(&folder),
        })
        .await;
    let current = move |client: &TestClient| {
        client
            .space_snapshot()
            .space(first.space)
            .and_then(|space| space.current.clone())
    };
    client
        .wait_until(|client| current(client).is_some_and(|current| current.path == folder))
        .await;

    // The only tab moved, so the workspace did.
    let key = TerminalKey::Pane(first.pane);
    client.subscribe_terminal(key.clone()).await;
    client.type_into(&key, "cd inner\n").await;
    client
        .wait_until(|client| current(client).is_some_and(|current| current.path == inner))
        .await;
    assert_eq!(
        client
            .space_snapshot()
            .space(first.space)
            .expect("the space")
            .label(),
        "inner"
    );

    // Two more tabs in the original folder outvote it.
    for _ in 0..2 {
        client
            .space_pane(SpaceRequest::OpenPane {
                content: shell_in(&folder),
                at: PanePlace::Tab {
                    space: first.space,
                    index: None,
                },
            })
            .await;
    }
    client
        .wait_until(|client| current(client).is_some_and(|current| current.path == folder))
        .await;
}

#[cfg(any(target_os = "macos", target_os = "linux", windows))]
#[tokio::test(flavor = "multi_thread")]
async fn agents_started_from_a_panes_shell_are_found() {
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

    // A shell pane, as the user opens one, with the agent typed at its prompt. On macOS the
    // pane's own process is `login`, which can't be inspected.
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let location = client
        .space_pane(SpaceRequest::CreateSpace {
            folder: server.project_dir.path().to_path_buf(),
            project_id: None,
            content: PaneContent::Terminal(PaneTerminal {
                folder: server.project_dir.path().to_path_buf(),
                command: None,
            }),
        })
        .await;
    let key = TerminalKey::Pane(location.pane);
    client.subscribe_terminal(key.clone()).await;
    let agent = move |client: &TestClient| {
        client
            .space_snapshot()
            .pane(location.pane)
            .and_then(|(_, _, pane)| pane.agent.clone())
    };
    client.type_into(&key, &start).await;
    client.wait_for_screen(&key, "codex ready").await;
    client.wait_until(|client| agent(client).is_some()).await;
    assert_eq!(agent(&client).expect("an agent").name, "Codex");

    // Back at the shell, the agent is gone.
    client.type_into(&key, end).await;
    client.wait_until(|client| agent(client).is_none()).await;
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[tokio::test(flavor = "multi_thread")]
async fn terminal_panes_show_their_agents() {
    let Some(server) = TestServer::start() else {
        return;
    };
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
    let location = client
        .space_pane(SpaceRequest::CreateSpace {
            folder: server.project_dir.path().to_path_buf(),
            project_id: None,
            content: PaneContent::Terminal(PaneTerminal {
                folder: server.project_dir.path().to_path_buf(),
                // dash, Linux's `/bin/sh`, waits on a `-c` command rather than becoming it, and
                // the agent must lead the group to be seen.
                command: Some(format!("exec {}", codex.display())),
            }),
        })
        .await;
    let key = TerminalKey::Pane(location.pane);
    client.subscribe_terminal(key.clone()).await;
    client.wait_for_screen(&key, "codex ready").await;
    let agent = move |client: &TestClient| {
        client
            .space_snapshot()
            .pane(location.pane)
            .and_then(|(_, _, pane)| pane.agent.clone())
    };
    client.type_into(&key, "⠋ project\n").await;
    client
        .wait_until(|client| {
            agent(client).is_some_and(|agent| agent.state == PaneAgentState::Working)
        })
        .await;
    assert_eq!(agent(&client).expect("an agent").name, "Codex");
    client.type_into(&key, "project\n").await;
    client
        .wait_until(|client| agent(client).is_some_and(|agent| agent.state == PaneAgentState::Idle))
        .await;
}

/// A repository with a commit, for counting the git commands run in it.
async fn committed_repository(folder: &std::path::Path) {
    git(folder, &["init", "--quiet", "--initial-branch", "main"]).await;
    std::fs::write(folder.join("README.md"), "hi\n").expect("a file");
    git(folder, &["add", "-A"]).await;
    git(
        folder,
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.com",
            "commit",
            "--quiet",
            "-m",
            "Start",
        ],
    )
    .await;
}

/// Workspace mode's and terminal threads' folders are read in git every 5 seconds: only
/// while an app shows them, one read at a time, and each folder once however many workspaces
/// are in it. A terminal thread's header takes two git commands, a workspace's seven.
#[tokio::test(flavor = "multi_thread")]
async fn workspaces_git_is_read_once_per_folder_and_only_while_shown() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let folder = dunce::canonicalize(server.project_dir.path()).expect("canonical path");
    committed_repository(&folder).await;

    // What each read takes.
    let before = crate::git::commands_in(&folder);
    let space_git = crate::spaces::space_git(&folder)
        .await
        .expect("a repository");
    let per_space = crate::git::commands_in(&folder) - before;
    assert_eq!(space_git.branch.as_deref(), Some("main"));
    assert_eq!(space_git.main_checkout.as_ref(), Some(&folder));
    let before = crate::git::commands_in(&folder);
    let folder_git = crate::spaces::folder_git(&folder)
        .await
        .expect("a repository");
    let per_terminal = crate::git::commands_in(&folder) - before;
    assert_eq!(folder_git.branch.as_deref(), Some("main"));
    assert_eq!(folder_git.repository, space_git.repository);
    assert_eq!((per_space, per_terminal), (7, 2));

    // Three workspaces in one folder.
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    for _ in 0..3 {
        client
            .space_pane(SpaceRequest::CreateSpace {
                folder: folder.clone(),
                project_id: None,
                content: shell_in(&folder),
            })
            .await;
    }
    client
        .wait_until(|client| {
            let spaces = client.space_snapshot();
            spaces.spaces.len() == 3 && spaces.spaces.iter().all(|space| space.git.is_some())
        })
        .await;

    // A minute of the 5-second refresh, each starting as the last ends, or overlapping.
    let tick = || async {
        server
            .handle
            .on_server(|server| server.refresh_spaces_git())
            .await;
        server
            .handle
            .on_server(|server| server.refresh_spaces_git())
            .await;
        while server
            .handle
            .on_server(|server| server.is_reading_spaces_git())
            .await
        {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    // Wait for any refresh already in flight (from the server's timer) before counting,
    // then for the reads pane events spawned one by one: the command count stays still once
    // they're done.
    while server
        .handle
        .on_server(|server| server.is_reading_spaces_git())
        .await
    {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let deadline = Instant::now() + TIMEOUT;
    let mut last = crate::git::commands_in(&folder);
    loop {
        tokio::time::sleep(Duration::from_millis(50)).await;
        let now = crate::git::commands_in(&folder);
        if now == last {
            break;
        }
        assert!(Instant::now() < deadline, "spaces git reads didn't settle");
        last = now;
    }
    let before = crate::git::commands_in(&folder);
    for _ in 0..12 {
        tick().await;
    }
    let shown = crate::git::commands_in(&folder) - before;
    // The server's own 5-second timer can fit at most one extra refresh in between ticks.
    assert!(
        (12 * per_space..=13 * per_space).contains(&shown),
        "{shown} git commands for 12 refreshes of 3 workspaces in one folder"
    );

    // Nobody shows them.
    drop(client);
    while server
        .handle
        .on_server(|server| server.has_session_subscribers())
        .await
    {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let before = crate::git::commands_in(&folder);
    for _ in 0..12 {
        tick().await;
    }
    assert_eq!(crate::git::commands_in(&folder) - before, 0);
    eprintln!(
        "spaces git: {per_space} commands a workspace, {per_terminal} a terminal thread; \
         {shown} for a minute of 3 workspaces in one folder while shown, 0 while not"
    );
}
