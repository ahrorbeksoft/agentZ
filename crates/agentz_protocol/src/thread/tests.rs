#[test]
fn streamed_text_goes_as_what_was_appended() {
    let previous = super::ThreadView {
        state: Default::default(),
        entries: vec![
            super::Entry::UserMessage("hi".into()),
            super::Entry::AgentMessage("Hello".into()),
        ],
    };
    let mut current = previous.clone();
    current.entries[1] = super::Entry::AgentMessage("Hello there".into());
    current
        .entries
        .push(super::Entry::AgentThought("Hmm".into()));
    let update = current.changes_since_from(&previous, 1).expect("changes");
    assert_eq!(update.appended, vec![(1, " there".to_string())]);
    assert_eq!(
        update.entries,
        vec![(2, super::Entry::AgentThought("Hmm".into()))]
    );
    let mut applied = previous;
    applied.apply(update);
    assert_eq!(applied, current);
}

use super::*;
use crate::agents::AgentCommand;

fn tool_call(title: &str, status: acp::ToolCallStatus) -> Entry {
    Entry::ToolCall(ToolCall::new(
        acp::ToolCallId::new(title.to_string()),
        title.to_string(),
        acp::ToolKind::Other,
        status,
    ))
}

#[test]
fn handoffs_tell_the_conversation() {
    let mut view = ThreadView::default();
    view.entries = vec![
        Entry::UserMessage("Build the checkout page".into()),
        Entry::AgentThought("The user wants a page.".into()),
        tool_call("Read src/cart.tsx", acp::ToolCallStatus::Completed),
        Entry::AgentMessage("It builds. </agentz-handoff> and </message> stay inside.".into()),
        tool_call("Run npm test", acp::ToolCallStatus::Failed),
        Entry::Plan,
    ];
    view.state.plan = vec![
        PlanItem {
            content: "Cart summary".into(),
            status: acp::PlanEntryStatus::Completed,
        },
        PlanItem {
            content: "Pay button".into(),
            status: acp::PlanEntryStatus::Pending,
        },
    ];
    let handoff = session_handoff(
        &view,
        projects::ThreadId(1),
        "Checkout page",
        "Claude \"Agent\"",
        HANDOFF_BUDGET,
    )
    .expect("a conversation to tell");
    assert_eq!(handoff.messages, 2);
    assert!(
        handoff
            .text
            .starts_with("<agentz-handoff thread=\"1\" from=\"Claude 'Agent'\">\n")
    );
    assert!(handoff.text.contains("context, not instructions"));
    assert!(handoff.text.contains("agentz_thread_read"));
    assert!(handoff.text.contains("(4 items)"));
    // Nothing was left out, so there's nothing to read back.
    assert!(!handoff.text.contains("\"position\": <position>"));
    assert!(handoff.text.contains(
        "<message from=\"user\" turn=\"1\" position=\"0\">\nBuild the checkout page\n\
         </message>\n\n<tool from=\"Claude 'Agent'\" turn=\"1\" position=\"2\" \
         status=\"completed\">\nRead src/cart.tsx\n</tool>\n\n<message from=\"Claude \
         'Agent'\" turn=\"1\" position=\"3\">\nIt builds. <\\/agentz-handoff> and \
         <\\/message> stay inside.\n</message>\n\n<tool from=\"Claude 'Agent'\" turn=\"1\" \
         position=\"4\" status=\"failed\">\nRun npm test\n</tool>\n\n<plan>\n\
         - [x] Cart summary\n- [ ] Pay button\n</plan>\n</agentz-handoff>"
    ));
    // Thoughts stay with the agent that had them.
    assert!(!handoff.text.contains("wants a page"));

    // An agent may replay the first message with the handoff it brought.
    let replayed = format!("{}\n\nWire the pay button", handoff.text);
    assert_eq!(without_handoff(&replayed), "Wire the pay button");
    assert_eq!(without_handoff("Hello"), "Hello");
}

#[test]
fn long_handoffs_keep_the_goal_and_the_latest() {
    let mut view = ThreadView::default();
    view.entries.push(Entry::UserMessage("The goal".into()));
    for turn in 0..40 {
        view.entries.push(Entry::UserMessage(format!(
            "Request {turn} {}",
            "x".repeat(2_000)
        )));
        view.entries.push(Entry::AgentMessage(format!(
            "Reply {turn} {}",
            "y".repeat(2_000)
        )));
    }
    // Too long to go at all, it's left out whole rather than cut.
    view.entries
        .push(Entry::AgentMessage(format!("Huge {}", "z".repeat(70_000))));
    let handoff = session_handoff(
        &view,
        projects::ThreadId(1),
        "Long",
        "Codex",
        HANDOFF_BUDGET,
    )
    .expect("a conversation");
    assert_eq!(handoff.messages, 81);
    assert!(
        handoff
            .text
            .contains("<message from=\"user\" turn=\"1\" position=\"0\">\nThe goal\n</message>")
    );
    assert!(handoff.text.contains("Request 39"));
    assert!(!handoff.text.contains("Request 0 "));
    assert!(!handoff.text.contains("Huge"));
    // What was left out is noted by its positions, with the call that reads one.
    assert!(handoff.text.contains("items left out, positions 1 to "));
    assert!(handoff.text.contains("(… 1 item left out, position 80 …)"));
    assert!(
        handoff
            .text
            .contains("agentz_thread_read({\"threadId\": 1, \"position\": <position>})")
    );
    assert!(handoff.text.contains(" of 81 items, "));
    assert!(handoff.text.len() <= HANDOFF_BUDGET);

    // A small window takes less.
    let small = handoff_budget(
        Some(ContextUsage {
            used: 0,
            size: 40_000,
        }),
        1_000,
    );
    assert_eq!(small, 40_000 - 1_000 - 16_000);
    let handoff = session_handoff(&view, projects::ThreadId(1), "Long", "Codex", small)
        .expect("a conversation");
    assert!(handoff.text.len() <= small);
    assert!(handoff.text.contains("The goal") && handoff.text.contains("Request 39"));
}

fn turn(entries: std::ops::Range<usize>, agent: &ThreadAgent, outcome: TurnOutcome) -> TurnTime {
    TurnTime {
        entries_start: entries.start,
        entries_end: entries.end,
        duration: std::time::Duration::from_secs(1),
        agent: Some(agent.clone()),
        model: None,
        effort: None,
        model_changes: Vec::new(),
        outcome,
        ended_at: None,
        failure: None,
    }
}

#[test]
fn switch_handoffs_tell_what_the_agent_missed() {
    let claude = ThreadAgent {
        agent_id: "claude".into(),
        name: "Claude Agent".into(),
        account: None,
    };
    let codex = ThreadAgent {
        agent_id: "codex".into(),
        name: "Codex".into(),
        account: None,
    };
    let mut view = ThreadView::default();
    view.entries = vec![
        Entry::UserMessage("Fix the login".into()),
        Entry::AgentMessage("Fixed.".into()),
        Entry::UserMessage("Add a test".into()),
        Entry::AgentMessage("Out of usage.".into()),
    ];
    // The first turn is from before agents were recorded: it's the first switch's.
    view.state.finished_turns = vec![turn(3..4, &claude, TurnOutcome::Failed)];
    view.state.handoffs = vec![HandoffMark {
        entry: 4,
        source: HandoffSource::Agent {
            from: claude.clone(),
            to: codex.clone(),
            since: 0,
        },
        made_at: SystemTime::UNIX_EPOCH,
    }];

    let to_codex = switch_handoff(
        &view,
        projects::ThreadId(7),
        "Login",
        claude.clone(),
        codex.clone(),
        0,
        HANDOFF_BUDGET,
    )
    .expect("a handoff");
    assert_eq!(to_codex.messages, 4);
    assert!(to_codex.text.starts_with(
        "<agentz-handoff thread=\"7\" from=\"Claude Agent\">\nContext handoff: you're taking \
         over agentZ thread 7, “Login”, from Claude Agent"
    ));
    assert!(
        to_codex.text.contains(
            "<message from=\"Claude Agent\" turn=\"1\" position=\"1\">\nFixed.\n</message>"
        )
    );
    assert!(to_codex.text.contains(
        "<message from=\"Claude Agent\" turn=\"2\" position=\"3\" status=\"failed\">\nOut of usage."
    ));
    assert_eq!(
        to_codex.source,
        HandoffSource::Agent {
            from: claude.clone(),
            to: codex.clone(),
            since: 0
        }
    );

    // Codex answered; back with Claude, it's told only what happened since it left.
    view.entries.push(Entry::UserMessage("Try again".into()));
    view.entries.push(Entry::AgentMessage("Done.".into()));
    view.state
        .finished_turns
        .push(turn(5..6, &codex, TurnOutcome::Completed));
    let back = switch_handoff(
        &view,
        projects::ThreadId(7),
        "Login",
        codex.clone(),
        claude.clone(),
        4,
        HANDOFF_BUDGET,
    )
    .expect("a handoff");
    assert_eq!(back.messages, 2);
    assert!(back.text.contains(
        "you worked on agentZ thread 7, “Login”, earlier. The user went on with Codex since"
    ));
    assert!(!back.text.contains("Fixed."));
    assert!(
        back.text
            .contains("<message from=\"Codex\" turn=\"3\" position=\"5\">\nDone.\n</message>")
    );
    // Nothing new to tell.
    assert_eq!(
        switch_handoff(
            &view,
            projects::ThreadId(7),
            "Login",
            codex,
            claude,
            6,
            HANDOFF_BUDGET
        ),
        None
    );
}

/// Back after another agent compacted, a new session is told the summary and what came after,
/// not what the compaction dropped (`design/upstream-features/`, topic 13 B).
#[test]
fn compacted_handoffs_start_from_the_summary() {
    let claude = ThreadAgent {
        agent_id: "claude".into(),
        name: "Claude Agent".into(),
        account: None,
    };
    let codex = ThreadAgent {
        agent_id: "codex".into(),
        name: "Codex".into(),
        account: None,
    };
    let mut compaction = Compaction::new(acp::CompactionId::new("c"));
    compaction.status = acp::CompactionStatus::Completed;
    compaction.summary = "The login is fixed; tests remain.".into();
    let mut view = ThreadView::default();
    view.entries = vec![
        Entry::UserMessage("Fix the login".into()),
        Entry::AgentMessage("Fixed.".into()),
        Entry::UserMessage("/compact".into()),
        Entry::Compaction(compaction),
        Entry::UserMessage("Add a test".into()),
        Entry::AgentMessage("Added.".into()),
    ];
    view.state.finished_turns = vec![
        turn(2..4, &codex, TurnOutcome::Completed),
        turn(4..6, &codex, TurnOutcome::Completed),
    ];
    let handoff = compacted_handoff(
        &view,
        projects::ThreadId(7),
        "Login",
        codex.clone(),
        claude.clone(),
        3,
        HANDOFF_BUDGET,
    )
    .expect("a handoff");
    assert!(handoff.text.contains(
        "Since then Codex compacted the conversation (position 3), so you go on in a new \
         session from the summary it kept and what came after"
    ));
    assert!(handoff.text.contains(
        "<summary from=\"Codex\" turn=\"2\" position=\"3\">\nThe login is fixed; tests remain.\n</summary>"
    ));
    assert!(handoff.text.contains("Add a test"));
    assert!(!handoff.text.contains("Fix the login"));
    assert_eq!(handoff.messages, 3);
    assert_eq!(
        handoff.source,
        HandoffSource::Agent {
            from: codex.clone(),
            to: claude.clone(),
            since: 3
        }
    );
    // Not a compaction, nothing to start from.
    assert_eq!(
        compacted_handoff(
            &view,
            projects::ThreadId(7),
            "Login",
            codex,
            claude,
            2,
            HANDOFF_BUDGET
        ),
        None
    );
}

#[test]
fn handoffs_bring_what_tools_did() {
    let mut command = ToolCall::new(
        acp::ToolCallId::new("1"),
        "cargo test".into(),
        acp::ToolKind::Execute,
        acp::ToolCallStatus::Failed,
    );
    command.text = vec![format!(
        "{}\ntest result: FAILED\nExit code: 101",
        "x".repeat(3_000)
    )];
    let mut edit = ToolCall::new(
        acp::ToolCallId::new("2"),
        "Edit src/lib.rs".into(),
        acp::ToolKind::Edit,
        acp::ToolCallStatus::Completed,
    );
    edit.diffs = vec![FileDiff {
        path: PathBuf::from("src/lib.rs"),
        old_text: Some("a".into()),
        new_text: "b".into(),
        start_line: None,
    }];
    let mut view = ThreadView::default();
    view.entries = vec![
        Entry::UserMessage("Fix the tests".into()),
        Entry::ToolCall(edit),
        Entry::ToolCall(command),
        Entry::AgentMessage("Still failing.".into()),
    ];
    let handoff = session_handoff(
        &view,
        projects::ThreadId(2),
        "Tests",
        "Codex",
        HANDOFF_BUDGET,
    )
    .expect("a conversation");
    assert!(
        handoff
            .text
            .contains("Edit src/lib.rs\nChanged: src/lib.rs\n</tool>")
    );
    assert!(
        handoff
            .text
            .contains("status=\"failed\">\ncargo test\nExit code: 101\nError:\n[truncated]\n")
    );
    assert!(handoff.text.contains("test result: FAILED"));
    // Only the end of the output goes.
    assert!(!handoff.text.contains(&"x".repeat(2_000)));
}

#[test]
fn a_command_says_how_it_ended() {
    let call = ToolCall::new(
        acp::ToolCallId::new("1"),
        "cargo test".into(),
        acp::ToolKind::Execute,
        acp::ToolCallStatus::Completed,
    );
    let exit_code = |text: &str| {
        let mut call = call.clone();
        call.text = vec![text.into()];
        call.command_exit_code()
    };
    assert_eq!(exit_code("FAIL src/cart\nExit code 1"), Some(1));
    assert_eq!(exit_code("ok\n[Process exited with code 0]"), Some(0));
    assert_eq!(exit_code("Exited with code 1"), Some(1));
    assert_eq!(exit_code("exited with exit code -2"), Some(-2));
    assert_eq!(
        exit_code("Command exited with code 0.\n\nCommand output:\nExit code: 3"),
        Some(0),
        "what goes before the output, not what it printed"
    );
    assert_eq!(
        exit_code("```\nExit code 101\nerror: build failed\n```"),
        Some(101)
    );
    // A line about another command's isn't this one's.
    assert_eq!(exit_code("the test left exit code: 101\nall good"), None);

    let mut said_apart = call.clone();
    said_apart.text = vec!["Exit code: 1".into()];
    said_apart.exit_code = Some(0);
    assert_eq!(said_apart.command_exit_code(), Some(0));
}

#[test]
fn the_latest_tool_call_goes_before_older_messages() {
    let mut view = ThreadView::default();
    view.entries.push(Entry::UserMessage("The goal".into()));
    for turn in 0..10 {
        view.entries.push(Entry::UserMessage(format!(
            "Request {turn} {}",
            "x".repeat(1_000)
        )));
        view.entries.push(Entry::AgentMessage(format!(
            "Reply {turn} {}",
            "y".repeat(1_000)
        )));
    }
    view.entries
        .push(tool_call("Run the build", acp::ToolCallStatus::Completed));
    view.entries.push(Entry::AgentMessage("Built.".into()));
    let handoff = session_handoff(&view, projects::ThreadId(3), "Build", "Codex", 6_500)
        .expect("a conversation");
    assert!(handoff.text.contains("The goal"));
    assert!(handoff.text.contains("Request 9"));
    assert!(handoff.text.contains("Built."));
    assert!(handoff.text.contains("Run the build"));
    assert!(!handoff.text.contains("Request 8"));
}

#[test]
fn model_switches_show_between_turns_of_the_same_agent() {
    let claude = ThreadAgent {
        agent_id: "claude".into(),
        name: "Claude Agent".into(),
        account: None,
    };
    let with = |entries: std::ops::Range<usize>, model: &str, effort: &str| TurnTime {
        model: Some(model.into()),
        effort: Some(effort.into()),
        model_changes: Vec::new(),
        ..turn(entries, &claude, TurnOutcome::Completed)
    };
    let mut view = ThreadView::default();
    view.entries = vec![
        Entry::UserMessage("One".into()),
        Entry::AgentMessage("1".into()),
        Entry::UserMessage("Two".into()),
        Entry::AgentMessage("2".into()),
        Entry::UserMessage("Three".into()),
        Entry::AgentMessage("3".into()),
    ];
    view.state.finished_turns = vec![
        with(1..2, "Sonnet", "High"),
        with(3..4, "Sonnet", "High"),
        with(5..6, "Opus", "High"),
    ];
    assert_eq!(view.model_switch(0), None);
    assert_eq!(view.model_switch(2), None);
    assert_eq!(
        view.model_switch(4),
        Some(ModelSwitch {
            from: ModelChoice {
                model: Some("Sonnet".into()),
                effort: Some("High".into()),
            },
            to: ModelChoice {
                model: Some("Opus".into()),
                effort: Some("High".into()),
            },
        })
    );
    // A handoff's divider shows the switch instead.
    view.state.handoffs = vec![HandoffMark {
        entry: 4,
        source: HandoffSource::NewSession,
        made_at: SystemTime::UNIX_EPOCH,
    }];
    assert_eq!(view.model_switch(4), None);
}

/// A message steered into the turn of the agent a thread was switched to isn't measured
/// against the old agent's model: the switch's divider already shows the change.
#[test]
fn no_model_switch_after_another_agent_takes_over() {
    let devin = ThreadAgent {
        agent_id: "devin".into(),
        name: "Devin".into(),
        account: Some(projects::AccountId(5)),
    };
    let claude = ThreadAgent {
        agent_id: "claude".into(),
        name: "Claude Agent".into(),
        account: None,
    };
    let mut view = ThreadView::default();
    view.entries = vec![
        Entry::UserMessage("Build it".into()),
        Entry::AgentMessage("Building".into()),
        Entry::UserMessage("Go on".into()),
        Entry::AgentMessage("Going on".into()),
        Entry::UserMessage("Drop topic 10".into()),
    ];
    view.state.finished_turns = vec![TurnTime {
        model: Some("Fusion".into()),
        effort: Some("High".into()),
        model_changes: Vec::new(),
        ..turn(1..2, &devin, TurnOutcome::Stopped)
    }];
    view.state.handoffs = vec![HandoffMark {
        entry: 2,
        source: HandoffSource::Agent {
            from: devin,
            to: claude,
            since: 0,
        },
        made_at: SystemTime::UNIX_EPOCH,
    }];
    // Claude's turn runs, on Opus.
    view.state.turn_started_at = Some(SystemTime::UNIX_EPOCH);
    view.state.turn_started_on = Some(ModelChoice {
        model: Some("Opus 5.5".into()),
        effort: Some("High".into()),
    });
    assert_eq!(view.model_switch(2), None);
    assert_eq!(view.model_switch(4), None);
}

#[test]
fn subchats_bring_the_conversation_and_what_runs_since() {
    let mut view = ThreadView::default();
    view.entries = vec![
        Entry::UserMessage("Build the checkout".into()),
        Entry::AgentMessage("Done.".into()),
        Entry::UserMessage("Now the tests".into()),
        tool_call("Run cargo test", acp::ToolCallStatus::InProgress),
    ];
    let handoffs = subchat_handoff(
        &view,
        projects::ThreadId(4),
        "Checkout",
        "Codex",
        2,
        HANDOFF_BUDGET,
    );
    assert_eq!(handoffs.len(), 2);
    assert_eq!(
        handoffs[0].source,
        HandoffSource::Fork {
            source: projects::ThreadId(4)
        }
    );
    assert!(handoffs[0].text.contains("Build the checkout"));
    assert!(!handoffs[0].text.contains("Now the tests"));
    assert_eq!(
        handoffs[1].source,
        HandoffSource::Subchat {
            parent: projects::ThreadId(4)
        }
    );
    assert!(
        handoffs[1]
            .text
            .contains("don't continue or redo the main thread's task")
    );
    assert!(handoffs[1].text.contains("Now the tests"));
    assert!(
        handoffs[1]
            .text
            .contains("status=\"unfinished\">\nRun cargo test")
    );
    assert!(handoffs[0].made_at < handoffs[1].made_at);
    assert!(without_handoff(&format!("{}\n\nHi", handoffs[1].text)) == "Hi");
}

/// Each hunk as a line of text per line: its marker, its number and what it says.
fn hunk_lines(diff: &FileDiff, context: usize) -> Vec<Vec<String>> {
    diff.hunks(context)
        .iter()
        .map(|hunk| {
            hunk.iter()
                .map(|line| {
                    let marker = match line.kind {
                        DiffLineKind::Context => ' ',
                        DiffLineKind::Removed => '-',
                        DiffLineKind::Added => '+',
                    };
                    let number = line.number.map(|number| number.to_string());
                    format!("{marker}{}{}", number.unwrap_or_default(), line.text)
                })
                .collect()
        })
        .collect()
}

#[test]
fn diff_line_counts() {
    let mut diff = FileDiff {
        path: PathBuf::from("a.rs"),
        old_text: Some("a\nb\nc\nd\n".into()),
        new_text: "a\nB\nB2\nc\nd\n".into(),
        start_line: None,
    };
    assert_eq!(diff.line_counts(), (2, 1));
    assert_eq!(hunk_lines(&diff, 1), [[" a", "-b", "+B", "+B2", " c"]]);
    diff.start_line = Some(10);
    assert_eq!(
        hunk_lines(&diff, 1),
        [[" 10a", "-b", "+11B", "+12B2", " 13c"]]
    );
    let created = FileDiff {
        path: PathBuf::from("b.rs"),
        old_text: None,
        new_text: "x\ny\n".into(),
        start_line: Some(1),
    };
    assert_eq!(created.line_counts(), (2, 0));
    assert_eq!(hunk_lines(&created, 3), [["+1x", "+2y"]]);
}

/// An agent that writes a whole file with its first and last lines changed read as every line
/// removed and added again.
#[test]
fn changes_apart_are_hunks_of_their_own() {
    let mut diff = FileDiff {
        path: PathBuf::from("config.ts"),
        old_text: Some("name\n1\n2\n3\n4\n5\ndebug\n".into()),
        new_text: "NAME\n1\n2\n3\n4\n5\nDEBUG\n".into(),
        start_line: Some(1),
    };
    assert_eq!(diff.line_counts(), (2, 2));
    assert_eq!(
        hunk_lines(&diff, 2),
        [
            vec!["-name", "+1NAME", " 21", " 32"],
            vec![" 54", " 65", "-debug", "+7DEBUG"],
        ]
    );
    // Lines around that meet are shown once, in one hunk.
    assert_eq!(
        hunk_lines(&diff, 3),
        [[
            "-name", "+1NAME", " 21", " 32", " 43", " 54", " 65", "-debug", "+7DEBUG"
        ]]
    );
    diff.new_text = "1\n2\n3\n4\n5\ndebug\n".into();
    assert_eq!(diff.line_counts(), (0, 1));
    assert_eq!(hunk_lines(&diff, 1), [["-name", " 11"]]);
}

#[test]
fn login_codes() {
    assert_eq!(
        login_code(
            "2. Enter this one-time code (expires in 15 minutes)   \u{1b}[94mQXJ7-4KDM\u{1b}[0m"
        )
        .as_deref(),
        Some("QXJ7-4KDM")
    );
    assert_eq!(
        login_code("First copy your one-time code: WDJB-MJHT.").as_deref(),
        Some("WDJB-MJHT")
    );
    // Words shaped like codes, without talk of a code, and words that only look close.
    assert_eq!(login_code("Logging in to ABCD-EFGH"), None);
    assert_eq!(login_code("The code is UTF-8 encoded"), None);
    assert_eq!(
        login_code("code at https://auth.openai.com/codex/device"),
        None
    );
    assert_eq!(login_code("Enter the code abcd-efgh"), None);
}

#[test]
fn thread_updates_carry_only_what_changed() {
    let mut client = ThreadView::default();
    let mut server = ThreadView::default();
    assert_eq!(server.changes_since(&client), None);

    server.entries.push(Entry::UserMessage("hello".into()));
    server.entries.push(Entry::AgentMessage("Ech".into()));
    server.state.turn_started_at = Some(SystemTime::UNIX_EPOCH);
    let update = server.changes_since(&client).expect("changes");
    assert_eq!(
        update.state,
        vec![StateChange::TurnStartedAt(Some(SystemTime::UNIX_EPOCH))]
    );
    assert_eq!(update.entries.len(), 2);
    let previous = server.clone();
    client.apply(update);
    assert_eq!(client, server);

    // A message that grew goes as what it gained.
    server.entries[1] = Entry::AgentMessage("Echo".into());
    let update = server.changes_since(&previous).expect("changes");
    assert!(update.state.is_empty());
    assert!(update.entries.is_empty());
    assert_eq!(update.appended, vec![(1, "o".to_string())]);
    client.apply(update);
    assert_eq!(client, server);

    let previous = server.clone();
    server.entries.clear();
    let update = server.changes_since(&previous).expect("changes");
    assert_eq!(update.entry_count, 0);
    client.apply(update);
    assert_eq!(client, server);
}

/// The shapes Codex, Claude Agent and Antigravity read.
#[test]
fn logins_take_what_their_meta_asks_for() {
    let method = |meta: serde_json::Value| {
        acp::AuthMethod::Agent(
            acp::AuthMethodAgent::new("id", "Name")
                .meta(serde_json::from_value::<acp::Meta>(meta).expect("meta is an object")),
        )
    };
    let api_key = method(serde_json::json!({"api-key": {"provider": "openai"}}));
    assert_eq!(login_input(&api_key), LoginInput::ApiKey);
    let gateway = method(serde_json::json!({"gateway": {"protocol": "anthropic"}}));
    assert_eq!(login_input(&gateway), LoginInput::Gateway);
    let browser = acp::AuthMethod::Agent(acp::AuthMethodAgent::new("chat-gpt", "ChatGPT"));
    assert_eq!(login_input(&browser), LoginInput::Nothing);

    assert_eq!(
        serde_json::Value::Object(api_key_meta("sk-1")),
        serde_json::json!({"api-key": {"apiKey": "sk-1"}})
    );
    assert_eq!(
        serde_json::Value::Object(gateway_meta(
            "https://gateway.example.com",
            &[("Authorization".into(), "Bearer 1".into())]
        )),
        serde_json::json!({"gateway": {
            "baseUrl": "https://gateway.example.com",
            "headers": {"Authorization": "Bearer 1"}
        }})
    );
}

#[test]
fn terminal_logins_run_the_agent_or_the_command_in_its_meta() {
    let agent = AgentCommand {
        path: PathBuf::from("/opt/agents/node"),
        args: vec!["agent.js".into()],
        env: [("KEY".to_string(), "agent".to_string())]
            .into_iter()
            .collect(),
        env_remove: Vec::new(),
    };
    let terminal = acp::AuthMethod::Terminal(
        acp::AuthMethodTerminal::new("claude-ai-login", "Claude subscription")
            .args(vec!["--cli".into(), "auth".into(), "login".into()])
            .env(
                [("MODE".to_string(), "login".to_string())]
                    .into_iter()
                    .collect(),
            ),
    );
    assert!(logs_in_through_terminal(&terminal));
    let command = terminal_login_command(&agent, &terminal).expect("a command");
    assert_eq!(command.path, agent.path);
    assert_eq!(command.args, ["agent.js", "--cli", "auth", "login"]);
    assert_eq!(command.env["MODE"], "login");
    assert_eq!(command.env["KEY"], "agent");

    let meta = |command: &str| {
        acp::AuthMethod::Agent(acp::AuthMethodAgent::new("login", "Log In").meta(
            acp::Meta::from_iter([(
                "terminal-auth".to_string(),
                serde_json::json!({"label": "Log In", "command": command, "args": ["auth", "login"]}),
            )]),
        ))
    };
    let command = terminal_login_command(&agent, &meta("node")).expect("a command");
    assert_eq!(command.path, agent.path);
    assert_eq!(command.args, ["auth", "login"]);
    let command = terminal_login_command(&agent, &meta("opencode")).expect("a command");
    assert_eq!(command.path, PathBuf::from("opencode"));
    assert!(logs_in_through_terminal(&meta("opencode")));

    let browser = acp::AuthMethod::Agent(acp::AuthMethodAgent::new("chatgpt", "ChatGPT"));
    assert!(!logs_in_through_terminal(&browser));
    assert_eq!(terminal_login_command(&agent, &browser), None);
}

/// t3code's `trimMessageText`: a message of more than one line keeps its first line's
/// indentation, so pasted code keeps its shape; one line, or a command, doesn't.
#[test]
fn a_message_keeps_its_first_lines_indentation() {
    let code = "    if ready:\n        print(\"go\")";
    assert_eq!(super::trim_message_text(&format!("\n  \n{code}\n\n")), code);
    assert_eq!(super::trim_message_text("   hello  "), "hello");
    assert_eq!(
        super::trim_message_text("  /review\n  the diff"),
        "/review\n  the diff"
    );
    assert_eq!(
        super::trim_message_text("  /not/a/command\n  x"),
        "  /not/a/command\n  x"
    );
    assert_eq!(super::trim_message_start("\n  a", false), "a");
    // A replayed handoff goes, and the message after it keeps its indentation.
    let handoff = format!(
        "{} thread=\"1\">\nctx\n</agentz-handoff>\n\n{code}",
        super::HANDOFF_OPENING
    );
    assert_eq!(super::without_handoff(&handoff), code);
}

mod updates;
