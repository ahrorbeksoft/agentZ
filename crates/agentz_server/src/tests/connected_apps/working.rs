//! Full access: threads an app starts are marked as its own and made once, what asks the user
//! or belongs to a thread is refused without harm, an app that goes wrong is held back, and
//! what it did is kept without what it typed.

use super::*;

fn launch(project: ProjectId, request: &str) -> Value {
    json!({"project": project.0, "agentId": "mock", "prompt": "hello", "clientRequestId": request})
}

async fn activity_log(server: &TestServer) -> String {
    let path = server.data_dir.path().join("activity.jsonl");
    // Written off the server's task.
    tokio::time::sleep(Duration::from_millis(300)).await;
    std::fs::read_to_string(path).unwrap_or_default()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_thread_an_app_started_says_so_also_after_a_restart() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let (mut client, project_id) = with_project(&server).await;
    let app = App::works(&server);
    for (missing, arguments) in [
        (
            "project",
            json!({"agentId": "mock", "clientRequestId": "1"}),
        ),
        (
            "agentId",
            json!({"project": project_id.0, "clientRequestId": "1"}),
        ),
        (
            "clientRequestId",
            json!({"project": project_id.0, "agentId": "mock"}),
        ),
    ] {
        let why = app.is_refused("agentz_thread_launch", arguments).await;
        assert!(why.contains(&format!("{missing} is required")), "{why}");
    }
    let launched = app
        .does("agentz_thread_launch", launch(project_id, "1"))
        .await;
    assert_eq!(launched["createdBy"], json!("app"));
    assert_eq!(launched["createdByApp"], json!("Claude Code"));
    let thread = ThreadId(launched["threadId"].as_u64().expect("an id"));
    let waited = app
        .does("agentz_thread_wait", json!({"threadId": thread.0}))
        .await;
    assert_eq!(waited["lastAgentMessage"], json!("Echo: hello"));
    let read = app
        .does("agentz_thread_read", json!({"threadId": thread.0}))
        .await;
    assert_eq!(read["items"][0]["createdBy"], json!("app"));
    assert_eq!(read["items"][0]["createdByApp"], json!("Claude Code"));
    let by_app = Some(projects::ThreadCreator::App(app.id));
    client
        .wait_until(|client| {
            client
                .project_thread(thread)
                .is_some_and(|thread| thread.created_by == by_app)
        })
        .await;

    let TestServer {
        handle,
        data_dir,
        project_dir,
    } = server;
    handle.shut_down();
    handle.stopped().await;
    let server = TestServer::start_with(data_dir, project_dir).expect("starts again");
    let list = App::reads(&server)
        .does("agentz_thread_list", json!({}))
        .await;
    assert_eq!(list["threads"][0]["createdByApp"], json!("Claude Code"));
}

/// An app that heard nothing sends its call again: that's one thread, not two.
#[tokio::test(flavor = "multi_thread")]
async fn the_same_request_twice_is_done_once() {
    use std::os::unix::fs::PermissionsExt as _;
    let Some(server) = TestServer::start() else {
        return;
    };
    let folder = server.project_dir.path();
    make_repository(folder, &[("README.md", "one\n")]).await;
    let (client, project_id) = with_project(&server).await;
    let app = App::works(&server);

    // Making the worktree takes longer than an app waits.
    let hook = folder.join(".git/hooks/post-checkout");
    std::fs::write(&hook, "#!/bin/sh\nsleep 5\n").expect("the hook");
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    let mut slow = launch(project_id, "slow");
    slow["workspaceStrategy"] = json!({"type": "worktree"});
    let (first, second) = tokio::join!(
        app.call("agentz_thread_launch", slow.clone()),
        app.call("agentz_thread_launch", slow.clone()),
    );
    let still = "Still being made. Call again with the same clientRequestId.";
    assert_eq!((first.is_error, first.text.as_str()), (false, still));
    assert_eq!(second, first);
    let made = app.does("agentz_thread_launch", slow.clone()).await;
    assert!(made["threadId"].is_u64(), "{made}");
    assert_eq!(app.does("agentz_thread_launch", slow.clone()).await, made);

    // The same id for anything else does nothing.
    slow["prompt"] = json!("something else");
    let why = app.is_refused("agentz_thread_launch", slow).await;
    assert!(why.contains("already used"), "{why}");
    let send = json!({"threadId": made["threadId"], "message": "hello", "clientRequestId": "slow"});
    let why = app.is_refused("agentz_thread_send", send).await;
    assert!(why.contains("already used"), "{why}");

    // Another app's is its own.
    let other = App::new(&server, 9, "Codex", AppLevel::Full);
    let theirs = other
        .does("agentz_thread_launch", launch(project_id, "slow"))
        .await;
    assert_ne!(theirs["threadId"], made["threadId"]);
    let list = app.does("agentz_thread_list", json!({})).await;
    assert_eq!(list["total"], json!(2));

    // One that failed did nothing, so it may be tried again.
    let mut wrong = launch(project_id, "again");
    wrong["agentId"] = json!("nobody");
    app.is_refused("agentz_thread_launch", wrong.clone()).await;
    app.is_refused("agentz_thread_launch", wrong).await;
    app.does("agentz_thread_launch", launch(project_id, "again"))
        .await;
    drop(client);
}

/// What asks the user raises its card on a thread, and an app's call has none: it's refused
/// before that, and the server goes on.
#[tokio::test(flavor = "multi_thread")]
async fn what_asks_the_user_is_refused_before_a_card() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let folder = server.project_dir.path();
    make_repository(folder, &[("README.md", "one\n")]).await;
    let (mut client, project_id) = with_project(&server).await;
    let thread = client.create_thread_in(project_id).await;
    prompt_and_wait(&mut client, thread, "hello").await;
    // Always Allow is a word to agents, whose thread shows what they did.
    client
        .ok(Request::SetAlwaysAllowedTools(vec![
            "agentz_thread_restore".into(),
        ]))
        .await;
    let app = App::works(&server);
    let id = json!(thread.0);
    for (tool, arguments) in [
        ("agentz_thread_restore", json!({"threadId": id})),
        ("agentz_network_set", json!({"browsers": false})),
        ("agentz_device_pair", json!({})),
        (
            "agentz_thread_commit",
            json!({"threadId": id, "message": "m", "push": true}),
        ),
        (
            "agentz_account_defaults",
            json!({"agentId": "mock", "account": 1, "configId": "mode", "value": "bypassPermissions"}),
        ),
        // Without one, the next thread starts in the mode picked last.
        (
            "agentz_account_defaults",
            json!({"agentId": "mock", "account": 1, "configId": "mode", "value": null}),
        ),
    ] {
        let why = app
            .is_refused(
                "agentz_tool_call",
                json!({"name": tool, "arguments": arguments}),
            )
            .await;
        assert!(why.contains("asks the user in a card"), "{tool}: {why}");
        assert!(why.contains("ask the thread"), "{tool}: {why}");
        // By its own name the catalog's aren't an app's at all.
        let why = app.is_refused(tool, json!({})).await;
        assert!(why.contains("There is no tool named"), "{tool}: {why}");
    }
    for (tool, instead) in [
        ("agentz_subthread_start", "agentz_thread_launch"),
        ("agentz_subthread_status", "agentz_thread_launch"),
        ("agentz_workspace_handoff", "agentz_thread_send"),
        ("agentz_background_wait", "agentz_thread_wait"),
        ("agentz_secret_request", "Ask the thread"),
        ("agentz_design_publish", "agentz_thread_send"),
    ] {
        let why = app.is_refused(tool, json!({})).await;
        assert!(why.contains(instead), "{tool}: {why}");
    }
    // Nor does it speak as the user, or have a thread start on words of its own that way.
    for (tool, arguments, instead) in [
        (
            "agentz_thread_edit",
            json!({"threadId": id, "entry": 0, "prompt": "x"}),
            "agentz_thread_send",
        ),
        (
            "agentz_thread_fork_subchat",
            json!({"threadId": id, "prompt": "x"}),
            "agentz_thread_send",
        ),
        (
            "agentz_thread_fork_subchat",
            json!({"threadId": id, "draft": "x"}),
            "agentz_thread_send",
        ),
        (
            "agentz_thread_continue_at_reset",
            json!({"threadId": id}),
            "agentz_thread_send",
        ),
    ] {
        let call = json!({"name": tool, "arguments": arguments});
        let why = app.is_refused("agentz_tool_call", call).await;
        assert!(why.contains(instead), "{tool}: {why}");
    }
    // The user types a secret in a thread's card, which an app's call has none of.
    let save = json!({"name": "docs", "command": "docs", "env": {"TOKEN": {"ask": true}}});
    let call = json!({"name": "agentz_mcp_server_save", "arguments": save});
    let why = app.is_refused("agentz_tool_call", call).await;
    assert!(why.contains("Settings › MCP Servers"), "{why}");
    let asked = json!({"name": "agentz_thread_order", "arguments": {"order": "last_activity"}});
    app.does("agentz_tool_call", asked).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_app_gone_wrong_is_held_back() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let (_client, project_id) = with_project(&server).await;
    let app = App::works(&server);
    let working = |count: usize| {
        let threads = vec![json!({"agentId": "mock", "prompt": "running"}); count];
        json!({"project": project_id.0, "threads": threads, "clientRequestId": count.to_string()})
    };
    let idle = app
        .does("agentz_thread_launch", launch(project_id, "idle"))
        .await["threadId"]
        .clone();
    app.does("agentz_thread_wait", json!({"threadId": idle}))
        .await;
    let why = app
        .is_refused("agentz_thread_launch_many", working(11))
        .await;
    assert!(why.contains("Claude Code has 0 threads working"), "{why}");
    let ten = app.does("agentz_thread_launch_many", working(10)).await;
    let first = ten["threads"][0]["threadId"].clone();
    let why = app
        .is_refused("agentz_thread_launch", launch(project_id, "one more"))
        .await;
    assert!(why.contains("Claude Code has 10 threads working"), "{why}");
    let retry = json!({"name": "agentz_thread_retry", "arguments": {"threadId": idle}});
    let why = app.is_refused("agentz_tool_call", retry).await;
    assert!(why.contains("Claude Code has 10 threads working"), "{why}");
    // Another app isn't held back by it.
    let other = App::new(&server, 9, "Codex", AppLevel::Full);
    let theirs = other
        .does("agentz_thread_launch", launch(project_id, "theirs"))
        .await;

    // Waits end in time to be answered, and only so many run at once.
    let wait = json!({"threadId": first, "timeoutMs": 600_000});
    let waits =
        futures::future::join_all((0..9).map(|_| app.try_call("agentz_thread_wait", wait.clone())))
            .await;
    let (answered, busy): (Vec<_>, Vec<_>) = waits.into_iter().partition(|wait| wait.is_ok());
    assert_eq!((answered.len(), busy.len()), (8, 1));
    for answer in answered.into_iter().flatten() {
        assert_eq!(answer.json()["timedOut"], json!(true));
    }
    let ran = app
        .does(
            "agentz_command_run",
            json!({"folder": "/", "command": "sleep 60"}),
        )
        .await;
    assert_eq!(ran["timedOut"], json!(true));
    drop(theirs);

    // One that stopped makes room for another.
    app.does("agentz_thread_interrupt", json!({"threadId": first}))
        .await;
    app.does("agentz_thread_wait", json!({"threadId": first}))
        .await;
    app.does("agentz_thread_launch", launch(project_id, "room"))
        .await;
}

/// A request id is for what's done once: with any other tool nothing is kept, which would let
/// an app that only reads fill the memory.
#[tokio::test(flavor = "multi_thread")]
async fn only_what_is_done_once_is_kept() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let reader = App::reads(&server);
    for pad in ["a", "b"] {
        let asked = json!({"clientRequestId": "1", "pad": pad});
        reader.does("agentz_project_list", asked).await;
    }
}

/// A fork an app made is its own, so it counts among those it may have working.
#[tokio::test(flavor = "multi_thread")]
async fn a_fork_an_app_makes_is_its_own() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let (mut client, project_id) = with_project(&server).await;
    let thread = client.create_thread_in(project_id).await;
    client.wait_until_ready(thread).await;
    let app = App::works(&server);
    let call = json!({"name": "agentz_thread_fork_subchat", "arguments": {"threadId": thread.0}});
    let made = app.does("agentz_tool_call", call).await;
    let read = app
        .does("agentz_thread_read", json!({"threadId": made["subchat"]}))
        .await;
    assert!(read.to_string().contains(r#""createdBy":"app""#), "{read}");
}

/// A password can be in what an app types: the log says what was done, never that.
#[tokio::test(flavor = "multi_thread")]
async fn activity_names_the_app_and_never_what_it_typed() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let (mut client, project_id) = with_project(&server).await;
    let app = App::works(&server);
    let mut titled = launch(project_id, "1");
    titled["prompt"] = json!("hunter2 is the password");
    let launched = app.does("agentz_thread_launch", titled).await;
    let id = launched["threadId"].clone();
    // Untitled, it's named by its prompt.
    app.does(
        "agentz_thread_wait",
        json!({"threadId": id, "timeoutMs": 1_000}),
    )
    .await;
    app.does(
        "agentz_tool_call",
        json!({"name": "agentz_thread_wake", "arguments": {"threadId": id}}),
    )
    .await;
    app.does(
        "agentz_thread_update",
        json!({"threadId": id, "title": "Not hunter2"}),
    )
    .await;
    app.does(
        "agentz_thread_send",
        json!({"threadId": id, "message": "hunter2", "clientRequestId": "2"}),
    )
    .await;
    app.does(
        "agentz_command_run",
        json!({"folder": "/", "command": "echo hunter2"}),
    )
    .await;
    let terminal = app
        .does(
            "agentz_terminal_start",
            json!({"folder": "/", "command": "cat # hunter2"}),
        )
        .await;
    app.does(
        "agentz_terminal_send",
        json!({"threadId": terminal["threadId"], "text": "hunter2", "submit": true}),
    )
    .await;
    app.does(
        "agentz_tool_call",
        json!({"name": "agentz_thread_order", "arguments": {"order": "created"}}),
    )
    .await;
    // Reading isn't listed.
    app.does("agentz_thread_read", json!({"threadId": id}))
        .await;

    let Response::Activity(activity) = client.ok(Request::Activity { since: None }).await else {
        panic!("expected the activity");
    };
    let did: Vec<(&str, Option<&str>)> = activity
        .iter()
        .map(|entry| (entry.summary.as_str(), entry.app.as_deref()))
        .collect();
    let app_did = |summary| (summary, Some("Claude Code"));
    assert_eq!(
        did,
        vec![
            app_did("Started a thread"),
            app_did("Wake a thread"),
            app_did("Renamed a thread"),
            app_did("Wrote in a thread"),
            app_did("Ran a command in /"),
            app_did("Opened a terminal in /"),
            app_did("Typed in a terminal"),
            app_did("Order threads newest first"),
        ]
    );
    for did in &activity[..4] {
        assert_eq!(did.thread_id, id.as_u64().map(ThreadId), "{}", did.summary);
    }
    let log = activity_log(&server).await;
    assert!(log.contains("Wrote in"), "{log}");
    assert!(!log.contains("hunter2"), "{log}");
}

/// The settings a tool gives a thread are that thread's: they don't become what the user's
/// next one starts with, for agents inside as for apps. Modes are `agent_thread`'s test.
#[tokio::test(flavor = "multi_thread")]
async fn a_setting_a_tool_changes_is_no_default() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let (mut client, project_id) = with_project(&server).await;
    let thread = client.create_thread_in(project_id).await;
    client.wait_until_ready(thread).await;
    let models = |client: &TestClient, thread: ThreadId| {
        let options = client.thread(ConnectionId::Thread(thread)).config_options();
        let model = acp::SessionConfigOptionCategory::Model;
        agentz_protocol::agents::select_choices(options, model).expect("models")
    };
    let (config_id, offered, model) = models(&client, thread);
    let other = offered
        .into_iter()
        .map(|(id, _)| id)
        .find(|id| *id != model)
        .expect("another model");
    let set = json!({"threadId": thread.0, "configId": config_id.0, "value": other});
    App::works(&server)
        .does(
            "agentz_tool_call",
            json!({"name": "agentz_thread_config", "arguments": set}),
        )
        .await;
    client
        .wait_until(|client| models(client, thread).2 == other)
        .await;
    let next = client.create_thread_in(project_id).await;
    client.wait_until_ready(next).await;
    assert_eq!(models(&client, next).2, model);
}

/// Settings copied between accounts bring a mode that asks for less along, the account's own or
/// Shared's: that's for the user to allow.
#[tokio::test(flavor = "multi_thread")]
async fn no_mode_comes_along_with_copied_settings() {
    let data_dir = tempfile::tempdir().expect("temp dir");
    std::fs::create_dir_all(data_dir.path().join("agents")).expect("agents folder");
    std::fs::write(
        data_dir.path().join("agents/accounts.json"),
        r#"{"mock": {"accounts": [{"id": 1}, {"id": 2}], "last_id": 2}}"#,
    )
    .expect("two accounts");
    let project_dir = tempfile::tempdir().expect("temp dir");
    let Some(server) = TestServer::start_with(data_dir, project_dir) else {
        return;
    };
    let (mut client, _) = with_project(&server).await;
    let app = App::works(&server);
    let copy = |from: Value| {
        let to = json!({"agentId": "mock", "account": 1, "from": from});
        json!({"name": "agentz_account_copy_settings", "arguments": to})
    };
    app.does("agentz_tool_call", copy(json!("nothing"))).await;
    // An account's files can hold more than agentZ knows of.
    let why = app.is_refused("agentz_tool_call", copy(json!(2))).await;
    assert!(why.contains("asks the user in a card"), "{why}");

    let agent_id = AgentId::new("mock");
    let mode = |mode: Option<&'static str>| {
        AgentSettingsChange::SetDefaultMode(mode.map(acp::SessionModeId::new))
    };
    client
        .ok(Request::UpdateSharedAccountSettings {
            agent_id: agent_id.clone(),
            change: mode(Some("bypassPermissions")),
        })
        .await;
    let share = json!({"agentId": "mock", "account": 1, "section": "defaults", "on": true});
    for call in [
        copy(json!("nothing")),
        json!({"name": "agentz_account_use_shared", "arguments": share}),
    ] {
        let why = app.is_refused("agentz_tool_call", call).await;
        assert!(why.contains("asks the user in a card"), "{why}");
    }
}

/// Another account for new threads is an app's to pick, unless they'd never ask there.
#[tokio::test(flavor = "multi_thread")]
async fn no_account_that_never_asks_becomes_the_default() {
    let data_dir = tempfile::tempdir().expect("temp dir");
    std::fs::create_dir_all(data_dir.path().join("agents")).expect("agents folder");
    std::fs::write(
        data_dir.path().join("agents/accounts.json"),
        r#"{"mock": {"accounts": [{"id": 1}, {"id": 2}], "last_id": 2}}"#,
    )
    .expect("two accounts");
    let project_dir = tempfile::tempdir().expect("temp dir");
    let Some(server) = TestServer::start_with(data_dir, project_dir) else {
        return;
    };
    let (mut client, _) = with_project(&server).await;
    let app = App::works(&server);
    let pick = || {
        let account = json!({"agentId": "mock", "account": 2});
        json!({"name": "agentz_account_make_default", "arguments": account})
    };
    let never_asks = "bypassPermissions";
    let mode = |mode: &str| {
        AgentSettingsChange::SetDefaultMode(Some(acp::SessionModeId::new(mode.to_string())))
    };
    let option = |mode: &str| AgentSettingsChange::SetDefaultConfigOption {
        config_id: "mode".into(),
        value: Some(acp::SessionConfigOptionValue::value_id(mode.to_string())),
    };
    for (change, is_asked) in [
        (mode("plan"), false),
        (mode(never_asks), true),
        (mode("plan"), false),
        (option(never_asks), true),
        (option("plan"), false),
    ] {
        client
            .ok(Request::UpdateAgentSettings {
                agent_id: AgentId::new("mock"),
                account: Some(AccountId(2)),
                change: change.clone(),
            })
            .await;
        let answer = app.call("agentz_tool_call", pick()).await;
        assert_eq!(answer.is_error, is_asked, "{change:?}: {}", answer.text);
        assert!(!is_asked || answer.text.contains("asks the user in a card"));
    }
}

static LOGGED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// Notes what the server logs of apps' calls, for the test below.
struct AppsLog;

impl log::Log for AppsLog {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        metadata.target().ends_with("server::connected_apps")
    }

    fn log(&self, record: &log::Record) {
        if self.enabled(record.metadata())
            && let Ok(mut logged) = LOGGED.lock()
        {
            logged.push(record.args().to_string());
        }
    }

    fn flush(&self) {}
}

/// A name that isn't a tool's is the app's own text, of any length, and stays out of the log.
#[tokio::test(flavor = "multi_thread")]
async fn only_tools_names_are_logged() {
    let Some(server) = TestServer::start() else {
        return;
    };
    log::set_logger(&AppsLog).expect("no other test takes the log");
    log::set_max_level(log::LevelFilter::Info);
    let app = App::new(&server, 77, "Logged app", AppLevel::Read);
    app.is_refused("made up\nname", json!({})).await;
    app.does("agentz_project_list", json!({})).await;
    let logged = LOGGED.lock().expect("the log").join("|");
    assert!(logged.contains("calls agentz_project_list"), "{logged}");
    assert!(!logged.contains("made up"), "{logged}");
}
