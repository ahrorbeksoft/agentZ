//! Agent CLIs started again in their terminals after a restart ended them (herdr's deferred
//! agent resumes, `src/app/agent_resume.rs`): the session each workspace pane's and terminal
//! thread's agent runs is learned as agent detection sees it, and forgotten once the agent
//! exits; on the next start, the terminals whose agents were lost start again in their folders
//! with their resume commands, one at a time.

use std::collections::HashSet;
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};

use agentz_protocol::spaces::PaneContent;
use agentz_protocol::terminal::TerminalKey;
use util::ResultExt as _;

use crate::agent_resume::agent_files::{self, RunningAgent};
use crate::agent_resume::{self, AgentSession};
use crate::detect::{self, Agent};
use crate::server::{Input, Server};
use crate::terminals::TerminalSpawn;

/// herdr's `[session] startup_per_agent_delay_ms`: agents start this far apart, so they don't
/// all load at once.
const RESUME_SPACING: Duration = Duration::from_millis(100);
/// How long the shell is in front before the agent counts as exited. A machine shutting
/// down ends the agents before the server, which mustn't take that for the user quitting them.
const FORGET_AFTER: Duration = Duration::from_secs(5);
/// How long before detection first sees an agent it may have started, for the files it wrote.
const STARTED_BEFORE_SEEN: Duration = Duration::from_secs(10);

/// How often the session of an agent whose session isn't known yet is looked for again: it
/// may write its files only after it starts, or once it's first prompted.
const LOOK_UP_AGAIN: Duration = Duration::from_secs(2);

/// What a terminal's agent detection said last, for learning its session.
#[derive(Default)]
pub(super) struct AgentWatch {
    agent: Option<Agent>,
    since: Option<SystemTime>,
    looked_up_at: Option<Instant>,
    /// The session the agent runs was found.
    found: bool,
    /// Since when no agent has been in front: its shell, or nothing yet.
    left_at: Option<Instant>,
    forgotten: bool,
}

pub(super) enum WatchAction {
    /// Find the session the agent runs: it started, or its state changed, as it does when it
    /// begins a turn or ends one, writing its files.
    LookUp(RunningAgent),
    /// The agent exited a while ago: nothing to resume there anymore.
    Forget,
}

impl AgentWatch {
    pub(super) fn observe(
        &mut self,
        now: Instant,
        agent: Option<Agent>,
        state_changed: bool,
        process_group: Option<u32>,
        folder: Option<&PathBuf>,
    ) -> Option<WatchAction> {
        let Some(agent) = agent else {
            self.agent = None;
            let left_at = *self.left_at.get_or_insert(now);
            if !self.forgotten && now.duration_since(left_at) >= FORGET_AFTER {
                self.forgotten = true;
                return Some(WatchAction::Forget);
            }
            return None;
        };
        self.left_at = None;
        self.forgotten = false;
        let started = self.agent != Some(agent);
        if started {
            self.agent = Some(agent);
            self.since = Some(SystemTime::now() - STARTED_BEFORE_SEEN);
            self.found = false;
        }
        let look_again = !self.found
            && self
                .looked_up_at
                .is_some_and(|at| now.duration_since(at) >= LOOK_UP_AGAIN);
        if !started && !state_changed && !look_again {
            return None;
        }
        self.looked_up_at = Some(now);
        Some(WatchAction::LookUp(RunningAgent {
            agent,
            process_group: process_group?,
            folder: folder?.clone(),
            since: self.since?,
            claimed: Vec::new(),
            home: None,
        }))
    }
}

impl Server {
    /// Finds the session a terminal's agent runs, off the server's loop, and keeps it for a
    /// restart. One that can't be found keeps what was known, unless that was another agent's.
    pub(super) fn look_up_agent_session(&mut self, key: TerminalKey, mut running: RunningAgent) {
        let label = running.agent.label();
        running.claimed = self
            .terminals
            .sessions
            .iter()
            .filter(|(other, session)| *other != key && session.agent == label)
            .map(|(_, session)| session.session_id.clone())
            .collect();
        running.home = self.agent_cli_home.clone();
        self.spawn_then(
            async move {
                tokio::task::spawn_blocking(move || {
                    let session_id = agent_files::session_id(&running).or_else(|| {
                        let leader = detect::process::group_leader(running.process_group)?;
                        agent_resume::session_id_from_argv(running.agent, leader.argv.as_deref()?)
                    });
                    (running, session_id)
                })
                .await
            },
            move |server, result| {
                let Some((running, session_id)) = result.log_err() else {
                    return;
                };
                // Unless it ended meanwhile.
                let Some(terminal) = server
                    .terminals
                    .running
                    .get_mut(&key)
                    .filter(|terminal| terminal.agent_watch.agent == Some(running.agent))
                else {
                    return;
                };
                terminal.agent_watch.found |= session_id.is_some();
                match session_id {
                    Some(session_id) => server.terminals.sessions.set(
                        key,
                        AgentSession {
                            agent: label.to_string(),
                            folder: running.folder,
                            session_id,
                        },
                    ),
                    None => {
                        if server
                            .terminals
                            .sessions
                            .get(&key)
                            .is_some_and(|session| session.agent != label)
                        {
                            server.terminals.sessions.forget(&key);
                        }
                    }
                }
            },
        );
    }

    /// The terminals whose agents ran when the server before ended, still there and not handed
    /// over, to start again with them. A session that two terminals ran resumes in the first,
    /// as herdr dedupes its plans; the other comes back as a shell.
    pub(in crate::server) fn queue_agent_resumes(&mut self) {
        let mut resumed = HashSet::new();
        let mut pending = Vec::new();
        let mut gone = Vec::new();
        for (key, session) in self.terminals.sessions.iter() {
            // Handed over by the server before, still running.
            if self.terminals.running.contains_key(key) {
                continue;
            }
            let exists = match key {
                TerminalKey::Pane(pane) => self
                    .spaces
                    .pane(*pane)
                    .is_some_and(|pane| matches!(pane.content, PaneContent::Terminal(_))),
                TerminalKey::Thread(thread_id) => self
                    .projects
                    .thread(*thread_id)
                    .is_some_and(|thread| thread.terminal.is_some()),
                _ => false,
            };
            if exists && resumed.insert((&session.agent, &session.session_id)) {
                pending.push(key.clone());
            } else {
                gone.push(key.clone());
            }
        }
        for key in gone {
            self.terminals.sessions.forget(&key);
        }
        self.terminals.pending_resumes = pending.into();
    }

    pub(in crate::server) fn is_resume_pending(&self, key: &TerminalKey) -> bool {
        self.terminals.pending_resumes.contains(key)
    }

    /// Starts the next terminal whose agent resumes, then the one after a moment later.
    pub(in crate::server) fn start_next_agent_resume(&mut self) {
        let Some(key) = self.terminals.pending_resumes.front().cloned() else {
            return;
        };
        // Starting it takes it off the list, unless it can't start.
        self.ensure_terminal(&key).log_err();
        self.terminals
            .pending_resumes
            .retain(|pending| *pending != key);
        if self.terminals.pending_resumes.is_empty() {
            return;
        }
        let inputs = self.inputs.clone();
        self.runtime.spawn(async move {
            tokio::time::sleep(RESUME_SPACING).await;
            inputs
                .unbounded_send(Input::Run(Box::new(Server::start_next_agent_resume)))
                .ok();
        });
    }

    /// Makes a terminal about to start resume the agent it ran before the restart, if it's
    /// due to: in the agent's folder, running the resume command in place of the terminal's
    /// own, or else typed into its shell, as herdr does. Returns what to type.
    pub(super) fn take_agent_resume(
        &mut self,
        key: &TerminalKey,
        spawn: &mut TerminalSpawn,
    ) -> Option<String> {
        let index = self
            .terminals
            .pending_resumes
            .iter()
            .position(|pending| pending == key)?;
        self.terminals.pending_resumes.remove(index);
        let session = self.terminals.sessions.get(key)?;
        let command = session.resume_command()?;
        if !session.folder.is_dir() {
            log::info!(
                "not resuming {} in {}: the folder is gone",
                session.agent,
                session.folder.display()
            );
            return None;
        }
        log::info!("resuming {command} in {}", session.folder.display());
        spawn.cwd = session.folder.clone();
        let has_command = match key {
            TerminalKey::Pane(pane) => self.spaces.pane(*pane).is_some_and(|pane| {
                matches!(&pane.content, PaneContent::Terminal(terminal) if terminal.command.is_some())
            }),
            TerminalKey::Thread(thread_id) => self
                .projects
                .thread(*thread_id)
                .and_then(|thread| thread.terminal.as_ref())
                .is_some_and(|terminal| terminal.command.is_some()),
            _ => false,
        };
        if has_command {
            spawn.program = self.terminal_program(Some(command));
            return None;
        }
        Some(command)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_agent_is_forgotten_once_its_shell_stays_in_front() {
        let folder = PathBuf::from("/tmp");
        let start = Instant::now();
        let mut watch = AgentWatch::default();
        let mut observe = |at: Duration, agent, changed| {
            watch.observe(start + at, agent, changed, Some(7), Some(&folder))
        };
        assert!(matches!(
            observe(Duration::ZERO, Some(Agent::Claude), false),
            Some(WatchAction::LookUp(running)) if running.agent == Agent::Claude
        ));
        assert!(observe(Duration::from_secs(1), Some(Agent::Claude), false).is_none());
        // Each turn's start and end.
        assert!(matches!(
            observe(Duration::from_secs(2), Some(Agent::Claude), true),
            Some(WatchAction::LookUp(_))
        ));
        // Quit, and started again in a moment, as when it restarts itself.
        assert!(observe(Duration::from_secs(3), None, false).is_none());
        assert!(matches!(
            observe(Duration::from_secs(4), Some(Agent::Claude), false),
            Some(WatchAction::LookUp(_))
        ));
        assert!(observe(Duration::from_secs(5), None, false).is_none());
        assert!(observe(Duration::from_secs(9), None, false).is_none());
        assert!(matches!(
            observe(Duration::from_secs(10), None, false),
            Some(WatchAction::Forget)
        ));
        assert!(observe(Duration::from_secs(11), None, false).is_none());
    }
}
