//! Updating a server over a connection of its own that speaks only the bare protocol, which
//! every server takes (round topic 9 A in `design/updates/`): a server too old to connect to
//! is asked to hand off to the binary installed at its path (over SSH the one connecting
//! installed; on this Mac, the app bundle's), and the app's Update has a server download the
//! app's new version itself, sending the app's copy when it can't (topic 7 A).

use std::path::PathBuf;

use agentz_client::bare::{BareConnection, BareResult};
use agentz_client::ssh::{RemotePlatform, Ssh};
use agentz_protocol::ClientKind;
use agentz_protocol::bare::{BareResponse, UpdateStage, UpdateStep};
use anyhow::{Context as _, Result, anyhow};
use futures::channel::mpsc;
use futures::future::BoxFuture;

use agentz_client::network::Credential;

use crate::machines::LOCAL_MACHINE_IN_SENTENCE;

use super::connection::with_token;
use super::routes::ConnectionPlan;
use super::{ServerUpdate, Transport, VERSION};

/// The app's copy of a server for the machine's platform (when its welcome names one), sent
/// when the server can't reach the release.
pub type ServerFallback =
    Box<dyn FnOnce(Option<RemotePlatform>) -> BoxFuture<'static, Result<PathBuf>> + Send>;

async fn connect(transport: &Transport, plan: ConnectionPlan) -> Result<BareConnection> {
    // A test client stands for a machine; the socket here is the user's own server's.
    if cfg!(test) {
        anyhow::bail!("tests don't connect to {transport:?}");
    }
    Ok(match transport {
        Transport::Network => connect_network(plan).await?,
        Transport::Local => agentz_client::bare::connect_local(
            &paths::server_socket(),
            ClientKind::App,
            VERSION.to_string(),
        )
        .await?
        .context("agentz-server isn't running")?,
        Transport::Ssh(target) => {
            agentz_client::ssh::connect_bare(&Ssh::new(target)?, VERSION, ClientKind::App).await?
        }
    })
}

/// A machine reached over the network alone: its first network route, with its token, or
/// over Cloud Relay with the account's access.
async fn connect_network(plan: ConnectionPlan) -> Result<BareConnection> {
    let plan = with_token(plan);
    let machine_id = plan
        .machine_id
        .as_deref()
        .context("it hasn't been connected to before")?;
    let token = plan.token.as_ref().map(|kept| kept.token.clone());
    let runtime = reqwest_client::runtime().handle().clone();
    let mut last_error = anyhow!("it wasn't found on this network, tailnet, or Cloud Relay");
    for route in plan.routes.iter().filter(|route| route.kind.is_network()) {
        let attempt = if route.is_websocket() {
            match plan.websocket_hello(route, token.clone()).await {
                Ok(hello) => {
                    agentz_client::network_ws::connect_bare_relay(
                        &runtime,
                        &route.address,
                        machine_id,
                        hello,
                        ClientKind::App,
                        VERSION.to_string(),
                    )
                    .await
                }
                Err(error) => Err(error),
            }
        } else {
            let (Some(fingerprint), Some(token)) = (plan.fingerprint(route), token.clone()) else {
                last_error = anyhow!("{LOCAL_MACHINE_IN_SENTENCE} isn't paired with it");
                continue;
            };
            agentz_client::network::connect_bare_route(
                &route.address,
                machine_id,
                &fingerprint,
                Credential::Token(token),
                ClientKind::App,
                VERSION.to_string(),
            )
            .await
        };
        match attempt {
            Ok(connection) => return Ok(connection),
            Err(error) => last_error = error,
        }
    }
    Err(last_error)
}

pub(super) async fn hand_off(
    transport: Transport,
    plan: ConnectionPlan,
    stop_running_turns: bool,
) -> Result<ServerUpdate> {
    let runtime = reqwest_client::runtime().handle().clone();
    runtime
        .spawn(async move {
            let mut connection = connect(&transport, plan).await?;
            match connection.hand_off(stop_running_turns).await? {
                Ok(BareResponse::HandedOff | BareResponse::Restarting) => Ok(ServerUpdate::Started),
                Ok(BareResponse::TurnsRunning(threads)) => Ok(ServerUpdate::TurnsRunning(threads)),
                Ok(BareResponse::WouldRestart { turns, terminals }) => {
                    Ok(ServerUpdate::WouldRestart { turns, terminals })
                }
                Ok(response) => Err(anyhow!("unexpected response: {response:?}")),
                Err(failure) => Err(failure.into()),
            }
        })
        .await
        .context("the update task ended")?
}

/// Has the server download `version` itself, check it and hand off to it. Only when it can't
/// reach the release is `fallback`'s binary sent over the same connection and handed off to.
/// Its steps go to `steps`, the upload's as the download's.
pub(super) async fn update_to(
    transport: Transport,
    plan: ConnectionPlan,
    version: String,
    stop_running_turns: bool,
    fallback: ServerFallback,
    steps: mpsc::UnboundedSender<UpdateStep>,
) -> Result<BareResult> {
    let runtime = reqwest_client::runtime().handle().clone();
    runtime
        .spawn(async move {
            let mut connection = connect(&transport, plan).await?;
            let mut on_step = |step| {
                steps.unbounded_send(step).ok();
            };
            let result = connection
                .update_to(Some(version), stop_running_turns, &mut on_step)
                .await?;
            match &result {
                Err(failure) if failure.stage == UpdateStage::Download => {
                    log::info!("the server couldn't download its update ({failure}); sending it");
                }
                _ => return Ok(result),
            }
            let machine = &connection.welcome().machine;
            let os = match machine.os.as_str() {
                "macos" => "Darwin",
                "linux" => "Linux",
                "windows" => "Windows",
                other => other,
            };
            let platform = RemotePlatform::from_uname(os, &machine.arch).ok();
            let binary = fallback(platform).await?;
            let binary = tokio::fs::read(&binary)
                .await
                .with_context(|| format!("reading {}", binary.display()))?;
            let total = binary.len() as u64;
            let uploaded = connection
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
            connection.hand_off(stop_running_turns).await
        })
        .await
        .context("the update task ended")?
}
