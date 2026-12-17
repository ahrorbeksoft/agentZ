//! A connection that speaks only the bare protocol ([`agentz_protocol::bare`]), which any
//! server takes whatever its protocol version: for updating it. `agentz-server update` uses
//! it, and the app for a machine whose server is too old to connect to (round topic 9 A).

use std::path::Path;
use std::time::Duration;

use agentz_protocol::bare::{
    BareClientMessage, BareRequest, BareResponse, BareServerMessage, UpdateStage, UpdateStep,
};
use agentz_protocol::{
    ClientHello, ClientKind, PROTOCOL_VERSION, ServerWelcome, read_message, write_message,
};
use anyhow::{Context as _, Result, anyhow};
use base64::Engine as _;
use sha2::{Digest as _, Sha256};
use tokio::io::{AsyncRead, AsyncWrite, ReadHalf, WriteHalf};

/// How much of a binary [`BareConnection::upload_server`] sends in one frame.
const UPLOAD_PART_SIZE: usize = 1024 * 1024;

pub use agentz_protocol::bare::BareResult;

trait Stream: AsyncRead + AsyncWrite + Send + Unpin {}
impl<T: AsyncRead + AsyncWrite + Send + Unpin> Stream for T {}

pub struct BareConnection {
    reader: ReadHalf<Box<dyn Stream>>,
    writer: WriteHalf<Box<dyn Stream>>,
    welcome: ServerWelcome,
    next_id: u64,
}

impl BareConnection {
    /// Says hello asking for the bare protocol. A server of another protocol version answers
    /// with an error in its welcome, and takes the bare requests all the same.
    pub async fn new(
        stream: impl AsyncRead + AsyncWrite + Send + Unpin + 'static,
        client_kind: ClientKind,
        client_version: String,
        welcome_timeout: Duration,
    ) -> Result<Self> {
        let stream: Box<dyn Stream> = Box::new(stream);
        let (mut reader, mut writer) = tokio::io::split(stream);
        let hello = ClientHello {
            protocol_version: PROTOCOL_VERSION,
            client_version,
            client_kind,
            bare: true,
            machine: crate::hostname(),
            compress: false,
            over_ssh: false,
        };
        let handshake = async {
            write_message(&mut writer, &hello).await?;
            read_message::<ServerWelcome>(&mut reader)
                .await?
                .context("the server closed the connection")
        };
        let welcome = tokio::time::timeout(welcome_timeout, handshake)
            .await
            .map_err(|_| {
                anyhow!(
                    "agentz-server didn't answer within {} seconds",
                    welcome_timeout.as_secs()
                )
            })??;
        Ok(Self {
            reader,
            writer,
            welcome,
            next_id: 1,
        })
    }

    pub fn welcome(&self) -> &ServerWelcome {
        &self.welcome
    }

    /// Sends `request` and waits for its answer, telling `on_step` where it is. Fails when the
    /// connection does.
    pub async fn request(
        &mut self,
        request: BareRequest,
        on_step: &mut (dyn FnMut(UpdateStep) + Send),
    ) -> Result<BareResult> {
        let id = self.next_id;
        self.next_id += 1;
        write_message(&mut self.writer, &BareClientMessage { id, request }).await?;
        loop {
            match read_message::<BareServerMessage>(&mut self.reader).await? {
                Some(BareServerMessage::Progress { id: of, step }) if of == id => on_step(step),
                Some(BareServerMessage::Response { id: of, result }) if of == id => {
                    return Ok(result);
                }
                Some(_) => {}
                None => {
                    return Err(anyhow!(
                        "the server closed the connection before it answered"
                    ));
                }
            }
        }
    }

    /// Has the server download the release of `version` (the newest with none) itself and
    /// hand off to it.
    pub async fn update_to(
        &mut self,
        version: Option<String>,
        stop_running_turns: bool,
        on_step: &mut (dyn FnMut(UpdateStep) + Send),
    ) -> Result<BareResult> {
        let request = BareRequest::UpdateTo {
            version,
            stop_running_turns,
        };
        self.request(request, on_step).await
    }

    /// Has the server hand off to the binary installed at its path now.
    pub async fn hand_off(&mut self, stop_running_turns: bool) -> Result<BareResult> {
        self.request(BareRequest::HandOff { stop_running_turns }, &mut |_| {})
            .await
    }

    /// Sends `binary` to be installed over the server's own, in parts. `on_progress` hears
    /// how many bytes the server has taken.
    pub async fn upload_server(
        &mut self,
        binary: &[u8],
        on_progress: &mut (dyn FnMut(u64) + Send),
    ) -> Result<BareResult> {
        let sha256 = format!("{:x}", Sha256::digest(binary));
        let total = binary.len() as u64;
        let mut result = Ok(BareResponse::Uploaded { received: 0 });
        let mut offset = 0u64;
        for part in binary.chunks(UPLOAD_PART_SIZE) {
            let request = BareRequest::UploadServer {
                offset,
                total,
                sha256: sha256.clone(),
                data: base64::engine::general_purpose::STANDARD.encode(part),
            };
            result = self.request(request, &mut |_| {}).await?;
            match &result {
                Ok(BareResponse::Uploaded { received }) => on_progress(*received),
                _ => return Ok(result),
            }
            offset += part.len() as u64;
        }
        Ok(result)
    }

    /// Updates the server to `version`: it downloads the release itself, and only when it
    /// can't reach it is `fallback` (the client's own copy of that server) sent and handed off
    /// to (round topic 7 A). The upload's progress is told as the download's.
    pub async fn update_with_fallback(
        &mut self,
        version: Option<String>,
        stop_running_turns: bool,
        fallback: Option<&Path>,
        on_step: &mut (dyn FnMut(UpdateStep) + Send),
    ) -> Result<BareResult> {
        let result = self.update_to(version, stop_running_turns, on_step).await?;
        let Some(fallback) = fallback else {
            return Ok(result);
        };
        match &result {
            Err(failure) if failure.stage == UpdateStage::Download => {
                log::info!(
                    "the server couldn't download its update ({failure}); sending {}",
                    fallback.display()
                );
            }
            _ => return Ok(result),
        }
        let binary = tokio::fs::read(fallback)
            .await
            .with_context(|| format!("reading {}", fallback.display()))?;
        let total = binary.len() as u64;
        let uploaded = self
            .upload_server(&binary, &mut |received| {
                on_step(UpdateStep::Downloading {
                    received,
                    total: Some(total),
                })
            })
            .await?;
        if uploaded.is_err() {
            return Ok(uploaded);
        }
        on_step(UpdateStep::HandingOff);
        self.hand_off(stop_running_turns).await
    }
}

/// Connects to the server listening on `socket` for the bare protocol; `None` when nothing
/// listens there. A server that's there but doesn't take the connection is an error, not
/// `None`: `update --latest` would otherwise install over the binary it runs from.
pub async fn connect_local(
    socket: &Path,
    client_kind: ClientKind,
    client_version: String,
) -> Result<Option<BareConnection>> {
    let stream = match crate::connect_local_stream(socket).await {
        Ok(stream) => stream,
        Err(error)
            if matches!(
                error.kind(),
                std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused
            ) =>
        {
            return Ok(None);
        }
        Err(error) => {
            return Err(error).with_context(|| format!("connecting to {}", socket.display()));
        }
    };
    BareConnection::new(
        stream,
        client_kind,
        client_version,
        crate::LOCAL_WELCOME_TIMEOUT,
    )
    .await
    .map(Some)
}
