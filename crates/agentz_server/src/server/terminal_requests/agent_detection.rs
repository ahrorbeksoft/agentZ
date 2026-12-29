//! Agent CLIs in terminals, as herdr detects them: which agent a terminal thread's terminal
//! runs, and what its screen says it's doing.

use std::path::Path;
use std::time::{Duration, Instant};

use agent_thread::TurnPoint;
use agentz_protocol::terminal::TerminalKey;
use projects::ThreadId;

use super::agent_resume::WatchAction;
use crate::detect::process::{ForegroundProcess, Foregrounds};
use crate::detect::{self, Agent, AgentState, AgentTracker, DetectionInput, ProcessObservation};
use crate::server::{Input, Server};
use crate::terminal_programs;

impl Server {
    pub(super) fn schedule_agent_detection(&mut self, wait: Duration) {
        if self.terminals.detection_scheduled {
            return;
        }
        self.terminals.detection_scheduled = true;
        let inputs = self.inputs.clone();
        self.runtime.spawn(async move {
            tokio::time::sleep(wait).await;
            inputs
                .unbounded_send(Input::Run(Box::new(Server::detect_terminal_agents)))
                .ok();
        });
    }

    /// Reads which agent each terminal thread's terminal runs and what its screen says, as
    /// herdr's detection loop does.
    fn detect_terminal_agents(&mut self) {
        self.terminals.detection_scheduled = false;
        let now = Instant::now();
        let mut published = Vec::new();
        // Terminal threads' and drawer terminals' whose foreground changed, and the program
        // now there unless it's the shell.
        let mut foregrounds: Vec<(TerminalKey, Option<ForegroundProcess>)> = Vec::new();
        // Terminal threads whose foreground moved to another folder.
        let mut folders = Vec::new();
        // Terminals whose agents' sessions to look up, and those whose agents exited.
        let mut session_lookups = Vec::new();
        let mut agents_exited = Vec::new();
        let mut next_tick: Option<Duration> = None;
        let in_front = Foregrounds::read(
            self.terminals
                .running
                .values()
                .map(|running| &running.terminal),
        );
        for (key, running) in &mut self.terminals.running {
            // A drawer's terminals aren't watched for agents, only for what runs in them.
            if matches!(
                key,
                TerminalKey::Drawer(_) | TerminalKey::DrawerTerminal { .. }
            ) {
                let group = if running.terminal.exit().is_some() {
                    None
                } else {
                    in_front.group(&running.terminal)
                };
                if group != running.foreground_group {
                    running.foreground_group = group;
                    foregrounds.push((key.clone(), foreground_program(group)));
                }
                if running.terminal.exit().is_none() {
                    let tick = detect::TICK_NO_AGENT;
                    next_tick = Some(next_tick.map_or(tick, |next| next.min(tick)));
                }
                continue;
            }
            let Some(tracker) = &mut running.tracker else {
                continue;
            };
            if running.terminal.exit().is_some() {
                if let Some(state) = tracker.exited() {
                    published.push((key.clone(), None, state));
                }
                if let TerminalKey::Thread(_) = key
                    && running.foreground_group.take().is_some()
                {
                    foregrounds.push((key.clone(), None));
                }
                continue;
            }
            let mut update = None;
            let process_group_id = in_front.group(&running.terminal);
            if let TerminalKey::Thread(_) = key
                && process_group_id != running.foreground_group
            {
                running.foreground_group = process_group_id;
                foregrounds.push((key.clone(), foreground_program(process_group_id)));
            }
            // The group's leader is the shell, or a program it started, which works where
            // the shell is.
            if let TerminalKey::Thread(thread_id) = key
                && let Some(folder) =
                    process_group_id.and_then(|group| in_front.folder(&running.terminal, group))
                && running.folder.as_ref() != Some(&folder)
            {
                running.folder = Some(folder.clone());
                folders.push((*thread_id, folder));
            }
            if tracker.should_probe(now, process_group_id) {
                let leader = process_group_id.and_then(detect::process::group_leader);
                let agent = leader.as_ref().and_then(Agent::of_process);
                // The shell may not be the terminal's own process (`login` starts it on
                // macOS), so it's known by name.
                let shell_in_foreground =
                    agent.is_none() && leader.as_ref().is_some_and(detect::is_shell);
                update = tracker.observe_process(
                    now,
                    ProcessObservation {
                        process_group_id,
                        shell_in_foreground,
                        agent,
                    },
                );
            }
            if let Some(agent) = tracker.agent()
                && tracker.should_scan(now, running.content)
            {
                let screen = running.terminal.detection_text();
                let detection = detect::detect(
                    agent,
                    DetectionInput {
                        screen: &screen,
                        osc_title: running.terminal.title().unwrap_or_default(),
                        osc_progress: "",
                    },
                );
                if let Some(state) = tracker.observe_screen(now, running.content, detection) {
                    update = Some(state);
                }
            }
            match running.agent_watch.observe(
                now,
                tracker.agent(),
                update.is_some(),
                process_group_id,
                running.folder.as_ref(),
            ) {
                Some(WatchAction::LookUp(agent)) => session_lookups.push((key.clone(), agent)),
                Some(WatchAction::Forget) => agents_exited.push(key.clone()),
                None => {}
            }
            if let Some(state) = update {
                published.push((key.clone(), tracker.agent(), state));
            }
            let tick = tracker.next_tick();
            next_tick = Some(next_tick.map_or(tick, |next| next.min(tick)));
        }
        for (key, leader) in foregrounds {
            let program = leader
                .as_ref()
                .map(|leader| leader.argv0.clone().unwrap_or_else(|| leader.name.clone()));
            match key {
                TerminalKey::Thread(thread_id) => {
                    // A thread started with a command runs it until it exits, whatever its
                    // shell shows in front.
                    let command = self
                        .projects
                        .thread(thread_id)
                        .and_then(|thread| thread.terminal.as_ref()?.command.clone());
                    self.projects
                        .set_terminal_command(thread_id, command.or(program));
                }
                TerminalKey::Drawer(_) | TerminalKey::DrawerTerminal { .. } => {
                    if let Some((thread_id, number)) = key.drawer_terminal() {
                        self.projects.set_drawer_command(thread_id, number, program);
                    }
                }
                TerminalKey::Agent { .. }
                | TerminalKey::Login(_)
                | TerminalKey::LongLivedLogin { .. } => {}
            }
        }
        for (thread_id, folder) in folders {
            self.refresh_terminal_folder(thread_id, folder.clone());
            // A shell is named after where it is; one started with a command keeps its name.
            let is_shell = self
                .projects
                .thread(thread_id)
                .and_then(|thread| thread.terminal.as_ref())
                .is_some_and(|terminal| terminal.command.is_none());
            if is_shell {
                self.projects
                    .rename_thread(thread_id, folder_title(&folder));
            }
        }
        for key in agents_exited {
            self.terminals.sessions.forget(&key);
        }
        for (key, agent) in session_lookups {
            self.look_up_agent_session(key, agent);
        }
        for (key, agent, state) in published {
            match key {
                TerminalKey::Thread(thread_id) => {
                    self.publish_terminal_agent(thread_id, agent, state)
                }
                TerminalKey::Drawer(_)
                | TerminalKey::DrawerTerminal { .. }
                | TerminalKey::Agent { .. }
                | TerminalKey::Login(_)
                | TerminalKey::LongLivedLogin { .. } => {}
            }
        }
        if let Some(next_tick) = next_tick {
            self.schedule_agent_detection(next_tick);
        }
    }

    /// A terminal thread's agent CLI, which makes it a thread rather than a shell, and its
    /// state as the thread's own: working, waiting for an answer as a permission request
    /// waits, or done once working ends.
    ///
    /// Its turns are checkpointed as an ACP thread's are, with the turns read from the screen:
    /// the baseline once the agent starts (or starts working), then each turn as working ends.
    pub(super) fn publish_terminal_agent(
        &mut self,
        thread_id: ThreadId,
        agent: Option<Agent>,
        state: AgentState,
    ) {
        let name = agent.map(|agent| {
            terminal_programs::label(agent.label())
                .unwrap_or(agent.label())
                .to_string()
        });
        let started = name.is_some() && self.projects.terminal_agent(thread_id).is_none();
        self.projects.set_terminal_agent(thread_id, name);
        self.projects
            .set_thread_blocked(thread_id, state == AgentState::Blocked);
        let working = matches!(state, AgentState::Working | AgentState::Blocked);
        let was_working = self.projects.is_thread_working(thread_id);
        if started || (working && !was_working) {
            self.take_terminal_checkpoint(thread_id, TurnPoint::Starting { message: None }, None);
        }
        if working {
            self.projects.set_thread_working(thread_id, true);
        } else if was_working {
            // Done once the turn's checkpoint is there, since the changes panel reloads then.
            self.take_terminal_checkpoint(
                thread_id,
                TurnPoint::Ended,
                Some(Box::new(move |server: &mut Server| {
                    if !server.is_terminal_agent_working(thread_id) {
                        server.projects.set_thread_working(thread_id, false);
                    }
                })),
            );
        }
    }

    /// What a terminal thread's agent CLI is doing now, if one runs there.
    pub(in crate::server) fn terminal_agent_state(
        &self,
        thread_id: ThreadId,
    ) -> Option<AgentState> {
        self.terminals
            .running
            .get(&TerminalKey::Thread(thread_id))
            .and_then(|running| running.tracker.as_ref()?.state())
    }

    /// Whether a terminal thread's agent CLI is working, or waiting for an answer, now.
    fn is_terminal_agent_working(&self, thread_id: ThreadId) -> bool {
        self.terminal_agent_state(thread_id)
            .is_some_and(|state| matches!(state, AgentState::Working | AgentState::Blocked))
    }

    /// Whether a command an agent started still runs (until the agent lets it go), or an agent
    /// CLI in a terminal thread works rather than waiting on the user.
    pub(in crate::server) fn terminal_agents_work(&self) -> bool {
        self.terminals
            .running
            .iter()
            .any(|(key, running)| match key {
                TerminalKey::Agent { .. } => !running.released && running.terminal.exit().is_none(),
                _ => running
                    .tracker
                    .as_ref()
                    .and_then(AgentTracker::state)
                    .is_some_and(|state| state == AgentState::Working),
            })
    }
}

/// A shell's name for its folder: `~` for home, else the folder's own name.
pub(in crate::server) fn folder_title(folder: &Path) -> String {
    if folder == util::paths::home_dir().as_path() {
        return "~".to_string();
    }
    folder.file_name().map_or_else(
        || folder.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

/// The program leading a terminal's foreground, unless that's the shell itself.
pub(super) fn foreground_program(group: Option<u32>) -> Option<ForegroundProcess> {
    group
        .and_then(detect::process::group_leader)
        .filter(|leader| !detect::is_shell(leader))
}
