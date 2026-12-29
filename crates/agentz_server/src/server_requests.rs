//! The commands that ask the running server something over its socket: `stop`, and the
//! connection it shares with `status`. `update` speaks the bare protocol (`update_command`).

use std::path::Path;
use std::time::{Duration, Instant};

use agentz_protocol::{
    ClientHello, ClientKind, ClientMessage, PROTOCOL_VERSION, Request, Response, ServerMessage,
    ServerWelcome, read_message, write_message,
};
use agentz_server::service::{self, ServiceDefinition};
use anyhow::{Context as _, Result, anyhow, bail};

use crate::VERSION;

pub(crate) type Reader = tokio::io::ReadHalf<agentz_client::BoxedByteStream>;
pub(crate) type Writer = tokio::io::WriteHalf<agentz_client::BoxedByteStream>;

/// A server that takes connections and never answers them: stopped or stuck.
#[derive(Debug)]
pub(crate) struct NotAnswering {
    /// Its pid, as it noted it when it started.
    pub(crate) pid: Option<u32>,
}

impl std::fmt::Display for NotAnswering {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.pid {
            Some(pid) => write!(
                formatter,
                "The server (pid {pid}) takes connections but doesn't answer."
            ),
            None => write!(
                formatter,
                "The server takes connections but doesn't answer."
            ),
        }
    }
}

impl std::error::Error for NotAnswering {}

/// Connects to the server on this data directory as a command-line client; `None` when none is
/// running. Done by hand rather than with `agentz_client`, so a server refusing the connection
/// (one on another protocol version) can be told apart. Fails with [`NotAnswering`] when it
/// says nothing within [`agentz_client::LOCAL_WELCOME_TIMEOUT`].
pub(crate) async fn connect_cli(socket: &Path) -> Result<Option<(Reader, Writer, ServerWelcome)>> {
    let Ok(stream) = agentz_client::connect_local_stream(socket).await else {
        return Ok(None);
    };
    let (mut reader, mut writer) = tokio::io::split(stream);
    let hello = ClientHello {
        protocol_version: PROTOCOL_VERSION,
        client_version: VERSION.to_string(),
        client_kind: ClientKind::Cli,
        bare: false,
        machine: agentz_client::hostname(),
        compress: false,
        over_ssh: false,
    };
    let welcome = tokio::time::timeout(agentz_client::LOCAL_WELCOME_TIMEOUT, async {
        write_message(&mut writer, &hello).await?;
        read_message::<ServerWelcome>(&mut reader)
            .await?
            .context("the server closed the connection")
    })
    .await
    .map_err(|_| NotAnswering {
        pid: std::fs::read_to_string(paths::server_pid_file())
            .ok()
            .and_then(|pid| pid.trim().parse().ok()),
    })??;
    Ok(Some((reader, writer, welcome)))
}

/// Sends `request` and returns its answer, or `None` when the server closes the connection
/// first.
pub(crate) async fn request_once(
    reader: &mut Reader,
    writer: &mut Writer,
    request: Request,
) -> Result<Option<Result<Response, agentz_protocol::ErrorResponse>>> {
    write_message(writer, &ClientMessage::Request { id: 1, request }).await?;
    while let Some(message) = read_message::<ServerMessage>(reader).await? {
        if let ServerMessage::Response { id: 1, result } = message {
            return Ok(Some(result));
        }
    }
    Ok(None)
}

/// Stops the server for good: through the boot service when it's installed, so the service
/// doesn't start it again, and marked for a launcher run by hand.
pub(crate) async fn stop() -> Result<()> {
    let socket = paths::server_socket();
    let running = connect_cli(&socket)
        .await
        .ok()
        .flatten()
        .map(|(_, _, welcome)| welcome.pid);
    let definition = ServiceDefinition::current()?;
    if service::is_installed(&definition) {
        match service::stop(&definition).await {
            Ok(()) => log::info!("stopped the service {}", definition.name),
            Err(error) => log::warn!("couldn't stop the service: {error:#}"),
        }
    }
    let connected = match connect_cli(&socket).await {
        Err(error) => match error.downcast_ref::<NotAnswering>() {
            Some(NotAnswering { pid: Some(pid) }) => {
                bail!("{error} End it with `{}`.", end_process_command(*pid))
            }
            _ => return Err(error),
        },
        connected => connected?,
    };
    // A launcher run by hand exits once the server does, rather than start it again; it's
    // marked even while it waits to start a server that crashed.
    if connected
        .as_ref()
        .is_some_and(|(_, _, welcome)| welcome.service)
        || service::running_launcher(paths::data_dir()).is_some()
    {
        service::mark_stop(paths::data_dir())?;
    }
    let Some((mut reader, mut writer, welcome)) = connected else {
        match running {
            Some(pid) => log::info!("stopped the server (pid {pid})"),
            None => log::info!("no server is running"),
        }
        return Ok(());
    };
    if let Some(error) = &welcome.error {
        // It takes no requests from this binary, but stops for SIGTERM as for a request.
        log::info!("the server refused the connection ({error}), so it's sent SIGTERM");
        drop((reader, writer));
        #[cfg(unix)]
        {
            let pid = libc::pid_t::try_from(welcome.pid).context("the server's pid")?;
            // SAFETY: only sends a signal.
            if unsafe { libc::kill(pid, libc::SIGTERM) } != 0 {
                return Err(std::io::Error::last_os_error())
                    .with_context(|| format!("stopping pid {pid}"));
            }
        }
        #[cfg(windows)]
        terminate_process(welcome.pid)?;
    } else if let Some(result) = request_once(&mut reader, &mut writer, Request::Shutdown).await? {
        result.map_err(|error| anyhow!("the server refused to stop: {}", error.message))?;
        // The server closes the connection once it has stopped.
        while read_message::<ServerMessage>(&mut reader).await?.is_some() {}
    }
    // It removes its socket or exits just after.
    let deadline = Instant::now() + service::STOP_TIMEOUT;
    while server_still_up(&socket, welcome.pid) {
        if Instant::now() >= deadline {
            bail!("the server didn't exit (pid {})", welcome.pid);
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    log::info!("stopped the server (pid {})", welcome.pid);
    Ok(())
}

/// What ends a process that no longer listens to anyone.
pub(crate) fn end_process_command(pid: u32) -> String {
    if cfg!(windows) {
        format!("taskkill /F /PID {pid}")
    } else {
        format!("kill -9 {pid}")
    }
}

#[cfg(unix)]
fn server_still_up(socket: &Path, _pid: u32) -> bool {
    socket.exists()
}

#[cfg(windows)]
fn server_still_up(_socket: &Path, pid: u32) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, STILL_ACTIVE};
    use windows_sys::Win32::System::Threading::{
        GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };

    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if process.is_null() {
        return false;
    }
    let mut exit_code = 0;
    let running = unsafe { GetExitCodeProcess(process, &mut exit_code) } != 0
        && exit_code as i32 == STILL_ACTIVE;
    if unsafe { CloseHandle(process) } == 0 {
        log::warn!("failed to close the server process handle");
    }
    running
}

#[cfg(windows)]
fn terminate_process(pid: u32) -> Result<()> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_TERMINATE, TerminateProcess};

    let process = unsafe { OpenProcess(PROCESS_TERMINATE, 0, pid) };
    if process.is_null() {
        return Err(std::io::Error::last_os_error()).context("opening the server");
    }
    let terminated = unsafe { TerminateProcess(process, 1) };
    if unsafe { CloseHandle(process) } == 0 {
        log::warn!("failed to close the server process handle");
    }
    if terminated == 0 {
        return Err(std::io::Error::last_os_error()).context("stopping the server");
    }
    Ok(())
}
