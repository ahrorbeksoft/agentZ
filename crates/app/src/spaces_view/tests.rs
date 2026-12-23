//! Workspace mode's tests, by feature, and the workspaces and windows they share.

use agentz_protocol::Request;
use agentz_protocol::layout::Direction;
use agentz_protocol::spaces::{
    PaneAgent, PaneAgentState, PaneContent, PanePlace, PaneTerminal, SpaceRequest, SpacesSnapshot,
    Tab,
};
use gpui::Bounds;
use gpui::TestAppContext;

use super::*;
use crate::server_client::ServerClient;

mod empty_pane;
mod hidden_terminals;
mod opening;
mod pane_tabs;
mod panes;
mod phone;
mod places;
mod tabs;
mod thread_terminals;

fn pane(id: u64, agent: Option<PaneAgent>) -> Pane {
    Pane {
        agent,
        ..Pane::new(PaneId(id), PaneContent::Unknown(serde_json::Value::Null))
    }
}

/// An idle shell in the workspace's folder.
fn new_shell() -> PaneContent {
    PaneContent::Terminal(PaneTerminal {
        folder: PathBuf::new(),
        command: None,
    })
}

fn pane_key(id: u64) -> PaneKey {
    PaneKey {
        machine: MachineId::Local,
        pane: PaneId(id),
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

/// demo (1) and api (2) on this Mac with their threads: 5 and 7 are demo's, 6 api's.
fn add_threads(client: &Entity<ServerClient>, cx: &mut gpui::VisualTestContext) {
    let store = client.read_with(cx, |client, _| client.projects().clone());
    store.update(cx, |store, cx| {
        store.set_snapshot(crate::shell::draft_tests::demo_snapshot(&[], &[]), cx)
    });
    client.update(cx, |client, cx| client.set_online_for_test(cx));
    cx.run_until_parked();
}

fn thread_key(id: u64) -> ThreadKey {
    ThreadKey {
        machine: MachineId::Local,
        thread: projects::ThreadId(id),
    }
}

/// `content` in the demo workspace's panes, 3 to 5, in their order.
fn spaces_of(content: [PaneContent; 3]) -> SpacesSnapshot {
    let mut state = spaces();
    for (pane, content) in state.spaces[0].tabs[0].panes.iter_mut().zip(content) {
        pane.content = content;
        pane.agent = None;
    }
    state
}

fn set_tabs_in_panes(on: bool, cx: &mut gpui::VisualTestContext) {
    cx.update(|_, cx| {
        AppSettingsStore::global(cx).update(cx, |store, cx| {
            store.update(|settings| settings.tabs_in_panes = on, cx)
        })
    });
    cx.run_until_parked();
}

/// The workspaces' window, and the client whose requests it records.
fn workspace_with(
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
