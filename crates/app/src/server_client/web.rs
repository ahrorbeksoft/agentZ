//! A browser's connection to a paired machine (design/network-access, "The browser"): a
//! WebSocket to the machine's address with the device token it gave this browser when it
//! paired, kept in the page's storage (`web_storage.rs`). Pairing itself is [`pair`].

use agentz_client::routes::Route;
use agentz_client::web::{Refused, WebConnection};
use agentz_client::{Connection, ProtocolMismatch};
use agentz_protocol::network::{DeviceKind, NetworkHello};
use anyhow::{Context as _, Result};
use futures::future::{Fuse, LocalBoxFuture};
use gpui::{AsyncApp, WeakEntity};
use ui::SharedString;

use super::connection::{Connected, Probe};
use super::{MachineStatus, ServerClient, VERSION};
use crate::web_storage::{self, DeviceToken};

/// A browser installs no server, so there's never one to install over.
pub(super) enum InstallOver {}

const PAIR_AGAIN: &str = "Remove it in Settings › Machines and add it again with a new code \
                          from `agentz-server pair` or its Settings › Sharing.";

/// Connects a browser's machines: over the route it paired at, with the token it was given.
pub(super) struct Connector;

impl Connector {
    pub(super) fn new(_: &mut AsyncApp) -> Self {
        Self
    }

    /// A browser installs nothing, so there's no progress to show.
    pub(super) fn show_upload_progress(&self, _: &WeakEntity<ServerClient>, _: &mut AsyncApp) {}

    /// Nothing once the client is gone.
    pub(super) async fn connect(
        &self,
        this: &WeakEntity<ServerClient>,
        _: &(),
        cx: &mut AsyncApp,
    ) -> Option<Result<Connected, MachineStatus>> {
        let plan = this.update(cx, |this, _| this.connection_plan()).ok()?;
        let mut network = plan
            .routes
            .into_iter()
            .filter(|route| route.kind.is_network())
            .peekable();
        if network.peek().is_none() {
            return Some(Err(MachineStatus::Attention {
                error: "A browser reaches only the machines it's paired with.".into(),
                hint: Some(PAIR_AGAIN.into()),
            }));
        }
        // A machine paired again at another name keeps both; the browser holds a token for
        // the names it paired at.
        let Some((route, token)) = network
            .find_map(|route| web_storage::token_for(&route.address).map(|token| (route, token)))
        else {
            return Some(Err(MachineStatus::Attention {
                error: "This browser isn't paired with it.".into(),
                hint: Some(PAIR_AGAIN.into()),
            }));
        };
        let connected = agentz_client::web::connect(
            &route.address,
            NetworkHello::Token(token.token),
            VERSION.to_string(),
            Some(web_storage::browser_name()),
        )
        .await;
        Some(match connected {
            Ok(WebConnection {
                connection, events, ..
            }) => Ok(Connected {
                connection,
                events,
                // A browser never sees the binary installed there.
                is_outdated: false,
                route,
                install_over: None,
            }),
            Err(error) => {
                this.update(cx, |this, cx| this.note_route(&route, false, None, cx))
                    .ok()?;
                Err(status_after(&error))
            }
        })
    }

    /// A browser has its one route, so there's nothing above it to try.
    pub(super) fn probe(
        &self,
        _: &WeakEntity<ServerClient>,
        _: &Connection,
        _: &Route,
        _: &mut AsyncApp,
    ) -> Fuse<LocalBoxFuture<'static, Probe>> {
        Fuse::terminated()
    }

    pub(super) fn install_over(
        &self,
        _: &WeakEntity<ServerClient>,
        install_over: InstallOver,
        _: &Connection,
        _: (),
        _: &mut AsyncApp,
    ) {
        match install_over {}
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
    /// The id its server reports, which matches it to what's found on the tailnet.
    pub machine_id: String,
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
    let machine_id = connected.connection.welcome().machine.id.clone();
    connected.connection.close();
    web_storage::keep_token(
        &address,
        DeviceToken {
            device: connected.device.0,
            token,
        },
    )?;
    Ok(Paired {
        hostname,
        machine_id,
    })
}
