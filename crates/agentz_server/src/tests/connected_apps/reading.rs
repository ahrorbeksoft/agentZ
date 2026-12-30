//! Reading: an app sees every project's threads on the machine it asked, without what tool
//! calls printed at Read only, and nothing of the machines the open app joins it to.

use super::*;

#[tokio::test(flavor = "multi_thread")]
async fn an_app_reads_every_projects_threads_but_not_what_commands_printed() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let other_dir = tempfile::tempdir().expect("temp dir");
    let (mut client, project_id) = with_project(&server).await;
    let other_project = client.add_project(other_dir.path()).await;
    let thread = client.create_thread_in(project_id).await;
    let elsewhere = client.create_thread_in(other_project).await;
    prompt_and_wait(&mut client, elsewhere, "hello").await;
    let printed = json!([{
        "sessionUpdate": "tool_call",
        "toolCallId": "1",
        "title": "Print the token",
        "kind": "execute",
        "status": "completed",
        "content": [{"type": "content", "content": {"type": "text", "text": "TOKEN=printed-secret"}}],
    }]);
    let connection = ConnectionId::Thread(thread);
    client.subscribe_thread(connection).await;
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text(&format!("tool-call {printed}")),
            message_id: None,
        })
        .await;
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            let called = |entry: &Entry| matches!(entry, Entry::ToolCall(_));
            !thread.is_working() && thread.entries().iter().any(called)
        })
        .await;
    let app = App::reads(&server);

    let list = app.does("agentz_thread_list", json!({})).await;
    assert_eq!(thread_ids(&list), vec![elsewhere.0, thread.0]);
    let list = app
        .does("agentz_thread_list", json!({"project": other_project.0}))
        .await;
    assert_eq!(thread_ids(&list), vec![elsewhere.0]);
    let projects = app.does("agentz_project_list", json!({})).await;
    assert_eq!(projects["projects"].as_array().map(Vec::len), Some(2));

    let messages = app
        .does("agentz_thread_read", json!({"threadId": elsewhere.0}))
        .await;
    assert_eq!(messages["items"][1]["text"], json!("Echo: hello"));

    // Neither the list of what it did nor the one call by its position says what it printed.
    let activity = json!({"threadId": thread.0, "view": "activity"});
    let read = app.does("agentz_thread_read", activity.clone()).await;
    let call = read["items"]
        .as_array()
        .and_then(|items| items.iter().find(|item| item["type"] == "tool_call"))
        .cloned()
        .expect("the tool call");
    assert_eq!(call["title"], json!("Print the token"));
    assert_eq!(call["status"], json!("completed"));
    let one = json!({"threadId": thread.0, "position": call["position"]});
    for answer in [read, app.does("agentz_thread_read", one).await] {
        // The prompt itself has it, as a message.
        let without_messages: Vec<&Value> = answer["items"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|item| item["type"] != "user_message")
            .collect();
        let shown = serde_json::to_string(&without_messages).expect("JSON");
        assert!(shown.contains("Print the token"), "{shown}");
        assert!(!shown.contains("printed-secret"), "{shown}");
    }
    // At full access it's there, as for an agent.
    let read = App::works(&server)
        .does("agentz_thread_read", activity)
        .await;
    let call = read["items"]
        .as_array()
        .and_then(|items| items.iter().find(|item| item["type"] == "tool_call"))
        .cloned()
        .expect("the tool call");
    assert!(
        call["text"]
            .as_str()
            .is_some_and(|text| text.contains("printed-secret")),
        "{call}"
    );
}

/// Two machines joined by the open agentZ app: whatever an app asks of one, nothing of the
/// other is in the answer, and nothing is asked of the open app, which here never answers.
#[tokio::test(flavor = "multi_thread")]
async fn a_call_never_leaves_the_machine_it_came_to() {
    const OTHER: &str = "the-other-machine";
    let Some(server) = TestServer::start() else {
        return;
    };
    let (mut client, project_id) = with_project(&server).await;
    let thread = client.create_thread_in(project_id).await;
    client.wait_until_ready(thread).await;
    let mut open_app = server.connect().await;
    open_app
        .ok(Request::SetPeers(Peers {
            this_machine: "mac".into(),
            is_remote: false,
            machines: vec![PeerMachine {
                name: OTHER.into(),
                id: None,
                host: None,
                online: true,
            }],
            checkouts: vec![PeerCheckouts {
                project_id,
                checkouts: vec![PeerCheckout {
                    machine: OTHER.into(),
                    path: format!("/home/{OTHER}/project").into(),
                }],
            }],
        }))
        .await;
    let app = App::works(&server);
    let id = json!(thread.0);
    let catalog = |name: &str, arguments: Value| json!({"name": name, "arguments": arguments});
    for (tool, arguments) in [
        ("agentz_agent_capabilities", json!({})),
        ("agentz_usage_limits", json!({})),
        ("agentz_project_list", json!({})),
        ("agentz_thread_list", json!({})),
        ("agentz_thread_list", json!({"project": project_id.0})),
        ("agentz_artifact_list", json!({})),
        ("agentz_artifact_list", json!({"scope": "all"})),
        ("agentz_thread_read", json!({"threadId": id})),
        ("agentz_thread_diff", json!({"threadId": id})),
        ("agentz_thread_wait", json!({"threadId": id})),
        ("agentz_workspace_list", json!({"project": project_id.0})),
        (
            "agentz_thread_questions",
            json!({"threadId": id, "action": "list"}),
        ),
        ("agentz_terminal_list", json!({})),
        (
            "agentz_command_run",
            json!({"threadId": id, "command": "true"}),
        ),
        (
            "agentz_project_add",
            json!({"path": server.project_dir.path()}),
        ),
        ("agentz_tool_search", json!({"query": "machine"})),
        ("agentz_tool_call", catalog("agentz_agent_list", json!({}))),
        (
            "agentz_tool_call",
            catalog("agentz_activity_list", json!({})),
        ),
        (
            "agentz_tool_call",
            catalog("agentz_network_status", json!({})),
        ),
        (
            "agentz_tool_call",
            catalog("agentz_settings_get", json!({"key": "prompt_suggestions"})),
        ),
    ] {
        let answer = app.call(tool, arguments.clone()).await;
        assert!(!answer.is_error, "{tool} {arguments}: {}", answer.text);
        assert!(
            !answer.text.contains(OTHER),
            "{tool} {arguments}: {}",
            answer.text
        );
        assert!(
            !answer.text.starts_with("Still"),
            "{tool} {arguments} waits on the open app"
        );
    }
    // Naming the other machine, or a tool of the open app's, is refused at once.
    for (tool, arguments) in [
        ("agentz_thread_list", json!({"machine": OTHER})),
        (
            "agentz_command_run",
            json!({"machine": OTHER, "command": "true", "folder": "/"}),
        ),
        (
            "agentz_tool_call",
            catalog("agentz_agent_list", json!({"machine": OTHER})),
        ),
        (
            "agentz_tool_call",
            catalog("agentz_machine_list", json!({})),
        ),
        (
            "agentz_tool_call",
            catalog("agentz_machine_retry", json!({"machine": OTHER})),
        ),
        (
            "agentz_tool_call",
            catalog("agentz_thread_mark_unread", json!({"threadId": id})),
        ),
        (
            "agentz_tool_call",
            catalog("agentz_skill_list", json!({"scope": "shared"})),
        ),
        (
            "agentz_tool_call",
            catalog("agentz_settings_get", json!({"key": "theme_mode"})),
        ),
    ] {
        let answer = app.call(tool, arguments.clone()).await;
        assert!(answer.is_error, "{tool} {arguments}: {}", answer.text);
        assert!(
            !answer.text.contains(OTHER),
            "{tool} {arguments}: {}",
            answer.text
        );
    }
}

/// A Read only app is told how to be let do more, and changes nothing by asking.
#[tokio::test(flavor = "multi_thread")]
async fn an_app_that_may_only_read_changes_nothing() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let (mut client, project_id) = with_project(&server).await;
    let thread = client.create_thread_in(project_id).await;
    client.wait_until_ready(thread).await;
    let app = App::reads(&server);
    let id = json!(thread.0);
    let made = server.project_dir.path().join("made");
    let touch = format!("touch {}", made.display());
    for (tool, arguments) in [
        (
            "agentz_thread_launch",
            json!({"project": project_id.0, "agentId": "mock", "clientRequestId": "1"}),
        ),
        (
            "agentz_thread_launch_many",
            json!({"project": project_id.0, "threads": [{"agentId": "mock"}], "clientRequestId": "1"}),
        ),
        (
            "agentz_thread_send",
            json!({"threadId": id, "message": "hello", "clientRequestId": "1"}),
        ),
        ("agentz_thread_interrupt", json!({"threadId": id})),
        (
            "agentz_thread_update",
            json!({"threadId": id, "title": "Mine"}),
        ),
        (
            "agentz_thread_organize",
            json!({"threadId": id, "action": "archive"}),
        ),
        ("agentz_project_add", json!({"path": "/"})),
        (
            "agentz_command_run",
            json!({"threadId": id, "command": touch}),
        ),
        (
            "agentz_terminal_start",
            json!({"threadId": id, "command": touch}),
        ),
        ("agentz_terminal_list", json!({})),
        (
            "agentz_terminal_send",
            json!({"threadId": id, "text": touch, "submit": true}),
        ),
        ("agentz_terminal_read", json!({"threadId": id})),
        ("agentz_terminal_wait", json!({"threadId": id})),
        (
            "agentz_thread_questions",
            json!({"threadId": id, "action": "respond", "requestId": 1, "answers": {}}),
        ),
        (
            "agentz_tool_call",
            json!({"name": "agentz_thread_order", "arguments": {"order": "created"}}),
        ),
        (
            "agentz_tool_call",
            json!({"name": " agentz_thread_order ", "arguments": {"order": "created"}}),
        ),
    ] {
        assert_eq!(
            app.is_refused(tool, arguments).await,
            "ChatGPT may only read. To let it do more, connect it again and pick Full access.",
            "{tool}"
        );
    }
    assert!(!made.exists());
    let shown = client.project_thread(thread).expect("the thread");
    assert!(shown.archived_at.is_none());
    assert_eq!(
        client.projects.as_ref().map(|all| all.threads.len()),
        Some(1)
    );

    // The search finds only what it could run.
    let query = json!({"query": "agentz_thread_order skill list"});
    let at_full = App::works(&server)
        .call("agentz_tool_search", query.clone())
        .await;
    assert!(
        at_full.text.contains("\"agentz_thread_order\""),
        "{}",
        at_full.text
    );
    let found = app.does("agentz_tool_search", query).await;
    let found = found["tools"].as_array().expect("tools");
    assert!(!found.is_empty());
    for tool in found {
        assert_ne!(tool["name"], json!("agentz_thread_order"));
        assert!(
            tool["inputSchema"]["properties"]["machine"].is_null(),
            "{tool}"
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_answer_stays_short_enough_for_an_app() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let (mut client, project_id) = with_project(&server).await;
    let thread = client.create_thread_in(project_id).await;
    for letter in ["a", "b", "c"] {
        prompt_and_wait(&mut client, thread, &letter.repeat(30_000)).await;
    }
    let app = App::works(&server);

    // A conversation comes in pages, each item whole.
    let mut after = Value::Null;
    let mut read = String::new();
    loop {
        let answer = app
            .call(
                "agentz_thread_read",
                json!({"threadId": thread.0, "maxCharsPerItem": 50_000, "afterPosition": after}),
            )
            .await;
        assert!(answer.text.chars().count() <= 50_000);
        let page = answer.json();
        for item in page["items"].as_array().expect("items") {
            assert_eq!(item["textTruncated"], json!(false));
            read.push_str(item["text"].as_str().expect("text"));
        }
        if page["hasMore"] == json!(false) {
            break;
        }
        after = page["nextPosition"].clone();
    }
    // Each prompt and its echo.
    assert_eq!(read.matches('c').count(), 60_000 + 3);

    // A command's output keeps its end, however much of it are characters JSON makes longer.
    let ran = app
        .call(
            "agentz_command_run",
            json!({"folder": "/", "command": "yes '\"' 2>/dev/null | head -n 40000; echo the end"}),
        )
        .await;
    assert!(ran.text.chars().count() <= 50_000);
    let ran = ran.json();
    assert!(
        ran["output"]
            .as_str()
            .is_some_and(|output| output.ends_with("the end\n")),
        "{:?}",
        ran["output"]
            .as_str()
            .map(|output| &output[output.len().saturating_sub(40)..])
    );
    assert!(ran["cut"].is_string());
}
