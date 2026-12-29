//! What the agent says of a tool call besides ACP's fields, kept on the call: its own name for
//! the tool, the folder and exit code of a command, the output Claude Agent streams while a
//! command runs, and each message as it was sent, for "What the Agent Sent".

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::thread::ToolCall;
use serde::Serialize;
use serde_json::Value;

/// The most of one string kept in a sent message, in bytes: a long output or file is cut
/// short, as the call keeps it already.
const SENT_STRING_LIMIT: usize = 2_000;
/// The most of a command's streamed output kept while it runs: the end of it, as a terminal
/// shows.
const LIVE_OUTPUT_LIMIT: usize = 64 * 1024;

/// Notes what the agent says of the call in its `_meta` and `rawOutput`.
pub(crate) fn read_meta(
    tool_call: &mut ToolCall,
    meta: Option<&acp::Meta>,
    raw_output: Option<&Value>,
) {
    if let Some(meta) = meta {
        if let Some(name) = tool_name(meta) {
            tool_call.tool_name = Some(name.to_string());
        }
        if let Some(folder) = meta
            .get("cognition.ai/cwd")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|folder| !folder.is_empty())
        {
            tool_call.folder = Some(folder.to_string());
        }
        // Devin's, and Claude Agent's once a command it streams ends.
        if let Some(code) = meta
            .get("terminal_exit")
            .and_then(|exit| exit.get("exit_code"))
            .and_then(Value::as_i64)
            .and_then(|code| i32::try_from(code).ok())
        {
            tool_call.exit_code = Some(code);
        }
        // Claude Agent's terminal is one it shows only through these updates, not one agentZ
        // runs: its output becomes the call's text.
        for key in ["terminal_info", "terminal_output"] {
            if let Some(id) = meta
                .get(key)
                .and_then(|terminal| terminal.get("terminal_id"))
                .and_then(Value::as_str)
            {
                tool_call.terminals.retain(|terminal| terminal != id);
            }
        }
        if let Some(data) = meta
            .get("terminal_output")
            .and_then(|output| output.get("data"))
            .and_then(Value::as_str)
        {
            append_live_output(tool_call, data);
        }
    }
    // Antigravity's command's.
    if let Some(code) = raw_output
        .and_then(|output| output.get("exit_code"))
        .and_then(Value::as_i64)
        .and_then(|code| i32::try_from(code).ok())
    {
        tool_call.exit_code = Some(code);
    }
    if tool_call.task_id.is_none() {
        tool_call.task_id = meta
            .and_then(task_id_in_meta)
            .or_else(|| {
                (tool_call.kind == acp::ToolKind::Execute)
                    .then(|| task_id_in_text(tool_call.text.first()?))?
            })
            .map(str::to_string);
    }
}

/// Claude Code's id for the task a call left running, from its structured result, which Claude
/// Agent passes on over v1 only.
fn task_id_in_meta(meta: &acp::Meta) -> Option<&str> {
    let response = meta.get("claudeCode")?.get("toolResponse")?;
    ["backgroundTaskId", "taskId"]
        .iter()
        .find_map(|key| response.get(key)?.as_str())
}

/// That id in the words a command's result has in place of its output, in a code block. A
/// command can print the same words, so only where the text starts with them.
fn task_id_in_text(text: &str) -> Option<&str> {
    let text = match text.strip_prefix("```") {
        Some(block) => block.split_once('\n')?.1,
        None => text,
    };
    let rest = [
        "Command running in background with ID: ",
        "Command was manually backgrounded by user with ID: ",
        "Command was moved to the background (ID: ",
    ]
    .iter()
    .find_map(|words| text.strip_prefix(words))?;
    let end = rest
        .find(|character: char| !(character.is_ascii_alphanumeric() || "-_".contains(character)))
        .unwrap_or(rest.len());
    (end > 0).then_some(&rest[..end])
}

/// The agent's own name for the tool: Claude Agent's `claudeCode.toolName`, Devin's
/// `cognition.ai/inferenceToolName`.
pub(crate) fn tool_name(meta: &acp::Meta) -> Option<&str> {
    meta.get("claudeCode")
        .and_then(|claude| claude.get("toolName"))
        .or_else(|| meta.get("cognition.ai/inferenceToolName"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|name| !name.is_empty())
}

/// Adds output Claude Agent streams while a command runs (Zed's `terminal_output`), as the
/// call's text: a code block, which the command's final output replaces.
fn append_live_output(tool_call: &mut ToolCall, data: &str) {
    let data = data.replace("\r\n", "\n");
    let streamed = match tool_call.text.as_slice() {
        [] => String::new(),
        [text] => match live_output(text) {
            Some(output) => output.to_string(),
            // The command's own output came already; a late chunk doesn't replace it.
            None => return,
        },
        _ => return,
    };
    let mut output = streamed + &data;
    if output.len() > LIVE_OUTPUT_LIMIT {
        let mut start = output.len() - LIVE_OUTPUT_LIMIT;
        while !output.is_char_boundary(start) {
            start += 1;
        }
        output = output[start..].to_string();
    }
    tool_call.text = vec![format!("{LIVE_FENCE}{output}\n```")];
}

/// Marks the code block of a command's streamed output apart from a block the agent sent.
const LIVE_FENCE: &str = "```live\n";

/// The output in a block of streamed output.
fn live_output(text: &str) -> Option<&str> {
    text.strip_prefix(LIVE_FENCE)?.strip_suffix("\n```")
}

/// A message the agent sent of a call, as JSON with ACP's `sessionUpdate` named, long strings
/// cut short and `request_secret`'s values hidden, as its input is: it's kept with the
/// thread and sent to every app.
pub(crate) fn sent_json(
    update: &str,
    message: &impl Serialize,
    is_request_secret: &dyn Fn() -> bool,
) -> Option<String> {
    let value = serde_json::to_value(message).ok()?;
    let mut value =
        crate::secret_requests::hide_secret_values(&value, is_request_secret).unwrap_or(value);
    if let Value::Object(map) = &mut value {
        map.insert("sessionUpdate".into(), update.into());
    }
    shorten_strings(&mut value);
    serde_json::to_string(&value).ok()
}

/// Keeps a message the agent sent of the call, keeping its first and last messages once there
/// are more than [`ToolCall::SENT_LIMIT`] bytes of them.
pub(crate) fn keep_sent(tool_call: &mut ToolCall, message: Option<String>) {
    let Some(message) = message else {
        return;
    };
    tool_call.sent.push(message);
    // The first message says what the call was; the latest how it ended.
    while tool_call.sent.len() > 2
        && tool_call.sent.iter().map(String::len).sum::<usize>() > ToolCall::SENT_LIMIT
    {
        tool_call.sent.remove(1);
    }
}

fn shorten_strings(value: &mut Value) {
    match value {
        Value::String(text) if text.len() > SENT_STRING_LIMIT => {
            let mut end = SENT_STRING_LIMIT;
            while !text.is_char_boundary(end) {
                end -= 1;
            }
            let cut = text.len() - end;
            text.truncate(end);
            text.push_str(&format!("… ({cut} more bytes)"));
        }
        Value::Array(items) => items.iter_mut().for_each(shorten_strings),
        Value::Object(map) => map.values_mut().for_each(shorten_strings),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call() -> ToolCall {
        ToolCall::new(
            acp::ToolCallId::new("call"),
            "Terminal".into(),
            acp::ToolKind::Execute,
            acp::ToolCallStatus::InProgress,
        )
    }

    fn meta(value: Value) -> acp::Meta {
        match value {
            Value::Object(map) => map,
            _ => acp::Meta::new(),
        }
    }

    #[test]
    fn reads_each_agents_names_folders_and_exit_codes() {
        let mut claude = call();
        read_meta(
            &mut claude,
            Some(&meta(
                serde_json::json!({"claudeCode": {"toolName": "Bash"}}),
            )),
            None,
        );
        assert_eq!(claude.tool_name.as_deref(), Some("Bash"));

        let mut devin = call();
        read_meta(
            &mut devin,
            Some(&meta(serde_json::json!({
                "cognition.ai/inferenceToolName": "exec",
                "cognition.ai/cwd": "/work/agentZ",
                "terminal_exit": {"terminal_id": "1", "exit_code": 101, "signal": null},
            }))),
            None,
        );
        assert_eq!(devin.tool_name.as_deref(), Some("exec"));
        assert_eq!(devin.folder.as_deref(), Some("/work/agentZ"));
        assert_eq!(devin.exit_code, Some(101));

        let mut antigravity = call();
        read_meta(
            &mut antigravity,
            None,
            Some(&serde_json::json!({"exit_code": 2, "output": "no"})),
        );
        assert_eq!(antigravity.exit_code, Some(2));
    }

    #[test]
    fn streams_claude_agents_output_until_the_command_sends_its_own() {
        let mut tool_call = call();
        let chunk = |data: &str| {
            meta(serde_json::json!({"terminal_output": {"terminal_id": "t", "data": data}}))
        };
        read_meta(&mut tool_call, Some(&chunk("Compiling app\r\n")), None);
        read_meta(&mut tool_call, Some(&chunk("Finished")), None);
        assert_eq!(
            tool_call.text,
            vec!["```live\nCompiling app\nFinished\n```"]
        );

        tool_call.text = vec!["```\nFinished\n```".into()];
        read_meta(&mut tool_call, Some(&chunk("late")), None);
        assert_eq!(tool_call.text, vec!["```\nFinished\n```"]);
    }

    #[test]
    fn keeps_the_id_of_what_a_command_left_running() {
        for text in [
            "```console\nCommand running in background with ID: b3k9x2. Output is being written \
             to: /tmp/b3k9x2.output\n```",
            "Command was manually backgrounded by user with ID: b3k9x2",
            "```\nCommand was moved to the background (ID: b3k9x2). Its output so far:\n```",
        ] {
            let mut tool_call = call();
            tool_call.text = vec![text.into()];
            read_meta(&mut tool_call, None, None);
            assert_eq!(tool_call.task_id.as_deref(), Some("b3k9x2"), "{text}");
            // Its output takes the text's place.
            tool_call.text = vec!["```console\n   Compiling app\n```".into()];
            read_meta(&mut tool_call, None, None);
            assert_eq!(tool_call.task_id.as_deref(), Some("b3k9x2"));
        }
        let mut printed = call();
        printed.text = vec!["$ log\nCommand running in background with ID: b3k9x2".into()];
        read_meta(&mut printed, None, None);
        assert_eq!(printed.task_id, None);

        let mut structured = call();
        let response = serde_json::json!({
            "claudeCode": {"toolResponse": {"backgroundTaskId": "b7", "stdout": ""}},
        });
        read_meta(&mut structured, Some(&meta(response)), None);
        assert_eq!(structured.task_id.as_deref(), Some("b7"));
    }

    #[test]
    fn hides_a_secret_the_agent_sent() {
        let message = serde_json::json!({
            "rawInput": {"label": "API key", "value": "sk-very-secret"},
        });
        let sent = sent_json("tool_call", &message, &|| true).expect("sent");
        assert!(!sent.contains("sk-very-secret"), "{sent}");
        assert!(sent.contains("API key"), "{sent}");
    }

    #[test]
    fn keeps_the_first_and_latest_messages_cut_short() {
        let mut tool_call = call();
        let long = "x".repeat(10_000);
        for index in 0..40 {
            let message = serde_json::json!({"index": index, "output": long});
            let message = sent_json("tool_call_update", &message, &|| false);
            keep_sent(&mut tool_call, message);
        }
        assert!(tool_call.sent.iter().map(String::len).sum::<usize>() <= ToolCall::SENT_LIMIT);
        assert!(tool_call.sent[0].contains("\"index\":0"));
        assert!(
            tool_call
                .sent
                .last()
                .is_some_and(|last| last.contains("\"index\":39"))
        );
        assert!(tool_call.sent[0].contains("more bytes"));
    }
}
