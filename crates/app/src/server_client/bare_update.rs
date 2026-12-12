//! Updating a server too old to connect to (round topic 9 A in `design/updates/`): over a
//! connection of its own that speaks only the bare protocol, which every server takes, it's
//! asked to hand off to the binary installed at its path. Over SSH that's the one connecting
//! installed; on this Mac, the app bundle's.

use agentz_client::ssh::Ssh;
use agentz_protocol::ClientKind;
use agentz_protocol::bare::BareResponse;
use anyhow::{Context as _, Result, anyhow};

use super::{ServerUpdate, Transport, VERSION};

pub(super) async fn hand_off(
    transport: Transport,
    stop_running_turns: bool,
) -> Result<ServerUpdate> {
    let runtime = reqwest_client::runtime().handle().clone();
    runtime
        .spawn(async move {
            let mut connection = match &transport {
                Transport::Local => agentz_client::bare::connect_local(
                    &paths::server_socket(),
                    ClientKind::App,
                    VERSION.to_string(),
                )
                .await?
                .context("agentz-server isn't running")?,
                Transport::Ssh(target) => {
                    agentz_client::ssh::connect_bare(&Ssh::new(target)?, VERSION, ClientKind::App)
                        .await?
                }
            };
            match connection.hand_off(stop_running_turns).await? {
                Ok(BareResponse::HandedOff) => Ok(ServerUpdate::Started),
                Ok(BareResponse::TurnsRunning(threads)) => Ok(ServerUpdate::TurnsRunning(threads)),
                Ok(response) => Err(anyhow!("unexpected response: {response:?}")),
                Err(failure) => Err(failure.into()),
            }
        })
        .await
        .context("the update task ended")?
}
