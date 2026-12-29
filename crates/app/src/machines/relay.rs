//! Agents' calls and artifacts relayed from one machine's server to another.

use agentz_protocol::artifacts::{ArtifactId, ArtifactRequest};
use agentz_protocol::{RelayToolCall, Request, Response, ToolCaller, ToolResult};
use futures::FutureExt as _;
use gpui::{App, Context, Entity};

use crate::server_client::ServerClient;

use super::{MachineId, Machines};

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
        cx.spawn(async move |_, cx| {
            let result = match response.await {
                Ok(Response::ToolResult(result)) => result,
                Ok(response) => relay_failure(format!("unexpected response: {response:?}")),
                Err(error) => relay_failure(format!("{error:#}")),
            };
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
