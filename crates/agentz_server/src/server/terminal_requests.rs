//! The server's terminals: starting them for threads, applying clients' input, and streaming
//! screens to the clients watching (herdr's "surface interest"), at most once a frame.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::terminal::TerminalKey;
use agentz_protocol::{ConnectionId, ErrorResponse, Event, Request, Response, ServerMessage};
use alacritty_terminal::event::Event as AlacEvent;
use anyhow::{Context as _, Result, anyhow};
use futures::channel::mpsc;
use projects::ThreadId;

use super::{ClientId, Input, Server, send_to};
use crate::agent_resume::AgentSessions;
use crate::detect::process::Foregrounds;
use crate::detect::{self, AgentState, AgentTracker};
use crate::terminals::{Terminal, TerminalSize, TerminalSpawn, frame_changes};
#[cfg(unix)]
use crate::workspace_shells::SavedTerminalKey;

mod agent_detection;
mod agent_resume;
mod agent_terminals;
mod drawer_terminals;
mod folders;

pub(super) use agent_detection::folder_title;
use agent_resume::AgentWatch;
use folders::CheckpointJob;
pub(super) use folders::home_relative;

/// Screens are sent at most this often, however fast the output.
const FRAME_INTERVAL: Duration = Duration::from_millis(16);
/// A terminal thread's output counts as activity at most this often: a busy terminal
/// shouldn't save the threads on every frame.
const TERMINAL_ACTIVITY_INTERVAL: Duration = Duration::from_secs(10);
/// How long after a resize or focus change a terminal's output counts as a redraw.
const TERMINAL_REDRAW_GRACE: Duration = Duration::from_secs(1);

pub(super) struct RunningTerminal {
    /// Tells this run's events from an earlier run's, after a restart.
    serial: u64,
    pub(super) terminal: Terminal,
    /// For an agent's terminal: how much output `terminal/output` returns.
    output_byte_limit: Option<usize>,
    /// The agent released it. It stays for the user to look at, as ACP asks, but the agent
    /// can't use it anymore.
    released: bool,
    /// Counts the screen's changes, so agent detection only rereads a changed screen.
    content: u64,
    /// For a terminal thread's terminal: the agent CLI running in it and its state.
    /// A thread's drawer isn't watched.
    tracker: Option<AgentTracker>,
    /// For a terminal thread: the process group last in front, to look up what runs there
    /// only when it changes.
    foreground_group: Option<u32>,
    /// When the terminal's output last counted as its thread's activity.
    activity_recorded_at: Option<Instant>,
    /// Until when output is the program redrawing for a resize or a focus change, which
    /// isn't activity.
    redraw_until: Option<Instant>,
    /// For a terminal thread: the folder last seen in front, which names a shell.
    pub(super) folder: Option<PathBuf>,
    /// For a terminal thread's terminal: its agent, to learn the session it runs.
    agent_watch: AgentWatch,
}

impl RunningTerminal {
    /// A terminal that nothing has been seen of yet, in its run `serial`.
    fn new(serial: u64, terminal: Terminal, key: &TerminalKey) -> Self {
        let tracker = match key {
            TerminalKey::Thread(_) => Some(AgentTracker::default()),
            TerminalKey::Drawer(_)
            | TerminalKey::DrawerTerminal { .. }
            | TerminalKey::Agent { .. }
            | TerminalKey::Login(_)
            | TerminalKey::LongLivedLogin { .. } => None,
        };
        Self {
            serial,
            terminal,
            output_byte_limit: None,
            released: false,
            content: 0,
            tracker,
            foreground_group: None,
            activity_recorded_at: None,
            redraw_until: None,
            folder: None,
            agent_watch: AgentWatch::default(),
        }
    }
}

/// The server's terminal bookkeeping.
#[derive(Default)]
pub(super) struct Terminals {
    pub(super) running: HashMap<TerminalKey, RunningTerminal>,
    /// The method each [`TerminalKey::Login`] terminal runs.
    logins: HashMap<ConnectionId, acp::AuthMethodId>,
    next_serial: u64,
    /// The last theme colors a client sent, for terminals started later.
    pub(super) palette: Option<Vec<[u8; 3]>>,
    /// The highest number each thread's drawer terminals had since it last had none, so one
    /// that ended while others run doesn't lend its number to the next: clients that show it
    /// would take the new one for it.
    highest_numbers: HashMap<ThreadId, u32>,
    /// Terminals whose screens may have changed since they were last sent.
    dirty: Vec<TerminalKey>,
    frames_sent_at: Option<Instant>,
    tick_scheduled: bool,
    detection_scheduled: bool,
    /// Takes each terminal thread's checkpoints one after another, so a turn's end follows its
    /// start. Not one for all: a finished agent CLI shows as working until its checkpoint is
    /// taken, which would then wait for another thread's large folder. Started with a thread's
    /// first.
    checkpoint_queues: HashMap<ThreadId, mpsc::UnboundedSender<CheckpointJob>>,
    /// The session each terminal thread's agent CLI runs, to resume it after a
    /// restart ([`crate::agent_resume`]).
    pub(super) sessions: AgentSessions,
    /// The terminals to start again with their agents, after the server before ended.
    pending_resumes: VecDeque<TerminalKey>,
}

impl Terminals {
    pub(super) fn new(sessions: AgentSessions) -> Self {
        Self {
            sessions,
            ..Self::default()
        }
    }
}

impl Server {
    pub(super) fn terminal_request(
        &mut self,
        client: ClientId,
        request: Request,
    ) -> Result<Response> {
        match request {
            Request::StartTerminal(thread_id) => self
                .start_drawer_terminal(thread_id)
                .map(Response::TerminalStarted),
            Request::UnsubscribeTerminal(key) => {
                self.client(client)?.terminals.remove(&key);
                Ok(Response::Ok)
            }
            Request::TerminalInput { terminal, input } => {
                if let agentz_protocol::terminal::TerminalInput::Palette(palette) = &input {
                    self.terminals.palette = Some(palette.clone());
                }
                let running = self
                    .terminals
                    .running
                    .get_mut(&terminal)
                    .context("the terminal isn't running")?;
                // Opening or focusing a thread resizes its terminal or tells the program, and
                // the program redraws; that isn't the thread doing something.
                if matches!(
                    input,
                    agentz_protocol::terminal::TerminalInput::Resize { .. }
                        | agentz_protocol::terminal::TerminalInput::Focus(_)
                ) {
                    running.redraw_until = Some(Instant::now() + TERMINAL_REDRAW_GRACE);
                }
                let changed = running.terminal.input(input);
                if changed {
                    self.terminal_changed(terminal);
                }
                Ok(Response::Ok)
            }
            Request::TerminalSelectionText(key) => Ok(Response::Message(
                self.terminal(&key)?.selection_text().unwrap_or_default(),
            )),
            Request::FindInTerminal { terminal, query } => Ok(Response::TerminalMatches(
                self.terminal(&terminal)?.find(&query),
            )),
            Request::RestartTerminal(key) => {
                let spawn = match self.terminal_spawn(&key) {
                    Ok(spawn) => spawn,
                    // An agent's terminal runs what the agent asked for.
                    Err(_) => self.terminal(&key)?.spawn().clone(),
                };
                let size = self.terminal(&key).map(Terminal::size).unwrap_or_default();
                self.start_terminal(key, spawn, size)?;
                Ok(Response::Ok)
            }
            Request::CloseTerminal(key) => {
                self.close_terminal(&key);
                Ok(Response::Ok)
            }
            request => Err(anyhow!("not a terminal request: {request:?}")),
        }
    }

    /// Answers with the terminal's screen, starting it if it isn't running. Its changes since
    /// go to the client after the answer: one that came before would be lost, as the client has
    /// no screen yet to put it on. The program writes meanwhile, on its own thread.
    pub(super) fn subscribe_terminal(&mut self, client: ClientId, id: u64, key: TerminalKey) {
        let started = self
            .client(client)
            .map(|_| ())
            .and_then(|()| self.ensure_terminal(&key));
        // What starting it changed goes first, as before any answer.
        self.send_changes();
        let frame = started
            .and_then(|()| Ok(self.terminal(&key)?.frame()))
            .and_then(|frame| {
                self.client(client)?.terminals.insert(key, frame.clone());
                Ok(Response::TerminalFrame(frame))
            });
        let result = frame.map_err(|error| ErrorResponse {
            message: format!("{error:#}"),
        });
        self.send(client, ServerMessage::Response { id, result });
    }

    fn terminal(&self, key: &TerminalKey) -> Result<&Terminal> {
        self.terminals
            .running
            .get(key)
            .map(|running| &running.terminal)
            .context("the terminal isn't running")
    }

    /// Starts a thread's terminal or drawer if it isn't running. Agents' terminals only start
    /// when the agent asks.
    pub(super) fn ensure_terminal(&mut self, key: &TerminalKey) -> Result<()> {
        if self.terminals.running.contains_key(key) {
            return Ok(());
        }
        let mut spawn = self.terminal_spawn(key)?;
        let typed = self.take_agent_resume(key, &mut spawn);
        self.start_terminal(key.clone(), spawn, TerminalSize::default())?;
        if let Some(command) = typed
            && let Some(running) = self.terminals.running.get(key)
        {
            running.terminal.write(format!("{command}\r").into_bytes());
        }
        Ok(())
    }

    /// What a thread's terminal or drawer runs.
    fn terminal_spawn(&self, key: &TerminalKey) -> Result<TerminalSpawn> {
        let thread_id = match key {
            TerminalKey::Thread(thread_id)
            | TerminalKey::Drawer(thread_id)
            | TerminalKey::DrawerTerminal { thread_id, .. } => *thread_id,
            TerminalKey::Agent { .. } => {
                return Err(anyhow!("an agent's terminal starts when the agent asks"));
            }
            TerminalKey::Login(_) => {
                return Err(anyhow!(
                    "a login terminal starts when a login method is chosen"
                ));
            }
            TerminalKey::LongLivedLogin { .. } => {
                return Err(anyhow!(
                    "a long-lived login's terminal starts when the account first syncs"
                ));
            }
        };
        if let Some(reason) = self.shut_by_move(thread_id) {
            return Err(anyhow!(reason));
        }
        let thread = self.projects.thread(thread_id).context("no such thread")?;
        let terminal = match key {
            TerminalKey::Thread(_) => Some(
                thread
                    .terminal
                    .as_ref()
                    .context("this thread runs an agent, not a terminal")?,
            ),
            _ => None,
        };
        let command = terminal.and_then(|terminal| terminal.command.clone());
        Ok(TerminalSpawn {
            program: self.terminal_program(command),
            cwd: self
                .projects
                .thread_folder(thread_id)
                .context("no such project")?,
            env: self.terminal_env(Some(thread_id)),
            env_remove: Vec::new(),
        })
    }

    /// The shell, or the shell running `command`. A plain shell is the one chosen in Settings
    /// › General › Shell, if any; a command runs with the default rule, as agents' do.
    pub(super) fn terminal_program(
        &self,
        command: Option<String>,
    ) -> Option<(String, Vec<String>)> {
        if self.terminal_shell.is_none()
            && command.is_none()
            && let Some(shell) = self.chosen_terminal_shell()
        {
            let program = shell.path.to_string_lossy().into_owned();
            #[cfg(windows)]
            let program = Self::windows_shell_program(&program);
            return Some((program, shell.args.clone()));
        }
        match (&self.terminal_shell, command) {
            #[cfg(unix)]
            (Some(shell), None) => Some((shell.clone(), Vec::new())),
            #[cfg(windows)]
            (Some(shell), None) => Some((Self::windows_shell_program(shell), Vec::new())),
            #[cfg(unix)]
            (Some(shell), Some(command)) => Some((shell.clone(), vec!["-c".into(), command])),
            #[cfg(windows)]
            (Some(shell), Some(command)) => {
                let kind = util::shell::ShellKind::new(shell, true);
                Some((
                    Self::windows_shell_program(shell),
                    kind.args_for_shell(false, command),
                ))
            }
            #[cfg(unix)]
            (None, None) => None,
            // Alacritty's own Windows default is plain `powershell`; make decision 9 A's
            // pwsh-then-PowerShell-then-ComSpec lookup explicit instead.
            #[cfg(windows)]
            (None, None) => Some((
                Self::windows_shell_program(&util::shell::get_system_shell()),
                Vec::new(),
            )),
            // A login, interactive shell, so the command finds what the user's shell setup puts
            // on `PATH` (Zed loads its environment the same way). Windows has no login shell:
            // its system shell runs the command directly.
            #[cfg(unix)]
            (None, Some(command)) => Some((
                util::shell::get_system_shell(),
                vec!["-l".into(), "-i".into(), "-c".into(), command],
            )),
            #[cfg(windows)]
            (None, Some(command)) => {
                let shell = util::shell::get_system_shell();
                let kind = util::shell::ShellKind::new(&shell, true);
                Some((
                    Self::windows_shell_program(&shell),
                    kind.args_for_shell(false, command),
                ))
            }
        }
    }

    /// Alacritty builds ConPTY's command line itself and quotes only the arguments, so a shell
    /// path with spaces, as PowerShell 7's Program Files path, has to arrive quoted.
    #[cfg(windows)]
    fn windows_shell_program(shell: &str) -> String {
        if shell.contains(' ') && !shell.starts_with('"') {
            format!("\"{shell}\"")
        } else {
            shell.to_string()
        }
    }

    /// herdr's `HERDR_*` variables, so the CLI run in the terminal knows its thread.
    pub(super) fn terminal_env(&self, thread_id: Option<ThreadId>) -> HashMap<String, String> {
        let mut env = HashMap::new();
        if let Some(control) = &self.agent_control {
            env.insert(
                "AGENTZ_BIN_PATH".to_string(),
                control.executable.to_string_lossy().into_owned(),
            );
            env.insert(
                "AGENTZ_SOCKET".to_string(),
                control.socket.to_string_lossy().into_owned(),
            );
            if let Some(thread_id) = thread_id {
                env.insert("AGENTZ_THREAD_ID".to_string(), thread_id.0.to_string());
            }
        }
        env
    }

    /// Starts `spawn` under `key`, replacing whatever ran there.
    pub(super) fn start_terminal(
        &mut self,
        key: TerminalKey,
        spawn: TerminalSpawn,
        size: TerminalSize,
    ) -> Result<()> {
        if self.handing_off {
            return Err(anyhow!("the server is being updated"));
        }
        let serial = self.terminals.next_serial;
        self.terminals.next_serial += 1;
        let terminal = Terminal::start(
            spawn,
            size,
            self.terminals.palette.clone(),
            self.terminal_events(&key, serial),
        )?;
        let output_byte_limit = self
            .terminals
            .running
            .get(&key)
            .and_then(|running| running.output_byte_limit);
        // Whatever ran before is gone with its terminal.
        if let TerminalKey::Thread(thread_id) = key {
            self.publish_terminal_agent(thread_id, None, AgentState::Unknown);
        }
        self.terminals.running.insert(
            key.clone(),
            RunningTerminal {
                output_byte_limit,
                ..RunningTerminal::new(serial, terminal, &key)
            },
        );
        self.drawer_terminal_started(&key);
        self.terminal_changed(key);
        self.schedule_agent_detection(detect::TICK_NO_AGENT);
        Ok(())
    }

    /// Passes a terminal's events from its run `serial` on to the server.
    fn terminal_events(
        &self,
        key: &TerminalKey,
        serial: u64,
    ) -> Arc<dyn Fn(AlacEvent) + Send + Sync> {
        let inputs = self.inputs.clone();
        let key = key.clone();
        Arc::new(move |event| {
            inputs
                .unbounded_send(Input::Terminal {
                    key: key.clone(),
                    serial,
                    event,
                })
                .ok();
        })
    }

    /// Stops reading the terminals to hand them to a newer server: each one whose process
    /// runs, with its PTY. An agent's terminals go with it, or end with it when it isn't handed
    /// over.
    #[cfg(unix)]
    pub(super) fn pause_terminals(
        &mut self,
        handed_threads: &collections::HashSet<projects::ThreadId>,
    ) -> Vec<(
        TerminalKey,
        crate::handoff::HandedOffTerminal,
        std::os::fd::OwnedFd,
    )> {
        let mut paused = Vec::new();
        for (key, running) in &mut self.terminals.running {
            // A login is quick to start again, and the new server wouldn't know its method.
            let ends_with_agent = matches!(
                key,
                TerminalKey::Agent { thread_id, .. } if !handed_threads.contains(thread_id)
            ) || matches!(
                key,
                TerminalKey::Login(_) | TerminalKey::LongLivedLogin { .. }
            );
            if ends_with_agent || running.terminal.exit().is_some() {
                continue;
            }
            let pty = match running.terminal.pty().try_clone_to_owned() {
                Ok(pty) => pty,
                Err(error) => {
                    log::error!("can't hand off a terminal: {error}");
                    continue;
                }
            };
            match running.terminal.pause() {
                Ok(terminal) => paused.push((
                    key.clone(),
                    crate::handoff::HandedOffTerminal {
                        key: SavedTerminalKey::Terminal(key.clone()),
                        terminal,
                        output_byte_limit: running.output_byte_limit,
                        released: running.released,
                        folder: running.folder.clone(),
                    },
                    pty,
                )),
                Err(error) => log::error!("can't hand off a terminal: {error:#}"),
            }
        }
        paused
    }

    /// The handoff failed: the terminals go on here.
    #[cfg(unix)]
    pub(super) fn resume_terminals(&mut self, keys: &[TerminalKey]) {
        for key in keys {
            if let Some(running) = self.terminals.running.get_mut(key) {
                running.terminal.resume();
            }
        }
    }

    /// The newer server runs the terminals now; their processes are left running.
    #[cfg(unix)]
    pub(super) fn detach_terminals(&mut self, keys: &[TerminalKey]) {
        for key in keys {
            if let Some(running) = self.terminals.running.remove(key) {
                running.terminal.detach();
            }
        }
    }

    /// Takes over the terminals the server before handed over. Workspace mode's shells are the
    /// threads' in `shells` now, by their panes.
    #[cfg(unix)]
    pub(super) fn adopt_terminals(
        &mut self,
        terminals: Vec<crate::handoff::HandedOffTerminal>,
        shells: &collections::HashMap<u64, ThreadId>,
        palette: Option<Vec<[u8; 3]>>,
        ptys: Vec<std::os::fd::OwnedFd>,
    ) {
        self.terminals.palette = palette;
        for (handed, pty) in terminals.into_iter().zip(ptys) {
            let key = match handed.key {
                SavedTerminalKey::Terminal(key) => key,
                SavedTerminalKey::Pane { pane } => match shells.get(&pane) {
                    Some(thread_id) => TerminalKey::Thread(*thread_id),
                    None => {
                        log::error!("no thread was made for the shell in pane {pane}");
                        continue;
                    }
                },
            };
            let serial = self.terminals.next_serial;
            self.terminals.next_serial += 1;
            let terminal =
                match Terminal::adopt(handed.terminal, pty, self.terminal_events(&key, serial)) {
                    Ok(terminal) => terminal,
                    Err(error) => {
                        log::error!("failed to take over a terminal: {error:#}");
                        continue;
                    }
                };
            self.terminals.running.insert(
                key.clone(),
                RunningTerminal {
                    output_byte_limit: handed.output_byte_limit,
                    released: handed.released,
                    folder: handed.folder.clone(),
                    ..RunningTerminal::new(serial, terminal, &key)
                },
            );
            // Agent detection looks a folder up only as the shell moves to another.
            if let (TerminalKey::Thread(thread_id), Some(folder)) = (&key, handed.folder) {
                self.refresh_terminal_folder(*thread_id, folder);
            }
            self.drawer_terminal_started(&key);
            self.terminal_changed(key);
        }
        self.schedule_agent_detection(detect::TICK_NO_AGENT);
    }

    pub(super) fn close_terminal(&mut self, key: &TerminalKey) {
        // Closed by the user, or with its thread: its agent isn't coming back.
        self.terminals.sessions.forget(key);
        self.terminals
            .pending_resumes
            .retain(|pending| pending != key);
        if self.terminals.running.remove(key).is_none() {
            return;
        }
        match key {
            TerminalKey::Thread(thread_id) => {
                self.publish_terminal_agent(*thread_id, None, AgentState::Unknown);
                self.projects.set_terminal_command(*thread_id, None);
                self.projects.set_terminal_folder(*thread_id, None);
            }
            TerminalKey::Drawer(_) | TerminalKey::DrawerTerminal { .. } => {
                self.drawer_terminal_ended(key)
            }
            TerminalKey::Agent { .. } => {}
            TerminalKey::Login(connection) => {
                self.terminals.logins.remove(connection);
            }
            TerminalKey::LongLivedLogin { .. } => {}
        }
        for client in self.clients.values_mut() {
            if client.terminals.remove(key).is_some() {
                send_to(
                    &client.outgoing,
                    ServerMessage::Event(Event::TerminalClosed(key.clone())),
                );
            }
        }
    }

    pub(super) fn terminal_event(&mut self, key: TerminalKey, serial: u64, event: AlacEvent) {
        let Some(running) = self.terminals.running.get_mut(&key) else {
            return;
        };
        if running.serial != serial {
            return;
        }
        if running.terminal.handle_event(event) {
            let now = Instant::now();
            running.content += 1;
            if let Some(tracker) = &mut running.tracker {
                tracker.content_changed(now);
            }
            // An agent CLI's activity is its turns, as an ACP agent's is: its screen also
            // changes while it only waits, as a focused prompt blinks.
            let runs_agent = running
                .tracker
                .as_ref()
                .is_some_and(|tracker| tracker.agent().is_some());
            let is_redraw = running.redraw_until.is_some_and(|until| now < until);
            let active_thread = match key {
                TerminalKey::Thread(thread_id)
                    if !runs_agent
                        && !is_redraw
                        && running.activity_recorded_at.is_none_or(|recorded| {
                            now.duration_since(recorded) >= TERMINAL_ACTIVITY_INTERVAL
                        }) =>
                {
                    running.activity_recorded_at = Some(now);
                    Some(thread_id)
                }
                _ => None,
            };
            let ended_drawer_terminal = (key.drawer_terminal().is_some()
                && running.terminal.exit().is_some())
            .then(|| key.clone());
            let long_lived_login = match &key {
                TerminalKey::LongLivedLogin { agent_id, account } => running
                    .terminal
                    .exit()
                    .map(|exit| (agent_id.clone(), *account, exit.code == Some(0))),
                _ => None,
            };
            let logged_in = match key {
                TerminalKey::Login(connection)
                    if running
                        .terminal
                        .exit()
                        .is_some_and(|exit| exit.code == Some(0)) =>
                {
                    Some(connection)
                }
                _ => None,
            };
            if let Some(thread_id) = active_thread {
                self.projects.record_terminal_activity(thread_id);
            }
            self.terminal_changed(key);
            // Whichever clients show it: it's listed only while it runs, as herdr closes a pane
            // when its process ends.
            if let Some(key) = ended_drawer_terminal {
                self.close_terminal(&key);
            }
            if let Some(connection) = logged_in {
                self.terminal_login_finished(connection);
            }
            if let Some((agent_id, account, succeeded)) = long_lived_login {
                self.long_lived_login_ended(&agent_id, account, succeeded);
            }
        }
    }

    pub(super) fn terminal_changed(&mut self, key: TerminalKey) {
        if !self.terminals.dirty.contains(&key) {
            self.terminals.dirty.push(key);
        }
    }

    /// Whether a command the thread's agent started in a terminal still runs.
    pub(super) fn has_running_agent_terminal(&self, thread_id: ThreadId) -> bool {
        self.terminals.running.iter().any(|(key, running)| {
            matches!(key, TerminalKey::Agent { thread_id: id, .. } if *id == thread_id)
                && !running.released
                && running.terminal.exit().is_none()
        })
    }

    /// Whether a terminal still running is in the folder: one whose shell was last seen there,
    /// or one of a thread that works there.
    pub(super) fn has_terminal_in(&self, folder: &Path) -> bool {
        self.terminals_in(folder).next().is_some()
    }

    /// Whether a command runs in a terminal in the folder, rather than only a shell waiting
    /// for one.
    pub(super) fn has_command_in(&self, folder: &Path) -> bool {
        let in_front =
            Foregrounds::read(self.terminals_in(folder).map(|running| &running.terminal));
        self.terminals_in(folder).any(|running| {
            agent_detection::foreground_program(in_front.group(&running.terminal)).is_some()
        })
    }

    /// The terminals still running whose shell, or whose thread, is in the folder.
    fn terminals_in(&self, folder: &Path) -> impl Iterator<Item = &RunningTerminal> {
        self.terminals
            .running
            .iter()
            .filter_map(move |(key, running)| {
                let in_folder = running
                    .folder
                    .as_ref()
                    .is_some_and(|seen| seen.starts_with(folder))
                    || key.thread_id().is_some_and(|thread_id| {
                        self.projects
                            .thread_folder(thread_id)
                            .is_some_and(|thread_folder| thread_folder.starts_with(folder))
                    });
                (in_folder && running.terminal.exit().is_none()).then_some(running)
            })
    }

    /// Closes the terminals of threads that are gone.
    pub(super) fn close_orphaned_terminals(&mut self) {
        // What's queued is still taken: the queue ends with its last job.
        self.terminals
            .checkpoint_queues
            .retain(|thread_id, _| self.projects.thread(*thread_id).is_some());
        let orphaned: Vec<TerminalKey> = self
            .terminals
            .running
            .keys()
            .filter(|key| match key {
                TerminalKey::Login(ConnectionId::LoginSession(login_session_id)) => {
                    !self.login_sessions.contains_key(login_session_id)
                }
                TerminalKey::LongLivedLogin { agent_id, account } => {
                    self.accounts.get(agent_id).account(*account).is_none()
                }
                key => key
                    .thread_id()
                    .is_none_or(|thread_id| self.projects.thread(thread_id).is_none()),
            })
            .cloned()
            .collect();
        for key in orphaned {
            self.close_terminal(&key);
        }
    }

    /// Sends the client the newest screens of the terminals it was too slow for, now that it
    /// has taken the ones before.
    pub(crate) fn draw_late_terminals(&mut self, client: ClientId) {
        let Some(client) = self.clients.get_mut(&client) else {
            return;
        };
        for key in std::mem::take(&mut client.late_terminals) {
            self.terminal_changed(key);
        }
    }

    /// Sends watchers what changed on their terminals, at most once per [`FRAME_INTERVAL`], and
    /// a client that can't keep up the newest screen once it has taken the ones before.
    pub(super) fn send_terminal_frames(&mut self) {
        if self.terminals.dirty.is_empty() {
            return;
        }
        let now = Instant::now();
        if let Some(sent_at) = self.terminals.frames_sent_at {
            let since = now.duration_since(sent_at);
            if since < FRAME_INTERVAL {
                if !self.terminals.tick_scheduled {
                    self.terminals.tick_scheduled = true;
                    let inputs = self.inputs.clone();
                    let wait = FRAME_INTERVAL - since;
                    self.runtime.spawn(async move {
                        tokio::time::sleep(wait).await;
                        inputs
                            .unbounded_send(Input::Run(Box::new(|server| {
                                server.terminals.tick_scheduled = false;
                            })))
                            .ok();
                    });
                }
                return;
            }
        }
        self.terminals.frames_sent_at = Some(now);
        for key in std::mem::take(&mut self.terminals.dirty) {
            let Some(running) = self.terminals.running.get(&key) else {
                continue;
            };
            running.terminal.take_wakeup();
            let mut frame = None;
            for client in self.clients.values_mut() {
                let Some(sent) = client.terminals.get_mut(&key) else {
                    continue;
                };
                if client.screens.is_full() {
                    client.late_terminals.insert(key.clone());
                    continue;
                }
                let frame = frame.get_or_insert_with(|| running.terminal.frame());
                if let Some(changes) = frame_changes(sent, frame) {
                    *sent = frame.clone();
                    client.screens.sent();
                    send_to(
                        &client.outgoing,
                        ServerMessage::Event(Event::TerminalFrame {
                            terminal: key.clone(),
                            frame: changes,
                        }),
                    );
                }
            }
        }
    }
}
