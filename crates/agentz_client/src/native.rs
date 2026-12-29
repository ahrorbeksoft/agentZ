//! Connections over a byte stream on a tokio runtime: this machine's socket, or SSH's proxy.

use std::path::Path;
use std::time::Duration;

use agentz_protocol::network::NetworkWelcome;
use agentz_protocol::{
    ClientHello, ClientKind, ClientMessage, MessageReader, MessageWriter, PROTOCOL_VERSION,
    ServerMessage, ServerWelcome, read_message,
};
use anyhow::{Context as _, Result, anyhow, bail};
use futures::StreamExt as _;
use futures::channel::mpsc;
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt as _};

use crate::{
    Connection, Events, Handshake, LOCAL_WELCOME_TIMEOUT, Parts, Pipeline, Started, Unanswered,
    admitted, check_welcome,
};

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
        let started = Self::start(
            runtime,
            stream,
            Handshake::new(client_kind, client_version, welcome_timeout),
        )
        .await?;
        Ok((started.connection, started.events))
    }

    /// Sends the handshake's flight at once (the device's hello, the protocol's, the first
    /// requests) and, once the server welcomes it within the handshake's timeout, starts
    /// reading and writing on the runtime.
    pub async fn start(
        runtime: &tokio::runtime::Handle,
        stream: impl AsyncRead + AsyncWrite + Send + 'static,
        handshake: Handshake,
    ) -> Result<Started> {
        let (mut reader, mut writer) = tokio::io::split(stream);
        let pipeline = Pipeline::new();
        let (first_messages, first_responses) = pipeline.first(handshake.first_requests);
        let hello = ClientHello {
            protocol_version: PROTOCOL_VERSION,
            client_version: handshake.client_version,
            client_kind: handshake.client_kind,
            bare: false,
            machine: hostname(),
            compress: handshake.compress,
            over_ssh: handshake.over_ssh,
        };
        // The hellos are plain; what follows the welcome is compressed when asked.
        let mut flight = Vec::new();
        if let Some(device) = &handshake.device {
            flight.extend(MessageWriter::Plain.frames(device)?);
        }
        flight.extend(MessageWriter::Plain.frames(&hello)?);
        let mut message_writer = MessageWriter::new(handshake.compress);
        for message in &first_messages {
            flight.extend(message_writer.frames(message)?);
        }
        let says_who = handshake.device.is_some();
        let asks_first = !first_messages.is_empty();
        let welcome_timeout = handshake.welcome_timeout;
        let answered = runtime
            .spawn(async move {
                let exchange = async {
                    let write = async {
                        writer.write_all(&flight).await?;
                        writer.flush().await?;
                        anyhow::Ok(())
                    };
                    let read = async {
                        let device = if says_who {
                            let welcome: NetworkWelcome =
                                read_answer(&mut reader, asks_first).await?;
                            Some(admitted(welcome)?)
                        } else {
                            None
                        };
                        let welcome: ServerWelcome = read_answer(&mut reader, asks_first).await?;
                        check_welcome(&welcome)?;
                        anyhow::Ok((device, welcome))
                    };
                    // A refusal may come while the flight is still being written; it's what
                    // the device is told, not the write's failure.
                    let (written, read) = futures::join!(write, read);
                    let answer = read?;
                    written?;
                    anyhow::Ok(answer)
                };
                // The whole answer, not each read: a server that sends part of it and stalls
                // would otherwise hold the connection forever.
                let answer = tokio::time::timeout(welcome_timeout, exchange)
                    .await
                    .map_err(|_| {
                        anyhow!(
                            "agentz-server didn't answer within {} seconds",
                            welcome_timeout.as_secs()
                        )
                    })??;
                anyhow::Ok((answer, reader, writer))
            })
            .await
            .context("the connection task ended")?;
        let ((device, welcome), mut reader, mut writer) = answered?;

        let (outgoing, mut outgoing_messages) = mpsc::unbounded::<ClientMessage>();
        let (incoming, incoming_receiver) = mpsc::unbounded();
        let writing = runtime.spawn(async move {
            while let Some(message) = outgoing_messages.next().await {
                if let Err(error) = message_writer.write(&mut writer, &message).await {
                    log::warn!("failed to write to the server: {error:#}");
                    break;
                }
            }
        });
        let activity = pipeline.activity.clone();
        let mut message_reader = MessageReader::new(handshake.compress);
        let reading = runtime.spawn(async move {
            let mut on_frame = move || activity.touch();
            loop {
                let message = match message_reader
                    .read::<ServerMessage>(&mut reader, &mut on_frame)
                    .await
                {
                    Ok(Some(message)) => message,
                    Ok(None) => break,
                    Err(error) => {
                        log::warn!("failed to read from the server: {error:#}");
                        break;
                    }
                };
                let Some(message) = crate::Incoming::from_server(message) else {
                    continue;
                };
                if incoming.unbounded_send(message).is_err() {
                    break;
                }
            }
        });

        let (connection, events) = Self::from_parts(
            Parts {
                welcome,
                outgoing,
                incoming: incoming_receiver,
                pipeline,
            },
            writing.abort_handle(),
            reading.abort_handle(),
        );
        Ok(Started {
            connection,
            events,
            first_responses,
            device,
        })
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

/// The server's answer to a hello. With first requests sent along (`asks_first`), one that
/// doesn't come is told as [`Unanswered`].
async fn read_answer<T: serde::de::DeserializeOwned>(
    reader: &mut (impl AsyncRead + Unpin),
    asks_first: bool,
) -> Result<T> {
    let error = match read_message(reader).await {
        Ok(Some(answer)) => return Ok(answer),
        Ok(None) => anyhow!("the server closed the connection"),
        Err(error) => error,
    };
    Err(match asks_first {
        true => error.context(Unanswered),
        false => error,
    })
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
