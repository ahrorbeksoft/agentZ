//! The server's Windows named pipe. The pipe lives in the kernel rather than the data
//! directory, and its DACL admits only this user (besides the system), as herdr's does.

#![cfg(windows)]

use std::io;
use std::mem::size_of;
use std::os::windows::io::{AsRawHandle as _, FromRawHandle as _, OwnedHandle};
use std::path::Path;
use std::ptr::null_mut;
use std::time::{Duration, Instant};

use interprocess::ConnectWaitMode;
use interprocess::os::windows::named_pipe::{PipeListenerOptions, pipe_mode, tokio as tokio_pipe};
use interprocess::os::windows::security_descriptor::SecurityDescriptor;
use tokio::sync::mpsc;
use windows_sys::Win32::Security::{
    GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation,
};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

pub(crate) type PipeStream = tokio_pipe::DuplexPipeStream<pipe_mode::Bytes>;

type PipeListener = tokio_pipe::PipeListener<pipe_mode::Bytes, pipe_mode::Bytes>;

/// The pipe, accepted on from the moment it's made, not only once the server is ready to
/// serve. A client connects to the instance waiting for one whether or not anything accepts
/// it, and until it's accepted, the next client finds the pipe busy. `start`'s probe, which
/// connects as soon as the pipe is there and hangs up, then left every client after it waiting
/// for as long as the server took to start (seconds, under load), longer than they wait for a
/// busy pipe, and they took it for no server at all: `update --latest` installed over a
/// running server. Connections accepted early wait here until the server serves them.
pub(crate) struct LocalListener {
    accepted: mpsc::UnboundedReceiver<io::Result<PipeStream>>,
    accepting: tokio::task::JoinHandle<()>,
}

impl LocalListener {
    pub(crate) fn bind(path: &Path) -> io::Result<Self> {
        let descriptor = user_security_descriptor()?;
        let listener = PipeListenerOptions::new()
            .path(path)
            .input_buffer_size_hint(64 * 1024)
            .output_buffer_size_hint(64 * 1024)
            .security_descriptor(Some(descriptor))
            .create_tokio_duplex::<pipe_mode::Bytes>()?;
        Ok(Self::accepting(listener))
    }

    fn accepting(listener: PipeListener) -> Self {
        let (sender, accepted) = mpsc::unbounded_channel();
        let accepting = tokio::spawn(async move {
            loop {
                let connection = listener.accept().await;
                let failed = connection.is_err();
                if sender.send(connection).is_err() {
                    break;
                }
                // Not to spin while the pipe can't make instances.
                if failed {
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
            }
        });
        Self {
            accepted,
            accepting,
        }
    }

    /// Binds the pipe in place of a server that just stopped to restart into this one. It
    /// closes its instances of the pipe first, but one it took longer to let go of (a
    /// connection it had to end by force) would have Windows refuse to make the pipe again
    /// ("Access is denied"), so this tries again for a while.
    pub(crate) async fn bind_after_restart(path: &Path) -> io::Result<Self> {
        let deadline = Instant::now() + crate::BIND_RETRY_TIMEOUT;
        let mut logged = false;
        loop {
            match Self::bind(path) {
                Err(error)
                    if error.kind() == io::ErrorKind::PermissionDenied
                        && Instant::now() < deadline =>
                {
                    if !logged {
                        log::info!("waiting for the server before to let go of the pipe: {error}");
                        logged = true;
                    }
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
                result => return result,
            }
        }
    }

    pub(crate) async fn accept(&mut self) -> io::Result<PipeStream> {
        self.accepted
            .recv()
            .await
            .unwrap_or_else(|| Err(io::Error::other("the pipe stopped accepting")))
    }

    /// Closes every instance of the pipe, the one waiting for a client included, before it
    /// returns: Windows refuses to make the pipe again for the next server until then.
    pub(crate) async fn close(mut self) {
        self.accepting.abort();
        if let Err(error) = (&mut self.accepting).await
            && !error.is_cancelled()
        {
            log::error!("accepting on the pipe failed: {error}");
        }
    }
}

impl Drop for LocalListener {
    fn drop(&mut self) {
        self.accepting.abort();
    }
}

/// Whether a server accepts connections on the pipe now.
pub(crate) fn probe(path: &Path) -> bool {
    use interprocess::os::windows::named_pipe::DuplexPipeStream;

    DuplexPipeStream::<pipe_mode::Bytes>::connect_by_path_with_wait_mode(
        path,
        ConnectWaitMode::Timeout(Duration::from_millis(100)),
    )
    .is_ok()
}

/// A descriptor that admits the system and this user. The mandatory label is high when the
/// server itself is elevated, as herdr's is, so an unelevated process can't use an elevated
/// server; otherwise medium integrity allows the user's ordinary clients.
fn user_security_descriptor() -> io::Result<SecurityDescriptor> {
    let integrity = if token_is_elevated()? { "HI" } else { "ME" };
    let sid = paths::user_sid()?;
    let sddl = widestring::U16CString::from_str(format!(
        "D:P(A;;GA;;;SY)(A;;GRGW;;;{sid})S:(ML;;NRNW;;;{integrity})"
    ))
    .map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error))?;
    SecurityDescriptor::deserialize(&sddl)
}

fn token_is_elevated() -> io::Result<bool> {
    let mut token = null_mut();
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: OpenProcessToken returned a handle we now own.
    let token = unsafe { OwnedHandle::from_raw_handle(token) };
    let mut elevation = TOKEN_ELEVATION::default();
    let mut needed = 0;
    if unsafe {
        GetTokenInformation(
            token.as_raw_handle(),
            TokenElevation,
            (&mut elevation as *mut TOKEN_ELEVATION).cast(),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut needed,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(elevation.TokenIsElevated != 0)
}
