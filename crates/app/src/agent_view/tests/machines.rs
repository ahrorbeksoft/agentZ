//! Tests of tasks and copies across machines: the machine picker, and tasks stopped and
//! followed on another machine.

use super::*;

/// A project on two machines is named as the project picker names it, and New Thread's
/// machine picker lists each copy. A machine without the draft's agent can be picked, and
/// the draft moves there with that machine's own agent, still planning its new worktree.
#[gpui::test]
fn the_machine_picker_lists_each_copy(cx: &mut TestAppContext) {
    let repository = projects::RepositoryIdentity {
        canonical_key: "github.com/ahrorbeksoft/fluency.uz".into(),
        root_path: "/tmp/demo".into(),
        remote_name: "origin".into(),
        remote_url: "https://github.com/ahrorbeksoft/fluency.uz.git".into(),
        display_name: Some("ahrorbeksoft/fluency.uz".into()),
        owner: Some("ahrorbeksoft".into()),
        name: Some("fluency.uz".into()),
    };
    let copy = |path: &str, branch: &str, behind: u32| {
        let mut snapshot = snapshot(None);
        snapshot.projects[0].path = path.into();
        snapshot.projects[0].repository = Some(repository.clone());
        snapshot.threads[2].planned_workspace = Some(PlannedWorkspace {
            kind: WorkspaceKind::Worktree,
            base: Some("main".into()),
            branch: None,
        });
        snapshot.copy_statuses = vec![(
            ProjectId(1),
            projects::CopyStatus {
                branch: Some(branch.into()),
                upstream: Some(format!("origin/{branch}")),
                behind,
                ..projects::CopyStatus::default()
            },
        )];
        snapshot
    };
    let created_with: Rc<RefCell<Vec<(AgentId, WorkspaceChoice)>>> = Rc::default();
    let (mac, _devbox) = cx.update(|cx| {
        crate::init_for_test(cx);
        let [mac, devbox] = [
            (MachineId::Local, "This Mac", copy("/tmp/demo", "main", 0)),
            (
                MachineId::Remote(1),
                "Devbox 1",
                copy("/srv/fluency", "payments", 2),
            ),
        ]
        .map(|(machine, label, snapshot)| {
            let client = ServerClient::new_for_test(machine, label.into(), cx);
            client.update(cx, |client, cx| client.set_online_for_test(cx));
            let projects = client.read(cx).projects().clone();
            projects.update(cx, |store, cx| store.set_snapshot(snapshot, cx));
            client
        });
        install_agents(&mac, &[("mock", "Mock")], cx);
        install_agents(&devbox, &[("other", "Other")], cx);
        let created_with = created_with.clone();
        devbox.update(cx, |client, _| {
            client.answer_for_test(move |request| match request {
                Request::CreateThread {
                    agent_id,
                    workspace,
                    ..
                } => {
                    created_with
                        .borrow_mut()
                        .push((agent_id.clone(), workspace.clone()));
                    Some(Response::ThreadCreated(ThreadId(9)))
                }
                _ => None,
            })
        });
        crate::machines::init_for_test(vec![mac.clone(), devbox.clone()], cx);
        (mac, devbox)
    });
    let (_view, cx) = open_on(&mac, 3, cx);
    cx.update(|_, cx| {
        let machines = Machines::global(cx).read(cx);
        let store = machines.projects(MachineId::Local, cx).expect("This Mac");
        let project = store
            .read(cx)
            .project(ProjectId(1))
            .cloned()
            .expect("the project");
        assert_eq!(
            machines
                .project_label(MachineId::Local, &project, cx)
                .as_ref(),
            "ahrorbeksoft/fluency.uz"
        );
    });

    let picker = cx
        .debug_bounds("new-thread-machine-picker")
        .expect("the machine picker");
    cx.simulate_click(picker.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    let mac_row = cx
        .debug_bounds("new-thread-copy-This Mac")
        .expect("This Mac's copy");
    let devbox_row = cx
        .debug_bounds("new-thread-copy-Devbox 1")
        .expect("Devbox 1's copy");
    assert!(mac_row.top() < devbox_row.top());

    cx.simulate_click(devbox_row.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(
        *created_with.borrow(),
        vec![(
            AgentId::new("other"),
            WorkspaceChoice::New {
                kind: WorkspaceKind::Worktree,
                base: Some("main".into()),
                branch: None,
            }
        )]
    );
}

/// A task delegated to another machine is a card in its parent whose Stop stops its thread
/// there, and its permission requests are asked and answered there.
#[gpui::test]
fn a_task_on_another_machine_is_stopped_there(cx: &mut TestAppContext) {
    use std::cell::RefCell;

    let (mac, devbox) = two_machines(cx);
    let (view, cx) = open_on(&mac, 2, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Spawn some".into()),
                mcp_call(
                    "agentz___delegate_task",
                    r#"{"task": "Look into it", "title": "Research", "machine": "Devbox 1"}"#,
                    r#"{"taskId": 10, "childThreadId": 10}"#,
                ),
            ],
            cx,
        )
    });
    cx.run_until_parked();
    let requests: Rc<RefCell<Vec<(MachineId, Request)>>> = Rc::default();
    for client in [&mac, &devbox] {
        client.update(cx, |client, _| {
            let machine = client.machine();
            let requests = requests.clone();
            client.answer_for_test(move |request| {
                requests.borrow_mut().push((machine, request.clone()));
                Some(Response::Ok)
            });
        });
    }
    hover("subthread-batch-row-10", cx);
    let stop = cx.debug_bounds("subthread-batch-stop-10").expect("Stop");
    cx.simulate_click(stop.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    let cancels: Vec<(MachineId, Request)> = requests
        .borrow()
        .iter()
        .filter(|(_, request)| matches!(request, Request::Cancel(_)))
        .cloned()
        .collect();
    assert_eq!(
        cancels,
        vec![(
            MachineId::Remote(1),
            Request::Cancel(agentz_protocol::ConnectionId::Thread(ThreadId(7)))
        )]
    );

    // Its permission requests are asked there.
    let mut blocked = delegated_snapshots().0;
    blocked.blocked_threads = vec![ThreadId(10)];
    let store = view.read_with(cx, |view, _| view.store.clone());
    store.update(cx, |store, cx| store.set_snapshot(blocked, cx));
    cx.run_until_parked();
    view.read_with(cx, |view, cx| {
        let asking = view.asking_subthreads.get(&ThreadId(10)).expect("followed");
        let thread = asking.thread().read(cx);
        assert_eq!(thread.client().read(cx).machine(), MachineId::Remote(1));
        assert!(
            devbox
                .read(cx)
                .thread(agentz_protocol::ConnectionId::Thread(ThreadId(7)))
                .is_some()
        );
    });
    // And answered there, one of its agent's own subagents' too. The ids there mean nothing
    // here, so the card opens the task.
    let working = cx.update(|_, cx| AgentThread::shared(&devbox, ThreadId(7), cx));
    let mut subagent = ToolCall::new(
        acp::ToolCallId::new("subagent:subagent-session"),
        "Find the login view".into(),
        acp::ToolKind::Other,
        acp::ToolCallStatus::InProgress,
    );
    subagent.subthread = Some(ThreadId(11));
    let request = agentz_protocol::thread::PermissionRequest {
        tool_call_id: acp::ToolCallId::new("step-1"),
        title: "Edit .env".into(),
        options: run_tests_options(),
        subagent_card: Some(subagent.id.clone()),
    };
    working.update(cx, |thread, cx| {
        thread.set_entries_for_test(vec![Entry::ToolCall(subagent)], cx);
        thread.set_permission_requests_for_test(vec![request], cx);
    });
    cx.run_until_parked();
    let opened: Rc<RefCell<Vec<ThreadKey>>> = Rc::default();
    cx.update(|_, cx| {
        let opened = opened.clone();
        cx.subscribe(&view, move |_, event: &AgentViewEvent, _| {
            if let AgentViewEvent::OpenInPanel(key) = event {
                opened.borrow_mut().push(*key);
            }
        })
        .detach();
    });
    click("subthread-permission-header-0", cx);
    let working = ThreadKey {
        machine: MachineId::Remote(1),
        thread: ThreadId(7),
    };
    assert_eq!(*opened.borrow(), vec![working]);
    view.update(cx, |view, cx| {
        view.answer_first_request(acp::PermissionOptionKind::AllowOnce, cx)
    });
    assert!(requests.borrow().iter().any(|(machine, request)| {
        *machine == MachineId::Remote(1) && matches!(request, Request::RespondToPermission { .. })
    }));
    cx.update(|_, cx| {
        let machines = Machines::global(cx).read(cx);
        let stub = ThreadKey {
            machine: MachineId::Local,
            thread: ThreadId(10),
        };
        assert_eq!(machines.working_thread(stub, cx), working);
        let parent = ThreadKey {
            machine: MachineId::Local,
            thread: ThreadId(2),
        };
        assert_eq!(machines.working_thread(parent, cx), parent);
        // The sidebar marks the parent's thread.
        assert_eq!(machines.root_thread(working, cx), parent);
    });
}

/// A task delegated from another machine opens under its parent's header there, and its
/// bar goes back to that parent.
#[gpui::test]
fn a_task_from_another_machine_shows_its_parent_there(cx: &mut TestAppContext) {
    use std::cell::RefCell;

    let (_, devbox) = two_machines(cx);
    let (view, cx) = open_on(&devbox, 7, cx);
    view.read_with(cx, |view, cx| {
        let (client, parent) = view.header_thread(cx);
        assert_eq!(client.read(cx).machine(), MachineId::Local);
        assert_eq!(parent, ThreadId(2));
        assert_eq!(view.header_title(cx).as_ref(), "Spawn some subthreads");
        assert_eq!(view.parent_title(cx).as_ref(), "Spawn some subthreads");
    });
    for selector in ["thread-lineage-crumbs", "thread-header-parent"] {
        assert!(cx.debug_bounds(selector).is_some(), "{selector} is shown");
    }

    let opened: Rc<RefCell<Vec<ThreadKey>>> = Rc::default();
    cx.update(|_, cx| {
        let opened = opened.clone();
        cx.subscribe(&view, move |_, event: &AgentViewEvent, _| {
            if let AgentViewEvent::OpenThreadOn(key) = event {
                opened.borrow_mut().push(*key);
            }
        })
        .detach();
    });
    let minimize = cx.debug_bounds("thread-header-parent").expect("Minimize");
    cx.simulate_click(minimize.center(), gpui::Modifiers::none());
    assert_eq!(
        *opened.borrow(),
        vec![ThreadKey {
            machine: MachineId::Local,
            thread: ThreadId(2),
        }]
    );
}
