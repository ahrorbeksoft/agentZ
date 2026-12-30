//! Switching a delegated task's agent, account or model with `agentz_subthread_send`, as the user's
//! model picker does.

use super::*;

#[tokio::test(flavor = "multi_thread")]
async fn task_send_switches_a_task_to_another_account_with_its_message() {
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
    client.wait_until_ready(parent).await;

    let helper = task_id(
        &client
            .tool(
                parent,
                "agentz_subthread_start",
                json!({"task": "hello", "title": "Helper"}),
            )
            .await,
    );
    task_notice(&mut client, parent, helper).await;

    // An agent that isn't installed is refused, and nothing is sent.
    let code = client
        .tool_failure(
            ToolCaller::Thread(parent),
            "agentz_subthread_send",
            json!({"threadId": helper.0, "message": "next", "agentId": "nobody"}),
        )
        .await;
    assert_eq!(code, "provider_unavailable");

    let Response::AccountAdded(work) = client.ok(Request::AddAccount(AgentId::new("mock"))).await
    else {
        panic!("expected an account");
    };
    let sent = client
        .tool(
            parent,
            "agentz_subthread_send",
            json!({"threadId": helper.0, "message": "next", "account": work.0.to_string()}),
        )
        .await;
    assert_eq!(sent["delivery"], json!("started"), "{sent}");
    // The new account's agent answers in the same thread, told what it hasn't seen.
    client
        .wait_until(|client| {
            client.user_messages(parent).iter().any(|message| {
                message.starts_with(&format!("Delegated task {} (Helper)", helper.0))
                    && message.ends_with("Echo: next [with agentz://handoff]")
            })
        })
        .await;
    let task_thread = client.project_thread(helper).expect("the subthread");
    assert_eq!(task_thread.account, Some(work));
    assert!(task_thread.task.is_some());
}
