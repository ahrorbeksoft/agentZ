//! An agent's CLI run as a terminal thread on an account of it (design/skills-sharing
//! topic 4 A): the CLI gets the account's environment and home and never the user's shell
//! startup, and an account that isn't there is refused rather than fallen back from.

use super::*;

/// The mock's CLI — `mock_cli.sh` beside the mock agent — runs with `MOCK_HOME` of the
/// account's home, as `claude` would with `CLAUDE_CONFIG_DIR`; the account's login
/// variables don't reach it. A bad account refuses the terminal; a plain terminal is
/// still the shell.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_cli_terminal_runs_on_the_agents_account() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let home = account_home(server.data_dir.path(), AccountId(1));
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let project_id = client.add_project(server.project_dir.path()).await;

    let thread_id = terminal_thread(
        &mut client,
        project_id,
        Some(("mock".to_string(), AccountId(1))),
    )
    .await;
    let key = TerminalKey::Thread(thread_id);
    client.subscribe_terminal(key.clone()).await;
    client.wait_for_screen(&key, "login env absent: true").await;
    // The home wraps on the screen's 80 columns, so compare it without the line ends.
    let flat: String = client.screen(&key).split_whitespace().collect();
    assert!(
        flat.contains(&format!("MOCK_HOME:{}", home.display())),
        "the screen is:\n{}",
        client.screen(&key)
    );
    client.type_into(&key, "hello\n").await;
    client.wait_for_screen(&key, "cli heard: hello").await;

    // An account that isn't there is an error, never a shell instead — as is an agent
    // the server doesn't run accounts for at all.
    let cli_thread = |cli_account| Request::CreateTerminalThread {
        project_id,
        command: TerminalCommand {
            cli_account,
            ..Default::default()
        },
        workspace: Default::default(),
    };
    client
        .request(cli_thread(Some(("mock".to_string(), AccountId(9)))))
        .await
        .expect_err("an account that isn't there refuses");
    client
        .request(cli_thread(Some(("qoder".to_string(), AccountId(1)))))
        .await
        .expect_err("an agent without the account refuses");

    // A terminal without a CLI account is the shell, as before.
    let shell = terminal_thread(&mut client, project_id, None).await;
    let key = TerminalKey::Thread(shell);
    client.subscribe_terminal(key.clone()).await;
    client.type_into(&key, "echo plain $PWD\n").await;
    let folder = dunce::canonicalize(server.project_dir.path()).expect("canonical");
    client
        .wait_for_screen(&key, &format!("plain {}", folder.display()))
        .await;
}

/// A terminal thread in `project_id` on `cli_account` — `None` for a plain shell.
async fn terminal_thread(
    client: &mut TestClient,
    project_id: ProjectId,
    cli_account: Option<(String, AccountId)>,
) -> ThreadId {
    match client
        .ok(Request::CreateTerminalThread {
            project_id,
            command: TerminalCommand {
                cli_account,
                ..Default::default()
            },
            workspace: Default::default(),
        })
        .await
    {
        Response::ThreadCreated(thread_id) => thread_id,
        response => panic!("unexpected response: {response:?}"),
    }
}
