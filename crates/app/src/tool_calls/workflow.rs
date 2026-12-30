//! Claude's Workflow tool, which runs a script of many agents ("ultracode"): what the script
//! says of itself, and how far it is, from what Claude Agent reports as it runs. Its adapter
//! writes that as Markdown (`workflow-progress.ts`): a summary, the last activity, what it used,
//! then each phase as a heading over its agents.

use std::time::Duration;

use agentz_protocol::thread::ToolCall;
use serde_json::Value;
use ui::utils::capitalize;

use super::row_parts::{ActionLabel, CallState, LabelPart};
use super::{raw_input, text_in};
use crate::subthread_state::SubthreadState;
use crate::times::format_duration;

#[derive(Debug, Default, PartialEq)]
pub struct Workflow {
    name: Option<String>,
    pub description: Option<String>,
    pub phases: Vec<WorkflowPhase>,
    /// "4,003 tokens · 2 tool calls · 1s".
    used: Option<String>,
    /// Its call says only that it was launched: ACP v1's ends there, the workflow at work.
    is_launch: bool,
}

#[derive(Debug, Default, PartialEq)]
pub struct WorkflowPhase {
    pub title: String,
    pub agents: Vec<WorkflowAgent>,
}

#[derive(Debug, PartialEq)]
pub struct WorkflowAgent {
    pub name: String,
    state: AgentState,
    pub time: Option<Duration>,
    /// What it does now.
    pub now: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AgentState {
    Running,
    Done,
    Failed,
}

impl Workflow {
    pub fn of(tool_call: &ToolCall) -> Option<Self> {
        if !is_workflow(tool_call) {
            return None;
        }
        let title = tool_call.title.trim();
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
                .map(|title| WorkflowPhase {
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
                    None => self.phases.push(WorkflowPhase {
                        title: title.to_string(),
                        agents: Vec::new(),
                    }),
                }
            } else if let Some(agent) = line.strip_prefix("- ").and_then(WorkflowAgent::of) {
                match self.phases.last_mut() {
                    Some(phase) => phase.agents.push(agent),
                    None => self.phases.push(WorkflowPhase {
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

    fn agents(&self) -> impl Iterator<Item = &WorkflowAgent> {
        self.phases.iter().flat_map(|phase| &phase.agents)
    }

    /// Whether its call told of any agent.
    pub fn has_agents(&self) -> bool {
        self.agents().next().is_some()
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
            let running = |agent: &WorkflowAgent| agent.state == AgentState::Running;
            !phase.title.is_empty() && phase.agents.iter().any(running)
        });
        let done = format!("{done} of {all} {agents} done");
        Some(match now {
            Some(phase) => format!("{} · {done}", phase.title),
            None => done,
        })
    }

    /// Its name: the script gives it as a file's, "december-26-backlog".
    pub fn title(&self) -> String {
        match self.name.as_deref() {
            Some(name) if name.contains(' ') => name.to_string(),
            Some(name) => capitalize(&name.replace(['-', '_'], " ")),
            None => "Workflow".to_string(),
        }
    }

    /// "412,300 tokens · 96 tool calls · 6m 21s".
    pub fn used(&self) -> Option<String> {
        let (used, seconds) = self.used.as_deref()?.rsplit_once(" · ")?;
        let time = Duration::from_secs(seconds.strip_suffix('s')?.parse().ok()?);
        Some(format!("{used} · {}", format_duration(time)))
    }

    pub(super) fn label(&self, tool_call: &ToolCall) -> ActionLabel {
        let state = CallState::of_call(tool_call);
        let verb = match state {
            CallState::Failed => "Run the workflow",
            CallState::Running => "Running the workflow",
            CallState::Done if self.is_launch => "Started the workflow",
            CallState::Done => "Ran the workflow",
        };
        let mut parts = vec![LabelPart::Words(verb.to_string())];
        parts.extend(self.name.is_some().then(|| LabelPart::Name(self.title())));
        ActionLabel {
            parts,
            detail: None,
            outcome: self.progress(state),
        }
    }
}

/// Whether the call runs a workflow, known before its script is read.
pub fn is_workflow(tool_call: &ToolCall) -> bool {
    let title = tool_call.title.trim();
    match tool_call.tool_name.as_deref() {
        Some(name) if !name.is_empty() => name == "Workflow",
        _ => title == "Workflow" || title.starts_with("Workflow: "),
    }
}

/// How many there are, and how many are done with.
fn counts<'a>(agents: impl Iterator<Item = &'a WorkflowAgent>) -> (usize, usize) {
    agents.fold((0, 0), |(all, done), agent| {
        (
            all + 1,
            done + usize::from(agent.state != AgentState::Running),
        )
    })
}

impl WorkflowAgent {
    /// "two: done · 14,629 tokens · 0 tool calls · 1s", "three: running · Bash: echo 3".
    fn of(line: &str) -> Option<Self> {
        let mut parts = line.split(" · ");
        // The label may hold a colon itself ("look:merges").
        let (name, state) = parts.next()?.rsplit_once(": ")?;
        let state = state
            .split_once(" (attempt ")
            .map_or(state, |(state, _)| state);
        let kind = match state {
            "running" | "start" | "queued" | "pending" => AgentState::Running,
            "done" | "completed" => AgentState::Done,
            _ => AgentState::Failed,
        };
        let mut agent = Self {
            name: name.to_string(),
            state: kind,
            time: None,
            now: None,
        };
        for part in parts {
            if let Some(seconds) = part.strip_suffix('s').and_then(|part| part.parse().ok()) {
                agent.time = Some(Duration::from_secs(seconds));
            } else if !part.ends_with(" tokens") && !part.ends_with(" tool calls") {
                agent.now = Some(part.to_string());
            }
        }
        Some(agent)
    }

    /// How it stands, in a workflow that's still at work or over.
    pub fn state(&self, is_running: bool) -> SubthreadState {
        match self.state {
            AgentState::Running if is_running => SubthreadState::Working,
            AgentState::Running => SubthreadState::Stopped,
            AgentState::Done => SubthreadState::Completed,
            AgentState::Failed => SubthreadState::Failed,
        }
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

    /// Each phase with its agents: how each stands, for how long, and what it does now.
    fn agents(call: &ToolCall) -> Vec<(String, Vec<String>)> {
        let workflow = Workflow::of(call).expect("a workflow");
        let phases = workflow.phases.iter().map(|phase| {
            let agents = phase.agents.iter().map(|agent| {
                format!(
                    "{} {:?} {:?} {}",
                    agent.name,
                    agent.state(call.is_running()),
                    agent.time.map(|time| time.as_secs()),
                    agent.now.as_deref().unwrap_or("-"),
                )
            });
            (phase.title.clone(), agents.collect())
        });
        phases.collect()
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
            agents(&call),
            [
                (
                    "Look".to_string(),
                    vec![
                        "look:merges Completed Some(1) -".to_string(),
                        "look:walk Working None Bash: echo 3".to_string(),
                    ]
                ),
                ("Disprove".to_string(), Vec::new()),
            ]
        );
        let workflow = Workflow::of(&call).expect("a workflow");
        assert_eq!(
            workflow.used().as_deref(),
            Some("4,003 tokens · 2 tool calls · 1m 1s")
        );
        // Over, none of its agents is still at work.
        let over = ToolCall {
            status: acp::ToolCallStatus::Completed,
            ..call
        };
        assert!(agents(&over)[0].1[1].starts_with("look:walk Stopped"));
    }

    /// Before the first report there's only its script.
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
        assert_eq!(
            agents(&call),
            [
                ("Look".to_string(), Vec::new()),
                ("Disprove".to_string(), Vec::new())
            ]
        );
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
