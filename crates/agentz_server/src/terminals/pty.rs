//! The PTY a terminal's event loop reads, whether this server started its process or took
//! it over from the server before it.

use std::fs::File;
use std::io::{self, Read as _, Write as _};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use alacritty_terminal::event::WindowSize;
use alacritty_terminal::tty::{self, ChildEvent, EventedPty, EventedReadWrite};
use anyhow::{Context as _, Result};
use polling::{Event as PollEvent, PollMode, Poller};
use util::ResultExt as _;

/// How often an adopted terminal's process is checked for, since it isn't this server's child
/// to wait for.
const ADOPTED_PROCESS_POLL: Duration = Duration::from_millis(250);
/// `alacritty_terminal`'s keys for a PTY's sources in its event loop's poller (crate-private
/// there).
const PTY_READ_WRITE_TOKEN: usize = 0;
const PTY_CHILD_EVENT_TOKEN: usize = 1;

/// The PTY a terminal's event loop reads: one this server started, or one handed over by the
/// server before it, whose process isn't this server's child.
pub(super) struct TerminalPty {
    pub(super) file: PtyFile,
    pub(super) kind: PtyKind,
}

pub(super) enum PtyKind {
    Started(tty::Pty),
    #[cfg(unix)]
    Adopted(AdoptedPty),
}

impl Drop for TerminalPty {
    fn drop(&mut self) {
        // `tty::Pty` hangs up and waits for its process before it closes the PTY, and nothing
        // reads the PTY by then. What the process writes as it ends fills it, and on macOS
        // `login` and the shell then can't finish exiting, so the wait never ends. Reading it
        // meanwhile lets them end.
        #[cfg(unix)]
        if let PtyKind::Started(pty) = &self.kind {
            let pid = pty.child().id();
            match self.file.file.try_clone() {
                Ok(file) => {
                    std::thread::Builder::new()
                        .name("terminal-drain".into())
                        .spawn(move || drain_pty(&file, pid))
                        .log_err();
                }
                Err(error) => log::error!("failed to read a closed terminal: {error}"),
            }
        }
    }
}

/// Reads and drops what's written to a PTY until `pid`, the process it started, is gone.
#[cfg(unix)]
fn drain_pty(file: &File, pid: u32) {
    let mut buffer = [0u8; 8192];
    let mut poll_fd = libc::pollfd {
        fd: std::os::fd::AsRawFd::as_raw_fd(file),
        events: libc::POLLIN,
        revents: 0,
    };
    while process_exists(pid) {
        // SAFETY: `poll_fd` is one entry with an open descriptor.
        let ready = unsafe { libc::poll(&mut poll_fd, 1, 50) };
        if ready < 0 && io::Error::last_os_error().kind() != io::ErrorKind::Interrupted {
            return;
        }
        if ready <= 0 {
            continue;
        }
        match (&*file).read(&mut buffer) {
            // Every process has let go of the PTY.
            Ok(0) => return,
            Ok(_) => {}
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                ) => {}
            Err(_) => return,
        }
    }
}

/// The PTY's controlling side as the event loop reads and writes it. For a started terminal,
/// a copy of `tty::Pty`'s descriptor.
pub(super) struct PtyFile {
    pub(super) file: File,
    /// For an adopted PTY: told once the other side hangs up, which is how the process's end is
    /// noticed without waiting for it.
    pub(super) hang_up: Option<(std::os::unix::net::UnixStream, bool)>,
}

impl io::Read for PtyFile {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let result = self.file.read(buffer);
        let Some((hang_up, told)) = &mut self.hang_up else {
            return result;
        };
        let hung_up = match &result {
            Ok(0) => !buffer.is_empty(),
            Ok(_) => false,
            #[cfg(unix)]
            Err(error) => error.raw_os_error() == Some(libc::EIO),
            #[cfg(not(unix))]
            Err(_) => false,
        };
        if !hung_up {
            return result;
        }
        if !*told {
            (&*hang_up).write_all(&[1]).log_err();
            *told = true;
        }
        Ok(0)
    }
}

impl io::Write for PtyFile {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        self.file.write(buffer)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

impl EventedReadWrite for TerminalPty {
    type Reader = PtyFile;
    type Writer = PtyFile;

    unsafe fn register(
        &mut self,
        poll: &Arc<Poller>,
        mut interest: PollEvent,
        mode: PollMode,
    ) -> io::Result<()> {
        match &mut self.kind {
            // SAFETY: the caller's.
            PtyKind::Started(pty) => unsafe { pty.register(poll, interest, mode) },
            #[cfg(unix)]
            PtyKind::Adopted(adopted) => {
                interest.key = PTY_READ_WRITE_TOKEN;
                // SAFETY: both sources live as long as the event loop, which deregisters them.
                unsafe {
                    poll.add_with_mode(&self.file.file, interest, mode)?;
                    poll.add_with_mode(
                        &adopted.ended,
                        PollEvent::readable(PTY_CHILD_EVENT_TOKEN),
                        PollMode::Level,
                    )
                }
            }
        }
    }

    fn reregister(
        &mut self,
        poll: &Arc<Poller>,
        mut interest: PollEvent,
        mode: PollMode,
    ) -> io::Result<()> {
        match &mut self.kind {
            PtyKind::Started(pty) => pty.reregister(poll, interest, mode),
            #[cfg(unix)]
            PtyKind::Adopted(adopted) => {
                interest.key = PTY_READ_WRITE_TOKEN;
                poll.modify_with_mode(&self.file.file, interest, mode)?;
                poll.modify_with_mode(
                    &adopted.ended,
                    PollEvent::readable(PTY_CHILD_EVENT_TOKEN),
                    PollMode::Level,
                )
            }
        }
    }

    fn deregister(&mut self, poll: &Arc<Poller>) -> io::Result<()> {
        match &mut self.kind {
            PtyKind::Started(pty) => pty.deregister(poll),
            #[cfg(unix)]
            PtyKind::Adopted(adopted) => {
                poll.delete(&self.file.file)?;
                poll.delete(&adopted.ended)
            }
        }
    }

    fn reader(&mut self) -> &mut PtyFile {
        &mut self.file
    }

    fn writer(&mut self) -> &mut PtyFile {
        &mut self.file
    }
}

impl EventedPty for TerminalPty {
    fn next_child_event(&mut self) -> Option<ChildEvent> {
        match &mut self.kind {
            PtyKind::Started(pty) => pty.next_child_event(),
            #[cfg(unix)]
            PtyKind::Adopted(adopted) => {
                let mut byte = [0u8; 1];
                match (&adopted.ended).read(&mut byte) {
                    // Its exit status went to the process that started it.
                    Ok(read) if read > 0 => Some(ChildEvent::Exited(None)),
                    Ok(_) => None,
                    Err(error) => {
                        if error.kind() != io::ErrorKind::WouldBlock {
                            log::error!("failed to learn whether a terminal ended: {error}");
                        }
                        None
                    }
                }
            }
        }
    }
}

impl alacritty_terminal::event::OnResize for TerminalPty {
    fn on_resize(&mut self, window_size: WindowSize) {
        match &mut self.kind {
            PtyKind::Started(pty) => pty.on_resize(window_size),
            #[cfg(unix)]
            PtyKind::Adopted(_) => {
                let size = libc::winsize {
                    ws_row: window_size.num_lines,
                    ws_col: window_size.num_cols,
                    ws_xpixel: window_size.num_cols.saturating_mul(window_size.cell_width),
                    ws_ypixel: window_size
                        .num_lines
                        .saturating_mul(window_size.cell_height),
                };
                let fd = std::os::fd::AsRawFd::as_raw_fd(&self.file.file);
                // SAFETY: the descriptor is the PTY's, and `size` outlives the call.
                if unsafe { libc::ioctl(fd, libc::TIOCSWINSZ, &size as *const libc::winsize) } < 0 {
                    log::error!(
                        "failed to resize a terminal: {}",
                        io::Error::last_os_error()
                    );
                }
            }
        }
    }
}

/// A PTY handed over by another server. Its process was that server's child, so its end is
/// noticed by the PTY hanging up or the process disappearing.
#[cfg(unix)]
pub(super) struct AdoptedPty {
    child_pid: Option<u32>,
    /// Readable once the process may have ended.
    ended: std::os::unix::net::UnixStream,
    watching: Arc<AtomicBool>,
}

#[cfg(unix)]
impl AdoptedPty {
    /// Also the side that tells `ended`, for the PTY's reader.
    pub(super) fn new(child_pid: Option<u32>) -> Result<(Self, std::os::unix::net::UnixStream)> {
        let (tell, ended) =
            std::os::unix::net::UnixStream::pair().context("watching a terminal's process")?;
        ended
            .set_nonblocking(true)
            .context("watching a terminal's process")?;
        let watching = Arc::new(AtomicBool::new(true));
        if let Some(pid) = child_pid {
            let tell = tell.try_clone().context("watching a terminal's process")?;
            let watching = watching.clone();
            std::thread::Builder::new()
                .name("terminal-process".into())
                .spawn(move || {
                    while watching.load(Ordering::Acquire) {
                        if !process_exists(pid) {
                            (&tell).write_all(&[1]).log_err();
                            return;
                        }
                        std::thread::sleep(ADOPTED_PROCESS_POLL);
                    }
                })
                .context("watching a terminal's process")?;
        }
        Ok((
            Self {
                child_pid,
                ended,
                watching,
            },
            tell,
        ))
    }
}

#[cfg(unix)]
impl Drop for AdoptedPty {
    fn drop(&mut self) {
        self.watching.store(false, Ordering::Release);
        // Hangs up on the process, as `tty::Pty` does when dropped.
        if let Some(pid) = self.child_pid
            && process_exists(pid)
        {
            // SAFETY: only sends a signal.
            unsafe { libc::kill(pid as libc::pid_t, libc::SIGHUP) };
        }
    }
}

/// Whether the process is there, even if it isn't this user's to signal (on macOS a terminal
/// runs `login`, as root).
#[cfg(unix)]
pub(super) fn process_exists(pid: u32) -> bool {
    // SAFETY: signal 0 only checks.
    let result = unsafe { libc::kill(pid as libc::pid_t, 0) };
    let exists = result == 0 || io::Error::last_os_error().raw_os_error() == Some(libc::EPERM);
    exists && !is_zombie(pid)
}

/// An ended process its parent hasn't waited for yet. On Linux `alacritty_terminal` doesn't
/// read a PTY that hung up, so an adopted terminal learns of its end only from this.
#[cfg(target_os = "linux")]
fn is_zombie(pid: u32) -> bool {
    std::fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|stat| {
        stat.rsplit_once(')')
            .and_then(|(_, rest)| rest.split_whitespace().next())
            == Some("Z")
    })
}

#[cfg(all(unix, not(target_os = "linux")))]
fn is_zombie(_pid: u32) -> bool {
    false
}

#[cfg(unix)]
pub(super) fn set_nonblocking(file: &File) -> Result<()> {
    let fd = std::os::fd::AsRawFd::as_raw_fd(file);
    // SAFETY: only reads and sets the descriptor's flags.
    unsafe {
        let flags = libc::fcntl(fd, libc::F_GETFL);
        if flags < 0 || libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) < 0 {
            return Err(io::Error::last_os_error()).context("setting up a terminal's PTY");
        }
    }
    Ok(())
}
