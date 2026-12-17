//! `agentz-server service run`, the process the service manager runs (t3code's
//! `serviceLauncher.ts`). It never serves itself: it starts `agentz-server run`, or adopts a
//! server already listening, and watches its pid. When the server exits it asks the socket who
//! answers now: another pid is the server it handed off to, which it follows rather than
//! starting another (t3code's launcher starts each new version itself; ours follows, because
//! our old server starts the new one and passes it the sockets, terminals and agents).
//! Nothing answering is a crash, and it starts the server again after [`RESTART_DELAY`],
//! unless the stop was asked for ([`super::mark_stop`]).
//!
//! On Linux it's the children's subreaper, so a server that hands off and exits leaves the new
//! one (its child) to the launcher, inside the service. macOS has no subreaper; it watches the
//! pid with kqueue.

use std::os::fd::OwnedFd;
use std::os::unix::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use agentz_protocol::server_status::Launcher;
use agentz_protocol::{
    ClientHello, ClientKind, PROTOCOL_VERSION, ServerWelcome, read_message, write_message,
};
use anyhow::{Context as _, Result};
use tokio::io::unix::AsyncFd;
use tokio::signal::unix::{Signal, SignalKind, signal};
use util::ResultExt as _;

use super::{VERSION, launcher_path, open_log, take_stop_marker, write_file};

/// How long after a crash the server is started again (systemd's `RestartSec`).
pub const RESTART_DELAY: Duration = Duration::from_secs(5);
/// How long a server gets to listen once started.
const START_TIMEOUT: Duration = Duration::from_secs(30);
/// How long the socket is asked who answers once a server exits. The server it handed off to
/// listens before the old one exits, so this only bridges a slow connect.
const FOLLOW_TIMEOUT: Duration = Duration::from_millis(500);
const WELCOME_TIMEOUT: Duration = Duration::from_secs(5);
/// How often a pid that can't be watched otherwise is checked.
const POLL_INTERVAL: Duration = Duration::from_millis(250);

/// Runs the launcher for the server at `executable` on `data_dir`'s socket until a stop is
/// asked for: SIGTERM or SIGINT, or a stop marked before the server exits.
pub fn run(executable: PathBuf, data_dir: PathBuf, socket: PathBuf, log: PathBuf) -> Result<()> {
    become_subreaper();
    // A launcher starting is asked to run the server, whatever stop came before.
    take_stop_marker(&data_dir);
    let note = launcher_path(&data_dir);
    let launcher = Launcher {
        pid: std::process::id(),
        version: VERSION.to_string(),
        executable: executable.clone(),
    };
    write_file(
        &note,
        &serde_json::to_string(&launcher).context("noting the launcher")?,
    )?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .context("starting the runtime")?;
    let result = runtime.block_on(
        LauncherLoop {
            executable,
            data_dir: data_dir.clone(),
            socket,
            log,
        }
        .run(),
    );
    // Unless a newer launcher noted itself meanwhile.
    if super::running_launcher(&data_dir).is_some_and(|noted| noted == launcher) {
        super::remove_file(&note).log_err();
    }
    result
}

struct LauncherLoop {
    executable: PathBuf,
    data_dir: PathBuf,
    socket: PathBuf,
    log: PathBuf,
}

/// How waiting on the server ended.
enum Waited {
    Exited,
    StopAsked,
}

impl LauncherLoop {
    async fn run(self) -> Result<()> {
        let mut terminate = signal(SignalKind::terminate()).context("handling SIGTERM")?;
        let mut interrupt = signal(SignalKind::interrupt()).context("handling SIGINT")?;
        // Reaps the servers that handed off and what they leave behind (Linux).
        let mut child_exited = signal(SignalKind::child()).context("handling SIGCHLD")?;
        let mut watched = None;
        loop {
            let pid = match watched.take() {
                Some(pid) => pid,
                None => match answering_pid(&self.socket).await {
                    Some(pid) => {
                        log::info!("adopting the server that's running (pid {pid})");
                        pid
                    }
                    None => match self.start_server().await {
                        Ok(pid) => pid,
                        Err(error) => {
                            log::error!("{error:#}");
                            match self.wait_to_restart(&mut terminate, &mut interrupt).await {
                                Waited::StopAsked => return Ok(()),
                                Waited::Exited => continue,
                            }
                        }
                    },
                },
            };
            let waited = tokio::select! {
                () = wait_for_exit(pid, &mut child_exited) => Waited::Exited,
                _ = terminate.recv() => Waited::StopAsked,
                _ = interrupt.recv() => Waited::StopAsked,
            };
            if let Waited::StopAsked = waited {
                self.stop_server(pid, &mut child_exited).await;
                return Ok(());
            }
            reap_children();
            if take_stop_marker(&self.data_dir) {
                log::info!("the server (pid {pid}) stopped as asked");
                return Ok(());
            }
            if let Some(next) = self.follow(pid).await {
                log::info!("the server (pid {pid}) handed off to pid {next}");
                watched = Some(next);
                continue;
            }
            log::error!(
                "the server (pid {pid}) exited; starting it again in {} seconds",
                RESTART_DELAY.as_secs()
            );
            if let Waited::StopAsked = self.wait_to_restart(&mut terminate, &mut interrupt).await {
                return Ok(());
            }
        }
    }

    /// Starts `agentz-server run` and returns the pid that answers on the socket: its own, or
    /// another server's that started meanwhile (the app's), which is adopted.
    #[allow(
        clippy::disallowed_methods,
        reason = "the launcher's only work is this process, and nothing else runs meanwhile"
    )]
    async fn start_server(&self) -> Result<u32> {
        let log = open_log(&self.log)?;
        let child = std::process::Command::new(&self.executable)
            .arg("run")
            .stdin(std::process::Stdio::null())
            .stdout(log.try_clone().context("opening the log")?)
            .stderr(log)
            // As `agentz-server start` runs it, so signals for the launcher's group don't
            // reach it.
            .process_group(0)
            .spawn()
            .with_context(|| format!("starting {} run", self.executable.display()))?;
        let child = child.id();
        log::info!("started the server (pid {child})");
        let deadline = Instant::now() + START_TIMEOUT;
        loop {
            if let Some(pid) = answering_pid(&self.socket).await {
                return Ok(pid);
            }
            reap_children();
            if !super::pid_is_alive(child) {
                anyhow::bail!(
                    "the server (pid {child}) exited as it started; see {}",
                    self.log.display()
                );
            }
            if Instant::now() >= deadline {
                anyhow::bail!(
                    "the server (pid {child}) didn't listen within {} seconds; see {}",
                    START_TIMEOUT.as_secs(),
                    self.log.display()
                );
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    /// The server the exited one handed off to, if one answers now.
    async fn follow(&self, exited: u32) -> Option<u32> {
        let deadline = Instant::now() + FOLLOW_TIMEOUT;
        loop {
            if let Some(pid) = answering_pid(&self.socket).await
                && pid != exited
            {
                return Some(pid);
            }
            if Instant::now() >= deadline {
                return None;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }

    /// Waits [`RESTART_DELAY`], unless a stop is asked for meanwhile.
    async fn wait_to_restart(&self, terminate: &mut Signal, interrupt: &mut Signal) -> Waited {
        let waited = tokio::select! {
            () = tokio::time::sleep(RESTART_DELAY) => Waited::Exited,
            _ = terminate.recv() => Waited::StopAsked,
            _ = interrupt.recv() => Waited::StopAsked,
        };
        if take_stop_marker(&self.data_dir) {
            log::info!("stopping, as asked");
            return Waited::StopAsked;
        }
        waited
    }

    /// Stops the server as SIGTERM does, and waits for it to exit.
    async fn stop_server(&self, pid: u32, child_exited: &mut Signal) {
        log::info!("stopping the server (pid {pid})");
        // Marked first, so a stop that reaches it otherwise isn't taken for a crash.
        super::mark_stop(&self.data_dir).log_err();
        if let Ok(pid) = libc::pid_t::try_from(pid) {
            // SAFETY: only sends a signal.
            unsafe { libc::kill(pid, libc::SIGTERM) };
        }
        if tokio::time::timeout(super::STOP_TIMEOUT, wait_for_exit(pid, child_exited))
            .await
            .is_err()
        {
            log::error!("the server (pid {pid}) didn't stop");
        }
        reap_children();
        take_stop_marker(&self.data_dir);
    }
}

/// The pid of the server answering on the socket, if one does.
pub async fn answering_pid(socket: &Path) -> Option<u32> {
    let welcome = tokio::time::timeout(WELCOME_TIMEOUT, async {
        let stream = tokio::net::UnixStream::connect(socket).await.ok()?;
        let (mut reader, mut writer) = stream.into_split();
        let hello = ClientHello {
            protocol_version: PROTOCOL_VERSION,
            client_version: VERSION.to_string(),
            client_kind: ClientKind::Cli,
            bare: false,
            machine: None,
            compress: false,
            over_ssh: false,
        };
        write_message(&mut writer, &hello).await.ok()?;
        read_message::<ServerWelcome>(&mut reader).await.ok()?
    })
    .await
    .ok()??;
    Some(welcome.pid)
}

/// Waits for the process to exit, reaping this launcher's children meanwhile.
async fn wait_for_exit(pid: u32, child_exited: &mut Signal) {
    let watch = match exit_watch(pid) {
        // SAFETY: the `OwnedFd` keeps its descriptor open for as long as the `AsyncFd` has it.
        Ok(Some(watch)) => {
            match unsafe { AsyncFd::register_with_interest(watch, tokio::io::Interest::READABLE) } {
                Ok(watch) => Some(watch),
                Err(error) => {
                    let (_, error) = error.into_parts();
                    log::warn!("watching pid {pid} by polling: {error}");
                    None
                }
            }
        }
        // It's gone already.
        Ok(None) => return,
        Err(error) => {
            log::warn!("watching pid {pid} by polling: {error}");
            None
        }
    };
    loop {
        let exited = async {
            if let Some(watch) = &watch
                && watch.readable().await.log_err().is_some()
            {
                // Readable once it has exited, even while it waits to be reaped.
                return true;
            }
            tokio::time::sleep(POLL_INTERVAL).await;
            reap_children();
            !is_running(pid)
        };
        tokio::select! {
            exited = exited => if exited {
                reap_children();
                return;
            },
            _ = child_exited.recv() => reap_children(),
        }
    }
}

/// On Linux, a server's orphans (the server a handoff started, once the old one exits) become
/// the launcher's children rather than init's, so they stay in the service. macOS has no
/// subreaper; there the server is watched by its pid alone.
fn become_subreaper() {
    #[cfg(target_os = "linux")]
    {
        // SAFETY: only sets this process's attribute.
        let result = unsafe {
            libc::prctl(
                libc::PR_SET_CHILD_SUBREAPER,
                1 as libc::c_ulong,
                0 as libc::c_ulong,
                0 as libc::c_ulong,
                0 as libc::c_ulong,
            )
        };
        if result != 0 {
            log::error!(
                "couldn't become the subreaper: {}",
                std::io::Error::last_os_error()
            );
        }
    }
}

/// Whether the process still runs: alive and not a zombie.
fn is_running(pid: u32) -> bool {
    #[cfg(target_os = "linux")]
    {
        std::fs::read_to_string(format!("/proc/{pid}/stat"))
            .ok()
            .and_then(|stat| {
                stat.rsplit_once(')')
                    .and_then(|(_, rest)| rest.split_whitespace().next().map(|state| state != "Z"))
            })
            .unwrap_or(false)
    }
    #[cfg(not(target_os = "linux"))]
    {
        super::pid_is_alive(pid)
    }
}

/// A descriptor that turns readable when the process exits: a pidfd on Linux, a kqueue on
/// macOS. `None` when it has exited already.
fn exit_watch(pid: u32) -> std::io::Result<Option<OwnedFd>> {
    use std::os::fd::FromRawFd as _;

    let pid = libc::pid_t::try_from(pid).map_err(std::io::Error::other)?;
    #[cfg(target_os = "linux")]
    {
        // SAFETY: pidfd_open takes a pid and flags, and returns a new descriptor.
        let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, pid, 0) };
        if fd < 0 {
            let error = std::io::Error::last_os_error();
            if error.raw_os_error() == Some(libc::ESRCH) {
                return Ok(None);
            }
            return Err(error);
        }
        let fd = i32::try_from(fd).map_err(std::io::Error::other)?;
        // SAFETY: the descriptor was just opened, and nothing else holds it.
        Ok(Some(unsafe { OwnedFd::from_raw_fd(fd) }))
    }
    #[cfg(target_os = "macos")]
    {
        // SAFETY: kqueue returns a new descriptor.
        let queue = unsafe { libc::kqueue() };
        if queue < 0 {
            return Err(std::io::Error::last_os_error());
        }
        // SAFETY: the descriptor was just opened, and nothing else holds it.
        let queue = unsafe { OwnedFd::from_raw_fd(queue) };
        // SAFETY: a zeroed kevent is a valid value to fill in.
        let mut event: libc::kevent = unsafe { std::mem::zeroed() };
        event.ident = pid as libc::uintptr_t;
        event.filter = libc::EVFILT_PROC;
        event.flags = libc::EV_ADD | libc::EV_ONESHOT;
        event.fflags = libc::NOTE_EXIT;
        use std::os::fd::AsRawFd as _;
        // SAFETY: registers one event, reading none.
        let registered = unsafe {
            libc::kevent(
                queue.as_raw_fd(),
                &event,
                1,
                std::ptr::null_mut(),
                0,
                std::ptr::null(),
            )
        };
        if registered < 0 {
            let error = std::io::Error::last_os_error();
            if error.raw_os_error() == Some(libc::ESRCH) {
                return Ok(None);
            }
            return Err(error);
        }
        Ok(Some(queue))
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        Err(std::io::Error::other(format!(
            "no way to watch pid {pid} here"
        )))
    }
}

/// Reaps this launcher's exited children: servers it started or that were reparented to it,
/// and on Linux what they left behind.
fn reap_children() {
    loop {
        let mut status = 0;
        // SAFETY: only collects exited children.
        let reaped = unsafe { libc::waitpid(-1, &mut status, libc::WNOHANG) };
        if reaped <= 0 {
            return;
        }
    }
}
