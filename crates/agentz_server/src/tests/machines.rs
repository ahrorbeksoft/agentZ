//! Agents working on other machines, with the app relaying their requests.

use super::*;

#[tokio::test(flavor = "multi_thread")]
async fn agents_work_on_other_machines_through_the_app() {
    let (Some(here), Some(there)) = (TestServer::start(), TestServer::start()) else {
        return;
    };
    let mut caller = here.connect().await;
    let Response::Session(session) = caller.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    caller.projects = Some(session.projects);
    let project_id = caller.add_project(here.project_dir.path()).await;
    let orchestrator = caller.create_thread_in(project_id).await;
    let connection = ConnectionId::Thread(orchestrator);
    caller.subscribe_thread(connection).await;
    caller
        .wait_until(|client| !client.thread(connection).config_options().is_empty())
        .await;

    // Without the app, other machines are out of reach.
    let code = caller
        .tool_failure(
            ToolCaller::Thread(orchestrator),
            "agentz_thread_list",
            json!({"machine": "devbox"}),
        )
        .await;
    assert_eq!(code, "machine_unavailable");

    // The app: it tells each server about the other machine, and runs relayed calls there.
    let mut app_there = there.connect().await;
    let there_project_id = app_there.add_project(there.project_dir.path()).await;
    let here_peers = Peers {
        this_machine: "mac".into(),
        is_remote: false,
        machines: vec![
            PeerMachine {
                name: "devbox".into(),
                id: None,
                host: None,
                online: true,
            },
            PeerMachine {
                name: "laptop".into(),
                id: None,
                host: None,
                online: false,
            },
        ],
        checkouts: vec![PeerCheckouts {
            project_id,
            checkouts: vec![PeerCheckout {
                machine: "devbox".into(),
                path: there.project_dir.path().to_path_buf(),
            }],
        }],
    };
    let mut app_here = here.connect().await;
    app_here.ok(Request::SetPeers(here_peers.clone())).await;
    app_there
        .ok(Request::SetPeers(Peers {
            this_machine: "devbox".into(),
            is_remote: true,
            machines: vec![PeerMachine {
                name: "mac".into(),
                id: None,
                host: None,
                online: true,
            }],
            checkouts: vec![PeerCheckouts {
                project_id: there_project_id,
                checkouts: vec![PeerCheckout {
                    machine: "mac".into(),
                    path: here.project_dir.path().to_path_buf(),
                }],
            }],
        }))
        .await;
    let relays = [
        relay_as_the_app(app_here, there.connect().await, "devbox"),
        relay_as_the_app(app_there, here.connect().await, "mac"),
    ];

    let capabilities = caller
        .tool(orchestrator, "agentz_agent_capabilities", json!({}))
        .await;
    assert_eq!(capabilities["machine"]["name"], json!("mac"));
    assert_eq!(capabilities["otherMachines"][0]["name"], json!("devbox"));
    assert_eq!(
        capabilities["otherMachines"][0]["hasThisProject"],
        json!(true)
    );
    assert_eq!(
        capabilities["otherMachines"][1]["status"],
        json!("disconnected")
    );
    let remote_capabilities = caller
        .tool(
            orchestrator,
            "agentz_agent_capabilities",
            json!({"machine": "DevBox"}),
        )
        .await;
    assert_eq!(remote_capabilities["machine"]["status"], json!("connected"));
    assert_eq!(remote_capabilities["agents"][0]["agentId"], json!("mock"));

    // A thread launched there takes this thread's agent, and is followed by machine.
    let launched = caller
        .tool(
            orchestrator,
            "agentz_thread_launch",
            json!({"prompt": "hello", "machine": "devbox"}),
        )
        .await;
    assert_eq!(launched["machine"], json!("devbox"));
    assert_eq!(launched["agentId"], json!("mock"));
    let remote_thread = launched["threadId"].clone();
    let waited = caller
        .tool(
            orchestrator,
            "agentz_thread_wait",
            json!({"threadId": remote_thread, "machine": "devbox"}),
        )
        .await;
    assert_eq!(waited["lastAgentMessage"], json!("Echo: hello"));

    // The project's list covers both machines.
    let list = caller
        .tool(orchestrator, "agentz_thread_list", json!({}))
        .await;
    let listed: Vec<(Value, Value)> = list["threads"]
        .as_array()
        .expect("threads")
        .iter()
        .map(|thread| (thread["machine"].clone(), thread["threadId"].clone()))
        .collect();
    assert!(listed.contains(&(json!("devbox"), remote_thread.clone())));
    assert!(listed.contains(&(json!("mac"), json!(orchestrator.0))));
    assert_eq!(list["total"], json!(2));
    assert_eq!(
        list["machines"],
        json!([
            {"machine": "mac", "nextCursor": null},
            {"machine": "devbox", "nextCursor": null},
        ])
    );
    // A project named here goes to the checkout combined with it there, which
    // agentz_project_list names.
    let projects = caller
        .tool(orchestrator, "agentz_project_list", json!({}))
        .await;
    assert_eq!(projects["projects"][0]["machines"], json!(["devbox"]));
    let list = caller
        .tool(
            orchestrator,
            "agentz_thread_list",
            json!({"machine": "devbox", "project": here.project_dir.path()}),
        )
        .await;
    assert_eq!(
        thread_ids(&list),
        vec![remote_thread.as_u64().expect("a thread id")]
    );
    // And so does the other machine's, though each lists the other: a relayed list isn't
    // relayed back.
    let mut caller_there = there.connect().await;
    let remote_thread_id = ThreadId(remote_thread.as_u64().expect("a thread id"));
    let list = caller_there
        .tool(remote_thread_id, "agentz_thread_list", json!({}))
        .await;
    let listed: Vec<(Value, Value)> = list["threads"]
        .as_array()
        .expect("threads")
        .iter()
        .map(|thread| (thread["machine"].clone(), thread["threadId"].clone()))
        .collect();
    assert!(listed.contains(&(json!("devbox"), remote_thread.clone())));
    assert!(listed.contains(&(json!("mac"), json!(orchestrator.0))));
    assert_eq!(list["total"], json!(2));

    // Another machine's design reads without paths, which would be there's; reading a file
    // copies it here.
    let picture = there.project_dir.path().join("cards.svg");
    let svg = "<svg xmlns='http://www.w3.org/2000/svg'/>";
    std::fs::write(&picture, svg).expect("picture");
    let published = caller_there
        .tool(
            remote_thread_id,
            "agentz_design_publish",
            json!({
                "title": "Plans page",
                "deviationReason": "the test publishes what it needs",
                "topics": [{
                    "title": "The plans page",
                    "variants": [{"name": "Three cards", "picture": picture}],
                }],
            }),
        )
        .await;
    let design_id = published["artifactId"].clone();
    let read = caller
        .tool(
            orchestrator,
            "agentz_artifact_read",
            json!({"artifactId": design_id, "machine": "devbox"}),
        )
        .await;
    let text = read["text"].as_str().expect("the design as text");
    assert!(text.contains("- Files: 1-A.svg (picture)"), "{text}");
    assert_eq!(read["files"][0]["name"], json!("1-A.svg"));
    assert_eq!(read["files"][0].get("path"), None);
    let file = caller
        .tool(
            orchestrator,
            "agentz_artifact_read",
            json!({"artifactId": design_id, "machine": "devbox", "file": "1-A.svg"}),
        )
        .await;
    let copy = file["path"].as_str().expect("the copy's path");
    assert!(copy.contains("fetched"), "{copy}");
    assert_eq!(std::fs::read_to_string(copy).expect("the copy"), svg);

    // A task for another machine works there in a thread whose parent is this one, in its
    // mode, and a subthread here stands for it, followed as any task is.
    caller
        .ok(Request::SetConfigOption {
            connection,
            config_id: acp::SessionConfigId::new("mode"),
            value: acp::SessionConfigOptionValue::value_id("plan"),
        })
        .await;
    caller
        .wait_until(|client| {
            config_value(client.thread(connection), "mode").as_deref() == Some("plan")
        })
        .await;
    let delegated = caller
        .tool(
            orchestrator,
            "agentz_subthread_start",
            json!({"task": "hi", "machine": "devbox"}),
        )
        .await;
    assert_eq!(
        delegated["runsOn"]["machine"],
        json!("devbox"),
        "{delegated}"
    );
    let task = task_id(&delegated);
    caller
        .wait_until(|client| client.task(task).is_some_and(|task| task.outcome.is_some()))
        .await;
    let status = caller
        .tool(
            orchestrator,
            "agentz_subthread_status",
            json!({"threadId": task.0}),
        )
        .await;
    assert_eq!(status["status"], json!("completed"), "{status}");
    assert_eq!(status["summary"], json!("Echo: hi"));
    let task_there = ThreadId(
        delegated["runsOn"]["threadId"]
            .as_u64()
            .expect("its thread there"),
    );
    caller
        .wait_until(|client| client.task(task).is_some_and(|task| task.delivered))
        .await;
    let subthread = caller.project_thread(task).expect("the subthread");
    assert_eq!(subthread.parent(), Some(orchestrator));
    assert_eq!(subthread.title, "hi");
    assert_eq!(
        subthread.runs_on(),
        Some(&RemoteThread {
            machine: "devbox".into(),
            thread: task_there,
        })
    );
    let Response::Session(session) = caller_there.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    caller_there.projects = Some(session.projects);
    let thread_there = caller_there
        .project_thread(task_there)
        .expect("the task's thread there");
    assert_eq!(thread_there.parent(), None);
    assert_eq!(
        thread_there.remote_parent(),
        Some(RemoteThread {
            machine: "mac".into(),
            thread: orchestrator,
        })
    );
    caller_there
        .subscribe_thread(ConnectionId::Thread(task_there))
        .await;
    assert_eq!(
        config_value(
            caller_there.thread(ConnectionId::Thread(task_there)),
            "mode"
        )
        .as_deref(),
        Some("plan")
    );

    // A task asking there for permission has its subthread here ask, and cancelling it here
    // cancels it there.
    let asking = task_id(
        &caller
            .tool(
                orchestrator,
                "agentz_subthread_start",
                json!({"task": "permission", "machine": "devbox"}),
            )
            .await,
    );
    caller
        .wait_until(|client| {
            client
                .projects
                .as_ref()
                .is_some_and(|projects| projects.blocked_threads.contains(&asking))
        })
        .await;
    let status = caller
        .tool(
            orchestrator,
            "agentz_subthread_status",
            json!({"threadId": asking.0}),
        )
        .await;
    assert_eq!(status["status"], json!("waiting"));
    assert_eq!(status["threadStatus"], json!("waiting_for_approval"));
    // It counts toward the limit, and one more isn't started there either.
    caller.ok(Request::SetSubthreadLimit(Some(1))).await;
    let code = caller
        .tool_failure(
            ToolCaller::Thread(orchestrator),
            "agentz_subthread_start",
            json!({"task": "hi", "machine": "devbox"}),
        )
        .await;
    assert_eq!(code, "subthread_limit_reached");
    caller.ok(Request::SetSubthreadLimit(None)).await;
    let asking_there = ThreadId(
        status["runsOn"]["threadId"]
            .as_u64()
            .expect("its thread there"),
    );
    let cancel = caller
        .tool(
            orchestrator,
            "agentz_subthread_cancel",
            json!({"threadId": asking.0, "reason": "Not needed"}),
        )
        .await;
    assert_eq!(cancel["status"], json!("cancel_requested"));
    caller_there
        .wait_until(|client| {
            client
                .task(asking_there)
                .and_then(|task| task.outcome.as_ref())
                .is_some_and(|outcome| outcome.end == TaskEnd::Cancelled)
        })
        .await;
    let status = caller
        .tool(
            orchestrator,
            "agentz_subthread_status",
            json!({"threadId": asking.0}),
        )
        .await;
    assert_eq!(status["status"], json!("cancelled"));
    assert_eq!(status["summary"], json!("Not needed"));

    // A task asking a question there wakes its parent here, which reads and answers it by the
    // task's id here (t3code's #57006).
    let questioning = task_id(
        &caller
            .tool(
                orchestrator,
                "agentz_subthread_start",
                json!({"task": "question", "machine": "devbox"}),
            )
            .await,
    );
    let label = format!("Delegated task {} is blocked on a question", questioning.0);
    caller
        .wait_until(|client| {
            client
                .user_messages(orchestrator)
                .iter()
                .any(|message| message.starts_with(&label))
        })
        .await;
    let status = caller
        .tool(
            orchestrator,
            "agentz_subthread_status",
            json!({"threadId": questioning.0}),
        )
        .await;
    assert_eq!(status["hasPendingQuestion"], json!(true), "{status}");
    let request_id = status["pendingRequestIds"][0].as_u64().expect("a question");
    let read = caller
        .tool(
            orchestrator,
            "agentz_thread_questions",
            json!({"action": "read", "threadId": questioning.0, "requestId": request_id}),
        )
        .await;
    assert_eq!(read["threadId"], json!(questioning.0));
    assert_eq!(read["message"], json!("How should I port the icon picker?"));
    caller
        .tool(
            orchestrator,
            "agentz_thread_questions",
            json!({"action": "respond", "threadId": questioning.0, "requestId": request_id,
                   "answers": {"question_0": "Port it as is"}}),
        )
        .await;
    caller
        .wait_until(|client| {
            client
                .task(questioning)
                .and_then(|task| task.outcome.as_ref())
                .is_some_and(|outcome| outcome.end == TaskEnd::Completed)
        })
        .await;

    for (machine, expected) in [
        ("nowhere", "invalid_request"),
        ("laptop", "machine_unavailable"),
    ] {
        let code = caller
            .tool_failure(
                ToolCaller::Thread(orchestrator),
                "agentz_thread_list",
                json!({"machine": machine}),
            )
            .await;
        assert_eq!(code, expected);
    }

    // Threads started there without an agent get the calling thread's, as they would here.
    let created = caller
        .tool(
            orchestrator,
            "agentz_thread_launch_many",
            json!({"machine": "devbox", "threads": [{"title": "One"}, {"title": "Two"}]}),
        )
        .await;
    let created = created["threads"].as_array().expect("threads");
    assert_eq!(created.len(), 2);
    for thread in created {
        assert_eq!(thread["agentId"], json!("mock"), "{thread}");
    }

    // A machine that doesn't answer is left out of the list instead of holding it up.
    let mut stalled_app = here.connect().await;
    stalled_app.ok(Request::SetPeers(here_peers)).await;
    let list = caller
        .tool(orchestrator, "agentz_thread_list", json!({}))
        .await;
    assert_eq!(thread_ids(&list), [orchestrator.0]);
    assert_eq!(
        list["machines"][1],
        json!({"machine": "devbox", "error": "devbox didn't answer within 2 seconds."})
    );
    for relay in relays {
        relay.abort();
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn agents_set_up_a_project_on_another_machine() {
    let (Some(here), Some(there)) = (TestServer::start(), TestServer::start()) else {
        return;
    };
    const REMOTE: &str = "https://github.com/team/repo.git";
    let folder = here.project_dir.path();
    git(folder, &["init", "--quiet"]).await;
    git(folder, &["remote", "add", "origin", REMOTE]).await;
    let mut caller = here.connect().await;
    let Response::Session(session) = caller.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    caller.projects = Some(session.projects);
    let project_id = caller.add_project(folder).await;
    caller
        .wait_until(|client| {
            client.projects.as_ref().is_some_and(|projects| {
                projects
                    .projects
                    .iter()
                    .any(|project| project.id == project_id && project.repository.is_some())
            })
        })
        .await;
    let orchestrator = caller.create_thread_in(project_id).await;

    // The app knows both machines, and the project is only here.
    let here_peers = move |checkouts: Vec<PeerCheckout>| Peers {
        this_machine: "mac".into(),
        is_remote: false,
        machines: vec![PeerMachine {
            name: "devbox".into(),
            id: None,
            host: None,
            online: true,
        }],
        checkouts: vec![PeerCheckouts {
            project_id,
            checkouts,
        }],
    };
    let mut app_here = here.connect().await;
    app_here.ok(Request::SetPeers(here_peers(Vec::new()))).await;
    let mut app_there = there.connect().await;
    app_there
        .ok(Request::SetPeers(Peers {
            this_machine: "devbox".into(),
            is_remote: true,
            machines: vec![PeerMachine {
                name: "mac".into(),
                id: None,
                host: None,
                online: true,
            }],
            checkouts: Vec::new(),
        }))
        .await;
    // The app combines the clone at `repo` once it's added; the one at `fork` its grouping
    // keeps apart.
    let relay = relay_as_the_app_then(
        app_here,
        there.connect().await,
        "devbox",
        move |name, result| {
            let path = result.value["path"].as_str()?;
            (name == "agentz_project_add" && path.ends_with("/repo")).then(|| {
                here_peers(vec![PeerCheckout {
                    machine: "devbox".into(),
                    path: path.into(),
                }])
            })
        },
    );

    let capabilities = caller
        .tool(orchestrator, "agentz_agent_capabilities", json!({}))
        .await;
    assert_eq!(
        capabilities["otherMachines"][0]["hasThisProject"],
        json!(false)
    );
    let code = caller
        .tool_failure(
            ToolCaller::Thread(orchestrator),
            "agentz_thread_list",
            json!({"machine": "devbox"}),
        )
        .await;
    assert_eq!(code, "capability_denied");
    // The other machine's server holds a call without a project to what needs none.
    let mut client_there = there.connect().await;
    let result = client_there
        .call_tool(ToolCaller::Relayed(None), "agentz_thread_list", json!({}))
        .await;
    assert!(result.is_error);
    assert_eq!(result.value["code"], json!("capability_denied"));

    // A terminal at a folder there needs no project: the agent makes the repository in it.
    let there_folder = there.project_dir.path();
    let terminal = caller
        .tool(
            orchestrator,
            "agentz_terminal_start",
            json!({"machine": "devbox", "folder": there_folder}),
        )
        .await;
    assert_eq!(terminal["kind"], json!("terminal_thread"));
    assert_eq!(terminal["machine"], json!("devbox"));
    let terminal_id = terminal["threadId"].clone();
    caller
        .tool(
            orchestrator,
            "agentz_terminal_send",
            json!({
                "machine": "devbox",
                "threadId": terminal_id,
                "text": format!(
                    "for d in repo fork; do git init -q $d && git -C $d remote add origin {REMOTE}; \
                     done; mkdir notes; echo made-$((40+2))"
                ),
                "submit": true,
            }),
        )
        .await;
    let waited = caller
        .tool(
            orchestrator,
            "agentz_terminal_wait",
            json!({"machine": "devbox", "threadId": terminal_id, "match": "made-42"}),
        )
        .await;
    assert_eq!(waited["matched"], json!(true));
    // A one-off command there needs none either.
    let there_canonical = dunce::canonicalize(there_folder).expect("the folder there");
    let ran = caller
        .tool(
            orchestrator,
            "agentz_command_run",
            json!({"machine": "devbox", "folder": there_folder, "command": "pwd -P; ls -d repo"}),
        )
        .await;
    assert_eq!(
        ran["output"],
        json!(format!("{}\nrepo\n", there_canonical.display()))
    );
    assert_eq!(ran["exitCode"], json!(0));
    assert_eq!(ran["machine"], json!("devbox"));
    // So does reading the accounts' usage there.
    let usage = caller
        .tool(
            orchestrator,
            "agentz_usage_limits",
            json!({"machine": "devbox"}),
        )
        .await;
    assert_eq!(usage["machine"], json!("devbox"));
    assert_eq!(usage["agents"][0]["accounts"][0]["account"], json!("1"));
    let terminals = caller
        .tool(
            orchestrator,
            "agentz_terminal_list",
            json!({"machine": "devbox"}),
        )
        .await;
    assert!(
        terminals["terminals"]
            .as_array()
            .expect("terminals")
            .iter()
            .any(|terminal| terminal["threadId"] == terminal_id)
    );

    // Added there, the clone is combined with this project, and the thread tools reach it.
    let added = caller
        .tool(
            orchestrator,
            "agentz_project_add",
            json!({"machine": "devbox", "path": there_folder.join("repo")}),
        )
        .await;
    assert_eq!(added["repository"], json!("github.com/team/repo"));
    assert_eq!(added["machine"], json!("devbox"));
    assert_eq!(added["alreadyAdded"], json!(false));
    assert_eq!(added["combinedWithThisProject"], json!(true));
    let list = caller
        .tool(
            orchestrator,
            "agentz_thread_list",
            json!({"machine": "devbox"}),
        )
        .await;
    assert_eq!(list["total"], json!(0));
    // Commands there now run in the project's checkout by default.
    let ran = caller
        .tool(
            orchestrator,
            "agentz_command_run",
            json!({"machine": "devbox", "command": "pwd -P"}),
        )
        .await;
    assert_eq!(
        ran["output"],
        json!(format!("{}\n", there_canonical.join("repo").display()))
    );

    // The same repository the app keeps apart is said to be, after a wait.
    let fork = caller
        .tool(
            orchestrator,
            "agentz_project_add",
            json!({"machine": "devbox", "path": there_folder.join("fork")}),
        )
        .await;
    assert_eq!(fork["repository"], json!("github.com/team/repo"));
    assert_eq!(fork["combinedWithThisProject"], json!(false));
    assert!(
        fork["note"]
            .as_str()
            .is_some_and(|note| note.contains("grouping"))
    );
    let notes = caller
        .tool(
            orchestrator,
            "agentz_project_add",
            json!({"machine": "devbox", "path": there_folder.join("notes")}),
        )
        .await;
    assert_eq!(notes["repository"], json!(null));
    assert_eq!(notes["combinedWithThisProject"], json!(false));

    // Here, adding the project again finds it, and only folders count.
    let again = caller
        .tool(orchestrator, "agentz_project_add", json!({"path": folder}))
        .await;
    assert_eq!(again["projectId"], json!(project_id.0));
    assert_eq!(again["alreadyAdded"], json!(true));
    for path in ["relative/path", "/no/such/folder"] {
        let code = caller
            .tool_failure(
                ToolCaller::Thread(orchestrator),
                "agentz_project_add",
                json!({"path": path}),
            )
            .await;
        assert_eq!(code, "invalid_request");
    }
    relay.abort();
}

/// A command an agent runs on another machine stops there once its call is gone, with what it
/// started: the app carries the word.
#[tokio::test(flavor = "multi_thread")]
async fn a_command_elsewhere_ends_with_its_call() {
    let (Some(here), Some(there)) = (TestServer::start(), TestServer::start()) else {
        return;
    };
    let mut app = here.connect().await;
    let project_id = app.add_project(here.project_dir.path()).await;
    let thread_id = app.create_thread_in(project_id).await;
    app.ok(Request::SetPeers(Peers {
        this_machine: "mac".into(),
        is_remote: false,
        machines: vec![PeerMachine {
            name: "devbox".into(),
            id: None,
            host: None,
            online: true,
        }],
        checkouts: Vec::new(),
    }))
    .await;

    let started = there.project_dir.path().join("started");
    let marker = there.project_dir.path().join("went-on");
    let command = format!(
        "touch '{}'; (sleep 2; touch '{}') & wait",
        started.display(),
        marker.display()
    );
    // An agent's call has a connection of its own, which goes as the call is cancelled.
    let mut call = here.connect().await;
    let running = tokio::spawn(async move {
        call.call_tool(
            ToolCaller::Thread(thread_id),
            "agentz_command_run",
            json!({"machine": "devbox", "command": command}),
        )
        .await
    });
    let relayed = |event: &Event| match event {
        Event::RelayToolCall(call) => Some(call.clone()),
        _ => None,
    };
    app.wait_until(|app| app.events.iter().any(|event| relayed(event).is_some()))
        .await;
    let relayed = app
        .events
        .iter()
        .find_map(relayed)
        .expect("the relayed call");
    let mut runner = there.connect().await;
    let ran = tokio::spawn(async move {
        runner
            .call_tool(ToolCaller::Relayed(None), &relayed.name, relayed.arguments)
            .await
    });
    for _ in 0..200 {
        if started.exists() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(started.exists(), "the command never started");

    running.abort();
    assert!(running.await.is_err());
    let stop = |event: &Event| match event {
        Event::StopRelayedCommand { machine, command } => Some((machine.clone(), command.clone())),
        _ => None,
    };
    app.wait_until(|app| app.events.iter().any(|event| stop(event).is_some()))
        .await;
    let (machine, command) = app.events.iter().find_map(stop).expect("the stop");
    assert_eq!(machine, "devbox");
    there
        .connect()
        .await
        .ok(Request::StopRelayedCommand { command })
        .await;
    let ran = ran.await.expect("answers");
    assert_eq!(ran.value["signal"], json!("SIGKILL"), "{}", ran.value);
    assert_eq!(ran.value["timedOut"], json!(false));
    tokio::time::sleep(Duration::from_millis(2_500)).await;
    assert!(!marker.exists(), "what the command started went on");
}

/// Runs the calls the server behind `app` relays on `target`'s server, as the app does.
fn relay_as_the_app(
    app: TestClient,
    target: TestClient,
    machine: &'static str,
) -> tokio::task::JoinHandle<()> {
    relay_as_the_app_then(app, target, machine, |_, _| None)
}

/// [`relay_as_the_app`], telling the server the peers `after` gives once a call is answered,
/// as the app does when a call there changed its projects.
fn relay_as_the_app_then(
    mut app: TestClient,
    mut target: TestClient,
    machine: &'static str,
    mut after: impl FnMut(&str, &ToolResult) -> Option<Peers> + Send + 'static,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        loop {
            // A call that came while the answer to another was sent is among the client's events.
            let held = app
                .events
                .iter()
                .position(|event| matches!(event, Event::RelayToolCall(_)));
            let event = match held {
                Some(index) => app.events.remove(index),
                None => match app.next_message().await {
                    ServerMessage::Event(event) => event,
                    _ => continue,
                },
            };
            let Event::RelayToolCall(call) = event else {
                continue;
            };
            assert_eq!(call.machine, machine);
            let result = target
                .call_tool(ToolCaller::Relayed(call.path), &call.name, call.arguments)
                .await;
            let peers = after(&call.name, &result);
            app.ok(Request::RelayToolResult {
                relay_id: call.relay_id,
                result,
            })
            .await;
            if let Some(peers) = peers {
                app.ok(Request::SetPeers(peers)).await;
            }
        }
    })
}
