//! What Claude Code writes down of a workflow's run, read as it goes, as t3code reads it
//! (`workflowAgentTranscript.ts`): its agents report nothing over ACP but a line of text each.
//! A run's folder (`<session>/subagents/workflows/wf_…`) has a `journal.jsonl`, with a line as
//! each agent starts and another with its result, and each agent's conversation in
//! `agent-<id>.jsonl`. Once the run is over, `<session>/workflows/wf_….json` has how each ended.

mod transcript;

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{ErrorKind, Read as _, Seek as _, SeekFrom};
use std::path::{Component, Path, PathBuf};

use agent_client_protocol::v1::schema as acp;
use anyhow::{Context as _, Result};
use projects::TaskEnd;
use serde_json::Value;
use util::ResultExt as _;

use transcript::Transcript;

/// The most of a file read at once, so a long conversation comes in parts.
const PART: u64 = 8 * 1024 * 1024;

/// What happened in a run since it was last read, in order.
#[derive(Debug, PartialEq)]
pub(crate) enum Step {
    Started {
        agent: String,
        label: String,
        phase: String,
    },
    Prompted {
        agent: String,
        prompt: String,
    },
    Updated {
        agent: String,
        update: acp::SessionUpdate,
    },
    Ended {
        agent: String,
        end: TaskEnd,
    },
}

/// Follows a run's files.
pub(crate) struct RunReader {
    folder: PathBuf,
    journal: Tail,
    agents: BTreeMap<String, RunAgent>,
    /// The run was over when it was last read, and what was written last may still be read.
    was_over: bool,
}

struct RunAgent {
    /// What the script runs it for: one started again for the same takes its place.
    key: Option<String>,
    file: Tail,
    transcript: Transcript,
    /// Its result came, and the end of its conversation may still be on its way.
    ending: Option<Option<String>>,
    has_ended: bool,
}

/// `folder` if it's a run's, in the agent's own `home`: it's named in what the agent says.
pub(crate) fn run_folder(folder: &Path, home: &Path) -> Option<PathBuf> {
    let is_plain = folder
        .components()
        .all(|part| !matches!(part, Component::ParentDir | Component::CurDir));
    let is_run = folder.file_name()?.to_str()?.starts_with("wf_")
        && folder.parent()?.ends_with("subagents/workflows");
    let is_home = folder.starts_with(home)
        || home
            .canonicalize()
            .is_ok_and(|home| folder.starts_with(home));
    (is_plain && is_run && is_home).then(|| folder.to_path_buf())
}

impl RunReader {
    pub(crate) fn new(folder: PathBuf) -> Self {
        Self {
            journal: Tail::new(folder.join("journal.jsonl")),
            folder,
            agents: BTreeMap::new(),
            was_over: false,
        }
    }

    pub(crate) fn folder(&self) -> &Path {
        &self.folder
    }

    /// An agent that ended before, whose conversation needn't be read again.
    pub(crate) fn skip(&mut self, agent: String) {
        let mut skipped = self.agent(&agent, None);
        skipped.has_ended = true;
        self.agents.insert(agent, skipped);
    }

    /// What's new in the run, and whether it's over.
    pub(crate) fn read(&mut self) -> (Vec<Step>, bool) {
        let was_over = self.was_over;
        let mut steps = Vec::new();
        // An agent's result is told only once its conversation was read after it: the two
        // files aren't written together.
        for (agent, run_agent) in &mut self.agents {
            run_agent.read(agent, &mut steps);
            if run_agent.file.is_at_end
                && let Some(result) = run_agent.ending.take()
            {
                steps.extend(result.map(|result| Step::Updated {
                    agent: agent.clone(),
                    update: transcript::words(result),
                }));
                run_agent.has_ended = true;
                steps.push(Step::Ended {
                    agent: agent.clone(),
                    end: TaskEnd::Completed,
                });
            }
        }
        for line in self.journal.lines().log_err().unwrap_or_default() {
            self.journal_line(&line, &mut steps);
        }
        let is_read = self.journal.is_at_end
            && (self.agents.values()).all(|agent| agent.has_ended || agent.file.is_at_end);
        let is_over = was_over && is_read;
        if is_over {
            self.end_all(&mut steps);
        }
        self.was_over = was_over || self.summary().exists();
        (steps, is_over)
    }

    fn agent(&self, agent: &str, key: Option<String>) -> RunAgent {
        RunAgent {
            key,
            file: Tail::new(self.folder.join(format!("agent-{agent}.jsonl"))),
            transcript: Transcript::default(),
            ending: None,
            has_ended: false,
        }
    }

    fn journal_line(&mut self, line: &Value, steps: &mut Vec<Step>) {
        let text = |key: &str| line.get(key).and_then(Value::as_str).map(str::to_string);
        // It names a file.
        let is_id = |id: &String| {
            !id.is_empty()
                && id.chars().all(|character| {
                    character.is_ascii_alphanumeric() || matches!(character, '-' | '_')
                })
        };
        let Some(agent) = text("agentId").filter(is_id) else {
            return;
        };
        match text("type").as_deref() {
            Some("started") if !self.agents.contains_key(&agent) => {
                let key = text("key");
                // Another try at the same: the one before failed.
                for (failed, run_agent) in &mut self.agents {
                    if key.is_some() && run_agent.key == key && !run_agent.has_ended {
                        run_agent.has_ended = true;
                        steps.push(Step::Ended {
                            agent: failed.clone(),
                            end: TaskEnd::Failed,
                        });
                    }
                }
                self.agents.insert(agent.clone(), self.agent(&agent, key));
                steps.push(Step::Started {
                    label: text("label").unwrap_or_else(|| "Agent".to_string()),
                    phase: text("phase").unwrap_or_default(),
                    agent,
                });
            }
            Some("result") => {
                if let Some(run_agent) = self.agents.get_mut(&agent)
                    && !run_agent.has_ended
                {
                    // Its last words are the result, unless it gave one in fields.
                    run_agent.ending = Some(
                        line.get("result")
                            .filter(|result| !result.is_string())
                            .and_then(transcript::result_words),
                    );
                }
            }
            _ => {}
        }
    }

    /// Those the run left without a result.
    fn end_all(&mut self, steps: &mut Vec<Step>) {
        let summary: Value = std::fs::read(self.summary())
            .ok()
            .and_then(|summary| serde_json::from_slice(&summary).ok())
            .unwrap_or_default();
        let failed = |agent: &str| {
            let progress = summary.get("workflowProgress").and_then(Value::as_array);
            progress.into_iter().flatten().any(|entry| {
                entry.get("agentId").and_then(Value::as_str) == Some(agent)
                    && entry.get("state").and_then(Value::as_str) == Some("error")
            })
        };
        for (agent, run_agent) in &mut self.agents {
            if !std::mem::replace(&mut run_agent.has_ended, true) {
                let end = match (&run_agent.ending, failed(agent)) {
                    (Some(_), _) => TaskEnd::Completed,
                    (None, true) => TaskEnd::Failed,
                    (None, false) => TaskEnd::Cancelled,
                };
                steps.push(Step::Ended {
                    agent: agent.clone(),
                    end,
                });
            }
        }
    }

    /// Written once the run is over: `<session>/workflows/wf_….json`.
    fn summary(&self) -> PathBuf {
        let session = self.folder.ancestors().nth(3).unwrap_or(&self.folder);
        let mut name = self.folder.file_name().unwrap_or_default().to_os_string();
        name.push(".json");
        session.join("workflows").join(name)
    }
}

impl RunAgent {
    fn read(&mut self, agent: &str, steps: &mut Vec<Step>) {
        if self.has_ended {
            return;
        }
        for line in self.file.lines().log_err().unwrap_or_default() {
            for read in self.transcript.line(&line) {
                steps.push(match read {
                    transcript::Read::Prompt(prompt) => Step::Prompted {
                        agent: agent.to_string(),
                        prompt,
                    },
                    transcript::Read::Update(update) => Step::Updated {
                        agent: agent.to_string(),
                        update,
                    },
                });
            }
        }
    }
}

/// A file of JSON lines that grows.
struct Tail {
    path: PathBuf,
    offset: u64,
    /// The start of a line too long to read at once was left out, up to its end.
    in_long_line: bool,
    /// The last read left nothing behind.
    is_at_end: bool,
}

impl Tail {
    fn new(path: PathBuf) -> Self {
        Self {
            path,
            offset: 0,
            in_long_line: false,
            is_at_end: true,
        }
    }

    /// The next whole lines, those that are JSON: a part of them when there are many, with the
    /// rest for the next read.
    fn lines(&mut self) -> Result<Vec<Value>> {
        self.is_at_end = true;
        let mut file = match File::open(&self.path) {
            Ok(file) => file,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error).context(format!("opening {}", self.path.display())),
        };
        file.seek(SeekFrom::Start(self.offset))?;
        let mut part = Vec::new();
        file.take(PART).read_to_end(&mut part)?;
        self.is_at_end = (part.len() as u64) < PART;
        let Some(end) = part.iter().rposition(|byte| *byte == b'\n') else {
            if !self.is_at_end {
                self.offset += PART;
                self.in_long_line = true;
            }
            return Ok(Vec::new());
        };
        self.offset += end as u64 + 1;
        let skipped = usize::from(std::mem::take(&mut self.in_long_line));
        Ok(part[..end]
            .split(|byte| *byte == b'\n')
            .skip(skipped)
            .filter_map(|line| serde_json::from_slice(line).ok())
            .collect())
    }
}

#[cfg(test)]
mod tests;
