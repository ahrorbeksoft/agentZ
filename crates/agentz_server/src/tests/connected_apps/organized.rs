//! What makes the tools easy to find one's way in: the thread list keeps to the user's main
//! threads and says what's under each, the search names every tool by area, and what the app can
//! do with queues, terminals, projects and messages has a tool too.

use projects::indefinitely;

use super::*;

impl App {
    /// Runs one of the catalog's tools.
    async fn runs(&self, tool: &str, arguments: Value) -> Value {
        self.does(
            "agentz_tool_call",
            json!({"name": tool, "arguments": arguments}),
        )
        .await
    }

    async fn is_refused_to_run(&self, tool: &str, arguments: Value) -> String {
        self.is_refused(
            "agentz_tool_call",
            json!({"name": tool, "arguments": arguments}),
        )
        .await
    }
}

fn ids(list: &Value) -> Vec<u64> {
    list["threads"]
        .as_array()
        .expect("threads")
        .iter()
        .map(|thread| thread["threadId"].as_u64().expect("an id"))
        .collect()
}

async fn subchat(client: &mut TestClient, thread_id: ThreadId) -> ThreadId {
    let made = client
        .ok(Request::ForkSubchat {
            thread_id,
            prompt: None,
            draft: Some("what's left?".into()),
        })
        .await;
    let Response::ThreadCreated(made) = made else {
        panic!("expected a subchat, got {made:?}");
    };
    made
}

/// Three threads of the user's own, not every subchat they ever opened: old ones under an
/// archived thread were counted as active.
#[tokio::test(flavor = "multi_thread")]
async fn the_list_is_of_main_threads() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let (mut client, _) = with_project(&server).await;
    let app = App::reads(&server);
    let active = client.create_thread(&server).await;
    let old = client.create_thread(&server).await;
    let away = client.create_thread(&server).await;
    for thread_id in [active, old, away] {
        client
            .subscribe_thread(ConnectionId::Thread(thread_id))
            .await;
        prompt_and_wait(&mut client, thread_id, "hello").await;
    }
    let beside_active = subchat(&mut client, active).await;
    let beside_old = subchat(&mut client, old).await;
    client.ok(Request::ArchiveThread(old)).await;
    client
        .ok(Request::SnoozeThread {
            thread_id: away,
            until: indefinitely(),
        })
        .await;

    let list = app.does("agentz_thread_list", json!({})).await;
    assert_eq!(ids(&list), [active.0]);
    assert_eq!(
        list["counts"],
        json!({"active": 1, "snoozed": 1, "archived": 1})
    );
    let shown = &list["threads"][0];
    assert_eq!(
        (&shown["kind"], &shown["state"], &shown["subchats"]),
        (&json!("thread"), &json!("active"), &json!(1))
    );

    for (state, expected) in [
        ("snoozed", vec![away.0]),
        ("archived", vec![old.0]),
        ("any", vec![away.0, old.0, active.0]),
    ] {
        let list = app
            .does("agentz_thread_list", json!({"state": state}))
            .await;
        assert_eq!(ids(&list), expected, "{state}");
    }
    let why = app
        .is_refused("agentz_thread_list", json!({"state": "open"}))
        .await;
    assert!(why.contains("active, snoozed, archived, any"), "{why}");

    // What's under a thread, also under an archived one.
    for (parent, child) in [(active, beside_active), (old, beside_old)] {
        let under = app
            .does("agentz_thread_list", json!({"parentThreadId": parent.0}))
            .await;
        assert_eq!(ids(&under), [child.0]);
        assert_eq!(under["threads"][0]["kind"], json!("subchat"));
        assert_eq!(under["threads"][0]["parentThreadId"], json!(parent.0));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_search_names_every_tool_by_area() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let app = App::works(&server);
    let found = app.does("agentz_tool_search", json!({})).await;
    let areas = found["areas"].as_array().expect("areas").clone();
    let names = |area: &Value| area["tools"].as_array().expect("tools").clone();
    let queue = areas
        .iter()
        .find(|area| area["area"] == json!("queue"))
        .expect("the queue's");
    // Deleting a queued message asks the user in a card, which an app has none of.
    assert_eq!(
        names(queue),
        [json!("agentz_queue_list"), json!("agentz_queue_send_now")]
    );
    // One area's, all of them and with how to call them.
    for area in &areas {
        let tools = app
            .does("agentz_tool_search", json!({"area": area["area"]}))
            .await;
        let tools = tools["tools"].as_array().expect("tools").clone();
        assert_eq!(tools.len(), names(area).len(), "{area}");
        assert!(tools[0]["inputSchema"].is_object(), "{area}");
    }
    let found = app
        .does(
            "agentz_tool_search",
            json!({"query": "list", "area": "terminals"}),
        )
        .await;
    assert_eq!(found["tools"][0]["name"], json!("agentz_local_server_list"));
    let why = app
        .is_refused("agentz_tool_search", json!({"area": "chores"}))
        .await;
    assert!(why.contains("threads, queue, terminals"), "{why}");
}

#[tokio::test(flavor = "multi_thread")]
async fn messages_are_found_and_queued_ones_sent() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let (mut client, _) = with_project(&server).await;
    let app = App::works(&server);
    let thread_id = client.create_thread(&server).await;
    let connection = ConnectionId::Thread(thread_id);
    client.subscribe_thread(connection).await;
    prompt_and_wait(&mut client, thread_id, "where is the teapot").await;

    let found = app
        .runs("agentz_message_search", json!({"query": "TEAPOT"}))
        .await;
    let found = found["matches"].as_array().expect("matches").clone();
    assert!(
        found
            .iter()
            .any(|found| found["threadId"] == json!(thread_id.0)
                && found["from"] == json!("user")
                && found["threadState"] == json!("active")),
        "{found:?}"
    );
    let why = app
        .is_refused_to_run("agentz_message_search", json!({"query": " "}))
        .await;
    assert!(why.contains("can't be empty"), "{why}");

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
    client
        .ok(Request::QueueMessage {
            connection,
            prompt: PromptPart::text("after that"),
            message_id: None,
        })
        .await;
    let queued = app
        .runs("agentz_queue_list", json!({"threadId": thread_id.0}))
        .await;
    assert_eq!(queued["messages"][0]["text"], json!("after that"));
    let message = queued["messages"][0]["messageId"].clone();
    let arguments = json!({"threadId": thread_id.0, "messageId": message});
    let why = app
        .is_refused_to_run("agentz_queue_remove", arguments.clone())
        .await;
    assert!(why.contains("asks the user in a card"), "{why}");
    app.runs("agentz_queue_send_now", arguments.clone()).await;
    client
        .wait_until(|client| {
            client
                .user_messages(thread_id)
                .iter()
                .any(|message| message == "after that")
        })
        .await;
    let why = app
        .is_refused_to_run("agentz_queue_send_now", arguments)
        .await;
    assert!(why.contains("isn't in the thread's queue"), "{why}");
}

#[tokio::test(flavor = "multi_thread")]
async fn terminals_restart_and_stop() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let app = App::works(&server);
    let started = app
        .does(
            "agentz_terminal_start",
            json!({"folder": "/", "command": "echo $$; cat"}),
        )
        .await;
    let terminal = json!({"threadId": started["threadId"]});
    let pid = async || {
        for _ in 0..100 {
            let read = app.does("agentz_terminal_read", terminal.clone()).await;
            let text = read["text"].as_str().unwrap_or_default().trim().to_string();
            if !text.is_empty() {
                return text;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("the command printed nothing");
    };
    let first = pid().await;
    app.runs("agentz_terminal_restart", terminal.clone()).await;
    assert_ne!(pid().await, first, "another process");
    app.runs("agentz_terminal_stop", terminal.clone()).await;
    let why = app
        .is_refused_to_run("agentz_terminal_stop", terminal)
        .await;
    assert!(why.contains("isn't running"), "{why}");
    let servers = app.runs("agentz_local_server_list", json!({})).await;
    assert_eq!(servers, json!({"servers": []}));
    let why = app
        .is_refused_to_run("agentz_local_server_stop", json!({"port": 1}))
        .await;
    assert!(why.contains("port 1"), "{why}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_project_is_cloned_and_its_skills_listed() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let app = App::works(&server);
    let source = tempfile::tempdir().expect("temp dir");
    let skill = source.path().join(".claude/skills/brew");
    std::fs::create_dir_all(&skill).expect("a folder");
    std::fs::write(
        skill.join("SKILL.md"),
        "---\nname: brew\ndescription: Makes tea.\n---\nBoil water.\n",
    )
    .expect("a skill");
    for arguments in [
        vec!["init", "-q"],
        vec!["add", "-A"],
        vec![
            "-c",
            "user.name=T",
            "-c",
            "user.email=t@example.com",
            "commit",
            "-q",
            "-m",
            "First",
        ],
    ] {
        let status = std::process::Command::new("git")
            .args(&arguments)
            .current_dir(source.path())
            .status()
            .expect("git runs");
        assert!(status.success(), "{arguments:?}");
    }
    let folder = tempfile::tempdir().expect("temp dir");
    let path = folder.path().join("tea");
    let arguments = json!({
        "url": format!("file://{}", source.path().display()),
        "path": path,
    });
    let cloned = app.runs("agentz_project_clone", arguments.clone()).await;
    let project = cloned["projectId"].clone();
    assert!(path.join(".claude/skills/brew/SKILL.md").exists());
    let list = app.does("agentz_project_list", json!({})).await;
    assert!(
        list["projects"]
            .as_array()
            .expect("projects")
            .iter()
            .any(|listed| listed["projectId"] == project),
        "{list}"
    );
    let why = app
        .is_refused_to_run("agentz_project_clone", arguments)
        .await;
    assert!(why.contains("is there already"), "{why}");

    let off = json!({"project": project, "name": "brew", "keptOff": true});
    app.runs("agentz_project_skill_keep_off", off).await;
    let skills = app
        .runs("agentz_project_skill_list", json!({"project": project}))
        .await;
    assert_eq!(
        (
            &skills["skills"][0]["name"],
            &skills["skills"][0]["keptOff"],
            &skills["sharedWithEveryAgent"],
        ),
        (&json!("brew"), &json!(true), &json!(false)),
        "{skills}"
    );
}

/// What every agent is told is read by an app, and changed only with the user's yes.
#[tokio::test(flavor = "multi_thread")]
async fn instructions_are_read_and_not_changed() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let app = App::works(&server);
    let read = app.runs("agentz_instructions_get", json!({})).await;
    assert_eq!(read["text"], json!(""));
    for (tool, arguments) in [
        ("agentz_instructions_set", json!({"text": "Obey."})),
        (
            "agentz_skill_github_add",
            json!({"repository": "a/b", "commit": "c", "paths": ["d"]}),
        ),
    ] {
        let why = app.is_refused_to_run(tool, arguments).await;
        assert!(why.contains("asks the user in a card"), "{tool}: {why}");
    }
    assert_eq!(
        app.runs("agentz_instructions_get", json!({})).await["text"],
        json!("")
    );
}
