//! Agents' own subagents, and ACP's subagent sessions, working in subthreads.

use super::*;

/// The agent's own subagents (Claude Agent's) work in subthreads, which show what the agent
/// sends in their sessions and end with their reports. The agent hears of their ends itself.
#[tokio::test(flavor = "multi_thread")]
async fn agents_own_subagents_work_in_subthreads() {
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
    let connection = ConnectionId::Thread(parent);
    client.wait_until_ready(parent).await;
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("subagents"),
            message_id: None,
        })
        .await;
    let subagents_of = |client: &TestClient, parent: ThreadId| -> Vec<projects::Thread> {
        client
            .projects
            .as_ref()
            .map(|projects| {
                projects
                    .threads
                    .iter()
                    .filter(|thread| {
                        thread
                            .task
                            .as_ref()
                            .is_some_and(|task| task.parent == parent)
                    })
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    };
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            !thread.is_working()
                && agent_text(thread) == "Both subagents are done."
                && subagents_of(client, parent).len() == 2
                && subagents_of(client, parent)
                    .iter()
                    .all(|thread| thread.task.as_ref().is_some_and(|task| task.delivered))
        })
        .await;
    let subagents = subagents_of(&client, parent);
    let expected = [
        (
            "Find where the login view is drawn",
            "Find the code that draws the login view in a thread.",
            vec![
                "Search for \"render_centered\"",
                "Read crates/app/src/agent_login.rs",
                "Read crates/app/src/agent_view.rs",
            ],
            "The thread's login is drawn by `AgentLogin::render_centered` in \
             `crates/app/src/agent_login.rs`.",
        ),
        (
            "Find how Add Account logs in",
            "Find how the Add Account dialog logs an account in.",
            vec![
                "Search for \"LoginLayout::Dialog\"",
                "Read crates/app/src/settings_page.rs",
            ],
            "Add Account shows the same login in `LoginLayout::Dialog`.",
        ),
    ];
    let mut subagent_entries = Vec::new();
    for (subagent, (name, prompt, steps, report)) in subagents.iter().zip(&expected) {
        assert_eq!(subagent.title.to_string(), *name);
        assert_eq!(subagent.created_by, Some(ThreadCreator::Thread(parent)));
        let task = subagent.task.as_ref().expect("a task");
        assert!(task.is_agents_own());
        let details = client.task_details(subagent.id).await;
        assert_eq!(details.prompt, *prompt);
        let outcome = task.outcome.as_ref().expect("ended");
        assert_eq!(outcome.end, projects::TaskEnd::Completed);
        assert_eq!(details.summary.as_deref(), Some(*report));

        // Its subthread shows its prompt, its steps and its report.
        let subthread = ConnectionId::Thread(subagent.id);
        client.subscribe_thread(subthread).await;
        let view = client.thread(subthread);
        assert!(!view.is_working());
        assert_eq!(client.user_messages(subagent.id), [*prompt]);
        let done_steps: Vec<&str> = view
            .entries()
            .iter()
            .filter_map(|entry| match entry {
                Entry::ToolCall(tool_call)
                    if tool_call.status == acp::ToolCallStatus::Completed =>
                {
                    Some(tool_call.title.as_str())
                }
                _ => None,
            })
            .collect();
        assert_eq!(done_steps, *steps);
        assert_eq!(agent_text(view), *report);
        subagent_entries.push((subthread, view.entries().to_vec()));

        // The agent runs it: it takes no messages.
        let refused = client
            .request(Request::Prompt {
                connection: subthread,
                prompt: PromptPart::text("more"),
                message_id: None,
            })
            .await;
        assert!(refused.is_err());
    }

    // The parent shows each as a card that opens its subthread, ended with its report.
    let cards: Vec<(
        Option<ThreadId>,
        String,
        acp::ToolCallStatus,
        Vec<String>,
        bool,
    )> = client
        .thread(connection)
        .entries()
        .iter()
        .filter_map(|entry| match entry {
            Entry::ToolCall(tool_call) => Some((
                tool_call.subthread,
                tool_call.title.clone(),
                tool_call.status,
                tool_call.text.clone(),
                tool_call.duration.is_some(),
            )),
            _ => None,
        })
        .collect();
    let expected_cards: Vec<_> = subagents
        .iter()
        .zip(&expected)
        .map(|(subagent, (name, _, _, report))| {
            (
                Some(subagent.id),
                name.to_string(),
                acp::ToolCallStatus::Completed,
                vec![report.to_string()],
                true,
            )
        })
        .collect();
    assert_eq!(cards, expected_cards);
    // It isn't told of their ends, and they aren't threads of the project.
    assert_eq!(client.user_messages(parent), ["subagents"]);
    let list = client.tool(parent, "agentz_thread_list", json!({})).await;
    assert_eq!(thread_ids(&list), vec![parent.0]);

    // Subagents running as the server stops end with their agent.
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("subagents 5"),
            message_id: None,
        })
        .await;
    client
        .wait_until(|client| subagents_of(client, parent).len() == 4)
        .await;
    let stopped: Vec<ThreadId> = subagents_of(&client, parent)[2..]
        .iter()
        .map(|thread| thread.id)
        .collect();
    client.ok(Request::Shutdown).await;
    tokio::time::timeout(TIMEOUT, server.handle.stopped())
        .await
        .expect("the server stops");
    drop(client);

    let Some(server) = TestServer::start_with(server.data_dir, server.project_dir) else {
        return;
    };
    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    client.projects = Some(session.projects);
    client
        .wait_until(|client| {
            stopped.iter().all(|subagent| {
                client
                    .task(*subagent)
                    .is_some_and(|task| task.outcome.is_some())
            })
        })
        .await;
    for subagent in &stopped {
        let task = client.task(*subagent).expect("a task");
        let outcome = task.outcome.as_ref().expect("ended");
        assert_eq!(outcome.end, projects::TaskEnd::Interrupted);
        assert!(task.delivered);
    }
    // Ended subagents' subthreads keep their conversations.
    for (subthread, entries) in subagent_entries {
        client.subscribe_thread(subthread).await;
        client
            .wait_until(|client| client.thread(subthread).entries() == entries.as_slice())
            .await;
        assert!(!client.thread(subthread).is_working());
    }
    for subagent in &stopped {
        client
            .subscribe_thread(ConnectionId::Thread(*subagent))
            .await;
        assert!(!client.thread(ConnectionId::Thread(*subagent)).is_working());
    }
    // The parent's cards of the stopped ones show they ended.
    client.subscribe_thread(connection).await;
    let running_cards = client
        .thread(connection)
        .entries()
        .iter()
        .filter(|entry| matches!(entry, Entry::ToolCall(tool_call) if tool_call.is_running()))
        .count();
    assert_eq!(running_cards, 0);
    assert!(
        !client
            .user_messages(parent)
            .iter()
            .any(|message| message.starts_with("Delegated task"))
    );
}

/// Subagents in ACP's subagent sessions work in subthreads too: one sent more work goes on in
/// its own, and one its agent lets agentZ stop stops when its subthread does.
#[tokio::test(flavor = "multi_thread")]
async fn acps_subagent_sessions_work_in_subthreads() {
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
    let connection = ConnectionId::Thread(parent);
    client.wait_until_ready(parent).await;
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("subagents standard resume"),
            message_id: None,
        })
        .await;
    let subagents_of = |client: &TestClient| -> Vec<projects::Thread> {
        client
            .projects
            .as_ref()
            .map(|projects| {
                projects
                    .threads
                    .iter()
                    .filter(|thread| {
                        thread
                            .task
                            .as_ref()
                            .is_some_and(|task| task.parent == parent)
                    })
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    };
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            !thread.is_working()
                && agent_text(thread) == "Both subagents are done."
                && subagents_of(client).len() == 2
                && subagents_of(client).iter().all(|thread| {
                    thread
                        .task
                        .as_ref()
                        .is_some_and(|task| task.delivered && task.outcome.is_some())
                })
        })
        .await;
    let subagents = subagents_of(&client);
    let expected = [
        (
            "Find where the login view is drawn",
            "Find the code that draws the login view in a thread.",
            vec![
                "Find the code that draws the login view in a thread.",
                "Find where it's styled too.",
            ],
            "It's styled in the same file.",
        ),
        (
            "Find how Add Account logs in",
            "Find how the Add Account dialog logs an account in.",
            vec!["Find how the Add Account dialog logs an account in."],
            "Add Account shows the same login in `LoginLayout::Dialog`.",
        ),
    ];
    for (subagent, (name, prompt, messages, report)) in subagents.iter().zip(&expected) {
        assert_eq!(subagent.title.to_string(), *name);
        let task = subagent.task.as_ref().expect("a task");
        assert!(task.is_agents_own());
        assert!(task.stoppable);
        // The second's prompt was streamed in parts.
        let details = client.task_details(subagent.id).await;
        assert_eq!(details.prompt, *prompt);
        let outcome = task.outcome.as_ref().expect("ended");
        assert_eq!(outcome.end, projects::TaskEnd::Completed);
        assert_eq!(details.summary.as_deref(), Some(*report));
        client
            .subscribe_thread(ConnectionId::Thread(subagent.id))
            .await;
        assert_eq!(client.user_messages(subagent.id), *messages);
    }
    // The one sent more work has a card for each run, and none runs any more.
    let cards: Vec<Option<ThreadId>> = client
        .thread(connection)
        .entries()
        .iter()
        .filter_map(|entry| match entry {
            Entry::ToolCall(tool_call) => {
                assert!(!tool_call.is_running());
                Some(tool_call.subthread)
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        cards,
        [
            Some(subagents[0].id),
            Some(subagents[1].id),
            Some(subagents[0].id)
        ]
    );

    // Stopping its subthread asks the agent to stop it, and the agent's turn goes on.
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("subagent-stop"),
            message_id: None,
        })
        .await;
    client
        .wait_until(|client| subagents_of(client).len() == 3)
        .await;
    let stoppable = subagents_of(&client)[2].id;
    assert!(client.task(stoppable).is_some_and(projects::Task::can_stop));
    client
        .ok(Request::Cancel(ConnectionId::Thread(stoppable)))
        .await;
    client
        .wait_until(|client| {
            !client.thread(connection).is_working()
                && client
                    .task(stoppable)
                    .is_some_and(|task| task.outcome.is_some())
        })
        .await;
    let outcome = client
        .task(stoppable)
        .and_then(|task| task.outcome.as_ref())
        .expect("ended");
    assert_eq!(outcome.end, projects::TaskEnd::Cancelled);
    assert!(agent_text(client.thread(connection)).ends_with("The subagent stopped."));
}

/// An agent asks for its subagent in the parent's session, yet it's the subagent that waits:
/// its subthread shows blocked too, until the answer.
#[tokio::test(flavor = "multi_thread")]
async fn a_subagent_that_asks_is_blocked() {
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
    let connection = ConnectionId::Thread(parent);
    client.wait_until_ready(parent).await;
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("subagents standard permission"),
            message_id: None,
        })
        .await;
    let blocked_subagents = |client: &TestClient| -> Vec<String> {
        let Some(projects) = client.projects.as_ref() else {
            return Vec::new();
        };
        projects
            .threads
            .iter()
            .filter(|thread| thread.task.is_some() && projects.blocked_threads.contains(&thread.id))
            .map(|thread| thread.title.clone())
            .collect()
    };
    client
        .wait_until(|client| {
            !client
                .thread(connection)
                .state
                .permission_requests
                .is_empty()
                && blocked_subagents(client) == ["Find where the login view is drawn"]
        })
        .await;
    let tool_call_id = client.thread(connection).state.permission_requests[0]
        .tool_call_id
        .clone();
    client
        .ok(Request::RespondToPermission {
            connection,
            tool_call_id,
            option_id: acp::PermissionOptionId::new("allow"),
        })
        .await;
    client
        .wait_until(|client| blocked_subagents(client).is_empty())
        .await;
}
