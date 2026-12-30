//! Claude's Workflow tool, which runs a script of many agents ("ultracode"): what the script
//! says of itself, and how far it is, from what Claude Agent reports as it runs. Its adapter
//! writes that as Markdown (`workflow-progress.ts`): a summary, the last activity, what it used,
//! then each phase as a heading over its agents.

use std::rc::Rc;

use agentz_protocol::thread::ToolCall;
use serde_json::Value;
use ui::utils::capitalize;

use super::answer::{Block, Fact, Item, cut};
use super::row_parts::{ActionLabel, CallState, LabelPart};
use super::{raw_input, text_in};

/// How much of what an agent does now is shown.
const NOW: usize = 80;

#[derive(Debug, Default, PartialEq)]
pub(super) struct Workflow {
    name: Option<String>,
    description: Option<String>,
    phases: Vec<Phase>,
    /// "4,003 tokens · 2 tool calls · 1s".
    used: Option<String>,
    /// Its call says only that it was launched: ACP v1's ends there, the workflow at work.
    is_launch: bool,
}

#[derive(Debug, Default, PartialEq)]
struct Phase {
    title: String,
    agents: Vec<Agent>,
}

#[derive(Debug, PartialEq)]
struct Agent {
    name: String,
    state: AgentState,
    /// What it used, and what it does now.
    details: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AgentState {
    Running,
    Done,
    Failed,
}

impl Workflow {
    pub(super) fn of(tool_call: &ToolCall) -> Option<Self> {
        let title = tool_call.title.trim();
        let is_workflow = match tool_call.tool_name.as_deref() {
            Some(name) if !name.is_empty() => name == "Workflow",
            _ => title == "Workflow" || title.starts_with("Workflow: "),
        };
        if !is_workflow {
            return None;
        }
        let mut workflow = Self::in_script(tool_call);
        for text in &tool_call.text {
            workflow.read_progress(text);
        }
        if workflow.name.is_none() {
            workflow.name = title.strip_prefix("Workflow: ").map(String::from);
        }
        Some(workflow)
    }

    /// Its name, what it's for and its phases, from the `meta` its script begins with. A long
    /// script comes cut short, so it's read as text.
    fn in_script(tool_call: &ToolCall) -> Self {
        let input = raw_input(tool_call).unwrap_or(Value::Null);
        let script = text_in(input.get("script")).or_else(|| {
            let cut_short = tool_call.raw_input.as_deref()?;
            Some(cut_short.replace("\\n", "\n").replace("\\\"", "\""))
        });
        let meta = script.as_deref().and_then(|script| {
            let (_, meta) = script.split_once("export const meta")?;
            Some(meta.split_once("\n}").map_or(meta, |(meta, _)| meta))
        });
        let named = text_in(input.get("name"));
        let Some(meta) = meta else {
            return Self {
                name: named,
                ..Self::default()
            };
        };
        let (about, phases) = meta.split_once("phases:").unwrap_or((meta, ""));
        Self {
            name: quoted_after(about, "name:").map(|(name, _)| name).or(named),
            description: quoted_after(about, "description:").map(|(text, _)| text),
            phases: titles(phases)
                .into_iter()
                .map(|title| Phase {
                    title,
                    agents: Vec::new(),
                })
                .collect(),
            ..Self::default()
        }
    }

    fn read_progress(&mut self, text: &str) {
        for line in text.lines().map(str::trim) {
            if let Some(title) = line
                .strip_prefix("**")
                .and_then(|line| line.strip_suffix("**"))
            {
                // Those of the script stay, in their order; the report's go by them.
                match self.phases.iter().position(|phase| phase.title == title) {
                    Some(index) => {
                        let phase = self.phases.remove(index);
                        self.phases.push(phase);
                    }
                    None => self.phases.push(Phase {
                        title: title.to_string(),
                        agents: Vec::new(),
                    }),
                }
            } else if let Some(agent) = line.strip_prefix("- ").and_then(Agent::of) {
                match self.phases.last_mut() {
                    Some(phase) => phase.agents.push(agent),
                    None => self.phases.push(Phase {
                        title: String::new(),
                        agents: vec![agent],
                    }),
                }
            } else if line.starts_with("Workflow launched in background") {
                self.is_launch = true;
            } else if line.contains(" tokens · ") {
                self.used = Some(line.to_string());
            }
        }
    }

    fn agents(&self) -> impl Iterator<Item = &Agent> {
        self.phases.iter().flat_map(|phase| &phase.agents)
    }

    /// "Review · 5 of 9 agents done".
    fn progress(&self, state: CallState) -> Option<String> {
        let (all, done) = counts(self.agents());
        if all == 0 {
            return match self.phases.len() {
                0 | 1 => None,
                phases => Some(format!("{phases} phases")),
            };
        }
        let failed = self
            .agents()
            .filter(|agent| agent.state == AgentState::Failed)
            .count();
        let agents = if all == 1 { "agent" } else { "agents" };
        if state != CallState::Running {
            return Some(match failed {
                0 => format!("{all} {agents}"),
                failed => format!("{all} {agents}, {failed} failed"),
            });
        }
        let now = self.phases.iter().find(|phase| {
            let running = |agent: &Agent| agent.state == AgentState::Running;
            !phase.title.is_empty() && phase.agents.iter().any(running)
        });
        let done = format!("{done} of {all} {agents} done");
        Some(match now {
            Some(phase) => format!("{} · {done}", phase.title),
            None => done,
        })
    }

    pub(super) fn label(&self, tool_call: &ToolCall) -> ActionLabel {
        let state = CallState::of_call(tool_call);
        let verb = match state {
            CallState::Failed => "Run the workflow",
            CallState::Running => "Running the workflow",
            CallState::Done if self.is_launch => "Started the workflow",
            CallState::Done => "Ran the workflow",
        };
        let name = self.name.as_deref().map(|name| {
            // The script names it as a file: "december-26-backlog".
            match name.contains(' ') {
                true => name.to_string(),
                false => capitalize(&name.replace(['-', '_'], " ")),
            }
        });
        let mut parts = vec![LabelPart::Words(verb.to_string())];
        parts.extend(name.map(LabelPart::Name));
        ActionLabel {
            parts,
            detail: None,
            outcome: self.progress(state),
        }
    }

    /// What it's for and used, then each phase with its agents. Never the script.
    pub(super) fn blocks(&self) -> Vec<Block> {
        let mut blocks = Vec::new();
        let facts: Vec<Fact> = [("For", &self.description), ("Used", &self.used)]
            .into_iter()
            .filter_map(|(name, value)| Some(Fact::words(name, value.clone()?)))
            .collect();
        if !facts.is_empty() {
            blocks.push(Block::Facts(facts));
        }
        for phase in &self.phases {
            let (all, done) = counts(phase.agents.iter());
            let stands = match all {
                0 => "not started".to_string(),
                all if all == done => "done".to_string(),
                all => format!("{done} of {all} done"),
            };
            if !phase.title.is_empty() {
                blocks.push(Block::Words(format!("{} · {stands}", phase.title)));
            }
            if all > 0 {
                let items = phase.agents.iter().map(|agent| Item {
                    name: agent.name.clone(),
                    details: agent.details.clone(),
                });
                blocks.push(Block::Items(Rc::new(items.collect())));
            }
        }
        blocks
    }
}

/// How many there are, and how many are done with.
fn counts<'a>(agents: impl Iterator<Item = &'a Agent>) -> (usize, usize) {
    agents.fold((0, 0), |(all, done), agent| {
        (
            all + 1,
            done + usize::from(agent.state != AgentState::Running),
        )
    })
}

impl Agent {
    /// "two: done · 14,629 tokens · 0 tool calls · 1s", "three: running · Bash: echo 3".
    fn of(line: &str) -> Option<Self> {
        let mut parts = line.split(" · ");
        // The label may hold a colon itself ("look:merges").
        let (name, state) = parts.next()?.rsplit_once(": ")?;
        let (state, retried) = match state.split_once(" (attempt ") {
            Some((state, attempt)) => (state, Some(attempt.trim_end_matches(')'))),
            None => (state, None),
        };
        let kind = match state {
            "running" | "start" | "queued" | "pending" => AgentState::Running,
            "done" | "completed" => AgentState::Done,
            _ => AgentState::Failed,
        };
        let mut details = vec![match kind {
            AgentState::Running => "Working".to_string(),
            AgentState::Done => "Done".to_string(),
            AgentState::Failed => capitalize(state),
        }];
        details.extend(retried.map(|attempt| format!("try {attempt}")));
        details.extend(
            parts
                .filter(|part| !part.starts_with("0 "))
                .map(|part| cut(part, NOW)),
        );
        Some(Self {
            name: name.to_string(),
            state: kind,
            details: details.join(" · "),
        })
    }
}

/// The text in quotes after `key`, and what follows it.
fn quoted_after<'a>(text: &'a str, key: &str) -> Option<(String, &'a str)> {
    let rest = text[text.find(key)? + key.len()..].trim_start();
    let quote = rest
        .chars()
        .next()
        .filter(|quote| "'\"`".contains(*quote))?;
    let mut quoted = String::new();
    let mut escaped = false;
    for (index, character) in rest.char_indices().skip(1) {
        match character {
            _ if escaped => {
                quoted.push(character);
                escaped = false;
            }
            '\\' => escaped = true,
            _ if character == quote => {
                return Some((quoted, &rest[index + character.len_utf8()..]));
            }
            _ => quoted.push(character),
        }
    }
    None
}

fn titles(phases: &str) -> Vec<String> {
    let mut titles = Vec::new();
    let mut rest = phases;
    while let Some((title, after)) = quoted_after(rest, "title:") {
        titles.push(title);
        rest = after;
    }
    titles
}

#[cfg(test)]
mod tests {
    use agent_client_protocol::v1::schema as acp;
    use serde_json::json;

    use super::*;

    const SCRIPT: &str = "export const meta = {\n  name: 'final-look',\n  description: 'Last look, \
                          then each finding\\'s check',\n  phases: [\n    { title: 'Look', detail: \
                          'four' },\n    { title: \"Disprove\" },\n  ],\n}\nconst X = {title: 'no'}";

    fn call(title: &str, status: acp::ToolCallStatus, text: &str) -> ToolCall {
        let input = json!({"script": SCRIPT});
        ToolCall {
            text: vec![text.to_string()],
            raw_input: Some(format!("```json\n{input}\n```")),
            tool_name: Some("Workflow".to_string()),
            ..ToolCall::new(
                acp::ToolCallId::new("call"),
                title.to_string(),
                acp::ToolKind::Other,
                status,
            )
        }
    }

    fn row(call: &ToolCall) -> (String, Option<String>) {
        let label = Workflow::of(call).expect("a workflow").label(call);
        let words: Vec<String> = label
            .parts
            .iter()
            .map(|part| match part {
                LabelPart::Words(text)
                | LabelPart::Name(text)
                | LabelPart::Code(text)
                | LabelPart::Title(text) => text.clone(),
            })
            .collect();
        (words.join(" "), label.outcome)
    }

    fn sheet(call: &ToolCall) -> Vec<String> {
        let blocks = Workflow::of(call).expect("a workflow").blocks();
        let lines = blocks.iter().flat_map(|block| match block {
            Block::Facts(facts) => facts
                .iter()
                .map(|fact| format!("{}: {:?}", fact.name, fact.value))
                .collect(),
            Block::Words(words) => vec![words.clone()],
            Block::Items(items) => items
                .iter()
                .map(|item| format!("- {}: {}", item.name, item.details))
                .collect(),
            other => panic!("nothing else is shown: {other:?}"),
        });
        lines.collect()
    }

    #[test]
    fn a_running_workflow_says_how_far_it_is() {
        let progress = "Last look\n\nLast activity: Bash\n\n4,003 tokens · 2 tool calls · 61s\n\n\
                        **Look**\n- look:merges: done · 14,629 tokens · 0 tool calls · 1s\n\
                        - look:walk: running (attempt 2) · Bash: echo 3\n\n\
                        **Disprove**\n- not started";
        let call = call(
            "Workflow: Last look",
            acp::ToolCallStatus::InProgress,
            progress,
        );
        assert_eq!(
            row(&call),
            (
                "Running the workflow Final look".to_string(),
                Some("Look · 1 of 2 agents done".to_string())
            )
        );
        assert_eq!(
            sheet(&call),
            [
                "For: Words(\"Last look, then each finding's check\")",
                "Used: Words(\"4,003 tokens · 2 tool calls · 61s\")",
                "Look · 1 of 2 done",
                "- look:merges: Done · 14,629 tokens · 1s",
                "- look:walk: Working · try 2 · Bash: echo 3",
                "Disprove · not started",
            ]
        );
    }

    /// Before the first report there's only its script, which is never shown.
    #[test]
    fn a_workflow_that_just_started_shows_its_phases() {
        let started = "Workflow launched in background. Task ID: wz7vx0cqj";
        let call = call("Workflow", acp::ToolCallStatus::InProgress, started);
        assert_eq!(
            row(&call),
            (
                "Running the workflow Final look".to_string(),
                Some("2 phases".to_string())
            )
        );
        let launched = ToolCall {
            status: acp::ToolCallStatus::Completed,
            ..call.clone()
        };
        assert_eq!(row(&launched).0, "Started the workflow Final look");
        assert_eq!(sheet(&call).len(), 3);
        assert!(!sheet(&call).concat().contains("export const"));
    }

    #[test]
    fn a_script_cut_short_and_a_saved_workflow_have_their_names() {
        let mut cut = call("Workflow", acp::ToolCallStatus::Completed, "");
        let input = cut.raw_input.take().expect("an input");
        cut.raw_input = Some(input[..150].to_string());
        assert_eq!(row(&cut).0, "Ran the workflow Final look");

        let saved = ToolCall {
            raw_input: Some(json!({"name": "nightly checks"}).to_string()),
            ..call("Workflow", acp::ToolCallStatus::Completed, "")
        };
        assert_eq!(
            row(&saved),
            ("Ran the workflow nightly checks".to_string(), None)
        );
        let other = ToolCall {
            tool_name: Some("Bash".to_string()),
            ..call("Workflow: x", acp::ToolCallStatus::Completed, "")
        };
        assert_eq!(Workflow::of(&other), None);
    }
}
