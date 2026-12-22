//! Agent CLIs in panes and terminal threads, started again with their sessions after a
//! restart ended them.
#![cfg(any(target_os = "macos", target_os = "linux"))]

use super::*;

fn write_script(path: &Path, script: &str) {
    std::fs::write(path, script).expect("script");
    std::fs::set_permissions(path, std::os::unix::fs::PermissionsExt::from_mode(0o755))
        .expect("permissions");
}

/// A shell for the server's terminals with fake `claude` and `codex` on its `PATH`, which
/// print their arguments and folder, and their own config folders.
struct FakeAgents {
    dir: tempfile::TempDir,
    shell: PathBuf,
}

impl FakeAgents {
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("temp dir");
        let bin = dir.path().join("bin");
        std::fs::create_dir(&bin).expect("bin");
        // Claude Code records its session under its pid, as it does from the start.
        write_script(
            &bin.join("claude"),
            r#"#!/bin/sh
echo "claude args: $*"
echo "claude in: $PWD"
if [ $# -eq 0 ]; then
  mkdir -p "$AGENT_HOME/.claude/sessions"
  echo "{\"pid\": $$, \"sessionId\": \"claude-session-1\"}" > "$AGENT_HOME/.claude/sessions/$$.json"
fi
while read line; do :; done
"#,
        );
        write_script(
            &bin.join("codex"),
            "#!/bin/sh\necho \"codex args: $*\"\nwhile read line; do :; done\n",
        );
        let shell = dir.path().join("shell");
        write_script(
            &shell,
            &format!(
                "#!/bin/sh\nexport PATH=\"{}:$PATH\"\nexport AGENT_HOME=\"{}\"\nexport CLAUDE_CONFIG_DIR= CODEX_HOME=\nexec /bin/sh \"$@\"\n",
                bin.display(),
                dir.path().display(),
            ),
        );
        Self { dir, shell }
    }

    fn start_server(
        &self,
        data_dir: tempfile::TempDir,
        project_dir: tempfile::TempDir,
    ) -> Option<TestServer> {
        let shell = self.shell.display().to_string();
        let home = self.dir.path().to_path_buf();
        TestServer::start_with_config(
            data_dir,
            project_dir,
            mock_agent()?,
            mock_accounts(),
            None,
            move |config| {
                config.terminal_shell = Some(shell);
                config.agent_cli_home = Some(home);
            },
        )
    }
}

/// Waits for the server to have saved what's in `text`.
async fn wait_for_saved_sessions(data_dir: &Path, texts: &[&str]) {
    let path = data_dir.join("terminal-agents.json");
    tokio::time::timeout(TIMEOUT, async {
        loop {
            let saved = std::fs::read_to_string(&path).unwrap_or_default();
            if texts.iter().all(|text| saved.contains(text)) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap_or_else(|_| {
        panic!(
            "timed out waiting for {texts:?} in {}: {:?}",
            path.display(),
            std::fs::read_to_string(&path)
        )
    });
}

#[tokio::test(flavor = "multi_thread")]
async fn agents_resume_where_they_ran_after_a_restart() {
    let agents = FakeAgents::new();
    let Some(server) = agents.start_server(
        tempfile::tempdir().expect("temp dir"),
        tempfile::tempdir().expect("temp dir"),
    ) else {
        return;
    };
    let folder = dunce::canonicalize(server.project_dir.path()).expect("canonical path");
    let sub = folder.join("sub");
    std::fs::create_dir(&sub).expect("sub");
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let shell = PaneContent::Terminal(PaneTerminal {
        folder: folder.clone(),
        command: None,
    });

    // Claude in a pane, in a folder of the workspace's: its session is in its own files.
    let Response::SpacePane(first) = client
        .ok(Request::Spaces(SpaceRequest::CreateSpace {
            folder: folder.clone(),
            project_id: None,
            content: shell.clone(),
        }))
        .await
    else {
        panic!("expected a pane");
    };
    let claude = TerminalKey::Pane(first.pane);
    client.subscribe_terminal(claude.clone()).await;
    client.type_into(&claude, "cd sub && claude\n").await;
    client.wait_for_screen(&claude, "claude args:").await;

    // Codex in another, with nothing to say which session it runs.
    let Response::SpacePane(plain) = client
        .ok(Request::Spaces(SpaceRequest::OpenPane {
            content: shell,
            at: PanePlace::Tab {
                space: first.space,
                index: None,
            },
        }))
        .await
    else {
        panic!("expected a pane");
    };
    let plain = TerminalKey::Pane(plain.pane);
    client.subscribe_terminal(plain.clone()).await;
    client.type_into(&plain, "codex\n").await;
    client.wait_for_screen(&plain, "codex args:").await;

    // Codex in a terminal thread, resuming a session by its command line.
    let project_id = client.add_project(&folder).await;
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
    let thread = TerminalKey::Thread(thread_id);
    client.subscribe_terminal(thread.clone()).await;
    client
        .type_into(&thread, "codex resume codex-session-9\n")
        .await;
    client.wait_for_screen(&thread, "codex args: resume").await;

    wait_for_saved_sessions(
        server.data_dir.path(),
        &["claude-session-1", "codex-session-9"],
    )
    .await;
    client.ok(Request::Shutdown).await;
    tokio::time::timeout(TIMEOUT, server.handle.stopped())
        .await
        .expect("the server stops");
    drop(client);

    // After the restart, each agent resumes its session where it ran; the one whose session
    // wasn't known comes back as a shell.
    let Some(server) = agents.start_server(server.data_dir, server.project_dir) else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    client.subscribe_terminal(claude.clone()).await;
    client
        .wait_for_screen(&claude, "claude args: --resume claude-session-1")
        .await;
    client.wait_for_screen(&claude, "claude in:").await;
    // Wrapped at the terminal's width.
    assert!(
        client
            .screen(&claude)
            .replace('\n', "")
            .contains(&format!("claude in: {}", sub.display()))
    );
    client.subscribe_terminal(thread.clone()).await;
    client
        .wait_for_screen(&thread, "codex args: resume codex-session-9")
        .await;
    client.subscribe_terminal(plain.clone()).await;
    client.type_into(&plain, "echo shell-$((1 + 1))\n").await;
    client.wait_for_screen(&plain, "shell-2").await;
    assert!(!client.screen(&plain).contains("codex args"));

    // Closing a pane forgets its agent.
    client
        .ok(Request::Spaces(SpaceRequest::ClosePane(first.pane)))
        .await;
    tokio::time::timeout(TIMEOUT, async {
        loop {
            let saved =
                std::fs::read_to_string(server.data_dir.path().join("terminal-agents.json"))
                    .unwrap_or_default();
            if !saved.contains("claude-session-1") {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("the closed pane's agent is forgotten");
}
