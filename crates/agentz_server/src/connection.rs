//! One client's connection: the handshake, then requests in and messages out, or only the
//! bare protocol's ([`crate::bare_connection`]).

use agentz_protocol::server_status::ConnectedClient;
use agentz_protocol::{
    ClientHello, ClientMessage, ErrorResponse, Event, MessageReader, MessageWriter,
    PROTOCOL_VERSION, ServerMessage, ServerWelcome, TooLarge, UnknownMessage, read_message,
    write_message,
};
use std::io;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::task::{Context, Poll, ready};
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

/// How long a client may take nothing of what waits for it before its connection ends. A phone
/// that slept or changed networks never says it's gone, and TCP takes a quarter of an hour to
/// notice, with everything sent meanwhile kept for it. One that's still there connects again
/// and goes on from the copies it has.
const STALLED_CLIENT_TIMEOUT: Duration = Duration::from_secs(30);

/// How many terminal screens may wait to be written to a client. A link slower than a
/// terminal's output gets the newest screen once it has taken these, rather than each one, ever
/// later.
const MAX_WAITING_SCREENS: usize = 2;

/// The terminal screens on their way to a client, counted by the server as it sends them and by
/// the connection as it has written them.
#[derive(Debug, Default)]
pub(crate) struct WaitingScreens {
    count: AtomicUsize,
    /// The server left a screen out, to send a newer one once these are written.
    left_out: AtomicBool,
}

impl WaitingScreens {
    /// Whether the client gets no more for now, but the newest one later: the connection says
    /// when ([`Server::draw_late_terminals`](crate::server::Server::draw_late_terminals)).
    pub(crate) fn is_full(&self) -> bool {
        if self.count.load(Ordering::SeqCst) < MAX_WAITING_SCREENS {
            return false;
        }
        self.left_out.store(true, Ordering::SeqCst);
        // Counted again: the last may have been written since, with nothing left out then.
        self.count.load(Ordering::SeqCst) >= MAX_WAITING_SCREENS
    }

    pub(crate) fn sent(&self) {
        self.count.fetch_add(1, Ordering::SeqCst);
    }

    /// One was written. Whether the server left out another meanwhile.
    fn written(&self) -> bool {
        self.count.fetch_sub(1, Ordering::SeqCst);
        self.left_out.swap(false, Ordering::SeqCst)
    }
}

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
    welcome.clock = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .and_then(|since| u64::try_from(since.as_millis()).ok());
    write_message(&mut writer, &welcome).await?;
    log::info!(
        "client {client} connected: {:?} {}{}",
        hello.client_kind,
        hello.client_version,
        if hello.compress { ", compressed" } else { "" }
    );
    // From here on, both ways.
    let mut writer = EndsWhenStalled::new(writer, STALLED_CLIENT_TIMEOUT);
    let mut message_writer = MessageWriter::new(hello.compress);
    let mut message_reader = MessageReader::new(hello.compress);

    let (outgoing, mut outgoing_messages) = mpsc::unbounded::<ServerMessage>();
    let screens = Arc::new(WaitingScreens::default());
    // What the connection answers by itself. Its own channel, as the server ends the
    // connection by dropping its sender.
    let (answers, mut own_answers) = mpsc::unbounded::<ServerMessage>();
    inputs
        .unbounded_send(Input::Connected {
            client,
            outgoing,
            screens: screens.clone(),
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
            let is_screen = matches!(message, ServerMessage::Event(Event::TerminalFrame { .. }));
            send(&mut message_writer, &mut writer, message).await?;
            if closes {
                break;
            }
            if is_screen && screens.written() {
                let draw = Input::Run(Box::new(move |server| server.draw_late_terminals(client)));
                inputs.unbounded_send(draw).ok();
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

/// A writer that fails once it has taken nothing for `timeout`. The limit is on progress: a
/// large diff over a slow link takes longer than that, and is fine.
struct EndsWhenStalled<W> {
    writer: W,
    timeout: Duration,
    /// Runs while the writer takes nothing.
    stalled: Option<Pin<Box<tokio::time::Sleep>>>,
}

impl<W: AsyncWrite + Unpin> EndsWhenStalled<W> {
    fn new(writer: W, timeout: Duration) -> Self {
        Self {
            writer,
            timeout,
            stalled: None,
        }
    }

    fn poll_writer<T>(
        &mut self,
        context: &mut Context<'_>,
        poll: impl FnOnce(Pin<&mut W>, &mut Context<'_>) -> Poll<io::Result<T>>,
    ) -> Poll<io::Result<T>> {
        let polled = poll(Pin::new(&mut self.writer), context);
        if polled.is_ready() {
            self.stalled = None;
            return polled;
        }
        let timeout = self.timeout;
        let stalled = self
            .stalled
            .get_or_insert_with(|| Box::pin(tokio::time::sleep(timeout)));
        ready!(stalled.as_mut().poll(context));
        Poll::Ready(Err(io::Error::new(
            io::ErrorKind::TimedOut,
            format!("the client took nothing for {} seconds", timeout.as_secs()),
        )))
    }
}

impl<W: AsyncWrite + Unpin> AsyncWrite for EndsWhenStalled<W> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        self.poll_writer(context, |writer, context| writer.poll_write(context, bytes))
    }

    fn poll_flush(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        self.poll_writer(context, |writer, context| writer.poll_flush(context))
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        self.poll_writer(context, |writer, context| writer.poll_shutdown(context))
    }
}

#[cfg(test)]
mod tests {
    use agentz_protocol::browser_files::BrowserFilesResponse;
    use agentz_protocol::{MAX_FRAME_SIZE, Response};
    use tokio::io::AsyncReadExt as _;

    use super::*;

    /// A client on a slow link takes a large message for longer than the limit, a piece at a
    /// time; one that's gone takes nothing.
    #[tokio::test(start_paused = true)]
    async fn only_a_client_that_takes_nothing_is_let_go() {
        let limit = Duration::from_secs(30);
        let (mut client, server) = tokio::io::duplex(16);
        let mut writer = EndsWhenStalled::new(server, limit);
        let reading = tokio::spawn(async move {
            let mut taken = [0; 16];
            for _ in 0..10 {
                tokio::time::sleep(Duration::from_secs(20)).await;
                client.read_exact(&mut taken).await.expect("a piece");
            }
            client
        });
        writer.write_all(&[0; 160]).await.expect("it takes them");
        let _client = reading.await.expect("it read them");

        let began = tokio::time::Instant::now();
        let error = writer.write_all(&[0; 160]).await.expect_err("it's gone");
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        assert_eq!(began.elapsed(), limit);
    }

    /// A screen left out as the last ones are written is still drawn.
    #[test]
    fn a_screen_left_out_is_drawn_later() {
        let screens = WaitingScreens::default();
        for _ in 0..MAX_WAITING_SCREENS {
            assert!(!screens.is_full());
            screens.sent();
        }
        assert!(!screens.written());
        screens.sent();
        assert!(screens.is_full());
        assert!(screens.written());
        assert!(!screens.is_full());
        assert!(!screens.written());
    }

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
