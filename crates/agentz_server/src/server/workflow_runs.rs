//! The agents of a workflow one of the agents runs (Claude's Workflow tool, "ultracode"), as
//! subthreads like its other subagents': each opens its conversation and shows what it does
//! now, in the workflow's card (`agent_view/workflow_card.rs`). Claude Agent says little of them
//! over ACP, so the run's files are read as they're written ([`crate::workflow_files`]).

use std::path::{Path, PathBuf};
use std::time::Duration;

use agent_thread::{AgentThreadEvent, Subagent};
use projects::{TaskEnd, ThreadId, WorkflowAgent};
use util::ResultExt as _;

use super::Server;
#[cfg(unix)]
use crate::handoff::HandedOffWorkflow;
use crate::workflow_files::{RunReader, Step, run_folder};

/// How often a run's files are read.
const READ_EVERY: Duration = Duration::from_secs(1);

/// A workflow's run, followed until it's over or its agent stops.
struct Run {
    thread_id: ThreadId,
    /// The tool call that runs it.
    call: String,
    /// The agent's process, which the run ends with.
    agent: Option<u32>,
    reader: RunReader,
}

/// The session a run's agent has under its workflow's: no agent names one so.
fn session(folder: &Path, agent: &str) -> String {
    let run = folder.file_name().unwrap_or_default().to_string_lossy();
    format!("workflow:{run}:{agent}")
}

impl Server {
    /// Follows a workflow `call` just launched, whose agent says it writes it down in `folder`.
    pub(super) fn workflow_launched(&mut self, thread_id: ThreadId, call: String, folder: &Path) {
        let home = self.projects.thread(thread_id).and_then(|thread| {
            let agent_id = agentz_protocol::agents::AgentId::new(thread.agent_id.clone()?);
            self.account_home(&agent_id, thread.account?).ok()
        });
        let Some(folder) = home.and_then(|(_, home)| run_folder(folder, &home)) else {
            log::warn!("a workflow is written down outside its agent's home");
            return;
        };
        self.follow_workflow(thread_id, call, folder);
    }

    /// Goes on following the workflows of a thread whose agent the server before handed over.
    /// What it read of agents still at work is read again. `handed` are those it followed, one
    /// with no agent yet too, which no subthread names.
    #[cfg(unix)]
    pub(super) fn follow_workflows_again(
        &mut self,
        thread_id: ThreadId,
        handed: Vec<HandedOffWorkflow>,
    ) {
        let mut runs: Vec<(String, PathBuf)> = handed
            .into_iter()
            .map(|workflow| (workflow.call, workflow.folder))
            .collect();
        runs.extend(
            self.projects
                .subthreads(thread_id)
                .into_iter()
                .filter_map(|thread| thread.task.as_ref())
                .filter_map(|task| task.workflow.as_ref())
                .map(|workflow| (workflow.call.clone(), workflow.folder.clone())),
        );
        // One followed already is passed over.
        for (call, folder) in runs {
            self.follow_workflow(thread_id, call, folder);
        }
    }

    /// The thread's workflows followed now, for the server that takes its agent over.
    #[cfg(unix)]
    pub(super) fn followed_workflows(&self, thread_id: ThreadId) -> Vec<HandedOffWorkflow> {
        self.workflow_runs
            .iter()
            .filter(|(_, (thread, _))| *thread == thread_id)
            .map(|(folder, (_, call))| HandedOffWorkflow {
                call: call.clone(),
                folder: folder.clone(),
            })
            .collect()
    }

    fn follow_workflow(&mut self, thread_id: ThreadId, call: String, folder: PathBuf) {
        if self.workflow_runs.contains_key(&folder) {
            return;
        }
        self.workflow_runs
            .insert(folder.clone(), (thread_id, call.clone()));
        let mut reader = RunReader::new(folder);
        // Those it knows from before: a done one's conversation is kept, and one at work starts
        // over, as what was read of it isn't known.
        let known: Vec<(ThreadId, String, bool)> = self
            .projects
            .subthreads(thread_id)
            .into_iter()
            .filter_map(|thread| {
                let task = thread.task.as_ref()?;
                let session = task.agent_session.as_deref()?;
                let agent = session.strip_prefix(&session_prefix(reader.folder()))?;
                Some((thread.id, agent.to_string(), task.outcome.is_some()))
            })
            .collect();
        for (subthread, agent, is_done) in known {
            if is_done {
                reader.skip(agent);
            } else {
                self.start_subagent_over(subthread);
            }
        }
        let agent = self
            .threads
            .get(&thread_id)
            .and_then(|thread| thread.agent_pid());
        self.read_workflow(Run {
            thread_id,
            call,
            agent,
            reader,
        });
    }

    fn read_workflow(&self, run: Run) {
        self.spawn_then(
            async move {
                tokio::time::sleep(READ_EVERY).await;
                tokio::task::spawn_blocking(move || {
                    let mut run = run;
                    let read = run.reader.read();
                    (run, read)
                })
                .await
            },
            |server, read| {
                if let Some((run, (steps, is_over))) = read.log_err() {
                    server.workflow_read(run, steps, is_over);
                }
            },
        );
    }

    fn workflow_read(&mut self, run: Run, steps: Vec<Step>, is_over: bool) {
        for step in steps {
            self.workflow_step(&run, step);
        }
        let agent = self
            .threads
            .get(&run.thread_id)
            .and_then(|thread| thread.agent_pid());
        // The agent ran them.
        let has_stopped = agent.is_none() || agent != run.agent;
        if !is_over && !has_stopped {
            self.read_workflow(run);
            return;
        }
        self.workflow_runs.remove(run.reader.folder());
        let prefix = session_prefix(run.reader.folder());
        let left: Vec<ThreadId> = self
            .projects
            .subthreads(run.thread_id)
            .into_iter()
            .filter(|thread| {
                thread.task.as_ref().is_some_and(|task| {
                    task.outcome.is_none()
                        && task
                            .agent_session
                            .as_deref()
                            .is_some_and(|session| session.starts_with(&prefix))
                })
            })
            .map(|thread| thread.id)
            .collect();
        for subthread in left {
            self.end_subagent(subthread, TaskEnd::Interrupted, None);
        }
    }

    fn workflow_step(&mut self, run: &Run, step: Step) {
        let session = |agent: &str| session(run.reader.folder(), agent);
        let event = match step {
            Step::Started {
                agent,
                label,
                phase,
            } => {
                let session = session(&agent);
                // It has one from before the server was handed over.
                if self.subagent_thread(run.thread_id, &session).is_some() {
                    return;
                }
                let subagent = Subagent {
                    session,
                    parent_session: None,
                    name: label,
                    stoppable: false,
                };
                let workflow = WorkflowAgent {
                    call: run.call.clone(),
                    phase,
                    folder: run.reader.folder().to_path_buf(),
                };
                self.add_subagent_thread(run.thread_id, run.thread_id, &subagent, Some(workflow));
                return;
            }
            Step::Prompted { agent, prompt } => AgentThreadEvent::SubagentPrompted {
                session: session(&agent),
                prompt,
            },
            Step::Updated { agent, update } => AgentThreadEvent::SubagentUpdate {
                session: session(&agent),
                update,
            },
            Step::Ended { agent, end } => AgentThreadEvent::SubagentEnded {
                session: session(&agent),
                end,
            },
        };
        self.subagent_event(run.thread_id, event);
    }
}

/// What the sessions of a run's agents start with.
fn session_prefix(folder: &Path) -> String {
    session(folder, "")
}
