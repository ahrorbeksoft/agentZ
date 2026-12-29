//! How messages travel: JSON behind a little-endian `u32` length, over any byte stream. A
//! connection that asked for it in its hello ([`crate::ClientHello::compress`]) carries
//! every frame after the welcome compressed ([`compression`]); over a WebSocket each message
//! is one frame's body, without the length.

pub mod compression;
mod unknown;

use anyhow::{Context as _, Result};
use serde::Serialize;
use serde::de::DeserializeOwned;
pub use unknown::UnknownMessage;

use tokio::io::{AsyncRead, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _};

/// Larger frames are refused, so a bad length can't make the reader allocate without bound.
/// Long threads with big tool outputs are the largest messages.
pub const MAX_FRAME_SIZE: usize = 64 * 1024 * 1024;

/// A message over [`MAX_FRAME_SIZE`], found before anything of it was compressed or written:
/// the connection can go on without it.
#[derive(Clone, Copy, Debug)]
pub struct TooLarge {
    pub bytes: usize,
}

impl std::fmt::Display for TooLarge {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "message of {} bytes is over the limit", self.bytes)
    }
}

impl std::error::Error for TooLarge {}

/// Writes one length-prefixed JSON message.
pub async fn write_message(
    writer: &mut (impl AsyncWrite + Unpin),
    message: &impl Serialize,
) -> Result<()> {
    let mut frame = Vec::with_capacity(4);
    frame.extend_from_slice(&[0; 4]);
    serde_json::to_writer(&mut frame, message).context("encoding a message")?;
    let body_len = frame.len() - 4;
    anyhow::ensure!(
        body_len <= MAX_FRAME_SIZE,
        "message of {} bytes is over the limit",
        body_len
    );
    let length = u32::try_from(body_len).context("message length")?;
    frame[..4].copy_from_slice(&length.to_le_bytes());
    writer.write_all(&frame).await?;
    writer.flush().await?;
    Ok(())
}

/// Reads one length-prefixed JSON message, or `None` if the stream ended cleanly before it.
pub async fn read_message<T: DeserializeOwned>(
    reader: &mut (impl AsyncRead + Unpin),
) -> Result<Option<T>> {
    read_message_within(reader, MAX_FRAME_SIZE).await
}

/// [`read_message`], refusing one of over `limit` bytes: for what's read from someone not let
/// in yet.
pub async fn read_message_within<T: DeserializeOwned>(
    reader: &mut (impl AsyncRead + Unpin),
    limit: usize,
) -> Result<Option<T>> {
    let Some(body) = read_frame_within(reader, limit).await? else {
        return Ok(None);
    };
    let message = serde_json::from_slice(&body).context("decoding a message")?;
    Ok(Some(message))
}

/// Reads one frame's body, or `None` if the stream ended cleanly before it.
pub async fn read_frame(reader: &mut (impl AsyncRead + Unpin)) -> Result<Option<Vec<u8>>> {
    read_frame_within(reader, MAX_FRAME_SIZE).await
}

async fn read_frame_within(
    reader: &mut (impl AsyncRead + Unpin),
    limit: usize,
) -> Result<Option<Vec<u8>>> {
    let mut length = [0; 4];
    match reader.read_exact(&mut length).await {
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(error) => return Err(error.into()),
    }
    let length = u32::from_le_bytes(length) as usize;
    anyhow::ensure!(
        length <= limit,
        "message of {length} bytes is over the limit"
    );
    let mut body = vec![0; length];
    reader
        .read_exact(&mut body)
        .await
        .context("reading a message")?;
    Ok(Some(body))
}

/// Writes a connection's messages, plain or compressed.
pub enum MessageWriter {
    Plain,
    Compressed(Box<compression::Compressor>),
}

impl MessageWriter {
    pub fn new(compressed: bool) -> Self {
        if compressed {
            Self::Compressed(Box::default())
        } else {
            Self::Plain
        }
    }

    /// The bodies of the frames that carry `message`, for a transport that delimits them
    /// itself (a WebSocket's messages).
    pub fn bodies(&mut self, message: &impl Serialize) -> Result<Vec<Vec<u8>>> {
        let json = serde_json::to_vec(message).context("encoding a message")?;
        if json.len() > MAX_FRAME_SIZE {
            return Err(TooLarge { bytes: json.len() }.into());
        }
        match self {
            Self::Plain => Ok(vec![json]),
            Self::Compressed(compressor) => compressor.encode(&json),
        }
    }

    /// `message`'s frames with their lengths, to write at once.
    pub fn frames(&mut self, message: &impl Serialize) -> Result<Vec<u8>> {
        let bodies = self.bodies(message)?;
        let mut frames = Vec::with_capacity(bodies.iter().map(|body| body.len() + 4).sum());
        for body in bodies {
            let length = u32::try_from(body.len()).context("message length")?;
            frames.extend_from_slice(&length.to_le_bytes());
            frames.extend_from_slice(&body);
        }
        Ok(frames)
    }

    pub async fn write(
        &mut self,
        writer: &mut (impl AsyncWrite + Unpin),
        message: &impl Serialize,
    ) -> Result<()> {
        let frames = self.frames(message)?;
        writer.write_all(&frames).await?;
        writer.flush().await?;
        Ok(())
    }
}

/// Reads a connection's messages, plain or compressed.
pub enum MessageReader {
    Plain,
    Compressed(Box<compression::Decompressor>),
}

impl MessageReader {
    pub fn new(compressed: bool) -> Self {
        if compressed {
            Self::Compressed(Box::default())
        } else {
            Self::Plain
        }
    }

    /// Takes one frame's body: the message, once its last frame came, or what can be told of
    /// one this side doesn't know.
    pub fn decode<T: DeserializeOwned>(
        &mut self,
        body: &[u8],
    ) -> Result<Option<Result<T, UnknownMessage>>> {
        let json = match self {
            Self::Plain => return decode_json(body).map(Some),
            Self::Compressed(decompressor) => match decompressor.decode(body)? {
                Some(json) => json,
                None => return Ok(None),
            },
        };
        decode_json(&json).map(Some)
    }

    /// Reads the next message, or `None` if the stream ended cleanly before it. `on_frame`
    /// runs as each frame arrives, a message's parts included: the other side is alive.
    pub async fn read<T: DeserializeOwned>(
        &mut self,
        reader: &mut (impl AsyncRead + Unpin),
        on_frame: &mut (dyn FnMut() + Send),
    ) -> Result<Option<Result<T, UnknownMessage>>> {
        loop {
            let Some(body) = read_frame(reader).await? else {
                return Ok(None);
            };
            on_frame();
            if let Some(message) = self.decode(&body)? {
                return Ok(Some(message));
            }
        }
    }
}

fn decode_json<T: DeserializeOwned>(json: &[u8]) -> Result<Result<T, UnknownMessage>> {
    match serde_json::from_slice(json) {
        Ok(message) => Ok(Ok(message)),
        Err(error) => match UnknownMessage::read(json) {
            Some(unknown) => Ok(Err(unknown)),
            None => Err(error).context("decoding a message"),
        },
    }
}

#[cfg(test)]
mod tests {
    use std::pin::Pin;
    use std::task::{Context, Poll};

    use super::*;
    use crate::{
        ClientHello, ClientKind, ClientMessage, ConnectionId, PROTOCOL_VERSION, PromptPart,
        Request, ThreadId,
    };

    #[tokio::test]
    async fn frames_round_trip() {
        let (mut client, mut server) = tokio::io::duplex(1024);
        let hello = ClientHello {
            protocol_version: PROTOCOL_VERSION,
            client_version: "0.1.0".into(),
            client_kind: ClientKind::App,
            bare: false,
            machine: None,
            compress: false,
            over_ssh: false,
        };
        let request = ClientMessage::Request {
            id: 7,
            request: Request::Prompt {
                connection: ConnectionId::Thread(ThreadId(3)),
                prompt: PromptPart::text("hello"),
                message_id: None,
            },
        };
        write_message(&mut client, &hello).await.expect("write");
        write_message(&mut client, &request).await.expect("write");
        drop(client);

        let received: Option<ClientHello> = read_message(&mut server).await.expect("read");
        assert_eq!(received, Some(hello));
        let received: Option<ClientMessage> = read_message(&mut server).await.expect("read");
        assert_eq!(received, Some(request));
        let received: Option<ClientMessage> = read_message(&mut server).await.expect("read");
        assert_eq!(received, None);
    }

    struct CountingWriter {
        writes: usize,
    }

    impl tokio::io::AsyncWrite for CountingWriter {
        fn poll_write(
            mut self: Pin<&mut Self>,
            _: &mut Context<'_>,
            bytes: &[u8],
        ) -> Poll<std::io::Result<usize>> {
            self.writes += 1;
            Poll::Ready(Ok(bytes.len()))
        }

        fn poll_flush(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<std::io::Result<()>> {
            Poll::Ready(Ok(()))
        }

        fn poll_shutdown(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<std::io::Result<()>> {
            Poll::Ready(Ok(()))
        }
    }

    #[tokio::test]
    async fn a_frame_is_written_in_one_write() {
        let mut writer = CountingWriter { writes: 0 };
        write_message(&mut writer, &ClientKind::App)
            .await
            .expect("write");
        assert_eq!(writer.writes, 1);
    }

    #[tokio::test]
    async fn oversized_frames_are_refused() {
        let (mut client, mut server) = tokio::io::duplex(64);
        let length = u32::try_from(MAX_FRAME_SIZE + 1).expect("fits");
        client
            .write_all(&length.to_le_bytes())
            .await
            .expect("write");
        let received = read_message::<ClientMessage>(&mut server).await;
        assert!(received.is_err());

        // What's read before a device is let in has a limit of its own.
        let (mut client, mut server) = tokio::io::duplex(64);
        write_message(&mut client, &ClientKind::App)
            .await
            .expect("write");
        let received = read_message_within::<ClientKind>(&mut server, 4).await;
        assert!(received.is_err());
    }
}
