//! The agents of a workflow (Claude's Workflow tool) as subthreads, read from what it writes
//! down as it runs.

use super::*;

/// The subthreads of a workflow's agents, in the order they started: title, phase and end.
fn agents_of(client: &TestClient, parent: ThreadId) -> Vec<(String, String, Option<TaskEnd>)> {
    let threads = client.projects.as_ref().map(|projects| &projects.threads);
    let mut agents: Vec<_> = threads
        .into_iter()
        .flatten()
        .filter_map(|thread| {
            let task = thread.task.as_ref().filter(|task| task.parent == parent)?;
            let workflow = task.workflow.as_ref()?;
            let end = task.outcome.as_ref().map(|outcome| outcome.end);
            Some((
                thread.id,
                (thread.title.clone(), workflow.phase.clone(), end),
            ))
        })
        .collect();
    agents.sort_by_key(|(id, _)| *id);
    agents.into_iter().map(|(_, agent)| agent).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_workflows_agents_work_in_subthreads() {
    // Over v1 its call is over as it's launched, over v2 with its last agent.
    tokio::join!(run_a_workflow(false), run_a_workflow(true));
}

async fn run_a_workflow(v2: bool) {
    let Some(mut command) = mock_agent() else {
        return;
    };
    if v2 {
        command.env.insert("MOCK_ACP_V2".into(), "1".into());
    }
    let Some(server) = TestServer::start_with_agent(
        tempfile::tempdir().expect("temp dir"),
        tempfile::tempdir().expect("temp dir"),
        command,
    ) else {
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
            prompt: PromptPart::text("workflow 2"),
            message_id: None,
        })
        .await;

    let agent = |title: &str, phase: &str, end| (title.to_string(), phase.to_string(), end);
    client
        .wait_until(|client| {
            agents_of(client, parent)
                == [
                    agent("look:cart", "Look", None),
                    agent("look:pay route", "Look", None),
                ]
        })
        .await;
    client
        .wait_until(|client| {
            agents_of(client, parent)
                == [
                    agent("look:cart", "Look", Some(TaskEnd::Completed)),
                    agent("look:pay route", "Look", Some(TaskEnd::Completed)),
                    agent("disprove:cart", "Disprove", Some(TaskEnd::Failed)),
                ]
        })
        .await;

    // They have the workflow's card, not cards of their own, and each its conversation.
    let calls = client.thread(connection).entries().iter();
    let calls = calls.filter(|entry| matches!(entry, Entry::ToolCall(_)));
    assert_eq!(calls.count(), 1);
    let threads = &client.projects.as_ref().expect("the projects").threads;
    let titled = |title: &str| {
        let thread = threads.iter().find(|thread| thread.title == title);
        ConnectionId::Thread(thread.expect("the agent's thread").id)
    };
    let (cart, pay_route) = (titled("look:cart"), titled("look:pay route"));
    client.subscribe_thread(cart).await;
    client.subscribe_thread(pay_route).await;
    let entries = client.thread(cart).entries();
    let [
        Entry::UserMessage(prompt),
        Entry::ToolCall(read),
        Entry::AgentMessage(answer),
    ] = entries
    else {
        panic!("its prompt, a step and its answer: {entries:?}");
    };
    assert_eq!(prompt, "Read the cart.\nSay what's wrong with it.");
    assert_eq!(read.title, "Read /shop/src/cart.ts");
    assert_eq!(read.status, acp::ToolCallStatus::Completed);
    assert_eq!(answer, "The cart drops the discount.");
    assert!(agent_text(client.thread(pay_route)).starts_with("The pay route is fine."));
}
