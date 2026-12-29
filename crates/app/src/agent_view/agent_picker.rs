//! The composer's kind of thread picker. The agent and account rows themselves became the
//! cascading model picker's targets (`design/model-picker`, topic 1 C).

use agentz_protocol::agents::AgentId;
use gpui::{Anchor, App, Entity, Pixels, Point, point};
use ui::prelude::*;

use crate::server_client::ServerClient;

/// Which composer a picker is in: a new thread's, made again with what's picked, or a sent
/// thread's, which goes on with it.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum PickerFor {
    NewThread,
    SentThread,
}

impl PickerFor {
    /// A sent thread's composer is at the bottom of the thread, so its menus open upward; the
    /// new thread screen's is in its middle, with room below.
    pub(super) fn menu_anchor(self) -> Anchor {
        match self {
            PickerFor::NewThread => Anchor::TopLeft,
            PickerFor::SentThread => Anchor::BottomLeft,
        }
    }

    pub(super) fn menu_offset(self) -> Point<Pixels> {
        match self {
            PickerFor::NewThread => point(px(0.), px(4.)),
            PickerFor::SentThread => point(px(0.), px(-4.)),
        }
    }
}

/// Whether a draft can move to `client`'s machine and, when that machine lacks `agent_id`, the
/// agent it takes there, by its id and name: the one that machine's new threads start with.
pub(crate) fn agent_on_machine(
    client: Option<&Entity<ServerClient>>,
    agent_id: &AgentId,
    cx: &App,
) -> (Option<SharedString>, Option<(AgentId, SharedString)>) {
    let Some(client) = client
        .map(|client| client.read(cx))
        .filter(|client| client.is_online())
    else {
        return (Some("Offline".into()), None);
    };
    if client.is_installed(agent_id, cx) {
        return (None, None);
    }
    match client.default_agent(cx) {
        Some(other) => {
            let name = client
                .registry()
                .read(cx)
                .agent(&other)
                .map(|agent| agent.name().clone())
                .unwrap_or_else(|| other.0.clone());
            (None, Some((other, name)))
        }
        None => (Some("No agents installed".into()), None),
    }
}
