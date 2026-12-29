//! The agents' own small tools as their rows and their facts say them, from calls as each agent
//! sent them.

use serde_json::json;

use super::super::describe;
use super::*;

fn call(title: &str, input: Value, answer: &str) -> ToolCall {
    ToolCall {
        text: (!answer.is_empty())
            .then(|| answer.to_string())
            .into_iter()
            .collect(),
        raw_input: Some(format!("```json\n{input}\n```")),
        ..ToolCall::new(
            acp::ToolCallId::new("call"),
            title.to_string(),
            acp::ToolKind::Other,
            acp::ToolCallStatus::Completed,
        )
    }
}

/// The row's words, whether they're the dimmer line, and the facts it opens to.
fn told(call: &ToolCall, referred: &Referred) -> (String, bool, Vec<String>) {
    let described = describe(call, referred).expect("a small call");
    let facts = described
        .blocks
        .iter()
        .flat_map(|block| match block {
            Block::Facts(facts) => facts
                .iter()
                .map(|fact| {
                    let value = match &fact.value {
                        FactValue::Words(text) | FactValue::Code(text) | FactValue::Link(text) => {
                            text
                        }
                    };
                    format!("{}: {value}", fact.name)
                })
                .collect(),
            other => vec![format!("{other:?}")],
        })
        .collect();
    (described.label.plain_text(), described.is_quiet, facts)
}

#[test]
fn loading_tools_is_a_quiet_line_naming_them() {
    let loaded = call(
        "ToolSearch",
        json!({"query": "select:SendMessage,mcp__linear__create_issue"}),
        "Tool: SendMessage\n\nTool: mcp__linear__create_issue",
    );
    assert_eq!(
        told(&loaded, &Referred::default()),
        (
            "Loaded tools SendMessage, linear/create_issue".to_string(),
            true,
            vec![
                "Asked for: SendMessage, linear/create_issue".to_string(),
                "Found: Both".to_string(),
            ]
        )
    );
}

#[test]
fn stopping_a_command_names_it_not_its_id() {
    let stop = call(
        "TaskStop",
        json!({"task_id": "b7k2m9xqd"}),
        r#"{"message":"Successfully stopped task: b7k2m9xqd","task_id":"b7k2m9xqd","task_type":"local_bash","command":"npm run dev"}"#,
    );
    let (words, is_quiet, facts) = told(&stop, &Referred::default());
    assert_eq!(words, "Stopped npm run dev");
    assert!(!is_quiet);
    assert_eq!(facts, ["Command: npm run dev"]);

    let referred = Referred {
        command: Some("npm run dev".to_string()),
        ran_for: Some(Duration::from_secs(252)),
        last_line: Some("ready on :3000".to_string()),
        ..Default::default()
    };
    let (words, _, facts) = told(&stop, &referred);
    assert_eq!(words, "Stopped npm run dev · ran 4m 12s");
    assert_eq!(
        facts,
        [
            "Command: npm run dev",
            "Ran for: 4m 12s",
            "Last line: ready on :3000"
        ]
    );
}

#[test]
fn a_message_names_the_subagent_and_never_an_id() {
    let answer = r#"{"success":true,"message":"Message queued for delivery to aa7be1029384."}"#;
    let sent = call(
        "SendMessage",
        json!({"to": "aa7be1029384", "message": "Check the tests too"}),
        answer,
    );
    assert_eq!(
        told(&sent, &Referred::default()).0,
        "Messaged a subagent: check the tests too"
    );
    let referred = Referred {
        agent: Some("Review the cart".to_string()),
        ..Default::default()
    };
    let (words, _, facts) = told(&sent, &referred);
    assert_eq!(words, "Messaged Review the cart: check the tests too");
    assert_eq!(
        facts,
        [
            "To: Review the cart, a subagent",
            "Message: Check the tests too"
        ]
    );
    // Claude Code often sends none of its input.
    let bare = call("SendMessage", json!({}), answer);
    assert_eq!(
        told(&bare, &Referred::default()).2,
        ["Answer: Message queued for delivery to aa7be1029384."]
    );
}

#[test]
fn a_watcher_says_until_when_it_watches() {
    let mut watch = call(
        "Monitor",
        json!({"command": "gh run watch 88", "description": "the CI run", "timeout_ms": 600_000}),
        "Monitor started (task bg19vdj9j, expires in 30m unless the source ends first).",
    );
    // Claude Agent ends its call as failed when the turn ends.
    watch.status = acp::ToolCallStatus::Failed;
    let started = SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000);
    watch.started_at = Some(started);
    let until = format_moment(started + Duration::from_secs(30 * 60), crate::clock::now());
    let (words, _, facts) = told(&watch, &Referred::default());
    assert_eq!(words, format!("Watching the CI run · until {until}"));
    assert_eq!(
        facts,
        [
            "Watching: gh run watch 88".to_string(),
            format!("Until: {until}, or when it ends"),
        ]
    );
}

#[test]
fn a_skill_reads_the_same_from_every_agent() {
    let claude = call(
        "Load skill: support",
        json!({"skill": "support", "args": "#88"}),
        "",
    );
    let devin = call(
        "Invoked skill support",
        json!({"command": "invoke", "skill": "support"}),
        "",
    );
    let referred = Referred {
        skill: Some("Answers customers".to_string()),
        ..Default::default()
    };
    assert_eq!(
        told(&claude, &referred),
        (
            "Loaded skill support".to_string(),
            false,
            vec![
                "Skill: support".to_string(),
                "Asked for: #88".to_string(),
                "For: Answers customers".to_string(),
            ]
        )
    );
    assert_eq!(told(&devin, &referred).0, "Loaded skill support");
}

#[test]
fn listing_and_checking_are_quiet() {
    let listed = call(
        "Listed MCP tools for linear",
        json!({"server_name": "linear"}),
        "- `create_issue`: Creates one\n- `list_issues`: Lists them",
    );
    assert_eq!(
        told(&listed, &Referred::default()),
        (
            "Listed the tools of linear".to_string(),
            true,
            vec![
                "Server: linear".to_string(),
                "Tools: create_issue, list_issues".to_string(),
            ]
        )
    );
    let checked = call(
        "Run manage_task",
        json!({"Action": "status", "TaskId": "t-12"}),
        "",
    );
    let (words, is_quiet, _) = told(&checked, &Referred::default());
    assert_eq!(words, "Checked on a background task");
    assert!(is_quiet);
}

#[test]
fn a_tool_nobody_knows_reads_as_its_name() {
    let wakeup = call(
        "ScheduleWakeup",
        json!({"delaySeconds": 1200, "reason": "Waiting for the CI run"}),
        "",
    );
    let (words, is_quiet, facts) = told(&wakeup, &Referred::default());
    assert!(words.starts_with("Scheduled wakeup"), "{words}");
    assert!(is_quiet);
    assert_eq!(
        facts,
        ["Delay seconds: 1200", "Reason: Waiting for the CI run"]
    );
    // As Claude Agent titles it.
    let titled = ToolCall {
        title: "Wake up in 1200s: Waiting for the CI run".to_string(),
        tool_name: Some("ScheduleWakeup".to_string()),
        ..wakeup.clone()
    };
    let (words, is_quiet, _) = told(&titled, &Referred::default());
    assert!(words.starts_with("Scheduled wakeup"), "{words}");
    assert!(is_quiet);
    let stopped = ToolCall {
        title: "Stop the scheduled wakeups".to_string(),
        tool_name: Some("ScheduleWakeup".to_string()),
        ..call("", json!({"stop": true}), "")
    };
    assert_eq!(describe(&stopped, &Referred::default()), None);
    // A title that's a sentence is the agent's own, and stays.
    let sentence = call("Workflow: Verify the release", json!({}), "");
    assert_eq!(describe(&sentence, &Referred::default()), None);
}

#[test]
fn durations_are_read_as_agents_write_them() {
    assert_eq!(parse_duration("30m"), Some(Duration::from_secs(1_800)));
    assert_eq!(parse_duration("1h30m,"), Some(Duration::from_secs(5_400)));
    assert_eq!(parse_duration("soon"), None);
}
