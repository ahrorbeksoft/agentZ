//! Agents' calls and artifacts relayed from one machine's server to another.

use agentz_protocol::artifacts::{ArtifactId, ArtifactRequest};
use agentz_protocol::{RELAYED_COMMAND, RelayToolCall, Request, Response, ToolCaller, ToolResult};
use futures::FutureExt as _;
use gpui::{App, Context, Entity};

use crate::server_client::ServerClient;

use super::{MachineId, Machines};

/// A command an agent on one machine runs on another.
pub(super) struct RelayedCommand {
    source: Entity<ServerClient>,
    target: Entity<ServerClient>,
}

impl Machines {
    /// Runs an agent's call on the machine it names, and answers the agent's server.
    pub(super) fn relay_tool_call(
        &mut self,
        source: Entity<ServerClient>,
        call: RelayToolCall,
        cx: &mut Context<Self>,
    ) {
        let target = self
            .machine_named(&call.machine, cx)
            .and_then(|machine| self.client(machine, cx));
        let command = call
            .arguments
            .get(RELAYED_COMMAND)
            .and_then(|command| command.as_str())
            .map(str::to_string);
        let response = match target {
            // A chat's calls only read, which the target's server holds them to.
            Some(target) if call.from_chat => target.read(cx).request(Request::CallTool {
                caller: ToolCaller::RelayedChat,
                name: call.name,
                arguments: call.arguments,
            }),
            // Only to checkouts the server was told of, whatever it asks.
            Some(target)
                if source
                    .read(cx)
                    .may_relay_to(&call.machine, call.path.as_deref()) =>
            {
                if let Some(command) = &command {
                    self.relayed_commands.insert(
                        command.clone(),
                        RelayedCommand {
                            source: source.clone(),
                            target: target.clone(),
                        },
                    );
                }
                target.read(cx).request(Request::CallTool {
                    caller: ToolCaller::Relayed(call.path),
                    name: call.name,
                    arguments: call.arguments,
                })
            }
            _ => futures::future::ready(Err(anyhow::anyhow!(
                "{} has no such project in agentZ",
                call.machine
            )))
            .boxed(),
        };
        let relay_id = call.relay_id;
        cx.spawn(async move |this, cx| {
            let result = match response.await {
                Ok(Response::ToolResult(result)) => result,
                Ok(response) => relay_failure(format!("unexpected response: {response:?}")),
                Err(error) => relay_failure(format!("{error:#}")),
            };
            if let Some(command) = command {
                this.update(cx, |this, _| this.relayed_commands.remove(&command))
                    .ok();
            }
            cx.update(|cx| {
                source
                    .read(cx)
                    .send(Request::RelayToolResult { relay_id, result }, cx)
            });
        })
        .detach();
    }

    /// The server whose pages show every machine's artifacts ([`Self::artifact_link`]) hears
    /// what changed in another machine's, for those that are open.
    pub(super) fn tell_pages(
        &self,
        machine: MachineId,
        changed: Vec<ArtifactId>,
        deleted: Vec<ArtifactId>,
        cx: &App,
    ) {
        let Some(pages) = self.clients.first().map(|client| client.read(cx)) else {
            return;
        };
        if pages.machine() == machine || !pages.is_online() {
            return;
        }
        let request = Request::PeerArtifacts {
            machine: self.label(machine, cx).to_string(),
            changed,
            deleted,
        };
        pages.send(request, cx);
    }

    /// A machine whose connection dropped can't say that its calls are gone, so the commands
    /// they run on other machines are stopped here: no answer reaches them any more.
    pub(super) fn stop_commands_of_disconnected(
        &mut self,
        source: &Entity<ServerClient>,
        cx: &mut Context<Self>,
    ) {
        if self.relayed_commands.is_empty() || source.read(cx).is_online() {
            return;
        }
        self.relayed_commands.retain(|command, relayed| {
            if relayed.source != *source {
                return true;
            }
            let command = command.clone();
            relayed
                .target
                .read(cx)
                .send(Request::StopRelayedCommand { command }, cx);
            false
        });
    }

    /// Tells the machine a relayed command runs on that the call for it is gone.
    pub(super) fn stop_relayed_command(
        &mut self,
        machine: &str,
        command: String,
        cx: &mut Context<Self>,
    ) {
        if let Some(target) = self
            .machine_named(machine, cx)
            .and_then(|machine| self.client(machine, cx))
        {
            target
                .read(cx)
                .send(Request::StopRelayedCommand { command }, cx);
        }
    }

    /// A pages server on one machine needs another's artifact answered: it asks here, and the
    /// answer goes back as `ArtifactRelayed`, as tool-call relays do (`design/artifacts`).
    pub(super) fn relay_artifact(
        &mut self,
        source: Entity<ServerClient>,
        relay_id: u64,
        machine: String,
        request: ArtifactRequest,
        cx: &mut Context<Self>,
    ) {
        let reply = self
            .clients
            .iter()
            .find(|client| client.read(cx).label().as_ref() == machine)
            .map(|client| client.read(cx).request(Request::Artifact(request)));
        let response = match reply {
            Some(response) => response,
            None => {
                source.read(cx).send(
                    Request::ArtifactRelayed {
                        relay_id,
                        result: Err(format!("agentZ knows no machine called {machine}")),
                    },
                    cx,
                );
                return;
            }
        };
        cx.spawn(async move |_, cx| {
            let result = match response.await {
                Ok(Response::Artifact(reply)) => Ok(reply),
                Ok(response) => Err(format!("unexpected response: {response:?}")),
                Err(error) => Err(format!("{error:#}")),
            };
            cx.update(|cx| {
                source
                    .read(cx)
                    .send(Request::ArtifactRelayed { relay_id, result }, cx)
            });
        })
        .detach();
    }
}

fn relay_failure(message: String) -> ToolResult {
    ToolResult {
        value: serde_json::json!({"code": "machine_unavailable", "message": message}),
        is_error: true,
    }
}
