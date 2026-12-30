//! Tools whose names alone don't say what they did: Claude's one-word tools, and controlling
//! the computer or running JavaScript, as Codex and MCP servers for it name them.

use serde_json::Value;

use super::row_parts::{CallState, LabelPart};
use super::text_in;

pub(super) struct Known {
    /// As an order, while it runs, and once it's done.
    verbs: [&'static str; 3],
    subject: Option<LabelPart>,
}

impl Known {
    fn new(verbs: [&'static str; 3], subject: Option<LabelPart>) -> Option<Self> {
        Some(Self { verbs, subject })
    }

    pub(super) fn parts(self, state: CallState) -> Vec<LabelPart> {
        let verb = match state {
            CallState::Failed => self.verbs[0],
            CallState::Running => self.verbs[1],
            CallState::Done => self.verbs[2],
        };
        let mut parts = vec![LabelPart::Words(verb.to_string())];
        parts.extend(self.subject);
        parts
    }
}

/// The first line of a text the call was given.
fn name_in(input: &Value, key: &str) -> Option<LabelPart> {
    let text = text_in(input.get(key))?;
    let line = text.lines().map(str::trim).find(|line| !line.is_empty())?;
    Some(LabelPart::Name(line.to_string()))
}

fn last_part(input: &Value, key: &str) -> Option<LabelPart> {
    let path = text_in(input.get(key))?;
    let last = path
        .trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()?;
    Some(LabelPart::Code(last.to_string()))
}

fn code_in(input: &Value, key: &str) -> Option<LabelPart> {
    text_in(input.get(key)).map(LabelPart::Code)
}

/// One of Claude's own tools.
pub(super) fn claude_tool(name: &str, input: &Value) -> Option<Known> {
    let action = |key: &str| text_in(input.get(key)).unwrap_or_default();
    match name {
        "Artifact" => match action("action").as_str() {
            "" | "publish" => Known::new(
                [
                    "Publish the artifact",
                    "Publishing the artifact",
                    "Published the artifact",
                ],
                name_in(input, "title").or_else(|| last_part(input, "file_path")),
            ),
            "list" => Known::new(
                ["List artifacts", "Listing artifacts", "Listed artifacts"],
                name_in(input, "search"),
            ),
            "read" => Known::new(
                [
                    "Read an artifact",
                    "Reading an artifact",
                    "Read an artifact",
                ],
                None,
            ),
            _ => Known::new(
                [
                    "Change an artifact",
                    "Changing an artifact",
                    "Changed an artifact",
                ],
                None,
            ),
        },
        "Projects" => match action("method").as_str() {
            "project_search" => Known::new(
                [
                    "Search the project for",
                    "Searching the project for",
                    "Searched the project for",
                ],
                name_in(input, "query"),
            ),
            "project_write" => Known::new(["Write", "Writing", "Wrote"], code_in(input, "path")),
            "project_delete" => {
                Known::new(["Delete", "Deleting", "Deleted"], code_in(input, "path"))
            }
            "project_read" => Known::new(["Read", "Reading", "Read"], code_in(input, "path")),
            _ => Known::new(
                [
                    "Read the project",
                    "Reading the project",
                    "Read the project",
                ],
                None,
            ),
        },
        "PushNotification" => Known::new(
            [
                "Send a notification:",
                "Sending a notification:",
                "Sent a notification:",
            ],
            name_in(input, "message"),
        ),
        "EnterWorktree" => Known::new(
            [
                "Switch to a worktree",
                "Switching to a worktree",
                "Switched to a worktree",
            ],
            code_in(input, "name").or_else(|| last_part(input, "path")),
        ),
        "ExitWorktree" => match action("action").as_str() {
            "remove" => Known::new(
                [
                    "Leave and remove the worktree",
                    "Leaving and removing the worktree",
                    "Left and removed the worktree",
                ],
                None,
            ),
            _ => Known::new(
                [
                    "Leave the worktree",
                    "Leaving the worktree",
                    "Left the worktree",
                ],
                None,
            ),
        },
        "ProposeGoal" => Known::new(
            [
                "Propose the goal",
                "Proposing the goal",
                "Proposed the goal",
            ],
            name_in(input, "condition"),
        ),
        "RemoteTrigger" => {
            let verbs = match action("action").as_str() {
                "create" | "create_webhook_trigger" => [
                    "Schedule an agent",
                    "Scheduling an agent",
                    "Scheduled an agent",
                ],
                "update" => [
                    "Change a scheduled agent",
                    "Changing a scheduled agent",
                    "Changed a scheduled agent",
                ],
                "run" => [
                    "Run a scheduled agent",
                    "Running a scheduled agent",
                    "Ran a scheduled agent",
                ],
                "list_runs" | "get_run_log" => [
                    "Read a scheduled agent's runs",
                    "Reading a scheduled agent's runs",
                    "Read a scheduled agent's runs",
                ],
                _ => [
                    "List scheduled agents",
                    "Listing scheduled agents",
                    "Listed scheduled agents",
                ],
            };
            Known::new(verbs, None)
        }
        "ProposeSkills" => Known::new(
            ["Propose skills", "Proposing skills", "Proposed skills"],
            None,
        ),
        "EnterPlanMode" => Known::new(
            [
                "Switch to plan mode",
                "Switching to plan mode",
                "Switched to plan mode",
            ],
            None,
        ),
        // By what it does then: its time comes as cron has it.
        "CronCreate" => Known::new(
            ["Schedule", "Scheduling", "Scheduled"],
            name_in(input, "prompt"),
        ),
        "CronDelete" => Known::new(
            [
                "Delete a schedule",
                "Deleting a schedule",
                "Deleted a schedule",
            ],
            None,
        ),
        "CronList" => Known::new(
            ["List schedules", "Listing schedules", "Listed schedules"],
            None,
        ),
        "ListMcpResources" | "ListMcpResourcesTool" => Known::new(
            [
                "List the MCP resources of",
                "Listing the MCP resources of",
                "Listed the MCP resources of",
            ],
            name_in(input, "server").or(Some(LabelPart::Name("every server".to_string()))),
        ),
        "ReadMcpResource"
        | "ReadMcpResourceTool"
        | "ReadMcpResourceDir"
        | "ReadMcpResourceDirTool" => Known::new(
            [
                "Read the MCP resource",
                "Reading the MCP resource",
                "Read the MCP resource",
            ],
            code_in(input, "uri"),
        ),
        "RefreshMcpTools" => Known::new(
            [
                "Refresh the MCP tools",
                "Refreshing the MCP tools",
                "Refreshed the MCP tools",
            ],
            None,
        ),
        _ => None,
    }
}

/// Whether an MCP server is one that controls the computer.
pub(super) fn is_computer(server: &str) -> bool {
    let server = server.to_lowercase().replace([' ', '_'], "-");
    matches!(server.as_str(), "computer-use" | "computer" | "cua-repl")
}

/// A call that controlled the computer, or ran JavaScript, which Codex does both with.
pub(super) fn server_tool(server: &str, tool: &str, input: &Value) -> Option<Known> {
    if tool == "js" {
        let title = name_in(input, "title");
        return match is_computer(server) {
            true => Known::new(
                [
                    "Use the computer",
                    "Using the computer",
                    "Used the computer",
                ],
                title,
            ),
            false => Known::new(
                ["Run JavaScript", "Running JavaScript", "Ran JavaScript"],
                title,
            ),
        };
    }
    // A browser's server has Anthropic's `computer` tool too.
    if !is_computer(server) && tool != "computer" {
        return None;
    }
    // Anthropic's own `computer` tool names what it does in `action`.
    let action = match tool {
        "computer" => text_in(input.get("action"))?,
        tool => tool.to_string(),
    };
    let place = || {
        let point = input.get("coordinate").and_then(Value::as_array);
        let (x, y) = match point.map(Vec::as_slice) {
            Some([x, y]) => (x.as_f64()?, y.as_f64()?),
            _ => (input.get("x")?.as_f64()?, input.get("y")?.as_f64()?),
        };
        Some(LabelPart::Name(format!("at {x:.0}, {y:.0}")))
    };
    let typed = || name_in(input, "text").or_else(|| name_in(input, "value"));
    let key = || code_in(input, "key").or_else(|| code_in(input, "text"));
    match action.as_str() {
        "screenshot" | "zoom" | "get_app_state" => Known::new(
            [
                "Take a screenshot",
                "Taking a screenshot",
                "Took a screenshot",
            ],
            None,
        ),
        "left_click" | "click" | "middle_click" => {
            Known::new(["Click", "Clicking", "Clicked"], place())
        }
        "right_click" | "perform_secondary_action" => {
            Known::new(["Right-click", "Right-clicking", "Right-clicked"], place())
        }
        "double_click" | "triple_click" => Known::new(
            ["Double-click", "Double-clicking", "Double-clicked"],
            place(),
        ),
        "left_click_drag" | "drag" => Known::new(["Drag", "Dragging", "Dragged"], None),
        "mouse_move" => Known::new(
            [
                "Move the pointer",
                "Moving the pointer",
                "Moved the pointer",
            ],
            place(),
        ),
        "type" | "type_text" | "set_value" => Known::new(["Type", "Typing", "Typed"], typed()),
        "key" | "press_key" | "hold_key" => Known::new(["Press", "Pressing", "Pressed"], key()),
        "scroll" => Known::new(
            ["Scroll", "Scrolling", "Scrolled"],
            name_in(input, "scroll_direction").or_else(|| name_in(input, "direction")),
        ),
        "open_application" => Known::new(["Open", "Opening", "Opened"], name_in(input, "app")),
        "request_access" => Known::new(
            ["Ask to use apps", "Asking to use apps", "Asked to use apps"],
            None,
        ),
        "wait" => Known::new(["Wait", "Waiting", "Waited"], None),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use agent_client_protocol::v1::schema as acp;
    use agentz_protocol::thread::ToolCall;
    use serde_json::json;

    use super::super::described::described_label;
    use super::*;

    fn row(tool: &str, title: &str, input: Value) -> String {
        let call = ToolCall {
            tool_name: Some(tool.to_string()),
            raw_input: Some(format!("```json\n{input}\n```")),
            ..ToolCall::new(
                acp::ToolCallId::new("call"),
                title.to_string(),
                acp::ToolKind::Other,
                acp::ToolCallStatus::Completed,
            )
        };
        let Some(label) = described_label(&call) else {
            return format!("(as titled) {title}");
        };
        let words = label.parts.into_iter().map(|part| match part {
            LabelPart::Words(text)
            | LabelPart::Name(text)
            | LabelPart::Code(text)
            | LabelPart::Title(text) => text,
        });
        let words = words.collect::<Vec<_>>().join(" ");
        match label.detail {
            Some(detail) => format!("{words} ({detail})"),
            None => words,
        }
    }

    #[test]
    fn a_tool_whose_name_says_little_says_what_it_did() {
        let own = |tool: &str, input: Value| row(tool, tool, input);
        for (said, expected) in [
            (
                own(
                    "Artifact",
                    json!({"file_path": "/a/plan.html", "title": "Plan"}),
                ),
                "Published the artifact Plan",
            ),
            (
                own("Artifact", json!({"action": "list"})),
                "Listed artifacts",
            ),
            (
                own(
                    "Projects",
                    json!({"method": "project_read", "path": "a/b.md"}),
                ),
                "Read a/b.md",
            ),
            (
                own("PushNotification", json!({"message": "Done"})),
                "Sent a notification: Done",
            ),
            (
                own("EnterWorktree", json!({"path": "/a/worktrees/tea"})),
                "Switched to a worktree tea",
            ),
            (
                own("ExitWorktree", json!({"action": "remove"})),
                "Left and removed the worktree",
            ),
            (
                row(
                    "CronCreate",
                    "Schedule \"0 9 * * *\": Check the build",
                    json!({"cron": "0 9 * * *", "prompt": "Check the build"}),
                ),
                "Scheduled Check the build",
            ),
            (own("ProposeSkills", json!({})), "Proposed skills"),
            (
                own("RemoteTrigger", json!({"action": "create"})),
                "Scheduled an agent",
            ),
            (
                own(
                    "ReadMcpResourceTool",
                    json!({"server": "x", "uri": "x://y"}),
                ),
                "Read the MCP resource x://y",
            ),
        ] {
            assert_eq!(said, expected);
        }
    }

    #[test]
    fn using_the_computer_reads_as_what_was_done() {
        let computer = |tool: &str, input: Value| {
            row(
                &format!("mcp__computer-use__{tool}"),
                &format!("computer-use: {tool}"),
                input,
            )
        };
        for (said, expected) in [
            (computer("screenshot", json!({})), "Took a screenshot"),
            (
                computer("left_click", json!({"coordinate": [120, 340.4]})),
                "Clicked at 120, 340",
            ),
            (
                computer("type", json!({"text": "hello\nthere"})),
                "Typed hello",
            ),
            (computer("key", json!({"text": "cmd+s"})), "Pressed cmd+s"),
            (
                row(
                    "mcp__claude-in-chrome__computer",
                    "claude-in-chrome: computer",
                    json!({"action": "screenshot"}),
                ),
                "Took a screenshot",
            ),
            (
                computer("open_application", json!({"app": "Safari"})),
                "Opened Safari",
            ),
            (
                row(
                    "mcp__node_repl__js",
                    "node_repl: js",
                    json!({"code": "1 + 1", "title": "Add them up"}),
                ),
                "Ran JavaScript Add them up",
            ),
            (
                row("mcp__cua_repl__js", "cua_repl: js", json!({"code": "x"})),
                "Used the computer",
            ),
        ] {
            let said = said.split(" (").next().unwrap_or_default();
            assert_eq!(said, expected);
        }
    }
}
