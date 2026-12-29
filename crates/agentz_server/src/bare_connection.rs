//! A connection that speaks only the bare protocol ([`agentz_protocol::bare`]): one whose
//! client asked for it, or whose protocol version differs from the server's, which can then
//! only update the server (round topic 9 A in `design/updates/`). Requests are taken one at a
//! time; the hand-off (or the restart, for a server that can't hand off) runs on the server's
//! task as `Request::HandOff` does.

use std::sync::Arc;

#[cfg(unix)]
use agentz_protocol::Response;
use agentz_protocol::bare::{
    BareClientMessage, BareRequest, BareResponse, BareServerMessage, UpdateFailure, UpdateStage,
    UpdateStep,
};
use agentz_protocol::{read_message, write_message};
use anyhow::{Result, anyhow};
use futures::StreamExt as _;
use futures::channel::{mpsc, oneshot};
use tokio::io::{AsyncRead, AsyncWrite};

use crate::restart_update::RestartAnswer;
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

/// Downloads the release's server over this one's binary and hands off to it (or restarts
/// into it). Turns that can't be handed over, or what a restart would stop, are asked about
/// before anything is downloaded.
async fn update_to(
    inputs: &mpsc::UnboundedSender<Input>,
    context: &UpdateContext,
    version: Option<&str>,
    stop_running_turns: bool,
    on_step: &(dyn Fn(UpdateStep) + Send + Sync),
) -> Result<BareResponse, UpdateFailure> {
    if !stop_running_turns && let Some(blocked) = on_server(inputs, update_blocked).await? {
        return Ok(blocked);
    }
    match self_update::install_release_for(context, version, on_step).await? {
        Installed::AlreadyCurrent(version) => Ok(BareResponse::AlreadyCurrent(version)),
        Installed::Version(_) => {
            let restarts = on_server(inputs, |server| server.restarts_to_update()).await?;
            on_step(if restarts {
                UpdateStep::Restarting
            } else {
                UpdateStep::HandingOff
            });
            hand_off(inputs, stop_running_turns).await
        }
    }
}

/// What the update would stop that the client hasn't said to: turns that can't be handed
/// over, or for a server that restarts, its turns and terminals.
fn update_blocked(server: &mut Server) -> Option<BareResponse> {
    if server.restarts_to_update() {
        let (turns, terminals) = server.restart_stops();
        return (!turns.is_empty() || terminals > 0)
            .then_some(BareResponse::WouldRestart { turns, terminals });
    }
    #[cfg(unix)]
    {
        let running = server.turns_blocking_hand_off();
        (!running.is_empty()).then_some(BareResponse::TurnsRunning(running))
    }
    #[cfg(not(unix))]
    None
}

/// Hands off to the binary at the server's path, or restarts into it where it can't.
async fn hand_off(
    inputs: &mpsc::UnboundedSender<Input>,
    stop_running_turns: bool,
) -> Result<BareResponse, UpdateFailure> {
    let (sender, receiver) = oneshot::channel();
    on_server(inputs, move |server| {
        if !server.restarts_to_update() {
            #[cfg(unix)]
            server.hand_off_then(
                stop_running_turns,
                None,
                Box::new(move |_, result| {
                    sender.send(hand_off_response(result)).ok();
                }),
            );
            #[cfg(not(unix))]
            sender
                .send(Err(failure(
                    UpdateStage::HandOff,
                    anyhow!("this server can't hand off or restart"),
                )))
                .ok();
            return;
        }
        server.restart_to_update(
            stop_running_turns,
            None,
            Box::new(move |answer| {
                sender.send(restart_response(answer)).ok();
            }),
        );
    })
    .await?;
    receiver.await.map_err(|_| stopping())?
}

#[cfg(unix)]
fn hand_off_response(result: Result<Response>) -> Result<BareResponse, UpdateFailure> {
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

fn restart_response(answer: RestartAnswer) -> Result<BareResponse, UpdateFailure> {
    match answer {
        RestartAnswer::WouldRestart { turns, terminals } => {
            Ok(BareResponse::WouldRestart { turns, terminals })
        }
        RestartAnswer::Restarting => Ok(BareResponse::Restarting),
        RestartAnswer::Failed(message) => Err(UpdateFailure {
            stage: UpdateStage::Restart,
            message,
            stopping: false,
        }),
    }
}

/// The server's task is over, so nothing asked of it is done any more.
fn stopping() -> UpdateFailure {
    UpdateFailure {
        stopping: true,
        ..failure(UpdateStage::HandOff, anyhow!("the server is stopping"))
    }
}

/// Runs `run` on the server's task and returns what it returned.
async fn on_server<T: Send + 'static>(
    inputs: &mpsc::UnboundedSender<Input>,
    run: impl FnOnce(&mut Server) -> T + Send + 'static,
) -> Result<T, UpdateFailure> {
    let (sender, receiver) = oneshot::channel();
    inputs
        .unbounded_send(Input::Run(Box::new(move |server| {
            sender.send(run(server)).ok();
        })))
        .map_err(|_| stopping())?;
    receiver.await.map_err(|_| stopping())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A client would believe that the server keeps running otherwise.
    #[tokio::test]
    async fn a_server_on_its_way_out_says_so() {
        let (inputs, ended) = mpsc::unbounded();
        drop(ended);
        let failure = hand_off(&inputs, false).await.expect_err("it's over");
        assert!(failure.stopping);
        // Or it stops with the handoff asked.
        let (inputs, mut taken) = mpsc::unbounded();
        let (result, ()) = futures::join!(hand_off(&inputs, false), async {
            drop(taken.next().await);
        });
        assert!(result.expect_err("it's over").stopping);
    }
}
