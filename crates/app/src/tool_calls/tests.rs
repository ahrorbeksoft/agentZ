use agentz_protocol::agents::AgentId;
use serde_json::json;

use super::*;
use crate::project_store::ThreadStatus;

fn tool_call(title: &str, raw_input: Option<Value>, output: Option<&str>) -> ToolCall {
    ToolCall {
        text: output.into_iter().map(str::to_string).collect(),
        raw_input: raw_input.map(|input| {
            format!(
                "```json\n{}\n```",
                serde_json::to_string_pretty(&input).unwrap_or_default()
            )
        }),
        ..ToolCall::new(
            acp::ToolCallId::new("call"),
            title.to_string(),
            acp::ToolKind::Other,
            acp::ToolCallStatus::Completed,
        )
    }
}

#[test]
fn the_tools_are_the_protocols_in_order() {
    for (position, tool) in OwnTool::ALL.iter().enumerate() {
        assert_eq!(*tool as usize, position);
        assert_eq!(OwnTool::named(AGENTZ_TOOLS[position].0), Some(*tool));
    }
}

/// A command whose text names a tool (a commit message about `agentz_secret_request`, in a
/// checkout of agentZ) is a command, not that tool.
#[test]
fn a_command_naming_a_tool_is_a_command() {
    let mut command = tool_call(
        "git add crates/agentz_client && git commit -m \"agentz_secret_request's value was kept\"",
        Some(json!({"command": "git commit"})),
        None,
    );
    command.kind = acp::ToolKind::Execute;
    assert!(matches!(ToolCallKind::of(&command), ToolCallKind::Plain));
    assert_eq!(own_tool_named_in(&command), None);
}

#[test]
fn agentzs_tools_are_known_in_every_spelling() {
    for title in [
        "agentz___agentz_subthread_start",
        "mcp__agentz__agentz_subthread_start",
        "agentz_subthread_start (agentz MCP Server)",
        "agentz_agentz_subthread_start",
        "agentz-agentz_subthread_start",
        "agentz_subthread_start",
    ] {
        assert!(
            matches!(
                ToolCallKind::of(&tool_call(title, None, None)),
                ToolCallKind::Own {
                    tool: OwnTool::DelegateTask,
                    ..
                }
            ),
            "{title}"
        );
    }
    // OpenCode joins the server and a tool named agentz_… with one more underscore.
    assert!(matches!(
        ToolCallKind::of(&tool_call("agentz_agentz_thread_list", None, None)),
        ToolCallKind::Own {
            tool: OwnTool::ThreadList,
            ..
        }
    ));
    // Codex passes the arguments inside its input.
    let codex = tool_call(
        "Tool: agentz/agentz_terminal_start",
        Some(json!({"server": "agentz", "tool": "agentz_terminal_start",
                    "arguments": {"command": "npm run dev"}})),
        None,
    );
    match ToolCallKind::of(&codex) {
        ToolCallKind::Own {
            tool, arguments, ..
        } => {
            assert_eq!(tool, OwnTool::TerminalStart);
            assert_eq!(arguments, json!({"command": "npm run dev"}));
        }
        _ => panic!("Codex's call to agentZ's tool"),
    }
    // Other MCP tools are shown by their title, as any tool call is.
    assert!(matches!(
        ToolCallKind::of(&tool_call("mcp__github__create_issue", None, None)),
        ToolCallKind::Plain
    ));
    assert!(matches!(
        ToolCallKind::of(&tool_call("Read README.md", None, None)),
        ToolCallKind::Plain
    ));
}

fn own_tool_of(tool_call: &ToolCall) -> Option<(OwnTool, Value)> {
    match ToolCallKind::of(tool_call) {
        ToolCallKind::Own {
            tool, arguments, ..
        } => Some((tool, arguments)),
        _ => None,
    }
}

#[test]
fn antigravitys_titles_name_agentzs_tools() {
    for title in [
        "Run mcp_agentz_agentz_subthread_start",
        "Running mcp_agentz_agentz_subthread_start",
        "Run mcp_agentz_agentz_subthread_start?",
        "Running agentz_subthread_start",
        "MCP Tool agentz_subthread_start",
        "MCP Tool agentz_agentz_subthread_start",
    ] {
        assert_eq!(
            own_tool_of(&tool_call(title, None, None)).map(|(tool, _)| tool),
            Some(OwnTool::DelegateTask),
            "{title}"
        );
    }
    assert_eq!(
        own_tool_of(&tool_call(
            "Run mcp_agentz_agentz_document_publish?",
            None,
            None
        ))
        .map(|(tool, _)| tool),
        Some(OwnTool::DocumentPublish)
    );
    // Words that only start like agy's titles name no tool.
    for title in [
        "Run tests",
        "Running cargo test",
        "Run mcp_github_create_issue",
    ] {
        assert!(
            own_tool_of(&tool_call(title, None, None)).is_none(),
            "{title}"
        );
    }
}

#[test]
fn antigravitys_proxied_calls_to_agentzs_tools_are_unwrapped() {
    for title in [
        "call_mcp_tool",
        "Running call_mcp_tool",
        "Run call_mcp_tool",
        "Run call_mcp_tool?",
        "MCP Tool agentz_subthread_start_many",
    ] {
        let call = tool_call(
            title,
            Some(
                json!({"ServerName": "agentz", "ToolName": "agentz_subthread_start_many",
                        "Arguments": {"tasks": [{"task": "hello"}, {"task": "slow"}]}}),
            ),
            Some(r#"{"tasks": [{"threadId": 7}, {"threadId": 8}]}"#),
        );
        let Some((tool, arguments)) = own_tool_of(&call) else {
            panic!("{title}");
        };
        assert_eq!(tool, OwnTool::DelegateTasks, "{title}");
        assert_eq!(
            arguments,
            json!({"tasks": [{"task": "hello"}, {"task": "slow"}]}),
            "{title}"
        );
        assert!(is_delegation(&call), "{title}");
        assert_eq!(
            ToolCallKind::of(&call).delegated_subthreads(),
            vec![ThreadId(7), ThreadId(8)]
        );
        assert_eq!(plain_label(&call, None), None, "{title}");
    }
    // Arguments in a string, and the tool by its prefixed name.
    let single = tool_call(
        "Running call_mcp_tool",
        Some(
            json!({"ServerName": "agentz", "ToolName": "mcp_agentz_agentz_subthread_start",
                    "Arguments": "{\"task\": \"hello\"}"}),
        ),
        None,
    );
    assert_eq!(
        own_tool_of(&single),
        Some((OwnTool::DelegateTask, json!({"task": "hello"})))
    );
    assert!(is_delegation(&single));
    for (tool, own) in [
        ("agentz_document_publish", OwnTool::DocumentPublish),
        ("agentz_design_publish", OwnTool::DesignPublish),
    ] {
        let call = tool_call(
            "Running call_mcp_tool",
            Some(json!({"ServerName": "agentz", "ToolName": tool,
                        "Arguments": {"title": "Plan"}})),
            Some(r#"{"artifactId": "a1", "version": 2}"#),
        );
        assert_eq!(own_tool_of(&call).map(|(tool, _)| tool), Some(own));
        assert_eq!(
            published_artifact(&call),
            Some((ArtifactId("a1".to_string()), 2)),
            "{tool}"
        );
        assert!(!is_delegation(&call));
    }
}

#[test]
fn antigravitys_proxied_calls_to_other_servers_are_named_by_their_tool() {
    let call = tool_call(
        "Running call_mcp_tool",
        Some(json!({"ServerName": "github", "ToolName": "create_issue",
                    "Arguments": {"title": "Bug"}})),
        None,
    );
    assert!(matches!(ToolCallKind::of(&call), ToolCallKind::Plain));
    assert!(!is_delegation(&call));
    assert_eq!(
        describe(&call, &Referred::default()).map(|call| call.label.plain_text()),
        Some("Created issue Bug github".to_string())
    );
    // Another server's tool of the same name as agentZ's isn't agentZ's.
    let lookalike = tool_call(
        "MCP Tool agentz_subthread_start",
        Some(
            json!({"ServerName": "other", "ToolName": "agentz_subthread_start",
                    "Arguments": {"task": "hello"}}),
        ),
        Some(r#"{"threadId": 7}"#),
    );
    assert!(matches!(ToolCallKind::of(&lookalike), ToolCallKind::Plain));
    assert!(!is_delegation(&lookalike));
    // Without the proxy's input, the title says nothing more.
    assert_eq!(
        plain_label(&tool_call("call_mcp_tool", None, None), None),
        None
    );
}

#[test]
fn antigravitys_own_tools_say_what_they_did() {
    let folder = Path::new("/project");
    let say = |title: &str, input: Value, status: acp::ToolCallStatus| {
        let call = ToolCall {
            status,
            ..tool_call(title, Some(input), None)
        };
        plain_label(&call, Some(folder)).map(|label| label.plain_text())
    };
    let done = acp::ToolCallStatus::Completed;
    assert_eq!(
        say(
            "Running view_file",
            json!({"AbsolutePath": "/project/crates/app/src/sidebar.rs", "StartLine": 1}),
            done
        )
        .as_deref(),
        Some("Read crates/app/src/sidebar.rs")
    );
    assert_eq!(
        say(
            "Running view_file",
            json!({"AbsolutePath": "/project/sidebar.rs"}),
            acp::ToolCallStatus::InProgress
        )
        .as_deref(),
        Some("Reading sidebar.rs")
    );
    assert_eq!(
        say(
            "Running replace_file_content",
            json!({"TargetFile": "/project/agent_view.rs"}),
            done
        )
        .as_deref(),
        Some("Edited agent_view.rs")
    );
    assert_eq!(
        say(
            "Run multi_replace_file_content?",
            json!({"TargetFile": "/project/agent_view.rs"}),
            acp::ToolCallStatus::Pending
        )
        .as_deref(),
        Some("Editing agent_view.rs")
    );
    assert_eq!(
        say(
            "Running write_to_file",
            json!({"TargetFile": "/elsewhere/notes.md"}),
            done
        )
        .as_deref(),
        Some("Wrote /elsewhere/notes.md")
    );
    assert_eq!(
        say(
            "Run run_command",
            json!({"CommandLine": "cargo test", "Cwd": "/project"}),
            done
        )
        .as_deref(),
        Some("Ran cargo test")
    );
    assert_eq!(
        say(
            "Running run_command",
            json!({"CommandLine": "cargo test"}),
            acp::ToolCallStatus::Failed
        )
        .as_deref(),
        Some("Run cargo test")
    );
    assert_eq!(
        say(
            "Running grep_search",
            json!({"Query": "fn plain_label", "SearchPath": "/project/crates"}),
            done
        )
        .as_deref(),
        Some("Searched for fn plain_label in crates")
    );
    // The thread's own folder goes without saying.
    assert_eq!(
        say(
            "Running grep_search",
            json!({"Query": "TODO", "SearchPath": "/project"}),
            done
        )
        .as_deref(),
        Some("Searched for TODO")
    );
    assert_eq!(
        say(
            "Running find_by_name",
            json!({"Pattern": "*.rs", "SearchDirectory": "/project/src"}),
            done
        )
        .as_deref(),
        Some("Searched for *.rs in src")
    );
    assert_eq!(
        say(
            "Running list_dir",
            json!({"DirectoryPath": "/project/crates"}),
            done
        )
        .as_deref(),
        Some("Listed crates")
    );
    assert_eq!(
        say(
            "Running search_web",
            json!({"query": "GPUI list remeasure"}),
            done
        )
        .as_deref(),
        Some("Searched the web for GPUI list remeasure")
    );
    assert_eq!(
        say("Running search_web", json!({}), done).as_deref(),
        Some("Searched the web")
    );
    assert_eq!(
        say(
            "Running read_url_content",
            json!({"Url": "https://agentclientprotocol.com"}),
            done
        )
        .as_deref(),
        Some("Read https://agentclientprotocol.com")
    );
    // Before its input comes, what it acts on stands in.
    assert_eq!(
        say(
            "Running run_command",
            json!({}),
            acp::ToolCallStatus::Pending
        )
        .as_deref(),
        Some("Running a command")
    );
    // Tools it doesn't know, and other agents' titles, are left as they are.
    assert_eq!(say("Running some_tool", json!({}), done), None);
    assert_eq!(say("Read README.md", json!({}), done), None);
    assert_eq!(say("Run tests", json!({}), done), None);
}

#[test]
fn antigravitys_reads_take_their_path_from_locations_until_the_input_comes() {
    let call = ToolCall {
        locations: vec![PathBuf::from("/project/README.md")],
        ..tool_call("Running view_file", None, None)
    };
    let label = plain_label(&call, Some(Path::new("/project")));
    assert_eq!(
        label,
        Some(ActionLabel {
            parts: vec![
                LabelPart::Words("Read".to_string()),
                LabelPart::Code("README.md".to_string()),
            ],
            detail: None,
            outcome: None,
        })
    );
}

fn sentence_text(sentence: &Sentence) -> String {
    let mut text = match &sentence.subject {
        Some(subject) => format!("{} {}", sentence.verb, subject.text),
        None => sentence.verb.clone(),
    };
    if let Some((joint, object)) = &sentence.object {
        text.push_str(&format!(" {joint} {}", object.text));
    }
    text
}

#[test]
fn agentzs_tools_say_what_they_did() {
    let titles = |thread_id: ThreadId| match thread_id.0 {
        12 => Some("Research: UI for child tasks".to_string()),
        20 => Some("npm run dev".to_string()),
        _ => None,
    };
    let say = |tool: OwnTool, arguments: Value, output: Option<Value>, state| {
        tool.sentence(&arguments, output.as_ref(), state, &titles, &|_| None)
    };
    let started = say(
        OwnTool::DelegateTask,
        json!({"task": "Find how child tasks should look", "title": "Research"}),
        Some(json!({"threadId": 12, "childThreadId": 12, "title": "Research"})),
        CallState::Done,
    );
    assert_eq!(
        sentence_text(&started),
        "Started a subthread: Research: UI for child tasks"
    );
    assert_eq!(started.opens, Some(ThreadId(12)));
    // While it runs, there's nothing to open yet.
    let starting = say(
        OwnTool::DelegateTask,
        json!({"task": "Find how child tasks should look"}),
        None,
        CallState::Running,
    );
    assert_eq!(
        sentence_text(&starting),
        "Starting a subthread: Find how child tasks should look"
    );
    assert_eq!(starting.opens, None);
    assert_eq!(
        sentence_text(&say(
            OwnTool::DelegateTask,
            json!({}),
            None,
            CallState::Running
        )),
        "Starting a subthread…"
    );
    assert_eq!(
        sentence_text(&say(
            OwnTool::DelegateTask,
            json!({"task": "x", "title": "Research"}),
            None,
            CallState::Failed
        )),
        "Start a subthread: Research"
    );

    // Tasks the subthread limit had no room for weren't started, though the call was made.
    let refused = json!({"error": {"code": "subthread_limit_reached", "message": "Not started"}});
    let batch = |tasks: Value, results: Value| {
        sentence_text(&say(
            OwnTool::DelegateTasks,
            json!({"tasks": tasks}),
            Some(json!({"tasks": results})),
            CallState::Done,
        ))
    };
    assert_eq!(
        batch(
            json!([{"task": "x"}, {"task": "y"}]),
            json!([{"threadId": 12}, refused])
        ),
        "Started 1 of 2 subthreads"
    );
    assert_eq!(
        batch(
            json!([{"task": "x"}, {"task": "y"}]),
            json!([refused, refused])
        ),
        "Couldn't start 2 subthreads"
    );
    assert_eq!(
        batch(
            json!([{"task": "x", "title": "Research"}]),
            json!([refused])
        ),
        "Couldn't start a subthread: Research"
    );

    let terminal = say(
        OwnTool::TerminalStart,
        json!({"command": "npm run dev"}),
        Some(json!({"threadId": 20, "kind": "terminal_thread"})),
        CallState::Done,
    );
    assert_eq!(sentence_text(&terminal), "Started a terminal: npm run dev");
    assert_eq!(
        terminal.subject.map(|subject| subject.style),
        Some(SubjectStyle::Code)
    );
    assert_eq!(terminal.opens, Some(ThreadId(20)));
    assert_eq!(
        sentence_text(&say(
            OwnTool::TerminalStart,
            json!({}),
            None,
            CallState::Done
        )),
        "Started a terminal"
    );

    let cases = [
        (OwnTool::Capabilities, json!({}), "Listed agents and models"),
        (
            OwnTool::ThreadWait,
            json!({"threadId": "12"}),
            "Waited for Research: UI for child tasks",
        ),
        (
            OwnTool::ThreadWait,
            json!({"threadId": 99}),
            "Waited for a thread",
        ),
        (
            OwnTool::ThreadUpdate,
            json!({"title": "Checkout"}),
            "Renamed this thread to Checkout",
        ),
        (
            OwnTool::ThreadOrganize,
            json!({"action": "archive"}),
            "Archived this thread",
        ),
        (
            OwnTool::TaskStatus,
            json!({"threadId": 12}),
            "Checked on Research: UI for child tasks",
        ),
        (
            OwnTool::TerminalSend,
            json!({"text": "npm test", "submit": true}),
            "Typed npm test ⏎ into this thread's terminal",
        ),
        (
            OwnTool::TerminalSend,
            json!({"keys": ["ctrl-c"], "threadId": 20}),
            "Typed ctrl-c into npm run dev",
        ),
        (
            OwnTool::TerminalSend,
            json!({}),
            "Typed into this thread's terminal",
        ),
        (
            OwnTool::TerminalRead,
            json!({"paneId": 3, "machine": "devbox"}),
            "Read a terminal",
        ),
        (
            OwnTool::TerminalStart,
            json!({"folder": "~/src", "machine": "devbox"}),
            "Started a terminal: ~/src",
        ),
        (
            OwnTool::ProjectAdd,
            json!({"path": "~/src/agentZ", "machine": "devbox"}),
            "Added a project: ~/src/agentZ",
        ),
        (
            OwnTool::CommandRun,
            json!({"command": "cargo test", "machine": "devbox"}),
            "Ran cargo test",
        ),
        (
            OwnTool::WorkspaceHandoff,
            json!({"type": "pasture", "branch": "agentz/fix"}),
            "Handed off to a new pasture: agentz/fix",
        ),
        (
            OwnTool::CreateThreads,
            json!({"threads": [{"prompt": "a"}, {"prompt": "b"}, {"prompt": "c"}]}),
            "Started 3 threads",
        ),
        // Another machine's thread ids aren't this one's.
        (
            OwnTool::ThreadRead,
            json!({"threadId": 12, "machine": "devbox"}),
            "Read a thread",
        ),
    ];
    for (tool, arguments, expected) in cases {
        assert_eq!(
            sentence_text(&say(tool, arguments, None, CallState::Done)),
            expected
        );
    }

    assert_eq!(OwnTool::DelegateTask.fold_label(3), "Started 3 subthreads");
    assert_eq!(OwnTool::TerminalStart.fold_label(1), "Started a terminal");
    assert_eq!(OwnTool::CreateThreads.fold_group(), OwnTool::ThreadLaunch);
}

#[test]
fn agentzs_tools_say_what_came_of_them() {
    let words = |text: &str| Some(OwnResult::Words(text.to_string()));
    let result = |tool: OwnTool, arguments: Value, output: Value| {
        tool.result(&arguments, &output, Some("2m 14s"))
    };
    let cases = [
        (
            OwnTool::ThreadList,
            json!({}),
            json!({"threads": [{"threadId": 1}], "total": 8}),
            words("8 threads"),
        ),
        (
            OwnTool::Capabilities,
            json!({}),
            json!({"agents": [{"name": "Claude Agent"}]}),
            words("1 agent"),
        ),
        (
            OwnTool::ThreadRead,
            json!({"threadId": 4}),
            json!({"thread": {}, "items": [{}, {}, {}]}),
            words("3 messages"),
        ),
        (
            OwnTool::CreateThreads,
            json!({}),
            json!({"threads": [{"title": "Fix flaky login test"},
                               {"title": "Checkout flow review"}, {"title": "Docs"}]}),
            words("Fix flaky login test, Checkout flow review, 1 more"),
        ),
        (
            OwnTool::ThreadWait,
            json!({}),
            json!({"status": "idle", "timedOut": false}),
            words("Completed in 2m 14s"),
        ),
        (
            OwnTool::ThreadWait,
            json!({}),
            json!({"status": "running", "timedOut": true}),
            words("Still working"),
        ),
        (
            OwnTool::ThreadWait,
            json!({}),
            json!({"status": "waiting_for_approval", "timedOut": false}),
            words("Pending approval"),
        ),
        (
            OwnTool::ThreadDiff,
            json!({}),
            json!({"files": [{"additions": 10, "deletions": 1},
                             {"additions": 2, "deletions": 2}]}),
            Some(OwnResult::Changes {
                added: 12,
                removed: 3,
            }),
        ),
        (
            OwnTool::TaskStatus,
            json!({}),
            json!({"status": "running", "workState": "working"}),
            words("Working"),
        ),
        (
            OwnTool::TaskStatus,
            json!({}),
            json!({"status": "completed", "workState": "result_available"}),
            words("Completed"),
        ),
        // A task only says that it waits, and Waiting is a thread that goes on by itself.
        (
            OwnTool::TaskStatus,
            json!({}),
            json!({"status": "waiting", "workState": "working",
                   "threadStatus": "waiting_for_input"}),
            words("Awaiting input"),
        ),
        (
            OwnTool::WorkspaceStatus,
            json!({}),
            json!({"kind": "pasture", "branch": "agentz/brave-otter"}),
            words("Pasture on agentz/brave-otter"),
        ),
        (
            OwnTool::WorkspaceList,
            json!({}),
            json!({"isRepository": true, "branches": [{}, {}, {}, {}, {}, {}],
                   "workspaces": [{}, {}]}),
            words("6 branches, 2 workspaces"),
        ),
        (
            OwnTool::WorkspaceSync,
            json!({}),
            json!({"message": "Rebased the pasture onto the project's `main`."}),
            words("Rebased"),
        ),
        (
            OwnTool::TerminalList,
            json!({}),
            json!({"terminals": [{}, {}, {}]}),
            words("3 terminals"),
        ),
        (
            OwnTool::TerminalRead,
            json!({}),
            json!({"text": "one\ntwo\n\n"}),
            words("2 lines"),
        ),
        // A preview's text is cut short; the server's count isn't.
        (
            OwnTool::TerminalRead,
            json!({}),
            json!({"lines": 100, "text": "one\ntwo…"}),
            words("100 lines"),
        ),
        (
            OwnTool::TerminalWait,
            json!({}),
            json!({"status": "exited", "exitCode": 0, "matched": false, "timedOut": false}),
            words("Exit 0"),
        ),
        (
            OwnTool::CommandRun,
            json!({}),
            json!({"exitCode": 0, "timedOut": false, "output": ""}),
            words("Exit 0 · 2m 14s"),
        ),
        (
            OwnTool::ProjectAdd,
            json!({}),
            json!({"name": "storefront", "path": "/src/storefront"}),
            words("storefront"),
        ),
        (
            OwnTool::ProjectList,
            json!({}),
            json!({"projects": [{"name": "storefront"}, {"name": "agentZ"}]}),
            words("2 projects"),
        ),
        (
            OwnTool::ArtifactList,
            json!({}),
            json!({"artifacts": [{}, {}]}),
            words("2 artifacts"),
        ),
        (
            OwnTool::ArtifactRead,
            json!({"artifactId": "a1"}),
            json!({"artifactId": "a1", "version": 3, "text": "# Plan"}),
            words("v3"),
        ),
        // A publish shows as the artifact's card.
        (
            OwnTool::DocumentPublish,
            json!({}),
            json!({"artifactId": "a1", "version": 2}),
            None,
        ),
        (
            OwnTool::DesignPublish,
            json!({}),
            json!({"artifactId": "a2", "version": 1}),
            None,
        ),
        // Tools that made something open it instead, and others only did something.
        (
            OwnTool::ThreadLaunch,
            json!({}),
            json!({"threadId": 4, "title": "Fix"}),
            None,
        ),
        (
            OwnTool::ThreadSend,
            json!({}),
            json!({"delivery": "queued"}),
            None,
        ),
    ];
    for (tool, arguments, output, expected) in cases {
        assert_eq!(result(tool, arguments, output), expected, "{tool:?}");
    }
}

#[test]
fn a_running_tool_says_what_its_doing() {
    let sentence = |tool: OwnTool, output: Option<&Value>, state| {
        let sentence = tool.sentence(&json!({}), output, state, &|_| None, &|_| None);
        let subject = sentence.subject.map(|subject| subject.text);
        (sentence.verb, subject)
    };
    for tool in OwnTool::ALL {
        let (verb, _) = sentence(tool, None, CallState::Running);
        assert!(!verb.contains("……"), "{tool:?}: {verb}");
    }
    assert_eq!(
        sentence(OwnTool::ArtifactRead, None, CallState::Running),
        ("Reading".into(), Some("an artifact".into()))
    );
    let read = json!({"artifactId": "a1", "title": "Plan", "version": 3});
    assert_eq!(
        sentence(OwnTool::ArtifactRead, Some(&read), CallState::Done),
        ("Read".into(), Some("Plan".into()))
    );
}

#[test]
fn a_finished_publish_names_its_artifact_and_version() {
    let published = tool_call(
        "mcp__agentz__agentz_design_publish",
        Some(json!({"title": "Checkout redesign"})),
        Some(r#"{"artifactId": "k3x9", "version": 2}"#),
    );
    assert_eq!(
        published_artifact(&published),
        Some((ArtifactId("k3x9".to_string()), 2))
    );
    let document = tool_call(
        "mcp__agentz__agentz_document_publish",
        Some(json!({"title": "Plan"})),
        Some(r#"{"artifactId": "p1", "version": 1}"#),
    );
    assert_eq!(
        published_artifact(&document),
        Some((ArtifactId("p1".to_string()), 1))
    );
    let failed = tool_call(
        "mcp__agentz__agentz_design_publish",
        Some(json!({"title": "Checkout redesign"})),
        Some("A design needs at least one topic."),
    );
    assert_eq!(published_artifact(&failed), None);
    let listed = tool_call(
        "mcp__agentz__agentz_artifact_list",
        None,
        Some(r#"{"artifactId": "k3x9", "version": 2}"#),
    );
    assert_eq!(published_artifact(&listed), None);
}

#[test]
fn agentzs_tools_open_to_what_came_back_in_words() {
    let listed = OwnTool::ThreadList.view(
        &json!({}),
        &json!({"threads": [
            {"threadId": 412, "title": "Fix flaky login test", "status": "running",
             "agentName": "Claude Agent", "model": "Opus 4.1",
             "lastActivityAt": "2025-10-09T18:02:11Z"},
            {"threadId": 398, "title": "Checkout flow review", "status": "idle",
             "agentName": "Codex", "model": null},
        ]}),
    );
    assert_eq!(
        listed,
        vec![
            OwnPart::Thread(ThreadLine {
                title: "Fix flaky login test".into(),
                details: vec!["Claude Agent".into(), "Opus 4.1".into(), "working".into()],
                status: Some(ThreadStatus::Working),
                at: Some("2025-10-09T18:02:11Z".into()),
            }),
            OwnPart::Thread(ThreadLine {
                title: "Checkout flow review".into(),
                details: vec!["Codex".into(), "idle".into()],
                status: None,
                at: None,
            }),
        ]
    );
    assert_eq!(
        OwnTool::CommandRun.view(
            &json!({"command": "cargo test"}),
            &json!({"exitCode": 0, "output": "running 2 tests\ntest result: ok\n"}),
        ),
        vec![OwnPart::Printed("running 2 tests\ntest result: ok".into())]
    );
    assert_eq!(
        OwnTool::WorkspaceStatus.view(
            &json!({}),
            &json!({"kind": "pasture", "branch": "agentz/brave-otter", "baseRef": "main",
                    "folder": "/data/pastures/storefront/brave-otter"}),
        ),
        vec![
            OwnPart::Line(vec![
                Span::plain("Pasture"),
                Span::plain("on"),
                Span::code("agentz/brave-otter"),
                Span::plain("from"),
                Span::code("main"),
            ]),
            OwnPart::Line(vec![Span::dim("/data/pastures/storefront/brave-otter")]),
        ]
    );
    assert_eq!(
        OwnTool::Capabilities.view(
            &json!({}),
            &json!({"agents": [{"name": "Claude Agent", "models": [
                {"id": "opus", "name": "Opus 4.1"}, {"id": "sonnet", "name": "Sonnet 4.5"}]}]}),
        ),
        vec![OwnPart::Line(vec![
            Span::bright("Claude Agent"),
            Span::plain("Opus 4.1, Sonnet 4.5"),
        ])]
    );
    assert_eq!(
        OwnTool::WorkspaceSync.view(
            &json!({}),
            &json!({"message": "Rebased the pasture onto the project's `main`."}),
        ),
        vec![OwnPart::Line(vec![
            Span::plain("Rebased the pasture onto the project's"),
            Span::code("main"),
        ])]
    );
    // An answer with nothing in it has nothing to open to, but one of another shape reads as
    // its fields.
    for (tool, output) in [
        (
            OwnTool::CommandRun,
            json!({"exitCode": 0, "timedOut": false, "output": "", "folder": "/work"}),
        ),
        (
            OwnTool::TerminalRead,
            json!({"text": "\n", "lines": 0, "status": "running"}),
        ),
        (OwnTool::ArtifactList, json!({"artifacts": []})),
        (
            OwnTool::ThreadWait,
            json!({"status": "idle", "timedOut": false}),
        ),
    ] {
        assert_eq!(tool.view(&json!({}), &output), []);
    }
    assert!(
        !OwnTool::CommandRun
            .view(&json!({}), &json!({"message": "It runs on in a terminal"}))
            .is_empty()
    );
    // Renaming says it all in its row: only its input is left.
    assert!(
        OwnTool::ThreadUpdate
            .view(
                &json!({"title": "x"}),
                &json!({"threadId": 1, "title": "x"})
            )
            .is_empty()
    );
}

#[test]
fn reads_and_edits_name_their_file() {
    let mut read = tool_call(
        "Read /tmp/az-linux-rel.png",
        Some(json!({"file_path": "/tmp/az-linux-rel.png"})),
        None,
    );
    read.kind = acp::ToolKind::Read;
    assert_eq!(
        file_path(&read),
        Some(PathBuf::from("/tmp/az-linux-rel.png"))
    );
    read.locations = vec![PathBuf::from("/tmp/other.rs")];
    assert_eq!(file_path(&read), Some(PathBuf::from("/tmp/other.rs")));
    let search = tool_call("Search", Some(json!({"path": "src"})), None);
    assert_eq!(file_path(&search), None);
}

#[test]
fn subagents_read_as_what_they_do() {
    let mut card = tool_call("Find where the login view is drawn", None, None);
    card.subthread = Some(ThreadId(7));
    let ToolCallKind::Subagent(subagent) = ToolCallKind::of(&card) else {
        panic!("a subagent");
    };
    assert_eq!(
        subagent,
        SubagentCall {
            description: "Find where the login view is drawn".into(),
            subthread: ThreadId(7),
        }
    );

    // Only ACP's subagent sessions make one: a call's input doesn't.
    let mut task = tool_call(
        "Task",
        Some(json!({"subagent_type": "worker", "description": "Build"})),
        None,
    );
    task.kind = acp::ToolKind::Think;
    assert!(matches!(ToolCallKind::of(&task), ToolCallKind::Plain));
}

#[test]
fn commands_say_where_they_ran() {
    let mut cwd = tool_call("ls", Some(json!({"command": "ls", "cwd": "/work"})), None);
    cwd.kind = acp::ToolKind::Execute;
    assert_eq!(command_folder(&cwd).as_deref(), Some("/work"));
}

#[test]
fn generic_acp_tool_calls_enrich_labels_from_locations_and_input() {
    let folder = Path::new("/work/repo");

    let mut read = tool_call(
        "Read file",
        Some(json!({
            "file_path": "/work/repo/crates/app/src/work_groups.rs",
            "offset": 540,
            "limit": 140
        })),
        Some("140 lines"),
    );
    read.kind = acp::ToolKind::Read;
    read.locations = vec![PathBuf::from("/work/repo/crates/app/src/work_groups.rs")];
    read.location_lines = vec![Some(540)];
    let read_label = plain_label(&read, Some(folder)).expect("enriched read label");
    assert_eq!(
        read_label.plain_text(),
        "Read crates/app/src/work_groups.rs lines 540–679"
    );

    // Claude Agent's title and Antigravity's input say the lines their own way.
    let path = PathBuf::from("/work/repo/src/cart.rs");
    let titled = |title: &str| {
        let mut read = tool_call(title, None, None);
        read.kind = acp::ToolKind::Read;
        read.locations = vec![path.clone()];
        plain_label(&read, Some(folder)).map(|label| label.plain_text())
    };
    for (title, words) in [
        (
            "Read src/cart.rs (540 - 679)",
            "Read src/cart.rs lines 540–679",
        ),
        (
            "Read src/cart.rs (from line 12)",
            "Read src/cart.rs from line 12",
        ),
        ("Read src/cart.rs", "Read src/cart.rs"),
    ] {
        assert_eq!(titled(title).as_deref(), Some(words));
    }
    assert_eq!(titled("Read the cart and its tests"), None);
    let mut antigravity = tool_call(
        "Running view_file",
        Some(json!({"AbsolutePath": path, "StartLine": 7, "EndLine": 43})),
        None,
    );
    antigravity.kind = acp::ToolKind::Read;
    assert_eq!(
        plain_label(&antigravity, Some(folder)).map(|label| label.plain_text()),
        Some("Read src/cart.rs lines 7–43".to_string())
    );

    let mut edit = tool_call(
        "Edit file",
        Some(json!({"file_path": "/work/repo/AGENTS.md"})),
        None,
    );
    edit.kind = acp::ToolKind::Edit;
    assert_eq!(
        plain_label(&edit, Some(folder))
            .expect("enriched edit label")
            .plain_text(),
        "Edited AGENTS.md"
    );

    let mut search = tool_call(
        "Search for 'thinking-row'",
        Some(json!({
            "query": "thinking-row",
            "path": "./crates/app/src/agent_view/tests"
        })),
        None,
    );
    search.kind = acp::ToolKind::Search;
    assert_eq!(
        plain_label(&search, Some(folder))
            .expect("enriched search label")
            .plain_text(),
        "Searched for thinking-row in crates/app/src/agent_view/tests"
    );
    assert_eq!(
        display_path("./crates/app/src/main.rs", Some(folder)),
        "crates/app/src/main.rs"
    );
}

/// A catalog tool called through `agentz_tool_call` says what it does in its own words, and
/// once it's done links to where its change shows in Settings.
#[test]
fn catalog_calls_say_what_they_changed() {
    let titles = |_: ThreadId| None;
    let names = |agent_id: &AgentId| (&*agent_id.0 == "codex-acp").then(|| "Codex".to_string());
    let install = json!({"name": "agentz_agent_install", "arguments": {"agentId": "codex-acp"}});
    let done = OwnTool::ToolCall.sentence(&install, None, CallState::Done, &titles, &names);
    assert_eq!(sentence_text(&done), "Installed Codex");
    assert_eq!(
        done.setting,
        Some(agentz_protocol::setup::SettingsPlace::Agent(AgentId::new(
            "codex-acp"
        )))
    );
    let running = OwnTool::ToolCall.sentence(&install, None, CallState::Running, &titles, &names);
    assert_eq!(sentence_text(&running), "Installing Codex");
    assert_eq!(running.setting, None, "nothing changed yet");

    // A read changes nothing, so it links nowhere.
    let list = json!({"name": "agentz_agent_list", "arguments": {}});
    let listed = OwnTool::ToolCall.sentence(&list, None, CallState::Done, &titles, &names);
    assert_eq!(sentence_text(&listed), "Listed agents");
    assert_eq!(listed.setting, None);

    // A call that names nothing leaves it to the verb, whose joint goes too.
    let say = |name: &str, arguments: Value| {
        let call = json!({"name": name, "arguments": arguments});
        sentence_text(&OwnTool::ToolCall.sentence(&call, None, CallState::Done, &titles, &names))
    };
    assert_eq!(
        say("agentz_artifact_delete", json!({"id": "a1"})),
        "Deleted the artifact"
    );
    assert_eq!(
        say("agentz_project_rename", json!({"name": null})),
        "Renamed the project"
    );
    assert_eq!(
        say("agentz_usage_model_price", json!({"model": "gpt-5"})),
        "Set the price of gpt-5"
    );
    assert_eq!(say("agentz_agent_install", json!({})), "Installed an agent");

    // A tool it doesn't know keeps the call's own words.
    let unknown = json!({"name": "agentz_nothing", "arguments": {}});
    assert_eq!(
        sentence_text(&OwnTool::ToolCall.sentence(
            &unknown,
            None,
            CallState::Done,
            &titles,
            &names
        )),
        "Called an agentZ tool: agentz_nothing"
    );
}

/// A catalog tool called by its own name, as a Claude caller is given them, reads as one
/// called through `agentz_tool_call`, and opens to its answer in words.
#[test]
fn catalog_tools_called_by_name_say_what_they_did() {
    let titles = |_: ThreadId| None;
    for title in [
        "agentz_workspace_remove",
        "mcp__agentz__agentz_workspace_remove",
        "agentz: agentz_workspace_remove",
    ] {
        let call = tool_call(
            title,
            Some(json!({"path": "/tmp/demo-agentz-1"})),
            Some(r#"{"removed": true, "path": "/tmp/demo-agentz-1"}"#),
        );
        let ToolCallKind::Own {
            tool,
            arguments,
            output,
        } = ToolCallKind::of(&call)
        else {
            panic!("{title} is agentZ's");
        };
        assert_eq!(tool, OwnTool::ToolCall, "{title}");
        assert_eq!(arguments["name"], "agentz_workspace_remove");
        assert_eq!(arguments["arguments"]["path"], "/tmp/demo-agentz-1");
        let done = tool.sentence(
            &arguments,
            output.as_ref(),
            CallState::Done,
            &titles,
            &|_| None,
        );
        assert!(
            !sentence_text(&done).starts_with("Called an agentZ tool"),
            "{title}: {}",
            sentence_text(&done)
        );
        let output = output.expect("its answer");
        assert!(!tool.view(&arguments, &output).is_empty());
    }
    // A tool of another server isn't agentZ's.
    let other = tool_call("github: create_issue", None, None);
    assert!(matches!(ToolCallKind::of(&other), ToolCallKind::Plain));
}

/// Antigravity titles a read and an edit alike: "File src/cart.rs".
#[test]
fn a_title_that_only_names_a_file_says_what_was_done_to_it() {
    let mut call = tool_call(
        "File src/cart.rs",
        Some(json!({"Path": "/tmp/demo/src/cart.rs"})),
        None,
    );
    let words = |call: &ToolCall| {
        plain_label(call, Some(Path::new("/tmp/demo"))).map(|label| label.plain_text())
    };
    call.kind = acp::ToolKind::Read;
    assert_eq!(words(&call).as_deref(), Some("Read src/cart.rs"));
    call.kind = acp::ToolKind::Edit;
    call.status = acp::ToolCallStatus::Failed;
    assert_eq!(words(&call).as_deref(), Some("Edit src/cart.rs"));
}

/// Codex and Antigravity report an MCP server's tool as a command.
#[test]
fn an_mcp_call_reported_as_a_command_is_no_command() {
    let mut call = tool_call(
        "postgres: run_query",
        Some(json!({
            "server": "postgres",
            "tool": "run_query",
            "arguments": {"sql": "select 1 from carts"},
        })),
        Some(r#"{"rows": [{"id": 1}]}"#),
    );
    call.kind = acp::ToolKind::Execute;
    assert!(is_mcp_command(&call));
    assert_eq!(commands::command(&call, None), None);
    let described = describe(&call, &Referred::default()).expect("an MCP call");
    assert!(
        described
            .label
            .plain_text()
            .starts_with("Ran query select 1 from carts postgres"),
        "{}",
        described.label.plain_text()
    );
    // One of agentZ's own, reached the same way, is agentZ's.
    let mut own = tool_call(
        "agentz: agentz_thread_list",
        Some(json!({"server": "agentz", "tool": "agentz_thread_list", "arguments": {}})),
        None,
    );
    own.kind = acp::ToolKind::Execute;
    assert!(matches!(ToolCallKind::of(&own), ToolCallKind::Own { .. }));
}
