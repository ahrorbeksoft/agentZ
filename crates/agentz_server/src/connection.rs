//! One client's connection: the handshake, then requests in and messages out, or only the
//! bare protocol's ([`crate::bare_connection`]).

use agentz_protocol::server_status::ConnectedClient;
use agentz_protocol::{
    ClientHello, ClientMessage, MessageReader, MessageWriter, PROTOCOL_VERSION, ServerMessage,
    ServerWelcome, read_message, write_message,
};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Result, anyhow};
use futures::StreamExt as _;
use futures::channel::mpsc;
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt as _};

use crate::self_update::UpdateContext;
use crate::server::{ClientId, Input};

/// How long a client that was refused may take to hang up: it does as it reads why.
const REFUSED_CLIENT_TIMEOUT: Duration = Duration::from_secs(10);

/// Serves the client until either side closes the connection or `until` resolves (a
/// device revoked, a restart closing every connection). `from_network`: it came over the
/// network, not the server's own socket, so it's on another computer whatever it says.
pub(crate) async fn serve(
    stream: impl AsyncRead + AsyncWrite + Send + 'static,
    client: ClientId,
    from_network: bool,
    mut welcome: ServerWelcome,
    inputs: mpsc::UnboundedSender<Input>,
    update: Arc<UpdateContext>,
    until: impl Future<Output = ()> + Send,
) -> Result<()> {
    let mut until = std::pin::pin!(until);
    let (mut reader, mut writer) = tokio::io::split(stream);
    // A client that never says hello still goes when `until` resolves: a restart closes
    // every connection before it starts the new server.
    let hello = tokio::select! {
        hello = read_message::<ClientHello>(&mut reader) => hello?,
        () = &mut until => return Ok(()),
    };
    let Some(hello) = hello else {
        return Ok(());
    };
    // A client of another protocol can still update the server (round topic 9 A), and
    // nothing else.
    let gated = hello.protocol_version != PROTOCOL_VERSION;
    if gated || hello.bare {
        if gated {
            welcome.error = Some(format!(
                "the server speaks protocol version {PROTOCOL_VERSION}, the client {}",
                hello.protocol_version
            ));
        }
        write_message(&mut writer, &welcome).await?;
        log::info!(
            "client {client} connected to update the server: {:?} {} (protocol {})",
            hello.client_kind,
            hello.client_version,
            hello.protocol_version
        );
        return tokio::select! {
            result = async {
                let served =
                    crate::bare_connection::serve(&mut reader, &mut writer, inputs, update).await;
                if served.is_err() && !hello.bare {
                    hang_up(&mut reader, &mut writer).await;
                }
                served
            } => result,
            () = &mut until => Ok(()),
        };
    }
    write_message(&mut writer, &welcome).await?;
    log::info!(
        "client {client} connected: {:?} {}{}",
        hello.client_kind,
        hello.client_version,
        if hello.compress { ", compressed" } else { "" }
    );
    // From here on, both ways.
    let mut message_writer = MessageWriter::new(hello.compress);
    let mut message_reader = MessageReader::new(hello.compress);

    let (outgoing, mut outgoing_messages) = mpsc::unbounded::<ServerMessage>();
    inputs
        .unbounded_send(Input::Connected {
            client,
            outgoing,
            hello: ConnectedClient {
                kind: hello.client_kind,
                version: hello.client_version,
                machine: hello.machine,
                remote: from_network || hello.over_ssh,
            },
        })
        .map_err(|_| anyhow!("the server has stopped"))?;

    let write = async {
        while let Some(message) = outgoing_messages.next().await {
            message_writer.write(&mut writer, &message).await?;
        }
        anyhow::Ok(())
    };
    let read = async {
        while let Some(message) = message_reader
            .read::<ClientMessage>(&mut reader, &mut || {})
            .await?
        {
            match message {
                ClientMessage::Request { id, request } => {
                    if inputs
                        .unbounded_send(Input::Request {
                            client,
                            id,
                            request,
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            }
        }
        anyhow::Ok(())
    };
    let result = tokio::select! {
        result = write => result,
        result = read => result,
        () = &mut until => Ok(()),
    };
    inputs.unbounded_send(Input::Disconnected(client)).ok();
    log::info!("client {client} disconnected");
    result
}

/// Ends a refused client's connection, taking what it had already sent until it hangs up
/// too. It sent its first requests with its hello, and closing with those unread resets the
/// connection, which can take the welcome that says why along: the client then takes this
/// server for one that's offline, not one that speaks another protocol.
async fn hang_up(reader: &mut (impl AsyncRead + Unpin), writer: &mut (impl AsyncWrite + Unpin)) {
    let hanging_up = async {
        writer.shutdown().await?;
        tokio::io::copy(reader, &mut tokio::io::sink()).await
    };
    if let Ok(Err(error)) = tokio::time::timeout(REFUSED_CLIENT_TIMEOUT, hanging_up).await {
        log::debug!("a refused client went: {error}");
    }
}
