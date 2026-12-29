//! Terminals the server runs: a PTY with `alacritty_terminal`'s `Term` and event loop, as in
//! Zed's `terminal` crate (`alacritty.rs`) without GPUI, settings or tasks. The terminal keeps
//! running, with its screen and scrollback, while nobody watches; watchers get its screen as
//! [`TerminalFrame`]s.

use std::borrow::Cow;
use std::collections::HashMap;
#[cfg(unix)]
use std::fs::File;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use util::ResultExt as _;

use agentz_protocol::terminal::{TerminalExit, TerminalModes};
use alacritty_terminal::event::{Event as AlacEvent, EventListener, Notify as _, WindowSize};
use alacritty_terminal::event_loop::{
    EventLoop, EventLoopSender, Msg, Notifier, State as EventLoopState,
};
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::{Config, SEMANTIC_ESCAPE_CHARS, Term};
use alacritty_terminal::tty;
use alacritty_terminal::vte::ansi::{Processor, Rgb};
#[cfg(unix)]
use anyhow::anyhow;
use anyhow::{Context as _, Result};
use futures::channel::oneshot;
use serde::{Deserialize, Serialize};

mod input;
mod links;
mod locale;
#[cfg(unix)]
mod pty;
// A handed-off terminal's screen, drawn again by the server taking over.
#[cfg(unix)]
mod replay;
mod screen;
// The process tests use Unix shells, PTY inheritance and signal exit statuses. Windows'
// ConPTY behavior is covered by the server binary tests and manual verification instead.
#[cfg(all(test, unix))]
mod tests;

#[cfg(unix)]
use pty::{AdoptedPty, PtyFile, PtyKind, TerminalPty, set_nonblocking};
#[cfg(windows)]
type TerminalPty = tty::Pty;
#[cfg(unix)]
use replay::screen_replay;
pub(crate) use screen::frame_changes;
use screen::modes_from_alacritty;

/// t3code keeps 5,000 lines of scrollback.
const SCROLLBACK_LINES: usize = 5_000;

/// What to start in a terminal.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct TerminalSpawn {
    /// A program and its arguments; `None` is the user's login shell.
    pub program: Option<(String, Vec<String>)>,
    pub cwd: PathBuf,
    /// Added to the server's own environment.
    pub env: HashMap<String, String>,
    /// Removed from the server's own environment. Windows needs this in the PTY's
    /// environment block; Unix login terminals use `/usr/bin/env -u` instead.
    #[serde(default)]
    pub env_remove: Vec<String>,
}

/// `program` with `args`, run without the variables `removed`: a terminal only adds to the
/// server's environment, so `env` leaves these out.
#[cfg(unix)]
pub(crate) fn without_variables(
    program: String,
    args: Vec<String>,
    removed: Vec<String>,
) -> (String, Vec<String>) {
    if removed.is_empty() {
        return (program, args);
    }
    let mut env_args = Vec::new();
    for variable in removed {
        env_args.extend(["-u".to_string(), variable]);
    }
    env_args.push(program);
    env_args.extend(args);
    ("/usr/bin/env".to_string(), env_args)
}

/// The terminal's size in cells, and the cell size in pixels for programs that ask.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct TerminalSize {
    pub columns: u16,
    pub screen_lines: u16,
    pub cell_width: u16,
    pub cell_height: u16,
}

impl Default for TerminalSize {
    fn default() -> Self {
        Self {
            columns: 80,
            screen_lines: 24,
            cell_width: 8,
            cell_height: 16,
        }
    }
}

impl TerminalSize {
    fn window_size(self) -> WindowSize {
        WindowSize {
            num_lines: self.screen_lines,
            num_cols: self.columns,
            cell_width: self.cell_width,
            cell_height: self.cell_height,
        }
    }
}

impl Dimensions for TerminalSize {
    // Only used to resize, which reads the screen size.
    fn total_lines(&self) -> usize {
        self.screen_lines()
    }

    fn screen_lines(&self) -> usize {
        self.screen_lines.max(1) as usize
    }

    fn columns(&self) -> usize {
        self.columns.max(2) as usize
    }
}

/// Hands the terminal's events to whoever owns it. Wakeups are only passed on once until the
/// owner has looked at the screen, so a stream of output doesn't flood the server.
#[derive(Clone)]
pub(crate) struct Listener {
    on_event: Arc<dyn Fn(AlacEvent) + Send + Sync>,
    wakeup_pending: Arc<AtomicBool>,
}

impl EventListener for Listener {
    fn send_event(&self, event: AlacEvent) {
        if matches!(event, AlacEvent::Wakeup) && self.wakeup_pending.swap(true, Ordering::AcqRel) {
            return;
        }
        (self.on_event)(event);
    }
}

/// A terminal as it's handed to the server taking over: enough to show the same screen and
/// keep using the same process, whose PTY goes alongside.
#[derive(Debug, Serialize, Deserialize)]
#[cfg(unix)]
pub(crate) struct TerminalHandoff {
    pub spawn: TerminalSpawn,
    pub size: TerminalSize,
    pub title: Option<String>,
    pub palette: Option<Vec<[u8; 3]>>,
    pub child_pid: Option<u32>,
    /// The screen and scrollback as escape sequences that draw them again.
    pub screen: String,
}

type TerminalEventLoop = EventLoop<TerminalPty, Listener>;

pub(crate) struct Terminal {
    term: Arc<FairMutex<Term<Listener>>>,
    /// Until the event loop ends. It holds the loop's poller, whose descriptors must go with
    /// the loop: an ended terminal stays for as long as its thread, to be looked at.
    sender: Option<EventLoopSender>,
    /// The event loop's thread, until the process ends. It gives the loop back when stopped.
    event_loop: Option<JoinHandle<(TerminalEventLoop, EventLoopState)>>,
    /// The stopped loop, while the terminal is being handed to another server.
    paused: Option<TerminalEventLoop>,
    /// Handed to another server, which runs its process now.
    detached: bool,
    wakeup_pending: Arc<AtomicBool>,
    spawn: TerminalSpawn,
    size: TerminalSize,
    title: Option<String>,
    exit: Option<TerminalExit>,
    /// The client's theme colors, to answer programs that ask for a color.
    palette: Option<Vec<[u8; 3]>>,
    /// How the process ended, while what it printed last is still read.
    child_exit: Option<TerminalExit>,
    exit_waiters: Vec<oneshot::Sender<TerminalExit>>,
    /// The process the terminal started: the shell, or on macOS `login` running it.
    child_pid: Option<u32>,
    /// Kills the shell's process tree when dropped. Kept until the terminal is ended:
    /// dropping it earlier would kill the shell while it is still in use.
    #[cfg(windows)]
    job: Option<util::process::JobObject>,
    /// The PTY's controlling side, kept to ask which process group is in front (Zed's
    /// `ProcessIdGetter`). Valid while the terminal runs.
    #[cfg(unix)]
    pty_fd: std::os::fd::RawFd,
}

impl Terminal {
    pub(crate) fn start(
        spawn: TerminalSpawn,
        size: TerminalSize,
        palette: Option<Vec<[u8; 3]>>,
        on_event: Arc<dyn Fn(AlacEvent) + Send + Sync>,
    ) -> Result<Self> {
        let mut env = spawn.env.clone();
        #[cfg(windows)]
        if !spawn.env_remove.is_empty() {
            let removed: std::collections::HashSet<String> = spawn
                .env_remove
                .iter()
                .map(|variable| variable.to_uppercase())
                .collect();
            let mut full: HashMap<String, String> = std::env::vars()
                .filter(|(name, _)| !removed.contains(&name.to_uppercase()))
                .collect();
            // Once the whole parent environment is here, alacritty's merge can't bring a
            // removed variable back; the terminal's own additions still override it.
            full.extend(env);
            env = full;
        }
        env.insert("TERM".into(), "xterm-256color".into());
        env.insert("COLORTERM".into(), "truecolor".into());
        env.insert("TERM_PROGRAM".into(), "agentZ".into());
        // So the shell counts itself as the first level, as in a terminal app (Zed).
        env.insert("SHLVL".into(), "0".into());
        let is_set = |name: &str| {
            let own = env.get(name).cloned();
            own.or_else(|| std::env::var(name).ok())
                .is_some_and(|value| !value.is_empty())
        };
        if let Some((variable, locale)) = locale::missing(is_set, |locale| locale.is_dir()) {
            env.insert(variable.into(), locale.into());
        }
        let options = tty::Options {
            shell: spawn
                .program
                .clone()
                .map(|(program, args)| tty::Shell::new(program, args)),
            working_directory: Some(spawn.cwd.clone()),
            drain_on_exit: true,
            env,
            #[cfg(not(windows))]
            child_signal_mask: tty::SignalMask::current().ok(),
            #[cfg(windows)]
            escape_args: true,
        };
        let pty = tty::new(&options, size.window_size(), 0)
            .with_context(|| format!("starting a terminal in {}", spawn.cwd.display()))?;
        #[cfg(unix)]
        let child_pid = Some(pty.child().id());
        #[cfg(not(unix))]
        let child_pid = None;
        #[cfg(unix)]
        let pty = {
            let file = pty
                .file()
                .try_clone()
                .context("opening the terminal's PTY")?;
            TerminalPty {
                file: PtyFile {
                    file,
                    hang_up: None,
                },
                kind: PtyKind::Started(pty),
            }
        };
        Self::run(spawn, size, palette, None, child_pid, pty, None, on_event)
    }

    /// Takes over a terminal another server ran, with its PTY. Its process keeps running and
    /// its screen is drawn again; programs that draw the whole screen are asked to draw it
    /// again, as after a resize.
    #[cfg(unix)]
    pub(crate) fn adopt(
        handoff: TerminalHandoff,
        pty: std::os::fd::OwnedFd,
        on_event: Arc<dyn Fn(AlacEvent) + Send + Sync>,
    ) -> Result<Self> {
        let file = File::from(pty);
        set_nonblocking(&file)?;
        let (adopted, hang_up) = AdoptedPty::new(handoff.child_pid)?;
        let pty = TerminalPty {
            file: PtyFile {
                file,
                hang_up: Some((hang_up, false)),
            },
            kind: PtyKind::Adopted(adopted),
        };
        let terminal = Self::run(
            handoff.spawn,
            handoff.size,
            handoff.palette,
            handoff.title,
            handoff.child_pid,
            pty,
            Some(&handoff.screen),
            on_event,
        )?;
        if let Some(group) = terminal.foreground_process_group_id() {
            // SAFETY: only sends a signal.
            unsafe { libc::kill(-(group as libc::pid_t), libc::SIGWINCH) };
        }
        Ok(terminal)
    }

    #[allow(clippy::too_many_arguments)]
    fn run(
        spawn: TerminalSpawn,
        size: TerminalSize,
        palette: Option<Vec<[u8; 3]>>,
        title: Option<String>,
        child_pid: Option<u32>,
        pty: TerminalPty,
        screen: Option<&str>,
        on_event: Arc<dyn Fn(AlacEvent) + Send + Sync>,
    ) -> Result<Self> {
        #[cfg(unix)]
        let pty_fd = std::os::fd::AsRawFd::as_raw_fd(&pty.file.file);
        #[cfg(windows)]
        let (child_pid, job) = {
            let child_pid = pty.child_watcher().pid().map(|pid| pid.get()).or(child_pid);
            let job = child_pid.and_then(|pid| {
                util::process::JobObject::new()
                    .and_then(|job| {
                        job.assign_process(pid)?;
                        Ok(job)
                    })
                    .map_err(|error| {
                        log::error!(
                            "failed to assign the terminal (pid {pid}) to a job object: {error:#}"
                        );
                    })
                    .ok()
            });
            (child_pid, job)
        };

        let wakeup_pending = Arc::new(AtomicBool::new(false));
        let listener = Listener {
            on_event,
            wakeup_pending: wakeup_pending.clone(),
        };
        let config = Config {
            scrolling_history: SCROLLBACK_LINES,
            semantic_escape_chars: format!("{SEMANTIC_ESCAPE_CHARS}─"),
            ..Config::default()
        };
        let term = Arc::new(FairMutex::new(Term::new(config, &size, listener.clone())));
        if let Some(screen) = screen {
            let mut processor: Processor = Processor::new();
            processor.advance(&mut *term.lock(), screen.as_bytes());
        }
        let event_loop = EventLoop::new(term.clone(), listener, pty, true, false)
            .context("starting the terminal's event loop")?;
        let sender = event_loop.channel();
        let event_loop = event_loop.spawn();
        Ok(Self {
            term,
            sender: Some(sender),
            event_loop: Some(event_loop),
            paused: None,
            detached: false,
            wakeup_pending,
            spawn,
            size,
            title,
            exit: None,
            palette,
            child_exit: None,
            exit_waiters: Vec::new(),
            child_pid,
            #[cfg(windows)]
            job,
            #[cfg(unix)]
            pty_fd,
        })
    }

    /// Stops reading the PTY, so the process's output waits for the server taking over, and
    /// describes the terminal for it. [`Self::resume`] undoes it, and [`Self::detach`] lets the
    /// terminal go.
    #[cfg(unix)]
    pub(crate) fn pause(&mut self) -> Result<TerminalHandoff> {
        if self.exit.is_some() {
            return Err(anyhow!("the terminal's process has ended"));
        }
        let event_loop = self
            .event_loop
            .take()
            .context("the terminal's event loop has stopped")?;
        self.send(Msg::Shutdown);
        let (event_loop, _) = event_loop
            .join()
            .map_err(|_| anyhow!("the terminal's event loop panicked"))?;
        self.paused = Some(event_loop);
        Ok(TerminalHandoff {
            spawn: self.spawn.clone(),
            size: self.size,
            title: self.title.clone(),
            palette: self.palette.clone(),
            child_pid: self.child_pid,
            screen: screen_replay(&mut self.term.lock()),
        })
    }

    #[cfg(unix)]
    pub(crate) fn resume(&mut self) {
        if let Some(event_loop) = self.paused.take() {
            self.event_loop = Some(event_loop.spawn());
        }
    }

    /// Lets a paused terminal go without ending its process, which another server runs now.
    #[cfg(unix)]
    pub(crate) fn detach(mut self) {
        // Dropping the PTY would hang up on the process.
        if let Some(event_loop) = self.paused.take() {
            std::mem::forget(event_loop);
        }
        self.detached = true;
    }

    /// The PTY's controlling side, for handing it to another server.
    #[cfg(unix)]
    pub(crate) fn pty(&self) -> std::os::fd::BorrowedFd<'_> {
        // SAFETY: the descriptor stays open while the terminal holds its event loop.
        unsafe { std::os::fd::BorrowedFd::borrow_raw(self.pty_fd) }
    }

    pub(crate) fn spawn(&self) -> &TerminalSpawn {
        &self.spawn
    }

    pub(crate) fn size(&self) -> TerminalSize {
        self.size
    }

    pub(crate) fn exit(&self) -> Option<&TerminalExit> {
        self.exit.as_ref()
    }

    pub(crate) fn modes(&self) -> TerminalModes {
        modes_from_alacritty(*self.term.lock().mode())
    }

    /// The program's own title for itself, if it set one.
    pub(crate) fn title(&self) -> Option<&str> {
        self.title.as_deref()
    }

    /// Lets the next output wake the owner again. Called before reading the screen, so output
    /// that arrives meanwhile isn't missed.
    pub(crate) fn take_wakeup(&self) {
        self.wakeup_pending.store(false, Ordering::Release);
    }

    /// Answers when the process exits, at once if it has.
    pub(crate) fn wait_for_exit(&mut self) -> oneshot::Receiver<TerminalExit> {
        let (sender, receiver) = oneshot::channel();
        match &self.exit {
            Some(exit) => {
                sender.send(exit.clone()).ok();
            }
            None => self.exit_waiters.push(sender),
        }
        receiver
    }

    /// Handles one of the terminal's events. Returns whether the screen may have changed.
    pub(crate) fn handle_event(&mut self, event: AlacEvent) -> bool {
        match event {
            AlacEvent::Wakeup | AlacEvent::MouseCursorDirty | AlacEvent::CursorBlinkingChange => {
                true
            }
            AlacEvent::Title(title) => {
                self.title = Some(title);
                true
            }
            AlacEvent::ResetTitle => {
                self.title = None;
                true
            }
            AlacEvent::PtyWrite(text) => {
                self.write(text.into_bytes());
                false
            }
            AlacEvent::TextAreaSizeRequest(format) => {
                self.write(format(self.size.window_size()).into_bytes());
                false
            }
            // Answered here rather than where it's emitted, to keep its order relative to
            // other replies (Zed).
            AlacEvent::ColorRequest(index, format) => {
                let color = self.term.lock().colors()[index].unwrap_or_else(|| {
                    let [r, g, b] = self
                        .palette
                        .as_ref()
                        .and_then(|palette| palette.get(index).copied())
                        .unwrap_or_else(|| default_color(index));
                    Rgb { r, g, b }
                });
                self.write(format(color).into_bytes());
                false
            }
            // The server has no clipboard; the client's own copy and paste go through
            // selections and `Paste`.
            AlacEvent::ClipboardStore(..) | AlacEvent::Bell => false,
            AlacEvent::ClipboardLoad(_, format) => {
                self.write(format("").into_bytes());
                false
            }
            AlacEvent::ChildExit(status) => {
                // Sent before the loop reads what the process printed last: it's over once
                // that's read, or an agent that waited for the end would miss it.
                self.child_exit = Some(exit_from_status(status));
                self.child_pid = None;
                false
            }
            AlacEvent::Exit => {
                // The loop has ended; its thread lets the PTY go as it finishes.
                self.event_loop.take();
                self.sender.take();
                free_spare_rows(&self.term);
                if self.exit.is_none() {
                    let exit = self.child_exit.take().unwrap_or(TerminalExit {
                        code: None,
                        signal: None,
                    });
                    self.exited(exit);
                }
                true
            }
        }
    }

    fn exited(&mut self, exit: TerminalExit) {
        for waiter in self.exit_waiters.drain(..) {
            waiter.send(exit.clone()).ok();
        }
        self.exit = Some(exit);
        // The system may give its id to another program from now on, and an ended terminal can
        // stay for days: closed then, it would end that program and its whole session.
        self.child_pid = None;
    }

    pub(crate) fn write(&self, bytes: impl Into<Cow<'static, [u8]>>) {
        if self.exit.is_none()
            && let Some(sender) = &self.sender
        {
            Notifier(sender.clone()).notify(bytes);
        }
    }

    fn send(&self, message: Msg) {
        if let Some(sender) = &self.sender {
            sender.send(message).ok();
        }
    }

    /// Ends the process, keeping the screen (ACP's `terminal/kill`), and everything else it
    /// started.
    pub(crate) fn kill(&mut self) {
        self.end();
        if self.exit.is_none() {
            // The status is the PTY's to collect, and the PTY is gone.
            let exit = self.child_exit.take().unwrap_or(TerminalExit {
                code: None,
                signal: None,
            });
            self.exited(exit);
        }
    }

    /// Stops the event loop and lets go of the PTY, which hangs up on the process, and ends
    /// everything else the session started, as herdr ends a closed pane's: a program that
    /// ignores the hangup, or one started with `nohup`, would otherwise outlive its terminal.
    fn end(&mut self) {
        #[cfg(unix)]
        let session = self.session_processes();
        self.send(Msg::Shutdown);
        self.sender.take();
        // A stopped loop gives back its PTY, which must go at once: until then its SIGCHLD
        // handler stays registered, writing to a socket nothing reads anymore, and once that
        // fills, every thread that takes a SIGCHLD blocks in the handler. Dropping it waits for
        // the process to end, which mustn't hold up the server.
        let event_loop = self.event_loop.take();
        let paused = self.paused.take();
        if event_loop.is_some() || paused.is_some() {
            let term = self.term.clone();
            std::thread::Builder::new()
                .name("terminal-end".into())
                .spawn(move || {
                    if let Some(event_loop) = event_loop
                        && event_loop.join().is_err()
                    {
                        log::error!("a terminal's event loop panicked");
                    }
                    free_spare_rows(&term);
                    drop(paused);
                })
                .log_err();
        }
        #[cfg(unix)]
        if !session.is_empty() {
            std::thread::Builder::new()
                .name("terminal-shutdown".into())
                .spawn(move || crate::detect::process::end_processes(session))
                .log_err();
        }
        #[cfg(windows)]
        if self.job.take().is_none()
            && let Some(pid) = self.child_pid
        {
            std::thread::Builder::new()
                .name("terminal-shutdown".into())
                .spawn(move || end_process_tree(pid))
                .log_err();
        }
    }

    /// The processes in the terminal's session: everything started in it that didn't leave. None
    /// once its process ended: an ended terminal stays as long as its thread, and the system may
    /// have given the process's number, and the session's with it, to another one since.
    /// Windows has no sessions: a terminal's processes are its job object's, ended with it.
    #[cfg(unix)]
    fn session_processes(&self) -> Vec<u32> {
        if self.exit.is_some() {
            return Vec::new();
        }
        // SAFETY: the descriptor is the PTY's, open while the terminal runs.
        let from_terminal =
            Some(unsafe { libc::tcgetsid(self.pty_fd) }).filter(|session| *session > 0);
        // SAFETY: `getsid` only reads.
        let session = from_terminal.or_else(|| {
            let pid = self.child_pid? as libc::pid_t;
            Some(unsafe { libc::getsid(pid) }).filter(|session| *session > 0)
        });
        // Never the server's own session.
        // SAFETY: as above.
        let own_session = unsafe { libc::getsid(0) };
        match session.filter(|session| *session != own_session) {
            Some(session) => crate::detect::process::session_processes(session as u32),
            None => Vec::new(),
        }
    }

    /// The terminal's own process, its shell.
    #[cfg(windows)]
    pub(crate) fn child_pid(&self) -> Option<u32> {
        self.child_pid
    }

    /// The process group in front, which gets the keyboard. Asked of the terminal itself, as
    /// Zed does: on macOS the child is `login`, which runs as root, so its own process
    /// information can't be read.
    #[cfg(unix)]
    pub(crate) fn foreground_process_group_id(&self) -> Option<u32> {
        // Its process's number may be another one's by now.
        if self.exit.is_some() {
            return None;
        }
        // SAFETY: the descriptor is the PTY's, open while the terminal runs.
        let group = unsafe { libc::tcgetpgrp(self.pty_fd) };
        if group > 0 {
            return Some(group as u32);
        }
        crate::detect::process::foreground_process_group_id(self.child_pid?)
    }
}

/// Frees the rows the screen keeps ready for more output, once there's no more to come: a
/// thousand at a time, some 2 MB, for a terminal an agent's thread can keep for days.
fn free_spare_rows<T>(term: &FairMutex<Term<T>>) {
    term.lock().grid_mut().truncate();
}

/// The fallback when the shell couldn't join a job object. It runs on a terminal-shutdown
/// thread, outside async code.
#[cfg(windows)]
#[allow(
    clippy::disallowed_methods,
    reason = "terminal shutdown is synchronous and can't await a child process"
)]
fn end_process_tree(pid: u32) {
    match std::process::Command::new("taskkill")
        .arg("/PID")
        .arg(pid.to_string())
        .args(["/T", "/F"])
        .output()
    {
        Ok(output) if output.status.success() => {}
        Ok(output) => log::warn!(
            "failed to stop the terminal (pid {pid}): {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ),
        Err(error) => log::warn!("failed to stop the terminal (pid {pid}): {error}"),
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        if !self.detached {
            self.end();
        }
    }
}

/// The exit code and signal, as Zed's ACP terminals report them (from `portable_pty`).
fn exit_from_status(status: std::process::ExitStatus) -> TerminalExit {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt as _;
        if let Some(signal) = status.signal() {
            let name = nix::sys::signal::Signal::try_from(signal)
                .map(|signal| signal.as_str().to_string())
                .unwrap_or_else(|_| format!("Signal {signal}"));
            return TerminalExit {
                // A signal leaves no code; `portable_pty` reports it as 1.
                code: Some(1),
                signal: Some(name),
            };
        }
    }
    TerminalExit {
        code: status.code().map(|code| code as u32),
        signal: None,
    }
}

/// xterm's colors, for programs that ask before a client has sent its theme's.
fn default_color(index: usize) -> [u8; 3] {
    const ANSI: [[u8; 3]; 16] = [
        [0, 0, 0],
        [205, 0, 0],
        [0, 205, 0],
        [205, 205, 0],
        [0, 0, 238],
        [205, 0, 205],
        [0, 205, 205],
        [229, 229, 229],
        [127, 127, 127],
        [255, 0, 0],
        [0, 255, 0],
        [255, 255, 0],
        [92, 92, 255],
        [255, 0, 255],
        [0, 255, 255],
        [255, 255, 255],
    ];
    match index {
        0..=15 => ANSI[index],
        16..=231 => {
            let index = index - 16;
            let step = |value: usize| {
                if value == 0 {
                    0
                } else {
                    (value * 40 + 55) as u8
                }
            };
            [step(index / 36), step(index / 6 % 6), step(index % 6)]
        }
        232..=255 => {
            let value = ((index - 232) * 10 + 8) as u8;
            [value, value, value]
        }
        // Background, and the dim background.
        257 | 268 => [0, 0, 0],
        _ => [229, 229, 229],
    }
}
