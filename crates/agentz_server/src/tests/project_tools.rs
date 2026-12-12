//! Agents working with the threads of the machine's other projects: listing the projects,
//! starting a thread in another one, and messaging and reading its threads.

use super::*;

#[tokio::test(flavor = "multi_thread")]
async fn agents_work_with_the_threads_of_other_projects() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let other_project_dir = tempfile::tempdir().expect("temp dir");
    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    client.projects = Some(session.projects);
    let project_id = client.add_project(server.project_dir.path()).await;
    let orchestrator = client.create_thread_in(project_id).await;
    let other_project = client.add_project(other_project_dir.path()).await;
    let elsewhere = client.create_thread_in(other_project).await;
    client.wait_until_ready(orchestrator).await;

    let listed = client
        .tool(orchestrator, "agentz_project_list", json!({}))
        .await;
    let projects = listed["projects"].as_array().expect("projects");
    let ids: Vec<(u64, bool)> = projects
        .iter()
        .filter_map(|project| {
            Some((
                project["projectId"].as_u64()?,
                project["isCaller"].as_bool()?,
            ))
        })
        .collect();
    assert_eq!(ids, vec![(project_id.0, true), (other_project.0, false)]);
    let other = &projects[1];
    let other_name = other["name"].as_str().expect("a name").to_string();
    let other_path = other["path"].as_str().expect("a path").to_string();

    // Without project, the tools keep to the caller's project.
    let list = client
        .tool(orchestrator, "agentz_thread_list", json!({}))
        .await;
    assert_eq!(thread_ids(&list), vec![orchestrator.0]);
    // With it, by id, name or path, they list that one's.
    for project in [json!(other_project.0), json!(other_name), json!(other_path)] {
        let list = client
            .tool(
                orchestrator,
                "agentz_thread_list",
                json!({"project": project}),
            )
            .await;
        assert_eq!(thread_ids(&list), vec![elsewhere.0], "{project}");
        assert_eq!(list["projectId"], json!(other_project.0));
    }

    // A thread launched there is marked as the caller's.
    let launched = client
        .tool(
            orchestrator,
            "agentz_thread_launch",
            json!({"prompt": "hello", "title": "Over there", "project": other_name}),
        )
        .await;
    let worker = ThreadId(launched["threadId"].as_u64().expect("a thread id"));
    assert_eq!(launched["createdBy"], json!("agent"));
    assert_eq!(launched["createdByThreadId"], json!(orchestrator.0));
    let waited = client
        .tool(
            orchestrator,
            "agentz_thread_wait",
            json!({"threadId": worker.0}),
        )
        .await;
    assert_eq!(waited["lastAgentMessage"], json!("Echo: hello"));
    client
        .wait_until(|client| {
            client.project_thread(worker).is_some_and(|thread| {
                thread.project_id == other_project
                    && thread.created_by == Some(ThreadCreator::Thread(orchestrator))
            })
        })
        .await;

    // A thread id alone reaches its thread there, which names its project.
    let sent = client
        .tool(
            orchestrator,
            "agentz_thread_send",
            json!({"threadId": elsewhere.0, "message": "hi there"}),
        )
        .await;
    assert_eq!(sent["delivery"], json!("started"));
    let waited = client
        .tool(
            orchestrator,
            "agentz_thread_wait",
            json!({"threadId": elsewhere.0}),
        )
        .await;
    assert_eq!(waited["lastAgentMessage"], json!("Echo: hi there"));
    let read = client
        .tool(
            orchestrator,
            "agentz_thread_read",
            json!({"threadId": elsewhere.0}),
        )
        .await;
    assert_eq!(read["thread"]["projectId"], json!(other_project.0));
    assert_eq!(read["thread"]["projectName"], json!(other_name));
    assert_eq!(read["items"][0]["createdBy"], json!("agent"));
    assert_eq!(read["items"][0]["createdByThreadId"], json!(orchestrator.0));
    assert_eq!(read["items"][1]["text"], json!("Echo: hi there"));

    // A launch without project stays in the caller's project.
    let launched = client
        .tool(orchestrator, "agentz_thread_launch", json!({}))
        .await;
    let here = ThreadId(launched["threadId"].as_u64().expect("a thread id"));
    client
        .wait_until(|client| {
            client
                .project_thread(here)
                .is_some_and(|thread| thread.project_id == project_id)
        })
        .await;
    let list = client
        .tool(
            orchestrator,
            "agentz_thread_list",
            json!({"project": other_project.0}),
        )
        .await;
    assert_eq!(thread_ids(&list), vec![worker.0, elsewhere.0]);

    // A project that isn't there, and a thread that isn't in the project named.
    let code = client
        .tool_failure(
            ToolCaller::Thread(orchestrator),
            "agentz_thread_launch",
            json!({"project": "nowhere"}),
        )
        .await;
    assert_eq!(code, "project_not_found");
    let code = client
        .tool_failure(
            ToolCaller::Thread(orchestrator),
            "agentz_thread_send",
            json!({"threadId": orchestrator.0, "message": "hi", "project": other_project.0}),
        )
        .await;
    assert_eq!(code, "thread_not_found");
    // A thread still can't message itself, whichever project it names.
    let code = client
        .tool_failure(
            ToolCaller::Thread(orchestrator),
            "agentz_thread_send",
            json!({"threadId": orchestrator.0, "message": "hi me", "project": project_id.0}),
        )
        .await;
    assert_eq!(code, "thread_not_sendable");
}
