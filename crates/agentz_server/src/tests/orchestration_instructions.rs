//! What agents are told about agentZ's tools: the instructions a session's prompts bring, the
//! setting for agents' own subagents, and the sends agentZ refuses.

use super::*;

/// A server whose agent gets agentZ's tools on its ACP connection.
fn server_with_tools() -> Option<TestServer> {
    let mut command = mock_agent()?;
    command.env.insert("MOCK_MCP_ACP".into(), "1".into());
    let data_dir = tempfile::tempdir().expect("temp dir");
    let control = crate::AgentControl {
        // Never run: the agent takes the tools on its ACP connection.
        executable: PathBuf::from("/bin/false"),
        socket: data_dir.path().join("server.sock"),
    };
    TestServer::start_with_control(
        data_dir,
        tempfile::tempdir().expect("temp dir"),
        command,
        mock_accounts(),
        Some(control),
    )
}

impl TestClient {
    async fn answer_to(&mut self, thread_id: ThreadId, prompt: &str) -> String {
        self.prompt_and_wait(thread_id, prompt).await;
        agent_messages(self.thread(ConnectionId::Thread(thread_id)))
            .pop()
            .unwrap_or_default()
    }

    async fn offered_tools(&mut self, thread_id: ThreadId) -> Vec<Value> {
        let Response::Tools(Value::Array(tools)) = self
            .ok(Request::ListTools {
                caller: Some(ToolCaller::Thread(thread_id)),
            })
            .await
        else {
            panic!("expected the tools");
        };
        tools
    }

    async fn delegate_task_description(&mut self, thread_id: ThreadId) -> String {
        self.offered_tools(thread_id)
            .await
            .iter()
            .find(|tool| tool["name"] == "agentz_subthread_start")
            .and_then(|tool| tool["description"].as_str())
            .unwrap_or_default()
            .to_string()
    }

    /// Calls a tool expecting it to fail, and returns the failure's message.
    async fn tool_refusal(&mut self, caller: ThreadId, name: &str, arguments: Value) -> String {
        let result = self
            .call_tool(ToolCaller::Thread(caller), name, arguments)
            .await;
        assert!(result.is_error, "{name} succeeded: {}", result.value);
        assert_eq!(result.value["code"], json!("thread_not_sendable"));
        result.value["message"]
            .as_str()
            .unwrap_or_default()
            .to_string()
    }
}

fn agent_messages(view: &ThreadView) -> Vec<String> {
    view.entries()
        .iter()
        .filter_map(|entry| match entry {
            Entry::AgentMessage(text) => Some(text.to_string()),
            _ => None,
        })
        .collect()
}

/// A session's first prompt brings the instructions, as t3code's ACP prompts do, and later
/// ones don't, until a compaction or the setting changes. A slash command goes as typed. The
/// conversation shows each message as the user typed it.
#[tokio::test(flavor = "multi_thread")]
async fn sessions_are_told_how_to_use_agentz_tools() {
    let Some(server) = server_with_tools() else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let thread_id = client.create_thread(&server).await;
    client.wait_until_ready(thread_id).await;

    assert_eq!(client.answer_to(thread_id, "hello").await, "Echo: hello");
    assert_eq!(
        client.answer_to(thread_id, "instructions").await,
        "Instructions: own-subagents none"
    );
    client.prompt_and_wait(thread_id, "/compact").await;
    assert_eq!(
        client.answer_to(thread_id, "instructions").await,
        "Instructions: own-subagents none none own-subagents"
    );
    assert!(
        client
            .delegate_task_description(thread_id)
            .await
            .contains("split off by yourself")
    );

    client.ok(Request::SetNativeSubagents(false)).await;
    assert_eq!(
        client.answer_to(thread_id, "instructions").await,
        "Instructions: own-subagents none none own-subagents delegate-only"
    );
    assert_eq!(
        client.answer_to(thread_id, "mcp-instructions").await,
        "MCP instructions: delegate-only"
    );
    let description = client.delegate_task_description(thread_id).await;
    assert!(
        description.contains("including when the child uses your agent and model"),
        "{description}"
    );
    assert!(!description.contains("split off by yourself"));
    let saved = std::fs::read_to_string(server.data_dir.path().join("native-subagents.json"))
        .expect("the setting is kept");
    assert_eq!(saved.trim(), "false");

    assert_eq!(
        client.user_messages(thread_id),
        [
            "hello",
            "instructions",
            "/compact",
            "instructions",
            "instructions",
            "mcp-instructions"
        ]
    );
}

/// An agent is offered only tools it may call: a chat's was given those that change projects'
/// workspaces, and a subthread's those that delegate, about 10,000 characters in each request.
#[tokio::test(flavor = "multi_thread")]
async fn threads_are_offered_the_tools_open_to_them() {
    let Some(server) = server_with_tools() else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let thread = client.create_thread(&server).await;
    client.wait_until_ready(thread).await;
    let task = async |client: &mut TestClient, can_delegate: bool| {
        let arguments = json!({"task": "hello", "canDelegate": can_delegate});
        let started = client
            .tool(thread, "agentz_subthread_start", arguments)
            .await;
        ThreadId(started["childThreadId"].as_u64().expect("its thread"))
    };
    let subthread = task(&mut client, false).await;
    let delegating = task(&mut client, true).await;
    let chat = client.create_thread_in(ProjectId::CHATS).await;

    let mut offered = async |thread_id: ThreadId| -> Vec<String> {
        let tools = client.offered_tools(thread_id).await;
        let names = tools.iter().filter_map(|tool| tool["name"].as_str());
        names.map(str::to_string).collect()
    };
    let all = offered(thread).await;
    let lacks = |offered: &[String]| -> Vec<String> {
        let lacking = all.iter().filter(|name| !offered.contains(name));
        lacking.cloned().collect()
    };
    assert_eq!(
        lacks(&offered(subthread).await),
        ["agentz_subthread_start", "agentz_subthread_start_many"]
    );
    assert!(lacks(&offered(delegating).await).is_empty());
    let chats = offered(chat).await;
    for refused in ["agentz_workspace_handoff", "agentz_workspace_sync"] {
        assert!(
            lacks(&chats).iter().any(|name| name == refused),
            "{refused}"
        );
    }
    for open in [
        "agentz_thread_launch",
        "agentz_thread_send",
        "agentz_subthread_start",
        "agentz_tool_search",
        "agentz_tool_call",
    ] {
        assert!(chats.iter().any(|name| name == open), "{open}");
    }
}

/// A subagent an agent runs itself takes no messages: a send to it is refused as t3code
/// refuses it, pointing its parent to its own subagent tool and anyone else to the parent.
#[tokio::test(flavor = "multi_thread")]
async fn sends_to_an_agents_own_subagent_are_refused() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    client.projects = Some(session.projects);
    let project_id = client.add_project(server.project_dir.path()).await;
    let parent = client.create_thread_in(project_id).await;
    let other = client.create_thread_in(project_id).await;
    client.wait_until_ready(parent).await;
    client.prompt_and_wait(parent, "subagents").await;
    client
        .wait_until(|client| {
            client.projects.as_ref().is_some_and(|projects| {
                projects.threads.iter().any(|thread| {
                    thread
                        .task
                        .as_ref()
                        .is_some_and(|task| task.parent == parent && task.is_agents_own())
                })
            })
        })
        .await;
    let subagent = client
        .projects
        .as_ref()
        .and_then(|projects| {
            projects.threads.iter().find(|thread| {
                thread
                    .task
                    .as_ref()
                    .is_some_and(|task| task.parent == parent)
            })
        })
        .map(|thread| thread.id)
        .expect("a subagent");

    let own = format!(
        "Nothing was sent: thread {} is a subagent its agent runs, so it is read-only.",
        subagent.0
    );
    let refusal = client
        .tool_refusal(
            parent,
            "agentz_subthread_send",
            json!({"threadId": subagent.0, "message": "more"}),
        )
        .await;
    assert!(refusal.starts_with(&own), "{refusal}");
    assert!(refusal.contains("agentz_thread_read shows its work"));
    assert!(refusal.ends_with("use your agent's own subagent tool if it can still reach it."));
    let refusal = client
        .tool_refusal(
            parent,
            "agentz_thread_send",
            json!({"threadId": subagent.0, "message": "more"}),
        )
        .await;
    assert!(refusal.ends_with("use your agent's own subagent tool if it can still reach it."));
    let refusal = client
        .tool_refusal(
            other,
            "agentz_thread_send",
            json!({"threadId": subagent.0, "message": "more"}),
        )
        .await;
    assert!(refusal.starts_with(&own), "{refusal}");
    assert!(
        refusal.ends_with(&format!(
            "To change its work, message its parent thread {}.",
            parent.0
        )),
        "{refusal}"
    );
}

/// A message steered into a turn that waits on a question never reaches the question, so it
/// isn't sent (t3code's #52085): the refusal says how to read and answer it. Queued, it goes.
#[tokio::test(flavor = "multi_thread")]
async fn steering_into_a_question_is_refused() {
    let Some(mut command) = mock_agent() else {
        return;
    };
    command.env.insert("MOCK_ACP_V2".into(), "1".into());
    let Some(server) = TestServer::start_with_agent(
        tempfile::tempdir().expect("temp dir"),
        tempfile::tempdir().expect("temp dir"),
        command,
    ) else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SetAcpV2(true)).await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let parent = client.create_thread_in(project_id).await;
    let asking = client.create_thread_in(project_id).await;
    client.wait_until_ready(parent).await;
    client.wait_until_ready(asking).await;
    let blocked_on_a_question = |client: &TestClient, thread_id: ThreadId| {
        let thread = client.thread(ConnectionId::Thread(thread_id));
        thread.state.supports_steering && thread.is_working() && !thread.elicitations().is_empty()
    };

    let delegated = client
        .tool(
            parent,
            "agentz_subthread_start",
            json!({"task": "question"}),
        )
        .await;
    let task = task_id(&delegated);
    client.subscribe_thread(ConnectionId::Thread(task)).await;
    client
        .wait_until(|client| blocked_on_a_question(client, task))
        .await;
    let refusal = client
        .tool_refusal(
            parent,
            "agentz_subthread_send",
            json!({"threadId": task.0, "message": "go on"}),
        )
        .await;
    let blocked = |thread_id: ThreadId| {
        format!(
            "Nothing was sent: thread {0} is waiting on a question, and a message cannot reach \
             it. Read the question with agentz_thread_questions action read, threadId {0}, and \
             requestId ",
            thread_id.0
        )
    };
    assert!(refusal.starts_with(&blocked(task)), "{refusal}");
    assert!(refusal.ends_with("Never guess an answer."));

    client
        .ok(Request::Prompt {
            connection: ConnectionId::Thread(asking),
            prompt: PromptPart::text("question"),
            message_id: None,
        })
        .await;
    client
        .wait_until(|client| blocked_on_a_question(client, asking))
        .await;
    let refusal = client
        .tool_refusal(
            parent,
            "agentz_thread_send",
            json!({"threadId": asking.0, "message": "go on"}),
        )
        .await;
    assert!(refusal.starts_with(&blocked(asking)), "{refusal}");
    let queued = client
        .tool(
            parent,
            "agentz_thread_send",
            json!({"threadId": asking.0, "message": "go on", "mode": "queue"}),
        )
        .await;
    assert_eq!(queued["delivery"], json!("queued"), "{queued}");
}
