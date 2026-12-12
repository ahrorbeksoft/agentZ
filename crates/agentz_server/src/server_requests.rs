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
use tokio::net::UnixStream;

use crate::VERSION;

pub(crate) type Reader = tokio::net::unix::OwnedReadHalf;
pub(crate) type Writer = tokio::net::unix::OwnedWriteHalf;

/// Connects to the server on this data directory as a command-line client; `None` when none is
/// running. Done by hand rather than with `agentz_client`, so a server refusing the connection
/// (one on another protocol version) can be told apart.
pub(crate) async fn connect_cli(socket: &Path) -> Result<Option<(Reader, Writer, ServerWelcome)>> {
    let Ok(stream) = UnixStream::connect(socket).await else {
        return Ok(None);
    };
    let (mut reader, mut writer) = stream.into_split();
    let hello = ClientHello {
        protocol_version: PROTOCOL_VERSION,
        client_version: VERSION.to_string(),
        client_kind: ClientKind::Cli,
        bare: false,
        machine: agentz_client::hostname(),
    };
    write_message(&mut writer, &hello).await?;
    let welcome: ServerWelcome = read_message(&mut reader)
        .await?
        .context("the server closed the connection")?;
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
    let connected = connect_cli(&socket).await?;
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
        let pid = libc::pid_t::try_from(welcome.pid).context("the server's pid")?;
        // SAFETY: only sends a signal.
        if unsafe { libc::kill(pid, libc::SIGTERM) } != 0 {
            return Err(std::io::Error::last_os_error())
                .with_context(|| format!("stopping pid {pid}"));
        }
    } else if let Some(result) = request_once(&mut reader, &mut writer, Request::Shutdown).await? {
        result.map_err(|error| anyhow!("the server refused to stop: {}", error.message))?;
        // The server closes the connection once it has stopped.
        while read_message::<ServerMessage>(&mut reader).await?.is_some() {}
    }
    // It removes its socket just after.
    let deadline = Instant::now() + service::STOP_TIMEOUT;
    while socket.exists() {
        if Instant::now() >= deadline {
            bail!("the server didn't exit (pid {})", welcome.pid);
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    log::info!("stopped the server (pid {})", welcome.pid);
    Ok(())
}
