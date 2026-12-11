//! The composer's kind of thread picker, and the agent options its menus can still carry.
//! The agent and account rows themselves became the cascading model picker's targets
//! (`design/model-picker`, topic 1 C).

use agentz_protocol::agents::AgentId;
use agentz_protocol::thread::ConnectionStatus;
use gpui::{Anchor, App, Entity, Pixels, Point, WeakEntity, point};
use ui::{ContextMenu, prelude::*};
use util::ResultExt as _;

use crate::confirm_dialog::ConfirmRequest;
use crate::server_client::ServerClient;
use crate::thread_entity::AgentThread;

use super::{AgentView, AgentViewEvent};

/// Which composer a picker is in: a new thread's, made again with what's picked, or a sent
/// thread's, which goes on with it.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum PickerFor {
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
pub(super) fn agent_on_machine(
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

/// The agent's options: Reauthenticate, Log Out… and Reload Agent, as the agent offers them.
pub(super) fn with_agent_options(
    mut menu: ContextMenu,
    thread: &Entity<AgentThread>,
    view: &WeakEntity<AgentView>,
    agent_name: &SharedString,
    cx: &App,
) -> ContextMenu {
    let (has_auth_methods, supports_logout, can_reload) = {
        let thread = thread.read(cx);
        (
            !thread.auth_methods().is_empty(),
            thread.supports_logout() && thread.status() == &ConnectionStatus::Ready,
            !matches!(thread.status(), ConnectionStatus::Connecting),
        )
    };
    if has_auth_methods {
        let thread = thread.clone();
        menu = menu.entry("Reauthenticate", None, move |_, cx| {
            thread.update(cx, |thread, cx| thread.reauthenticate(cx))
        });
    }
    if supports_logout {
        let thread = thread.clone();
        let view = view.clone();
        let agent_name = agent_name.clone();
        // Asks first: logging out affects every thread with the agent.
        menu = menu.entry("Log Out…", None, move |_, cx| {
            let thread = thread.clone();
            let request = ConfirmRequest::logout(&agent_name, move |_, cx| {
                thread.update(cx, |thread, cx| thread.logout(cx))
            });
            view.update(cx, |_, cx| cx.emit(AgentViewEvent::Confirm(request)))
                .log_err();
        });
    }
    if has_auth_methods || supports_logout {
        menu = menu.separator();
    }
    menu.when(can_reload, |menu| {
        let thread = thread.clone();
        menu.entry("Reload Agent", None, move |_, cx| {
            thread.update(cx, |thread, cx| thread.reload(cx))
        })
    })
}
