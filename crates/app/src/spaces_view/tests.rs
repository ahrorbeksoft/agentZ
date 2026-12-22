//! The Workspaces view's tests, by feature, and the workspaces and windows they share.

use agentz_protocol::Request;
use agentz_protocol::layout::Direction;
use agentz_protocol::spaces::{
    PaneAgent, PaneAgentState, PaneTerminal, SpaceRequest, SpacesSnapshot, Tab,
};
use gpui::Bounds;
use gpui::TestAppContext;

use super::*;
use crate::server_client::ServerClient;

mod hidden_terminals;
mod pane_drag;
mod panes;
mod phone;
mod sidebar;
mod space_drag;
mod tabs;

fn pane(id: u64, agent: Option<PaneAgent>) -> Pane {
    Pane {
        agent,
        ..Pane::new(PaneId(id), PaneContent::Unknown(serde_json::Value::Null))
    }
}

/// A tab of three panes: a quarter on the left, and the rest split in half, top and
/// bottom. The bottom pane runs an agent.
fn spaces() -> SpacesSnapshot {
    let root = Node::Split {
        direction: Direction::Horizontal,
        ratio: 0.25,
        first: Box::new(Node::Pane(PaneId(3))),
        second: Box::new(Node::Split {
            direction: Direction::Vertical,
            ratio: 0.5,
            first: Box::new(Node::Pane(PaneId(4))),
            second: Box::new(Node::Pane(PaneId(5))),
        }),
    };
    let mut agent_pane = pane(
        5,
        Some(PaneAgent {
            registry_agent: None,
            name: "Claude Code".to_string(),
            state: PaneAgentState::Working,
        }),
    );
    agent_pane.content = PaneContent::Terminal(PaneTerminal {
        folder: PathBuf::from("/tmp/demo"),
        command: Some("claude".to_string()),
    });
    SpacesSnapshot {
        spaces: vec![Space {
            id: SpaceId(1),
            name: None,
            folder: PathBuf::from("/tmp/demo"),
            project_id: None,
            tabs: vec![Tab {
                id: TabId(2),
                name: None,
                root,
                panes: vec![pane(3, None), pane(4, None), agent_pane],
            }],
            git: None,
            current: None,
        }],
    }
}

fn assert_close(actual: f32, expected: f32) {
    assert!(
        (actual - expected).abs() < 0.02,
        "expected about {expected}, got {actual}"
    );
}

/// A workspace of one shell, `name`, in its own folder.
fn named_space(id: u64, name: &str) -> Space {
    Space {
        id: SpaceId(id),
        name: Some(name.to_string()),
        folder: PathBuf::from(format!("/tmp/{name}")),
        project_id: None,
        tabs: vec![Tab {
            id: TabId(id + 1000),
            name: None,
            root: Node::Pane(PaneId(id + 2000)),
            panes: vec![pane(id + 2000, None)],
        }],
        git: None,
        current: None,
    }
}

/// The workspaces' window, and the client whose requests it records.
fn sidebar_with(
    state: SpacesSnapshot,
    cx: &mut TestAppContext,
) -> (
    Entity<SpacesView>,
    Entity<ServerClient>,
    &mut gpui::VisualTestContext,
) {
    let client = cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), state, cx);
        crate::machines::init_for_test(vec![client.clone()], cx);
        client
    });
    let (view, cx) = cx.add_window_view(|window, cx| SpacesView::new(window, cx));
    view.update_in(cx, |view, window, cx| view.set_visible(true, window, cx));
    cx.run_until_parked();
    (view, client, cx)
}

fn sent_space_requests(
    client: &Entity<ServerClient>,
    cx: &gpui::VisualTestContext,
) -> Vec<Request> {
    client.read_with(cx, |client, _| {
        client
            .sent_for_test()
            .into_iter()
            .filter(|request| matches!(request, Request::Spaces(_)))
            .collect()
    })
}

fn bounds(cx: &mut gpui::VisualTestContext, name: &'static str) -> Bounds<Pixels> {
    cx.debug_bounds(name)
        .unwrap_or_else(|| panic!("{name} is drawn"))
}
