//! What a command and its neighbours are, read the same way for every agent
//! (`design/tool-calls-3`, `design/tool-calls-4`): the command without the place it ran
//! (`cd … &&`, an ssh's options) and that place in words, a description the agent gave in its
//! place, its first line and how many more, its exit code wherever the agent put it, its
//! output without each agent's wrapping, and the calls that make no row of their own: hooks
//! that ran fine, calls dropped before they ran, and reading, stopping or typing into a
//! command left running, which join that command's row.

use std::path::Path;

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::thread::ToolCall;
use serde_json::Value;

use super::{raw_input, terminal_text, text_in};

/// A command as its row shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Command {
    /// As the agent typed it.
    pub typed: String,
    /// Without where it ran.
    pub command: String,
    /// Where it ran, in words ("in agentz-3e59b2", "on devin-linux"); none in the thread's
    /// own folder.
    pub place: Option<String>,
    /// What the agent said it does, which its row shows in place of the command (Claude
    /// Agent's `description`, Antigravity's summary).
    pub description: Option<String>,
    /// Whether the agent sent the command in its input, not only in its title, which some
    /// agents phrase themselves ("Ran python3, grep, heavy").
    pub from_input: bool,
}

impl Command {
    /// The command's first line, which its row shows.
    pub fn first_line(&self) -> &str {
        self.command.lines().next().unwrap_or_default().trim_end()
    }

    /// How many lines it has after its first.
    pub fn more_lines(&self) -> usize {
        self.command.trim_end().lines().count().saturating_sub(1)
    }

    /// Exit 1 says "nothing found" or "different" for these, not that they failed.
    pub fn is_soft_exit(&self, code: i32) -> bool {
        code == 1 && {
            let first = self.first_line().trim_start();
            let program = first.split_whitespace().next().unwrap_or_default();
            matches!(
                program,
                "grep" | "rg" | "egrep" | "fgrep" | "diff" | "cmp" | "test" | "["
            ) || first.starts_with("git diff")
        }
    }
}

/// The command an Execute call ran, as its row shows it. `folder` is the thread's own.
pub fn command(tool_call: &ToolCall, folder: Option<&Path>) -> Option<Command> {
    if !matches!(tool_call.kind, acp::ToolKind::Execute)
        || read_lines(tool_call).is_some()
        || super::is_mcp_command(tool_call)
    {
        return None;
    }
    let input = raw_input(tool_call);
    let field = |keys: &[&str]| {
        input
            .as_ref()
            .and_then(|input| keys.iter().find_map(|key| text_in(input.get(*key))))
    };
    let sent = field(&[
        "command",
        "cmd",
        "CommandLine",
        "commandLine",
        "command_line",
    ]);
    let from_input = sent.is_some();
    let typed = sent.unwrap_or_else(|| title_command(&tool_call.title));
    let typed = typed.replace("\\\r\n", " ").replace("\\\n", " ");
    let (command, mut place) = split_place(&typed, folder);
    if place.is_none()
        && let Some(cwd) = tool_call
            .folder
            .clone()
            .or_else(|| super::command_folder(tool_call))
    {
        place = place_of(&cwd, folder).map(|name| format!("in {name}"));
    }
    let description = field(&["description", "toolSummary", "ToolSummary"])
        .filter(|description| description.trim() != command.trim());
    Some(Command {
        typed,
        command,
        place,
        description,
        from_input,
    })
}

/// A command from a title, when the input doesn't hold it: Zed's "Run …", "`…`".
fn title_command(title: &str) -> String {
    let title = title.trim();
    let title = ["Running ", "Ran ", "Run "]
        .iter()
        .find_map(|prefix| title.strip_prefix(prefix))
        .unwrap_or(title);
    title.trim_matches('`').to_string()
}

/// The command without the place it says it runs in, and that place: a leading `cd <dir> &&`
/// or `cd <dir>;`, or an `ssh [options] [user@]host '<command>'` around it.
pub fn split_place(typed: &str, folder: Option<&Path>) -> (String, Option<String>) {
    let mut rest = typed.trim().to_string();
    let mut place = None;
    if let Some((dir, after)) = leading_cd(&rest) {
        place = place_of(&dir, folder).map(|name| format!("in {name}"));
        rest = after;
    }
    if let Some((host, inner)) = ssh_command(&rest) {
        place = Some(format!("on {host}"));
        rest = inner;
    }
    (rest, place)
}

fn leading_cd(command: &str) -> Option<(String, String)> {
    let rest = command.strip_prefix("cd ")?.trim_start();
    let (dir, after) = match rest.chars().next()? {
        quote @ ('"' | '\'') => {
            let end = rest[1..].find(quote)? + 1;
            (rest[1..end].to_string(), &rest[end + 1..])
        }
        _ => {
            let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
            let dir = rest[..end].trim_end_matches(';');
            (dir.to_string(), &rest[dir.len()..])
        }
    };
    let after = after.trim_start();
    let after = after
        .strip_prefix("&&")
        .or_else(|| after.strip_prefix(';'))?
        .trim_start();
    (!after.is_empty()).then(|| (dir, after.to_string()))
}

/// The host and the quoted command of `ssh [-o X]… [user@]host '<command>'`.
fn ssh_command(command: &str) -> Option<(String, String)> {
    let mut words = command.strip_prefix("ssh ")?.trim_start();
    loop {
        if let Some(option) = words.strip_prefix('-') {
            // An option and, for those that take one, its value.
            let (flag, after) = option.split_once(char::is_whitespace)?;
            words = after.trim_start();
            if flag.len() == 1 && "oiplFJLRDWEbcm".contains(flag) {
                let (_, after) = words.split_once(char::is_whitespace)?;
                words = after.trim_start();
            }
            continue;
        }
        break;
    }
    let (target, quoted) = words.split_once(char::is_whitespace)?;
    let quoted = quoted.trim();
    let quote = quoted.chars().next().filter(|c| *c == '\'' || *c == '"')?;
    let quoted = quoted.strip_prefix(quote)?;
    let end = quote_end(quoted, quote)?;
    // Anything after it runs here, not there.
    if !quoted[end + quote.len_utf8()..].trim().is_empty() {
        return None;
    }
    let inner = &quoted[..end];
    let host = target.rsplit('@').next()?;
    let host = host.split('.').next().unwrap_or(host);
    (!host.is_empty() && !inner.trim().is_empty())
        .then(|| (host.to_string(), inner.trim().to_string()))
}

/// Where a quoted word ends, `text` starting after its opening quote: a backslash escapes in
/// double quotes, and in single ones `'\''` goes on with the same word.
fn quote_end(text: &str, quote: char) -> Option<usize> {
    const ESCAPED: &str = r"'\''";
    let mut at = 0;
    loop {
        let rest = &text[at..];
        let character = rest.chars().next()?;
        if quote == '\'' && rest.starts_with(ESCAPED) {
            at += ESCAPED.len();
        } else if character == quote {
            return Some(at);
        } else {
            at += character.len_utf8();
            if quote == '"' && character == '\\' {
                at += text[at..].chars().next()?.len_utf8();
            }
        }
    }
}

/// A folder in words: a pasture or worktree by its name, another folder by its last part, the
/// thread's own folder by nothing.
fn place_of(dir: &str, folder: Option<&Path>) -> Option<String> {
    let dir = dir.trim().trim_end_matches('/');
    if dir.is_empty() || matches!(dir, "." | "$PWD" | "\"$PWD\"") {
        return None;
    }
    let path = Path::new(dir);
    if folder.is_some_and(|folder| folder == path) {
        return None;
    }
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
}

/// How a command ended: as the agent said apart from its output, or as its output says it
/// (Claude Agent's "Exit code 1", Antigravity's "Command exited with code 1.").
pub fn exit_code(tool_call: &ToolCall) -> Option<i32> {
    tool_call
        .exit_code
        .or_else(|| tool_call.text.iter().find_map(|text| output_parts(text).1))
        .or_else(|| super::exit_code(tool_call))
}

/// A command's output as printed, without what each agent wraps it in: a code block's fence,
/// Claude Agent's "Exit code 1" line, Antigravity's "Command exited with code 0." and
/// "Command output:", and CRLF line ends.
pub fn output(text: &str) -> String {
    output_parts(text).0
}

/// A command's [`output`] as a terminal would leave it on the screen, for where it's shown.
pub fn shown_output(text: &str) -> String {
    let output = output(text);
    terminal_text::on_screen(&output).unwrap_or(output)
}

fn output_parts(text: &str) -> (String, Option<i32>) {
    let text = text.replace("\r\n", "\n");
    let mut body = text.trim_end();
    if let Some(fenced) = body.strip_prefix("```") {
        let (_, rest) = fenced.split_once('\n').unwrap_or(("", ""));
        body = rest
            .strip_suffix("```")
            .unwrap_or(rest)
            .trim_end_matches('\n');
    }
    let mut code = None;
    if let Some(rest) = body.strip_prefix("Exit code ") {
        let (number, after) = rest.split_once('\n').unwrap_or((rest, ""));
        if let Ok(number) = number.trim().parse() {
            code = Some(number);
            body = after;
        }
    }
    if let Some(rest) = body.strip_prefix("Command exited with code ") {
        let (number, after) = rest.split_once('.').unwrap_or((rest, ""));
        if let Ok(number) = number.trim().parse() {
            code = Some(number);
            let after = after.trim_start_matches('\n');
            body = after.strip_prefix("Command output:").unwrap_or(after);
            body = body.strip_prefix('\n').unwrap_or(body);
        }
    }
    (body.trim_end().to_string(), code)
}

/// Devin's read with sed, an Execute call titled "Read lines 20-45 in crates/app/src/main.rs":
/// the file and the lines, as a read's row shows them.
pub fn read_lines(tool_call: &ToolCall) -> Option<(String, String)> {
    if !matches!(tool_call.kind, acp::ToolKind::Execute) {
        return None;
    }
    let rest = tool_call.title.trim().strip_prefix("Read lines ")?;
    let (range, path) = rest.split_once(" in ")?;
    let path = path.split(", ").next()?.trim();
    let (start, end) = range.split_once('-')?;
    Some((
        path.to_string(),
        format!("lines {}–{}", start.trim(), end.trim()),
    ))
}

/// A call that makes no row of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Joined {
    /// A hook the agent ran (Devin's "Ran hook: …") that ran fine.
    Hook,
    /// A call the agent dropped before it ran: Claude Agent's "Terminal" with no command,
    /// when another it started with it failed.
    Dropped,
    /// Reading a command left running: Devin's `get_output`, Claude Agent's `BashOutput`.
    ShellRead,
    /// Stopping it: Devin's `kill_shell`, Claude Agent's `KillShell`.
    ShellStop,
    /// Typing into it: Devin's `write_shell`.
    ShellWrite,
}

/// Whether the call joins another's row, or makes none.
pub fn joined(tool_call: &ToolCall) -> Option<Joined> {
    let title = tool_call.title.trim();
    let name = tool_call.tool_name.as_deref().unwrap_or_default();
    let failed = matches!(tool_call.status, acp::ToolCallStatus::Failed);
    if hook_event(tool_call).is_some() {
        return (!failed).then_some(Joined::Hook);
    }
    if matches!(tool_call.kind, acp::ToolKind::Execute)
        && title == "Terminal"
        && failed
        && tool_call.raw_input.is_none()
        && tool_call.terminals.is_empty()
    {
        return Some(Joined::Dropped);
    }
    match name {
        "get_output" | "BashOutput" => return Some(Joined::ShellRead),
        "kill_shell" | "KillShell" => return Some(Joined::ShellStop),
        "write_shell" => return Some(Joined::ShellWrite),
        _ => {}
    }
    if title == "Read shell" {
        Some(Joined::ShellRead)
    } else if title == "Kill shell" {
        Some(Joined::ShellStop)
    } else if title.starts_with("Wrote to `") {
        Some(Joined::ShellWrite)
    } else {
        None
    }
}

/// The event a hook ran on, from Devin's "Ran hook: bash '…' session (session_start)".
pub fn hook_event(tool_call: &ToolCall) -> Option<String> {
    let rest = tool_call.title.trim().strip_prefix("Ran hook")?;
    let event = rest
        .rsplit_once('(')
        .map(|(_, event)| event.trim_end_matches(')').trim().to_string())
        .filter(|event| !event.is_empty() && !event.contains(char::is_whitespace));
    Some(event.unwrap_or_else(|| "hook".to_string()))
}

/// What a call typing into a command left running typed, for that command's output.
pub fn typed_input(tool_call: &ToolCall) -> Option<String> {
    let input = raw_input(tool_call)?;
    ["input", "text", "data", "keys"]
        .iter()
        .find_map(|key| input.get(*key).and_then(Value::as_str))
        .map(|text| text.trim_end_matches(['\n', '\r']).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(title: &str, kind: acp::ToolKind, input: Option<Value>) -> ToolCall {
        ToolCall {
            raw_input: input.map(|input| format!("```json\n{input}\n```")),
            ..ToolCall::new(
                acp::ToolCallId::new("call"),
                title.to_string(),
                kind,
                acp::ToolCallStatus::Completed,
            )
        }
    }

    #[test]
    fn takes_the_place_out_of_a_command() {
        let project = Path::new("/work/agentZ");
        let (command, place) = split_place(
            "cd \"/Users/ana/Library/Application Support/agentZ/pastures/agentZ/agentz-3e59b2\" && cargo test",
            Some(project),
        );
        assert_eq!(command, "cargo test");
        assert_eq!(place.as_deref(), Some("in agentz-3e59b2"));

        let (command, place) = split_place("cd /work/agentZ && git status", Some(project));
        assert_eq!((command.as_str(), place), ("git status", None));

        let (command, place) = split_place(
            "ssh -o UserKnownHostsFile=/tmp/known -o StrictHostKeyChecking=accept-new ubuntu@devin-linux.tail.ts.net 'cd ~/work && cargo build'",
            Some(project),
        );
        assert_eq!(command, "cd ~/work && cargo build");
        assert_eq!(place.as_deref(), Some("on devin-linux"));

        let (command, place) = split_place("ls -la", Some(project));
        assert_eq!((command.as_str(), place), ("ls -la", None));
    }

    /// Only a command that runs whole on the other machine is said to run there.
    #[test]
    fn an_ssh_with_more_after_it_stays_as_typed() {
        for typed in [
            "ssh devbox1 'cat log' | grep 'error'",
            "ssh one 'a' && ssh two 'b'",
            "ssh one \"a\"; echo \"b\"",
        ] {
            assert_eq!(split_place(typed, None), (typed.to_string(), None));
        }
        for (typed, command) in [
            (r#"ssh one "echo \"hi\"""#, r#"echo \"hi\""#),
            (r"ssh one 'echo it'\''s'", r"echo it'\''s"),
        ] {
            assert_eq!(
                split_place(typed, None),
                (command.to_string(), Some("on one".to_string()))
            );
        }
    }

    #[test]
    fn a_description_stands_for_the_command_and_a_script_counts_its_lines() {
        let tool_call = call(
            "python3 - <<'EOF'",
            acp::ToolKind::Execute,
            Some(serde_json::json!({
                "command": "python3 - <<'EOF'\nprint(1)\nprint(2)\nEOF",
                "description": "Print two numbers",
            })),
        );
        let command = command(&tool_call, None).expect("a command");
        assert_eq!(command.description.as_deref(), Some("Print two numbers"));
        assert_eq!(command.first_line(), "python3 - <<'EOF'");
        assert_eq!(command.more_lines(), 3);
    }

    #[test]
    fn devins_folder_is_the_place() {
        let tool_call = ToolCall {
            folder: Some("/pastures/agentZ/agentz-1feddda2".into()),
            ..call(
                "Ran git",
                acp::ToolKind::Execute,
                Some(serde_json::json!({"command": "git status"})),
            )
        };
        let command = command(&tool_call, Some(Path::new("/work/agentZ"))).expect("a command");
        assert_eq!(command.command, "git status");
        assert_eq!(command.place.as_deref(), Some("in agentz-1feddda2"));
    }

    #[test]
    fn reads_every_agents_output_and_exit_code() {
        assert_eq!(
            output_parts("```\nExit code 101\nerror: build failed\n```"),
            ("error: build failed".to_string(), Some(101))
        );
        assert_eq!(
            output_parts("Command exited with code 1.\r\n\r\nCommand output:\r\nno such file\r\n"),
            ("no such file".to_string(), Some(1))
        );
        assert_eq!(output_parts("```\nok\n```"), ("ok".to_string(), None));
        assert_eq!(output_parts("```live\nCompiling\n```").0, "Compiling");
        assert_eq!(
            shown_output("```\nExit code 1\n 10%\r100%\n\u{1b}[31merror\u{1b}[0m\n```"),
            "100%\nerror"
        );
    }

    #[test]
    fn grep_finding_nothing_is_a_soft_exit() {
        let command = |typed: &str| Command {
            typed: typed.into(),
            command: typed.into(),
            place: None,
            description: None,
            from_input: true,
        };
        assert!(command("rg -n foo src").is_soft_exit(1));
        assert!(!command("rg -n foo src").is_soft_exit(2));
        assert!(!command("cargo test").is_soft_exit(1));
    }

    #[test]
    fn hooks_drops_and_shell_reads_join_other_rows() {
        let hook = call(
            "Ran hook: bash '~/.config/hooks/state.sh' session (session_start)",
            acp::ToolKind::Execute,
            None,
        );
        assert_eq!(joined(&hook), Some(Joined::Hook));
        assert_eq!(hook_event(&hook).as_deref(), Some("session_start"));
        let failed_hook = ToolCall {
            status: acp::ToolCallStatus::Failed,
            ..hook
        };
        assert_eq!(joined(&failed_hook), None);

        let dropped = ToolCall {
            status: acp::ToolCallStatus::Failed,
            ..call("Terminal", acp::ToolKind::Execute, None)
        };
        assert_eq!(joined(&dropped), Some(Joined::Dropped));

        let read = ToolCall {
            tool_name: Some("get_output".into()),
            ..call(
                "Read shell",
                acp::ToolKind::Other,
                Some(serde_json::json!({"shell_id": "7941f6"})),
            )
        };
        assert_eq!(joined(&read), Some(Joined::ShellRead));
        assert_eq!(
            read_lines(&call(
                "Read lines 20-45 in crates/app/src/main.rs",
                acp::ToolKind::Execute,
                None
            )),
            Some(("crates/app/src/main.rs".into(), "lines 20–45".into()))
        );
    }
}
