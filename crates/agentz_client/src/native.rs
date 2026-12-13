//! Connections over a byte stream on a tokio runtime: this machine's socket, or SSH's proxy.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use agentz_protocol::{
    ClientHello, ClientKind, ClientMessage, PROTOCOL_VERSION, ServerMessage, ServerWelcome,
    read_message, write_message,
};
use anyhow::{Context as _, Result, anyhow, bail};
use futures::StreamExt as _;
use futures::channel::mpsc;
use tokio::io::{AsyncRead, AsyncWrite};

use crate::{Connection, Events, LOCAL_WELCOME_TIMEOUT, Parts, check_welcome};

impl Connection {
    /// Says hello over the stream and, if the server accepts within `welcome_timeout`, starts
    /// reading and writing on the runtime.
    pub async fn new(
        runtime: &tokio::runtime::Handle,
        stream: impl AsyncRead + AsyncWrite + Send + 'static,
        client_kind: ClientKind,
        client_version: String,
        welcome_timeout: Duration,
    ) -> Result<(Self, Events)> {
        let (mut reader, mut writer) = tokio::io::split(stream);
        let hello = ClientHello {
            protocol_version: PROTOCOL_VERSION,
            client_version,
            client_kind,
            bare: false,
            machine: hostname(),
        };
        let welcome = runtime
            .spawn(async move {
                let handshake = async {
                    write_message(&mut writer, &hello).await?;
                    let welcome: ServerWelcome = read_message(&mut reader)
                        .await?
                        .context("the server closed the connection")?;
                    anyhow::Ok(welcome)
                };
                // The whole answer, not each read: a server that sends part of it and stalls
                // would otherwise hold the connection forever.
                let welcome = tokio::time::timeout(welcome_timeout, handshake)
                    .await
                    .map_err(|_| {
                        anyhow!(
                            "agentz-server didn't answer within {} seconds",
                            welcome_timeout.as_secs()
                        )
                    })??;
                anyhow::Ok((welcome, reader, writer))
            })
            .await
            .context("the connection task ended")?;
        let (welcome, mut reader, mut writer) = welcome?;
        check_welcome(&welcome)?;

        let (outgoing, mut outgoing_messages) = mpsc::unbounded::<ClientMessage>();
        let (incoming, incoming_receiver) = mpsc::unbounded();
        let writing = runtime.spawn(async move {
            while let Some(message) = outgoing_messages.next().await {
                if let Err(error) = write_message(&mut writer, &message).await {
                    log::warn!("failed to write to the server: {error:#}");
                    break;
                }
            }
        });
        let reading = runtime.spawn(async move {
            loop {
                let message = match read_message::<ServerMessage>(&mut reader).await {
                    Ok(Some(message)) => message.into(),
                    Ok(None) => break,
                    Err(error) => {
                        log::warn!("failed to read from the server: {error:#}");
                        break;
                    }
                };
                if incoming.unbounded_send(message).is_err() {
                    break;
                }
            }
        });

        Ok(Self::from_parts(
            Parts {
                welcome,
                outgoing,
                incoming: incoming_receiver,
            },
            Arc::new([writing.abort_handle(), reading.abort_handle()]),
        ))
    }
}

/// This machine's name, which the client gives the server in its hello.
pub fn hostname() -> Option<String> {
    #[cfg(unix)]
    {
        let mut buffer = [0u8; 256];
        // SAFETY: the buffer is as long as the length given.
        if unsafe { libc::gethostname(buffer.as_mut_ptr().cast(), buffer.len()) } != 0 {
            return None;
        }
        let length = buffer.iter().position(|byte| *byte == 0)?;
        let name = String::from_utf8_lossy(&buffer[..length]).into_owned();
        return Some(name).filter(|name| !name.is_empty());
    }
    #[cfg(windows)]
    {
        std::env::var("COMPUTERNAME")
            .ok()
            .filter(|name| !name.is_empty())
    }
}

#[doc(hidden)]
pub trait ByteStream: AsyncRead + AsyncWrite + Send + Unpin {}
impl<T: AsyncRead + AsyncWrite + Send + Unpin> ByteStream for T {}

#[doc(hidden)]
pub type BoxedByteStream = Box<dyn ByteStream>;

/// Opens the server's local IPC endpoint as a byte stream.
#[doc(hidden)]
pub async fn connect_local_stream(socket: &Path) -> std::io::Result<BoxedByteStream> {
    #[cfg(unix)]
    {
        return tokio::net::UnixStream::connect(socket)
            .await
            .map(|stream| Box::new(stream) as BoxedByteStream);
    }
    #[cfg(windows)]
    {
        use interprocess::ConnectWaitMode;
        use interprocess::os::windows::named_pipe::{pipe_mode, tokio::DuplexPipeStream};

        // Waits only while the pipe exists with every instance taken: the server makes the
        // next one after each connection, which a busy machine can hold up for seconds.
        return DuplexPipeStream::<pipe_mode::Bytes>::connect_by_path_with_wait_mode(
            socket,
            ConnectWaitMode::Timeout(Duration::from_secs(5)),
        )
        .await
        .map(|stream| Box::new(stream) as BoxedByteStream);
    }
}

/// Connects to the server listening on `socket`.
pub async fn connect_local(
    runtime: &tokio::runtime::Handle,
    socket: &Path,
    client_kind: ClientKind,
    client_version: String,
) -> Result<(Connection, Events)> {
    let path = socket.to_path_buf();
    let stream = runtime
        .spawn(async move { connect_local_stream(&path).await })
        .await
        .context("the connection task ended")?
        .with_context(|| format!("connecting to {}", socket.display()))?;
    Connection::new(
        runtime,
        stream,
        client_kind,
        client_version,
        LOCAL_WELCOME_TIMEOUT,
    )
    .await
}

/// Runs `agentz-server start`, which returns once a server is listening.
pub async fn start_local_server(runtime: &tokio::runtime::Handle, binary: &Path) -> Result<()> {
    let mut command = tokio::process::Command::new(binary);
    child_process::without_window(&mut command)
        .arg("start")
        .stdin(std::process::Stdio::null());
    let output = runtime
        .spawn(async move { child_process::output(&mut command).await })
        .await
        .context("the start task ended")?
        .with_context(|| format!("running {} start", binary.display()))?;
    if !output.status.success() {
        bail!(
            "{} start failed ({}): {}",
            binary.display(),
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(())
}
