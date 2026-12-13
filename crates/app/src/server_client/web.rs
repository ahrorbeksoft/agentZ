//! A browser's connection to a paired machine (design/network-access, "The browser"): a
//! WebSocket to the machine's address with the device token it gave this browser when it
//! paired, kept in the page's storage (`web_storage.rs`). Pairing itself is [`pair`].

use agentz_client::web::{Refused, WebConnection};
use agentz_client::{Connection, Events, ProtocolMismatch};
use agentz_protocol::network::{DeviceKind, NetworkHello};
use anyhow::{Context as _, Result};
use ui::SharedString;

use super::{MachineStatus, Transport, VERSION};
use crate::web_storage::{self, DeviceToken};

/// What tells the machine it's this browser.
pub(super) struct Prepared {
    address: String,
    token: String,
}

const PAIR_AGAIN: &str = "Remove it in Settings › Machines and add it again with a new code \
                          from `agentz-server pair` or its Settings › Sharing.";

pub(super) fn prepare_connection(transport: &Transport) -> Result<Prepared, MachineStatus> {
    let Transport::Web(address) = transport else {
        return Err(MachineStatus::Attention {
            error: "A browser reaches only the machines it's paired with.".into(),
            hint: None,
        });
    };
    let token = web_storage::token_for(address).ok_or_else(|| MachineStatus::Attention {
        error: "This browser isn't paired with it.".into(),
        hint: Some(PAIR_AGAIN.into()),
    })?;
    Ok(Prepared {
        address: address.clone(),
        token: token.token,
    })
}

/// The session; a browser never sees whether the server is older than one installed there.
pub(super) async fn connect_prepared(
    prepared: Prepared,
) -> Result<(Connection, Events, bool), MachineStatus> {
    let connected = agentz_client::web::connect(
        &prepared.address,
        NetworkHello::Token(prepared.token),
        VERSION.to_string(),
        Some(web_storage::browser_name()),
    )
    .await;
    match connected {
        Ok(WebConnection {
            connection, events, ..
        }) => Ok((connection, events, false)),
        Err(error) => Err(status_after(&error)),
    }
}

fn status_after(error: &anyhow::Error) -> MachineStatus {
    let message = SharedString::from(format!("{error:#}"));
    if let Some(mismatch) = error
        .downcast_ref::<ProtocolMismatch>()
        .filter(|mismatch| mismatch.server_is_older())
    {
        MachineStatus::NeedsUpdate {
            server_version: mismatch.server_version.clone().into(),
        }
    } else if error.downcast_ref::<Refused>().is_some() {
        MachineStatus::Attention {
            error: message,
            hint: Some(PAIR_AGAIN.into()),
        }
    } else {
        MachineStatus::Reconnecting(message)
    }
}

/// A machine this browser just paired with.
pub(crate) struct Paired {
    /// What the machine calls itself, for its label.
    pub hostname: String,
}

/// Pairs with the machine at `address` by its code or link secret, and keeps the token it
/// gives for connecting from now on.
pub(crate) async fn pair(address: String, code: String) -> Result<Paired> {
    let connected = agentz_client::web::connect(
        &address,
        NetworkHello::Pair {
            code,
            name: web_storage::browser_name(),
            kind: DeviceKind::Browser,
        },
        VERSION.to_string(),
        Some(web_storage::browser_name()),
    )
    .await?;
    let token = connected
        .token
        .context("the machine let this browser in without a token")?;
    let hostname = connected.connection.welcome().machine.hostname.clone();
    connected.connection.close();
    web_storage::keep_token(
        &address,
        DeviceToken {
            device: connected.device.0,
            token,
        },
    )?;
    Ok(Paired { hostname })
}
