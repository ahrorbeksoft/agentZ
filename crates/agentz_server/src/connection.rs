//! One client's connection: the handshake, then requests in and messages out, or only the
//! bare protocol's ([`crate::bare_connection`]).

use agentz_protocol::server_status::ConnectedClient;
use agentz_protocol::{
    ClientHello, ClientMessage, ErrorResponse, MessageReader, MessageWriter, PROTOCOL_VERSION,
    ServerMessage, ServerWelcome, TooLarge, UnknownMessage, read_message, write_message,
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

/// Said as a client sends what isn't even the outline of a message.
const UNREADABLE_MESSAGE: &str =
    "The server couldn't read what this app sent. Update the older of the two.";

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
    // What the connection answers by itself. Its own channel, as the server ends the
    // connection by dropping its sender.
    let (answers, mut own_answers) = mpsc::unbounded::<ServerMessage>();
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
        loop {
            let message = futures::select_biased! {
                message = own_answers.select_next_some() => message,
                message = outgoing_messages.next() => match message {
                    Some(message) => message,
                    None => break,
                },
            };
            let closes = matches!(message, ServerMessage::Closing { .. });
            send(&mut message_writer, &mut writer, message).await?;
            if closes {
                break;
            }
        }
        anyhow::Ok(())
    };
    let mut closes_with_reason = false;
    let read = async {
        loop {
            let message = match message_reader
                .read::<ClientMessage>(&mut reader, &mut || {})
                .await
            {
                Ok(Some(message)) => message,
                Ok(None) => break,
                Err(error) if error.is::<std::io::Error>() => return Err(error),
                Err(error) => {
                    closes_with_reason = true;
                    let reason = UNREADABLE_MESSAGE.to_string();
                    answers
                        .unbounded_send(ServerMessage::Closing { reason })
                        .ok();
                    // The writing ends once that's sent, and the connection with it.
                    tokio::time::sleep(REFUSED_CLIENT_TIMEOUT).await;
                    return Err(error);
                }
            };
            match message {
                // The client is of another version, though of the same protocol: this alone
                // fails, and the user reads why.
                Err(UnknownMessage::Request { id, name }) => {
                    log::warn!("client {client} sent a request this server doesn't know: {name}");
                    let message = format!("this server doesn't know {name}; update it");
                    let result = Err(ErrorResponse { message });
                    answers
                        .unbounded_send(ServerMessage::Response { id, result })
                        .ok();
                }
                // A client sends nothing else.
                Err(unknown) => log::warn!("client {client} sent {unknown:?}"),
                Ok(ClientMessage::Request { id, request }) => {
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
    if closes_with_reason {
        hang_up(&mut reader, &mut writer).await;
    }
    result
}

/// Sends one message. An answer too large for a frame is answered with that error, so the
/// request fails alone. A too large event ends the connection: left out, the client would
/// follow a state it doesn't have.
async fn send(
    message_writer: &mut MessageWriter,
    writer: &mut (impl AsyncWrite + Unpin),
    message: ServerMessage,
) -> Result<()> {
    let sent = message_writer.write(writer, &message).await;
    match (sent, message) {
        (Err(error), ServerMessage::Response { id, .. }) if error.is::<TooLarge>() => {
            log::error!("the answer to request {id}: {error}");
            let result = Err(ErrorResponse {
                message: "The answer is too large to send.".into(),
            });
            message_writer
                .write(writer, &ServerMessage::Response { id, result })
                .await
        }
        (sent, _) => sent,
    }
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

#[cfg(test)]
mod tests {
    use agentz_protocol::browser_files::BrowserFilesResponse;
    use agentz_protocol::{Event, MAX_FRAME_SIZE, Response};

    use super::*;

    /// One answer too large for a frame fails its request, not the connection every thread and
    /// terminal of the machine is on.
    #[tokio::test]
    async fn a_too_large_answer_fails_only_its_request() {
        let mut writer = MessageWriter::new(true);
        let mut reader = MessageReader::new(true);
        let mut sent = Vec::new();
        let file = BrowserFilesResponse::File {
            name: "big.bin".into(),
            data: "a".repeat(MAX_FRAME_SIZE),
        };
        let answer = |id, response| ServerMessage::Response {
            id,
            result: Ok(response),
        };
        let too_large = answer(1, Response::BrowserFiles(file));
        send(&mut writer, &mut sent, too_large)
            .await
            .expect("goes on");
        send(&mut writer, &mut sent, answer(2, Response::Ok))
            .await
            .expect("sends");

        let mut received = sent.as_slice();
        let mut next = async || {
            let mut heard = || {};
            let message = reader.read::<ServerMessage>(&mut received, &mut heard);
            let message = message.await.expect("reads").expect("a message");
            message.expect("one this side knows")
        };
        assert!(matches!(
            next().await,
            ServerMessage::Response {
                id: 1,
                result: Err(_)
            }
        ));
        assert_eq!(next().await, answer(2, Response::Ok));

        // Without this event the client would hold something else than the server thinks.
        let event =
            ServerMessage::Event(Event::AlwaysAllowedTools(vec!["a".repeat(MAX_FRAME_SIZE)]));
        assert!(send(&mut writer, &mut sent, event).await.is_err());
    }
}
