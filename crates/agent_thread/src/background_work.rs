//! What an agent on ACP v2 leaves running past its turn (`state_update`'s `background`), and
//! which of it the agent waits for. ACP lists the work but doesn't say whether the agent goes
//! on with it, so, as t3code does, a command holds the turn only once the agent marks it
//! awaited (`agentz_background_wait`), when it's a timer the agent set to check back or a
//! monitor it started, or when it's a command the agent waited on until a message sent into the
//! turn moved it here.

use std::collections::HashSet;
use std::time::SystemTime;

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::thread::{BackgroundTask, BackgroundTaskKind, Entry, ToolCall};
use serde_json::Value;

use crate::{AgentThread, BACKGROUND_RESULT_GRACE, MessageKind, error_message, subagent_card_id};

/// Claude Code's tool that runs a command and tells Claude of each line it prints.
const MONITOR_TOOL: &str = "Monitor";

/// What `agentz_background_wait` marked: the titles of the work it found, and the ids it
/// found nothing for. `running` is the titles of all it could have marked.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BackgroundWait {
    pub matched: Vec<String>,
    pub unmatched: Vec<String>,
    pub running: Vec<String>,
}

impl AgentThread {
    /// The agent listed what it left running (v2's `background`). Once the last of the work
    /// its turn waited for ended by itself while it's idle, it's due to go on with the result.
    pub(crate) fn background_reported(&mut self, items: &[Value]) {
        let previous = std::mem::take(&mut self.view.state.background_tasks);
        // What the user stopped brings no result to go on with.
        let held = previous
            .iter()
            .any(|task| task.holds_turn() && !task.stopping);
        let reported = reported_work(items);
        self.await_new_commands(&reported, &previous);
        let tasks: Vec<BackgroundTask> = reported
            .into_iter()
            .map(|work| self.background_task(work, &previous))
            .collect();
        let holds = tasks.iter().any(BackgroundTask::holds_turn);
        self.view.state.background_tasks = tasks;
        // Marks for work that ended are forgotten: a mark comes before the work is listed,
        // while its tool call still runs.
        let listed: HashSet<acp::ToolCallId> = self
            .view
            .state
            .background_tasks
            .iter()
            .filter_map(|task| task.tool_call_id.clone())
            .collect();
        let awaited = std::mem::take(&mut self.awaited_tool_calls);
        self.awaited_tool_calls = awaited
            .into_iter()
            .filter(|id| {
                listed.contains(id) || self.find_tool_call(id).is_some_and(ToolCall::is_running)
            })
            .collect();
        if held && !holds && !self.is_working() {
            self.expect_background_result();
        }
    }

    /// Marks awaited, as they're first listed, the commands the agent goes on with by itself:
    /// - What it watches with its Monitor tool, which tells it of each line (t3code marks those
    ///   too). The agent can't name one to `agentz_background_wait`: it isn't told its id.
    /// - Those a message sent into the turn just moved to the background: the agent ran them in
    ///   the foreground, for their results, and still goes on with those (t3code's 945ab375e).
    ///   Unmarked, the thread showed as done while its build ran.
    fn await_new_commands(&mut self, reported: &[ReportedWork], previous: &[BackgroundTask]) {
        for work in reported {
            let ReportedWork::ToolCall { id, shell: true } = work else {
                continue;
            };
            if previous
                .iter()
                .any(|task| task.tool_call_id.as_ref() == Some(id))
            {
                continue;
            }
            let monitors = self
                .find_tool_call(id)
                .is_some_and(|tool_call| tool_call.tool_name.as_deref() == Some(MONITOR_TOOL));
            if monitors {
                self.awaited_tool_calls.insert(id.clone());
                continue;
            }
            // The message waits still, or it was taken in as the command moved: Claude Code can
            // list the command after either.
            let mut has_message = self.has_message_to_take();
            for entry in self.view.entries.iter().rev() {
                match entry {
                    Entry::UserMessage(_) => has_message = true,
                    Entry::ToolCall(tool_call) if &tool_call.id == id => {
                        if has_message && runs_in_foreground(tool_call.raw_input.as_deref()) {
                            self.awaited_tool_calls.insert(id.clone());
                        }
                        break;
                    }
                    _ => {}
                }
            }
        }
    }

    fn background_task(&self, work: ReportedWork, previous: &[BackgroundTask]) -> BackgroundTask {
        let (id, kind, tool_call_id, reported_name) = match work {
            ReportedWork::ToolCall { id, shell } => {
                let kind = if shell {
                    BackgroundTaskKind::Shell
                } else {
                    BackgroundTaskKind::Task
                };
                (id.0.to_string(), kind, Some(id), None)
            }
            ReportedWork::Subagent { session } => {
                let card = subagent_card_id(&session);
                (session, BackgroundTaskKind::Subagent, Some(card), None)
            }
            ReportedWork::Other { id, name } => (id, BackgroundTaskKind::Task, None, name),
        };
        let tool_call = tool_call_id.as_ref().and_then(|id| self.find_tool_call(id));
        let before = previous.iter().find(|task| task.id.as_ref() == id);
        let fallback_name = match kind {
            BackgroundTaskKind::Shell => "Background command",
            BackgroundTaskKind::Subagent => "Subagent",
            BackgroundTaskKind::Task => "Background task",
        };
        let name = tool_call
            .map(|tool_call| tool_call.title.trim().to_string())
            .filter(|title| !title.is_empty())
            .or(reported_name)
            .unwrap_or_else(|| fallback_name.to_string());
        let awaited = self.is_awaited(kind, tool_call_id.as_ref(), tool_call);
        BackgroundTask {
            id: id.into(),
            name: name.into(),
            kind,
            awaited,
            // A subagent stops from its card.
            can_stop: kind != BackgroundTaskKind::Subagent
                && tool_call.is_some_and(|tool_call| tool_call.can_cancel),
            stopping: before.is_some_and(|task| task.stopping),
            started_at: before
                .map(|task| task.started_at)
                .or_else(|| tool_call.and_then(|tool_call| tool_call.started_at))
                .unwrap_or_else(SystemTime::now),
            tool_call_id,
        }
    }

    /// The agent marked it awaited, or it's a command that only sleeps: a timer the agent set
    /// to check back.
    fn is_awaited(
        &self,
        kind: BackgroundTaskKind,
        tool_call_id: Option<&acp::ToolCallId>,
        tool_call: Option<&ToolCall>,
    ) -> bool {
        tool_call_id.is_some_and(|id| self.awaited_tool_calls.contains(id))
            || (kind == BackgroundTaskKind::Shell
                && tool_call
                    .and_then(|tool_call| command_of(tool_call.raw_input.as_deref()))
                    .is_some_and(|command| is_sleep_timer(&command)))
    }

    pub(crate) fn find_tool_call(&self, id: &acp::ToolCallId) -> Option<&ToolCall> {
        self.view
            .entries
            .iter()
            .rev()
            .find_map(|entry| match entry {
                Entry::ToolCall(tool_call) if &tool_call.id == id => Some(tool_call),
                _ => None,
            })
    }

    fn expect_background_result(&mut self) {
        self.background_result_due = true;
        self.background_endings += 1;
        let ending = self.background_endings;
        self.spawn(async move {
            tokio::time::sleep(BACKGROUND_RESULT_GRACE).await;
            MessageKind::BackgroundResultOverdue(ending)
        });
    }

    /// The agent's work goes on past its turn: in the background, where its turn waits for
    /// it ([`BackgroundTask::holds_turn`]), or in what it goes on with once that ended.
    pub fn is_waiting(&self) -> bool {
        self.background_result_due
            || self
                .view
                .state
                .background_tasks
                .iter()
                .any(BackgroundTask::holds_turn)
    }

    /// The agent left anything running, a dev server too: its process must go on for it.
    pub fn has_background_work(&self) -> bool {
        self.background_result_due || !self.view.state.background_tasks.is_empty()
    }

    /// The agent says it waits for background work (`agentz_background_wait`), by ids it knows
    /// it by (its task id, which the tool call's input or output names, or the tool call's),
    /// or with none, for every command it left running. `waiting: false` takes the mark off.
    pub fn await_background(&mut self, ids: &[String], waiting: bool) -> BackgroundWait {
        let listed: HashSet<acp::ToolCallId> = self
            .view
            .state
            .background_tasks
            .iter()
            .filter(|task| task.kind != BackgroundTaskKind::Subagent)
            .filter_map(|task| task.tool_call_id.clone())
            .collect();
        let candidates: Vec<&ToolCall> = self
            .view
            .entries
            .iter()
            .filter_map(|entry| match entry {
                Entry::ToolCall(tool_call)
                    if tool_call.subthread.is_none()
                        && (listed.contains(&tool_call.id)
                            || (tool_call.is_running()
                                && tool_call.kind == acp::ToolKind::Execute)) =>
                {
                    Some(tool_call)
                }
                _ => None,
            })
            .collect();
        let mut wait = BackgroundWait {
            running: candidates
                .iter()
                .map(|tool_call| tool_call.title.clone())
                .collect(),
            ..BackgroundWait::default()
        };
        let mut chosen: Vec<(acp::ToolCallId, String)> = Vec::new();
        if ids.is_empty() {
            chosen.extend(
                candidates
                    .iter()
                    .map(|tool_call| (tool_call.id.clone(), tool_call.title.clone())),
            );
        }
        for id in ids {
            let found: Vec<&&ToolCall> = candidates
                .iter()
                .filter(|tool_call| names(tool_call, id))
                .collect();
            if found.is_empty() {
                wait.unmatched.push(id.clone());
            }
            chosen.extend(
                found
                    .into_iter()
                    .map(|tool_call| (tool_call.id.clone(), tool_call.title.clone())),
            );
        }
        for (id, title) in chosen {
            if waiting {
                self.awaited_tool_calls.insert(id);
            } else {
                self.awaited_tool_calls.remove(&id);
            }
            if !wait.matched.contains(&title) {
                wait.matched.push(title);
            }
        }
        let awaited: Vec<bool> = self
            .view
            .state
            .background_tasks
            .iter()
            .map(|task| {
                let tool_call = task
                    .tool_call_id
                    .as_ref()
                    .and_then(|id| self.find_tool_call(id));
                self.is_awaited(task.kind, task.tool_call_id.as_ref(), tool_call)
            })
            .collect();
        for (task, awaited) in self.view.state.background_tasks.iter_mut().zip(awaited) {
            task.awaited = awaited;
        }
        wait
    }

    /// Asks the agent to stop the background work its turn waits for, where it lets that be
    /// stopped. What it left running without waiting for (a dev server) goes on, as when a
    /// turn is stopped.
    pub fn stop_awaited_background(&mut self) {
        let awaited: Vec<BackgroundTask> = self
            .view
            .state
            .background_tasks
            .iter()
            .filter(|task| task.holds_turn() && !task.stopping)
            .cloned()
            .collect();
        for task in awaited {
            match (task.kind, task.tool_call_id) {
                (BackgroundTaskKind::Subagent, _) => self.stop_subagent(&task.id),
                (_, Some(tool_call_id)) => self.cancel_tool_call(&tool_call_id),
                (_, None) => {}
            }
        }
    }

    /// The agent's process is gone, and what it left running with it.
    pub(crate) fn clear_background(&mut self) {
        self.view.state.background_tasks.clear();
        self.awaited_tool_calls.clear();
        self.background_result_due = false;
    }

    /// Whether the agent lists the tool call as running in the background.
    pub(crate) fn runs_in_background(&self, id: &acp::ToolCallId) -> bool {
        self.view
            .state
            .background_tasks
            .iter()
            .any(|task| task.tool_call_id.as_ref() == Some(id))
    }

    /// Asked to stop: shown as stopping until the agent stops listing it.
    pub(crate) fn background_stopping(&mut self, id: &acp::ToolCallId) {
        for task in &mut self.view.state.background_tasks {
            if task.tool_call_id.as_ref() == Some(id) {
                task.stopping = true;
            }
        }
    }

    /// The agent didn't stop it: it runs on, and can be asked again. Work that ended meanwhile
    /// is off the list, with nothing to say of it.
    pub(crate) fn background_not_stopped(
        &mut self,
        id: &acp::ToolCallId,
        error: &agent_client_protocol::Error,
    ) {
        let error = error_message(error);
        log::warn!("the agent didn't cancel the tool call: {error}");
        let Some(task) = self
            .view
            .state
            .background_tasks
            .iter_mut()
            .find(|task| task.stopping && task.tool_call_id.as_ref() == Some(id))
        else {
            return;
        };
        task.stopping = false;
        let title = format!("Couldn't stop {}", task.name);
        self.show_notice(acp::NoticeSeverity::Error, title, Some(error));
    }
}

/// Whether the agent's id names the tool call: the one it gave the task as it started
/// ([`ToolCall::task_id`]), the call's own, or one in its title, input or output.
fn names(tool_call: &ToolCall, id: &str) -> bool {
    let id = id.trim();
    !id.is_empty()
        && (tool_call.task_id.as_deref() == Some(id)
            || tool_call.id.0.as_ref() == id
            || tool_call.title.contains(id)
            || tool_call
                .raw_input
                .as_deref()
                .is_some_and(|input| input.contains(id))
            || tool_call.text.iter().any(|text| text.contains(id)))
}

/// One item of v2's `background` list.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum ReportedWork {
    /// A command left running in its terminal (`shell`), or other work a tool call started:
    /// a watcher, a workflow, a scheduled wakeup.
    ToolCall { id: acp::ToolCallId, shell: bool },
    /// A subagent working in a session of its own.
    Subagent { session: String },
    /// Work of a kind ACP doesn't name yet, which still runs.
    Other { id: String, name: Option<String> },
}

/// The items of a `background` list. A terminal names its tool call as the translation found
/// it (`toolCallId`), or else by its own id, which is the tool call's for Claude Agent.
pub(crate) fn reported_work(items: &[Value]) -> Vec<ReportedWork> {
    items
        .iter()
        .filter_map(|item| {
            let field = |name: &str| item.get(name).and_then(Value::as_str);
            match field("type") {
                Some("terminal") => {
                    let id = field("toolCallId").or_else(|| field("terminalId"))?;
                    Some(ReportedWork::ToolCall {
                        id: acp::ToolCallId::new(id.to_string()),
                        shell: true,
                    })
                }
                Some("tool_call") => Some(ReportedWork::ToolCall {
                    id: acp::ToolCallId::new(field("toolCallId")?.to_string()),
                    shell: false,
                }),
                Some("subagent") => Some(ReportedWork::Subagent {
                    session: field("sessionId")?.to_string(),
                }),
                _ => Some(ReportedWork::Other {
                    id: item.to_string(),
                    name: field("title")
                        .or_else(|| field("description"))
                        .map(Into::into),
                }),
            }
        })
        .collect()
}

/// The command a tool call runs, from its input as the thread shows it (`raw_input`).
pub(crate) fn command_of(raw_input: Option<&str>) -> Option<String> {
    input_of(raw_input)?
        .get("command")?
        .as_str()
        .map(str::to_string)
}

/// Whether the agent ran a command to wait for it, rather than in the background itself.
fn runs_in_foreground(raw_input: Option<&str>) -> bool {
    input_of(raw_input).is_some_and(|input| {
        input.get("command").is_some()
            && input.get("run_in_background").and_then(Value::as_bool) != Some(true)
    })
}

fn input_of(raw_input: Option<&str>) -> Option<Value> {
    let json = raw_input?
        .strip_prefix("```json\n")
        .and_then(|rest| rest.strip_suffix("\n```"))?;
    serde_json::from_str(json).ok()
}

/// Whether a background command only sleeps for a while, then at most prints the time or a
/// note: a timer the agent set to check back, which it's woken for when it ends (t3code's
/// `isClaudeSleepTimer`). Any other step (`sleep 5 && npm run dev`) may never end.
pub(crate) fn is_sleep_timer(command: &str) -> bool {
    let Some(rest) = command.trim_start().strip_prefix("sleep") else {
        return false;
    };
    let Some(tail) = sleep_operands_end(rest) else {
        return false;
    };
    split_steps(tail).is_some_and(|steps| steps.iter().all(|step| is_report(step)))
}

/// What follows `sleep`'s durations, or `None` unless there's at least one and they end the
/// command or its first step.
fn sleep_operands_end(rest: &str) -> Option<&str> {
    let mut rest = rest;
    let mut operands = 0;
    loop {
        let trimmed = rest.trim_start_matches([' ', '\t']);
        if trimmed.len() == rest.len() && operands > 0 {
            break;
        }
        let Some(after) = duration_operand(trimmed) else {
            break;
        };
        if trimmed.len() == rest.len() {
            // A duration must be set apart from `sleep` by a space.
            return None;
        }
        operands += 1;
        rest = after;
    }
    if operands == 0 {
        return None;
    }
    let rest = rest.trim_start_matches([' ', '\t']);
    if rest.is_empty() {
        return Some("");
    }
    rest.strip_prefix("&&")
        .or_else(|| rest.strip_prefix(';'))
        .or_else(|| rest.strip_prefix('\n'))
}

/// A duration at the start of `text` (`5`, `1.5m`, `'30s'`, `"2m"`), and what follows it.
fn duration_operand(text: &str) -> Option<&str> {
    let (quote, body) = match text.chars().next()? {
        quote @ ('\'' | '"') => (Some(quote), &text[1..]),
        _ => (None, text),
    };
    let body_start = body.strip_prefix('.').unwrap_or(body);
    if !body_start.starts_with(|character: char| character.is_ascii_digit()) {
        return None;
    }
    let length = body
        .find(|character: char| !(character.is_ascii_alphanumeric() || "._".contains(character)))
        .unwrap_or(body.len());
    let after = &body[length..];
    match quote {
        Some(quote) => after.strip_prefix(quote),
        None => Some(after),
    }
}

/// The steps of the command after the sleep, split at unquoted `;`, `&&` and newlines. Gives up
/// on anything a report never needs that could run or hide another command: pipes, `||`, a
/// lone `&`, subshells, substitutions, `${…}`, `$'…'`, comments, and unbalanced quotes.
fn split_steps(tail: &str) -> Option<Vec<String>> {
    let characters: Vec<char> = tail.chars().collect();
    let mut steps = Vec::new();
    let mut step = String::new();
    let mut quote: Option<char> = None;
    let mut index = 0;
    while index < characters.len() {
        let character = characters[index];
        let next = characters.get(index + 1).copied();
        let previous = index.checked_sub(1).map(|previous| characters[previous]);
        index += 1;
        if quote == Some('\'') {
            if character == '\'' {
                quote = None;
            }
            step.push(character);
            continue;
        }
        if character == '\\' {
            step.push(character);
            step.push(next?);
            index += 1;
            continue;
        }
        if character == '`' || (character == '$' && next.is_some_and(|next| "({'\"".contains(next)))
        {
            return None;
        }
        if quote == Some('"') {
            if character == '"' {
                quote = None;
            }
            step.push(character);
            continue;
        }
        match character {
            '\'' | '"' => quote = Some(character),
            ';' | '\n' => {
                steps.push(std::mem::take(&mut step));
                continue;
            }
            '&' if next == Some('&') => {
                steps.push(std::mem::take(&mut step));
                index += 1;
                continue;
            }
            '&' if next != Some('>') && previous != Some('>') => return None,
            '|' | '(' | ')' | '<' | '#' => return None,
            _ => {}
        }
        step.push(character);
    }
    if quote.is_some() {
        return None;
    }
    steps.push(step);
    Some(steps)
}

/// A step that only reports: nothing, or `date`, `echo`, `printf`, `true` or `:`.
fn is_report(step: &str) -> bool {
    let step = step.trim_start_matches([' ', '\t']);
    if step.is_empty() {
        return true;
    }
    ["date", "echo", "printf", "true", ":"].iter().any(|word| {
        step.strip_prefix(word)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with([' ', '\t']))
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn reads_each_kind_of_item() {
        let items = [
            json!({"type": "terminal", "terminalId": "t1", "toolCallId": "call-1"}),
            json!({"type": "terminal", "terminalId": "toolu_2"}),
            json!({"type": "tool_call", "toolCallId": "call-3"}),
            json!({"type": "subagent", "sessionId": "child"}),
            json!({"type": "_cron", "title": "Nightly"}),
        ];
        assert_eq!(
            reported_work(&items),
            [
                ReportedWork::ToolCall {
                    id: acp::ToolCallId::new("call-1"),
                    shell: true
                },
                ReportedWork::ToolCall {
                    id: acp::ToolCallId::new("toolu_2"),
                    shell: true
                },
                ReportedWork::ToolCall {
                    id: acp::ToolCallId::new("call-3"),
                    shell: false
                },
                ReportedWork::Subagent {
                    session: "child".into()
                },
                ReportedWork::Other {
                    id: items[4].to_string(),
                    name: Some("Nightly".into())
                },
            ]
        );
    }

    #[test]
    fn reads_the_command_from_the_input() {
        let raw_input =
            "```json\n{\n  \"command\": \"sleep 30\",\n  \"run_in_background\": true\n}\n```";
        assert_eq!(command_of(Some(raw_input)).as_deref(), Some("sleep 30"));
        assert_eq!(command_of(Some("sleep 30")), None);
    }

    #[test]
    fn knows_a_timer_from_other_commands() {
        for timer in [
            "sleep 30",
            "sleep 1m 30s",
            "sleep 270 && echo done",
            "sleep '30s'; date",
            "  sleep 5\necho \"check the build\"",
            "sleep 60 && printf 'wake\\n' > /tmp/wake",
        ] {
            assert!(is_sleep_timer(timer), "{timer}");
        }
        for other in [
            "sleep 5 && npm run dev",
            "sleep",
            "sleep30",
            "sleep 5 | tee log",
            "sleep 5 & echo",
            "sleep 5 && echo $(whoami)",
            "sleep $DELAY",
            "sleep 5 && echo 'open",
            "cargo test",
            "sleep 5 # then",
        ] {
            assert!(!is_sleep_timer(other), "{other}");
        }
    }
}
