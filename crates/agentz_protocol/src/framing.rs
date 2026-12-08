//! How messages travel: JSON behind a little-endian `u32` length, over any byte stream.

use anyhow::{Context as _, Result};
use serde::Serialize;
use serde::de::DeserializeOwned;
use tokio::io::{AsyncRead, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _};

/// Larger frames are refused, so a bad length can't make the reader allocate without bound.
/// Long threads with big tool outputs are the largest messages.
pub const MAX_FRAME_SIZE: usize = 64 * 1024 * 1024;

/// Writes one length-prefixed JSON message.
pub async fn write_message(
    writer: &mut (impl AsyncWrite + Unpin),
    message: &impl Serialize,
) -> Result<()> {
    let body = serde_json::to_vec(message).context("encoding a message")?;
    anyhow::ensure!(
        body.len() <= MAX_FRAME_SIZE,
        "message of {} bytes is over the limit",
        body.len()
    );
    let length = u32::try_from(body.len()).context("message length")?;
    writer.write_all(&length.to_le_bytes()).await?;
    writer.write_all(&body).await?;
    writer.flush().await?;
    Ok(())
}

/// Reads one length-prefixed JSON message, or `None` if the stream ended cleanly before it.
pub async fn read_message<T: DeserializeOwned>(
    reader: &mut (impl AsyncRead + Unpin),
) -> Result<Option<T>> {
    let mut length = [0; 4];
    match reader.read_exact(&mut length).await {
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(error) => return Err(error.into()),
    }
    let length = u32::from_le_bytes(length) as usize;
    anyhow::ensure!(
        length <= MAX_FRAME_SIZE,
        "message of {length} bytes is over the limit"
    );
    let mut body = vec![0; length];
    reader
        .read_exact(&mut body)
        .await
        .context("reading a message")?;
    let message = serde_json::from_slice(&body).context("decoding a message")?;
    Ok(Some(message))
}

#[cfg(test)]
mod tests {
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
        };
        let request = ClientMessage::Request {
            id: 7,
            request: Request::Prompt {
                connection: ConnectionId::Thread(ThreadId(3)),
                prompt: PromptPart::text("hello"),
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
    }
}
