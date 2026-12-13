//! Setting an account's Network exit from the app (design/account-sync, topics 1 B, 3 C, 4 A
//! and 6 B). Servers don't talk to each other, so the app, connected to both, asks the exit's
//! server for a credential for the account's machine ([`NetworkRequest::GrantExit`]) and
//! hands it to the account's server with the account ([`Request::SetNetworkExit`]). The card's
//! Network exit row, the “Synced to” picker's route switch and a synced account's first push
//! all set it this way.

use agentz_protocol::Request;
use agentz_protocol::accounts::AccountId;
use agentz_protocol::agents::AgentId;
use agentz_protocol::network::{NetworkRequest, NetworkResponse};
use anyhow::{Context as _, Result, anyhow};
use gpui::{App, AppContext as _, Entity, Task};

use crate::server_client::ServerClient;

/// The account on `target`'s machine goes out through `exit`'s Agent HTTPS exit.
pub(crate) fn exit_through(
    exit: &Entity<ServerClient>,
    target: &Entity<ServerClient>,
    agent_id: AgentId,
    account: AccountId,
    cx: &App,
) -> Task<Result<()>> {
    let (machine_id, name) = {
        let target = target.read(cx);
        (target.machine_id(), target.label().to_string())
    };
    let Some(machine_id) = machine_id else {
        return Task::ready(Err(anyhow!("{name} isn't connected.")));
    };
    let granted = exit
        .read(cx)
        .network_request(NetworkRequest::GrantExit { machine_id, name }, cx);
    let target = target.clone();
    cx.spawn(async move |cx| {
        let NetworkResponse::ExitGrant(grant) = granted.await? else {
            return Err(anyhow!("expected the exit's credential"));
        };
        let set = cx.update(|cx| {
            target.read(cx).request(Request::SetNetworkExit {
                agent_id,
                account,
                exit: Some(grant),
            })
        });
        set.await.context("setting the account's exit")?;
        Ok(())
    })
}

/// The account on `target`'s machine goes out directly again.
pub(crate) fn exit_direct(
    target: &Entity<ServerClient>,
    agent_id: AgentId,
    account: AccountId,
    cx: &App,
) -> Task<Result<()>> {
    let set = target.read(cx).request(Request::SetNetworkExit {
        agent_id,
        account,
        exit: None,
    });
    cx.background_spawn(async move {
        set.await.context("setting the account's exit")?;
        Ok(())
    })
}

/// Turn On in the dialog that asks first: the Agent HTTPS exit's switch on `exit`'s machine,
/// done once it listens.
pub(crate) fn turn_on_exit(exit: &Entity<ServerClient>, cx: &App) -> Task<Result<()>> {
    let status = exit.read(cx).network_request(NetworkRequest::Status, cx);
    let name = exit.read(cx).label().clone();
    let exit = exit.clone();
    cx.spawn(async move |cx| {
        let NetworkResponse::Status(status) = status.await? else {
            return Err(anyhow!("{name} didn't say how it's reached"));
        };
        let mut settings = status.settings;
        settings.https_exit = true;
        let set = cx.update(|cx| {
            exit.read(cx)
                .network_request(NetworkRequest::Set(settings), cx)
        });
        let NetworkResponse::Status(status) = set.await? else {
            return Err(anyhow!("{name} didn't say how it's reached"));
        };
        anyhow::ensure!(
            !status.exit.listening.is_empty(),
            "{}",
            status.exit.error.unwrap_or_else(|| format!(
                "Turn on This network or Tailscale in {name}’s Sharing first."
            ))
        );
        Ok(())
    })
}
