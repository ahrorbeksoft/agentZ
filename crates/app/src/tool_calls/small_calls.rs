//! An agent's own small tools: loading a tool or a skill, stopping or watching a command,
//! messaging a subagent (`design/small-and-wide`, topics 9 A, 32 C and 34 B). Each reads as a
//! sentence and opens to a short sheet of facts; the ones that say nothing to the user are a
//! smaller, dimmer line.

use std::time::{Duration, SystemTime};

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::thread::ToolCall;
use serde_json::Value;
use ui::IconName;

use super::answer::{Block, Fact, FactValue, blocks, cut};
use super::json_words::words_of_key;
use super::known_tools::{Known, claude_tool, server_tool};
use super::mcp::{count_of, failure, is_identifier, request_lines, subject_in};
use super::row_parts::{ActionLabel, CallState, LabelPart};
use super::titles::antigravity_tool_name;
use super::tool_words::{ToolPhrase, words_of};
use super::{commands, json_in, raw_input, text_in};
use crate::times::{format_duration, format_moment};

/// What a small call refers to elsewhere in the conversation, for the app to look up.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reference {
    /// A command left running, by the id its agent gave it, and the command when the call
    /// names it itself.
    Task {
        id: String,
        command: Option<String>,
    },
    /// A subagent, by its id or its name.
    Agent(String),
    Skill(String),
}

/// What the app found of a call's [`Reference`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Referred {
    /// The command as its own row shows it.
    pub command: Option<String>,
    pub ran_for: Option<Duration>,
    pub last_line: Option<String>,
    /// The subagent's title.
    pub agent: Option<String>,
    /// What the skill is for.
    pub skill: Option<String>,
}

/// One of an agent's small tools, whatever its agent calls it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tool {
    LoadTools,
    Stop,
    /// Reading how something left running is doing.
    Check,
    Message,
    Watch,
    Skill,
    ListTools,
    ListAgents,
    /// One whose name says little, in words of its own ([`super::known_tools`]).
    Known,
    /// Any other, by its name's words.
    Named,
}

pub(super) struct SmallCall {
    tool: Tool,
    name: String,
    input: Value,
}

/// Codex's JavaScript tool comes by its bare name too.
fn known(name: &str, input: &Value) -> Option<Known> {
    claude_tool(name, input).or_else(|| match name {
        "js" => server_tool("", name, input),
        _ => None,
    })
}

/// Until when a watcher runs, and that it ends with its command.
const EXPIRY: &str = "expires in ";
/// The longest answer shown as a fact's value; a longer one is shown as the text it is.
const ANSWER: usize = 400;

impl SmallCall {
    pub(super) fn of(tool_call: &ToolCall) -> Option<Self> {
        let title = tool_call.title.trim();
        let given = tool_call.tool_name.as_deref().unwrap_or_default();
        let name = if given.is_empty() || given.starts_with("mcp__") {
            antigravity_tool_name(title).unwrap_or(title)
        } else {
            given
        };
        let tool = match name {
            "ToolSearch" => Tool::LoadTools,
            "TaskStop" => Tool::Stop,
            "TaskOutput" | "AgentOutputTool" | "McpTaskCheck" => Tool::Check,
            "manage_task" => Tool::Check,
            "SendMessage" => Tool::Message,
            "Monitor" => Tool::Watch,
            "Skill" | "skill" => Tool::Skill,
            "ListMcpTools" | "mcp_list_tools" => Tool::ListTools,
            "ListAgents" => Tool::ListAgents,
            // Its agent titles it "Wake up in 270s: …"; with `stop` it ends the wakeups, which
            // only the title says.
            "ScheduleWakeup" => {
                let input = raw_input(tool_call).unwrap_or(Value::Null);
                if input.get("stop").and_then(Value::as_bool) == Some(true) {
                    return None;
                }
                Tool::Named
            }
            _ if title.starts_with("Load skill") || title.starts_with("Invoked skill ") => {
                Tool::Skill
            }
            _ if title.starts_with("Listed MCP tools") => Tool::ListTools,
            _ if known(name, &raw_input(tool_call).unwrap_or(Value::Null)).is_some() => Tool::Known,
            // A tool ACP says no more of than its name.
            _ if matches!(tool_call.kind, acp::ToolKind::Other)
                && tool_call.diffs.is_empty()
                && tool_call.terminals.is_empty()
                && (name == title || antigravity_tool_name(title) == Some(name))
                && is_identifier(name)
                && words_of(name).len() > 1 =>
            {
                Tool::Named
            }
            _ => return None,
        };
        let input = raw_input(tool_call).unwrap_or(Value::Null);
        let action = text_in(input.get("Action")).unwrap_or_default();
        let tool = match action.to_lowercase().as_str() {
            "stop" | "kill" | "cancel" | "terminate" if name == "manage_task" => Tool::Stop,
            _ => tool,
        };
        Some(Self {
            tool,
            name: name.to_string(),
            input,
        })
    }

    fn field(&self, keys: &[&str]) -> Option<String> {
        keys.iter().find_map(|key| text_in(self.input.get(*key)))
    }

    /// Whether the call says nothing to the user, so its row is a smaller, dimmer line.
    pub(super) fn is_quiet(&self) -> bool {
        matches!(
            self.tool,
            Tool::LoadTools | Tool::Check | Tool::ListTools | Tool::ListAgents
        ) || matches!(
            self.name.as_str(),
            "ScheduleWakeup" | "CronList" | "TaskList" | "TaskGet"
        )
    }

    pub(super) fn icon(&self) -> IconName {
        match self.tool {
            Tool::LoadTools | Tool::ListTools => IconName::Blocks,
            Tool::Stop => IconName::Stop,
            Tool::Message => IconName::Thread,
            Tool::Watch | Tool::Check => IconName::Activity,
            Tool::Skill => IconName::Book,
            Tool::ListAgents => IconName::Bot,
            Tool::Known | Tool::Named => IconName::Wrench,
        }
    }

    pub(super) fn reference(&self, tool_call: &ToolCall) -> Option<Reference> {
        match self.tool {
            Tool::Stop | Tool::Check => {
                let answer = answer(tool_call);
                let id = self
                    .field(&["task_id", "TaskId", "taskId", "shell_id", "agentId", "id"])
                    .or_else(|| text_in(answer.as_ref()?.get("task_id")))?;
                Some(Reference::Task {
                    id,
                    command: answer.and_then(|answer| text_in(answer.get("command"))),
                })
            }
            Tool::Message => self
                .field(&["to", "recipient", "agent"])
                .or_else(|| {
                    let answer = answer(tool_call)?;
                    let pin = answer.get("pin")?;
                    text_in(pin.get("name")).or_else(|| text_in(pin.get("id")))
                })
                .map(Reference::Agent),
            Tool::Skill => self.skill(tool_call).map(Reference::Skill),
            _ => None,
        }
    }

    fn skill(&self, tool_call: &ToolCall) -> Option<String> {
        self.field(&["skill", "name"]).or_else(|| {
            let title = tool_call.title.trim();
            ["Load skill: ", "Invoked skill "]
                .iter()
                .find_map(|prefix| title.strip_prefix(prefix))
                .map(str::to_string)
        })
    }

    pub(super) fn label(&self, tool_call: &ToolCall, referred: &Referred) -> ActionLabel {
        // Claude Agent ends a watcher's call as failed when its turn ends, though it started.
        let state = match CallState::of_call(tool_call) {
            CallState::Failed if watcher_id(tool_call).is_some() => CallState::Done,
            state => state,
        };
        let verb = |verbs: [&str; 3]| {
            LabelPart::Words(
                match state {
                    CallState::Failed => verbs[0],
                    CallState::Running => verbs[1],
                    CallState::Done => verbs[2],
                }
                .to_string(),
            )
        };
        let mut outcome = None;
        let parts = match self.tool {
            Tool::LoadTools => {
                let asked = self.asked_tools();
                let found = found_tools(tool_call);
                let names = if found.is_empty() { &asked } else { &found };
                if names.is_empty() {
                    if state == CallState::Done {
                        outcome = Some(count_of(0, "tools"));
                    }
                    let mut parts = vec![verb([
                        "Look for tools",
                        "Looking for tools",
                        "Looked for tools",
                    ])];
                    parts.extend(self.field(&["query"]).map(LabelPart::Name));
                    parts
                } else {
                    vec![
                        verb(if names.len() == 1 {
                            ["Load tool", "Loading tool", "Loaded tool"]
                        } else {
                            ["Load tools", "Loading tools", "Loaded tools"]
                        }),
                        LabelPart::Code(names.join(", ")),
                    ]
                }
            }
            Tool::Stop => {
                outcome = referred
                    .ran_for
                    .map(|ran| format!("ran {}", format_duration(ran)));
                vec![
                    verb(["Stop", "Stopping", "Stopped"]),
                    self.task(tool_call, referred),
                ]
            }
            Tool::Check => {
                let waits = self.input.get("block").and_then(Value::as_bool) == Some(true);
                if waits && state == CallState::Done {
                    outcome = tool_call
                        .duration
                        .filter(|duration| duration.as_secs() > 0)
                        .map(format_duration);
                }
                vec![
                    verb(if waits {
                        ["Wait for", "Waiting for", "Waited for"]
                    } else {
                        ["Check on", "Checking on", "Checked on"]
                    }),
                    self.task(tool_call, referred),
                ]
            }
            Tool::Message => {
                let to = self.recipient(tool_call, referred);
                let summary = self
                    .field(&["summary", "message", "content"])
                    .and_then(|message| first_line(&message));
                let to = to.unwrap_or_else(|| "a subagent".to_string());
                vec![
                    verb(["Message", "Messaging", "Messaged"]),
                    LabelPart::Name(match summary {
                        Some(summary) => format!("{to}: {}", uncapitalized(&summary)),
                        None => to,
                    }),
                ]
            }
            Tool::Watch => {
                if state != CallState::Failed {
                    outcome = until(tool_call, &self.input).map(|until| {
                        format!("until {}", format_moment(until, crate::clock::now()))
                    });
                }
                let watched = self
                    .field(&["description"])
                    .map(LabelPart::Name)
                    .or_else(|| self.field(&["command"]).map(LabelPart::Code));
                vec![
                    // It goes on once the call that started it is done.
                    verb(["Watch", "Watching", "Watching"]),
                    watched.unwrap_or_else(|| LabelPart::Name("a command".to_string())),
                ]
            }
            Tool::Skill => vec![
                verb(["Load skill", "Loading skill", "Loaded skill"]),
                LabelPart::Code(self.skill(tool_call).unwrap_or_default()),
            ],
            Tool::ListTools => {
                let server = self.server(tool_call);
                vec![
                    verb([
                        "List the tools of",
                        "Listing the tools of",
                        "Listed the tools of",
                    ]),
                    LabelPart::Name(server.unwrap_or_else(|| "an MCP server".to_string())),
                ]
            }
            Tool::ListAgents => vec![verb([
                "List the agents",
                "Listing the agents",
                "Listed the agents",
            ])],
            Tool::Known => known(&self.name, &self.input)
                .map(|known| known.parts(state))
                .unwrap_or_default(),
            Tool::Named => {
                let phrase = ToolPhrase::of(&self.name, "");
                let subject = subject_in(&self.input);
                let mut parts = vec![LabelPart::Words(phrase.words(state, subject.is_some()))];
                parts.extend(subject);
                parts
            }
        };
        if state == CallState::Failed {
            outcome = failure(tool_call);
        }
        ActionLabel {
            parts,
            detail: None,
            outcome,
        }
    }

    pub(super) fn blocks(&self, tool_call: &ToolCall, referred: &Referred) -> Vec<Block> {
        if CallState::of_call(tool_call) == CallState::Failed && watcher_id(tool_call).is_none() {
            return blocks(&tool_call.text);
        }
        let mut facts = Vec::new();
        let mut rest = Vec::new();
        match self.tool {
            Tool::LoadTools => {
                let asked = self.asked_tools();
                let found = found_tools(tool_call);
                if asked.is_empty() {
                    facts.extend(
                        self.field(&["query"])
                            .map(|query| Fact::words("Asked for", query)),
                    );
                } else {
                    facts.push(Fact::code("Asked for", asked.join(", ")));
                }
                if !tool_call.is_running() {
                    let has_all =
                        !asked.is_empty() && asked.iter().all(|name| found.contains(name));
                    facts.push(match found.len() {
                        0 => Fact::words("Found", "Nothing"),
                        2 if has_all => Fact::words("Found", "Both"),
                        count if has_all && count > 2 => {
                            Fact::words("Found", format!("All {count}"))
                        }
                        _ => Fact::code("Found", found.join(", ")),
                    });
                }
            }
            Tool::Stop | Tool::Check => {
                match self.task(tool_call, referred) {
                    LabelPart::Code(command) => facts.push(Fact::code("Command", command)),
                    _ => facts.extend(
                        self.field(&["task_id", "TaskId", "shell_id"])
                            .map(|id| Fact::code("Task", id)),
                    ),
                }
                facts.extend(
                    referred
                        .ran_for
                        .map(|ran| Fact::words("Ran for", format_duration(ran))),
                );
                facts.extend(
                    referred
                        .last_line
                        .clone()
                        .map(|line| Fact::code("Last line", line)),
                );
                if self.tool == Tool::Check {
                    rest = blocks(&tool_call.text);
                }
            }
            Tool::Message => {
                let is_known = referred.agent.is_some();
                facts.extend(self.recipient(tool_call, referred).map(|to| {
                    Fact::words(
                        "To",
                        if is_known {
                            format!("{to}, a subagent")
                        } else {
                            to
                        },
                    )
                }));
                facts.extend(
                    self.field(&["message", "content", "summary"])
                        .map(|message| Fact::words("Message", message)),
                );
                // Without the message the agent sent, what the tool said of it is all there is.
                if self.input.get("message").is_none() {
                    facts.extend(
                        answer(tool_call)
                            .and_then(|answer| text_in(answer.get("message")))
                            .map(|said| Fact::words("Answer", said)),
                    );
                }
            }
            Tool::Watch => {
                facts.extend(
                    self.field(&["command"])
                        .map(|command| Fact::code("Watching", command)),
                );
                facts.push(match until(tool_call, &self.input) {
                    Some(until) => Fact::words(
                        "Until",
                        format!(
                            "{}, or when it ends",
                            format_moment(until, crate::clock::now())
                        ),
                    ),
                    None => Fact::words("Until", "It ends"),
                });
            }
            Tool::Skill => {
                facts.extend(
                    self.skill(tool_call)
                        .map(|skill| Fact::code("Skill", skill)),
                );
                facts.extend(
                    self.field(&["args", "arguments"])
                        .map(|arguments| Fact::words("Asked for", arguments)),
                );
                facts.extend(
                    referred
                        .skill
                        .clone()
                        .map(|description| Fact::words("For", description)),
                );
                facts.extend(skill_file(tool_call).map(|file| Fact::code("File", file)));
            }
            Tool::ListTools => {
                facts.extend(
                    self.server(tool_call)
                        .map(|server| Fact::words("Server", server)),
                );
                let tools = listed_tools(tool_call);
                if tools.is_empty() {
                    rest = blocks(&tool_call.text);
                } else {
                    facts.push(Fact::code("Tools", tools.join(", ")));
                }
            }
            Tool::ListAgents | Tool::Known | Tool::Named => {
                facts.extend(request_lines(&self.input).into_iter().map(|line| Fact {
                    name: words_of_key(line.name.as_deref().unwrap_or("query")),
                    value: FactValue::Words(cut(&line.value, 10 * ANSWER)),
                }));
                rest = blocks(&tool_call.text);
                if let [Block::Words(answer)] = rest.as_slice()
                    && answer.chars().count() <= ANSWER
                    && !facts.is_empty()
                {
                    facts.push(Fact::words("Answer", answer.clone()));
                    rest.clear();
                }
            }
        }
        (!facts.is_empty())
            .then_some(Block::Facts(facts))
            .into_iter()
            .chain(rest)
            .collect()
    }

    /// The command a call stops or reads, as the user saw it run.
    fn task(&self, tool_call: &ToolCall, referred: &Referred) -> LabelPart {
        let command = referred.command.clone().or_else(|| {
            let typed = text_in(answer(tool_call)?.get("command"))?;
            Some(commands::split_place(&typed, None).0)
        });
        match command.as_deref().and_then(first_line) {
            Some(command) => LabelPart::Code(command),
            None => match &referred.agent {
                Some(agent) => LabelPart::Name(agent.clone()),
                None => LabelPart::Name("a background task".to_string()),
            },
        }
    }

    fn recipient(&self, tool_call: &ToolCall, referred: &Referred) -> Option<String> {
        referred.agent.clone().or_else(|| {
            let Reference::Agent(to) = self.reference(tool_call)? else {
                return None;
            };
            // An id names nobody.
            let is_id = to.len() >= 6
                && to.chars().any(|character| character.is_ascii_digit())
                && to.chars().all(|character| character.is_ascii_hexdigit());
            (!is_id).then_some(to)
        })
    }

    fn server(&self, tool_call: &ToolCall) -> Option<String> {
        self.field(&["server_name", "server", "ServerName"])
            .or_else(|| {
                let title = tool_call.title.trim();
                title
                    .strip_prefix("Listed MCP tools for ")
                    .map(str::to_string)
            })
    }

    /// The tools a `select:` search asked for by name.
    fn asked_tools(&self) -> Vec<String> {
        self.field(&["query"])
            .and_then(|query| {
                let names = query.strip_prefix("select:")?;
                Some(names.split(',').map(short_tool).collect())
            })
            .unwrap_or_default()
    }
}

/// The tools a search says it found: "Tool: Monitor" a line.
fn found_tools(tool_call: &ToolCall) -> Vec<String> {
    let mut found = Vec::new();
    for line in tool_call.text.iter().flat_map(|text| text.lines()) {
        let line = line.trim();
        if let Some(name) = line.strip_prefix("Tool: ") {
            found.push(short_tool(name));
        } else if let Some(names) = line.strip_prefix("Tools found: ")
            && names != "none"
        {
            found.extend(names.split(',').map(short_tool));
        }
    }
    found
}

/// An MCP tool as "linear/create_issue"; the agent's own by its name.
fn short_tool(name: &str) -> String {
    let name = name.trim();
    match name
        .strip_prefix("mcp__")
        .and_then(|rest| rest.split_once("__"))
    {
        Some((server, tool)) => format!("{server}/{tool}"),
        None => name.to_string(),
    }
}

/// The tools an MCP server's list names: "- `create_issue`" a line.
fn listed_tools(tool_call: &ToolCall) -> Vec<String> {
    tool_call
        .text
        .iter()
        .flat_map(|text| text.lines())
        .filter_map(|line| {
            let name = line.trim().strip_prefix("- `")?.split('`').next()?;
            Some(name.to_string())
        })
        .collect()
}

fn answer(tool_call: &ToolCall) -> Option<Value> {
    tool_call.text.iter().find_map(|text| json_in(text))
}

/// "Monitor started (task b3n8w1rtz, expires in 30m unless …": the watcher's id.
fn watcher_id(tool_call: &ToolCall) -> Option<String> {
    tool_call.text.iter().find_map(|text| {
        let rest = text.trim().strip_prefix("Monitor started (task ")?;
        let id = rest.split([',', ')', ' ']).next()?;
        (!id.is_empty()).then(|| id.to_string())
    })
}

/// When a watcher stops by itself: as it said when it started, or as it was asked to.
fn until(tool_call: &ToolCall, input: &Value) -> Option<SystemTime> {
    let started = tool_call.started_at?;
    let said = tool_call.text.iter().find_map(|text| {
        let (_, rest) = text.split_once(EXPIRY)?;
        parse_duration(rest.split_whitespace().next()?)
    });
    let is_persistent = input.get("persistent").and_then(Value::as_bool) == Some(true);
    let asked = input
        .get("timeout_ms")
        .and_then(Value::as_u64)
        .filter(|_| !is_persistent)
        .map(Duration::from_millis);
    started.checked_add(said.or(asked)?)
}

/// "30m", "1h30m", "45s".
fn parse_duration(text: &str) -> Option<Duration> {
    let mut seconds = 0;
    let mut number = String::new();
    for character in text.trim_end_matches([',', '.', ';']).chars() {
        if character.is_ascii_digit() {
            number.push(character);
            continue;
        }
        let count: u64 = std::mem::take(&mut number).parse().ok()?;
        seconds += count
            * match character {
                's' => 1,
                'm' => 60,
                'h' => 3_600,
                'd' => 86_400,
                _ => return None,
            };
    }
    (seconds > 0 && number.is_empty()).then(|| Duration::from_secs(seconds))
}

/// "Base directory for this skill: /…/frontend-design", which Claude Code's skills start with.
fn skill_file(tool_call: &ToolCall) -> Option<String> {
    tool_call.text.iter().find_map(|text| {
        let (_, rest) = text.split_once("Base directory for this skill: ")?;
        let folder = rest.lines().next()?.trim().trim_end_matches('/');
        (!folder.is_empty()).then(|| format!("{folder}/SKILL.md"))
    })
}

fn first_line(text: &str) -> Option<String> {
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(str::to_string)
}

/// A message's start after a name and a colon, but "I" and names all in capitals stay.
fn uncapitalized(text: &str) -> String {
    let mut characters = text.chars();
    match (characters.next(), text.chars().nth(1)) {
        (Some(first), Some(second)) if first.is_uppercase() && second.is_lowercase() => {
            first.to_lowercase().chain(characters).collect()
        }
        _ => text.to_string(),
    }
}

#[cfg(test)]
mod tests;
