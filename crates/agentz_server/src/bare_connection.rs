//! A connection that speaks only the bare protocol ([`agentz_protocol::bare`]): one whose
//! client asked for it, or whose protocol version differs from the server's, which can then
//! only update the server (round topic 9 A in `design/updates/`). Requests are taken one at a
//! time; the hand-off runs on the server's task as `Request::HandOff` does.

use std::sync::Arc;

use agentz_protocol::bare::{
    BareClientMessage, BareRequest, BareResponse, BareServerMessage, UpdateFailure, UpdateStage,
    UpdateStep,
};
use agentz_protocol::{Response, read_message, write_message};
use anyhow::{Result, anyhow};
use futures::StreamExt as _;
use futures::channel::{mpsc, oneshot};
use tokio::io::{AsyncRead, AsyncWrite};

use crate::self_update::{self, Installed, UpdateContext, failure};
use crate::server::{Input, Server};

pub(crate) async fn serve(
    mut reader: impl AsyncRead + Unpin,
    mut writer: impl AsyncWrite + Unpin,
    inputs: mpsc::UnboundedSender<Input>,
    context: Arc<UpdateContext>,
) -> Result<()> {
    let (outgoing, mut outgoing_messages) = mpsc::unbounded::<BareServerMessage>();
    let write = async {
        while let Some(message) = outgoing_messages.next().await {
            write_message(&mut writer, &message).await?;
        }
        anyhow::Ok(())
    };
    let read = async {
        let mut upload = None;
        while let Some(message) = read_message::<BareClientMessage>(&mut reader).await? {
            let BareClientMessage { id, request } = message;
            let progress = |step| {
                outgoing
                    .unbounded_send(BareServerMessage::Progress { id, step })
                    .ok();
            };
            let result = match request {
                BareRequest::UpdateTo {
                    version,
                    stop_running_turns,
                } => {
                    update_to(
                        &inputs,
                        &context,
                        version.as_deref(),
                        stop_running_turns,
                        &progress,
                    )
                    .await
                }
                BareRequest::UploadServer {
                    offset,
                    total,
                    sha256,
                    data,
                } => {
                    self_update::upload_part(&context, &mut upload, offset, total, sha256, &data)
                        .await
                }
                BareRequest::HandOff { stop_running_turns } => {
                    hand_off(&inputs, stop_running_turns).await
                }
            };
            if let Err(failure) = &result {
                log::warn!("updating failed: {failure}");
            }
            if outgoing
                .unbounded_send(BareServerMessage::Response { id, result })
                .is_err()
            {
                break;
            }
        }
        anyhow::Ok(())
    };
    tokio::select! {
        result = write => result,
        result = read => result,
    }
}

/// Downloads the release's server over this one's binary and hands off to it. Turns that
/// can't be handed over are asked about before anything is downloaded.
async fn update_to(
    inputs: &mpsc::UnboundedSender<Input>,
    context: &UpdateContext,
    version: Option<&str>,
    stop_running_turns: bool,
    on_step: &(dyn Fn(UpdateStep) + Send + Sync),
) -> Result<BareResponse, UpdateFailure> {
    #[cfg(unix)]
    if !stop_running_turns {
        let running = on_server(inputs, |server| server.turns_blocking_hand_off()).await?;
        if !running.is_empty() {
            return Ok(BareResponse::TurnsRunning(running));
        }
    }
    match self_update::install_release_for(context, version, on_step).await? {
        Installed::AlreadyCurrent(version) => Ok(BareResponse::AlreadyCurrent(version)),
        Installed::Version(_) => {
            on_step(UpdateStep::HandingOff);
            hand_off(inputs, stop_running_turns).await
        }
    }
}

#[cfg(not(unix))]
async fn hand_off(
    _inputs: &mpsc::UnboundedSender<Input>,
    _stop_running_turns: bool,
) -> Result<BareResponse, UpdateFailure> {
    Err(failure(
        UpdateStage::HandOff,
        anyhow!("this server can't hand off"),
    ))
}

#[cfg(unix)]
async fn hand_off(
    inputs: &mpsc::UnboundedSender<Input>,
    stop_running_turns: bool,
) -> Result<BareResponse, UpdateFailure> {
    let (sender, receiver) = oneshot::channel();
    on_server(inputs, move |server| {
        server.hand_off_then(
            stop_running_turns,
            None,
            Box::new(move |_, result| {
                sender.send(result).ok();
            }),
        )
    })
    .await?;
    let result = receiver
        .await
        .map_err(|_| failure(UpdateStage::HandOff, anyhow!("the server stopped")))?;
    match result {
        Ok(Response::Ok) => Ok(BareResponse::HandedOff),
        Ok(Response::TurnsRunning(threads)) => Ok(BareResponse::TurnsRunning(threads)),
        Ok(response) => Err(failure(
            UpdateStage::HandOff,
            anyhow!("unexpected response: {response:?}"),
        )),
        Err(error) => Err(failure(UpdateStage::HandOff, error)),
    }
}

/// Runs `run` on the server's task and returns what it returned.
async fn on_server<T: Send + 'static>(
    inputs: &mpsc::UnboundedSender<Input>,
    run: impl FnOnce(&mut Server) -> T + Send + 'static,
) -> Result<T, UpdateFailure> {
    let stopped = || failure(UpdateStage::HandOff, anyhow!("the server is stopping"));
    let (sender, receiver) = oneshot::channel();
    inputs
        .unbounded_send(Input::Run(Box::new(move |server| {
            sender.send(run(server)).ok();
        })))
        .map_err(|_| stopped())?;
    receiver.await.map_err(|_| stopped())
}
