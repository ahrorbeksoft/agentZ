//! Unified updates (agents first, then servers, then app) and web self-update reload gate.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use agentz_protocol::agents::{
    AgentCommand, AgentId, AgentListing, InstallState, RegistryAgentMetadata, RegistrySnapshot,
};
use agentz_protocol::spaces::SpacesSnapshot;
use agentz_protocol::{CAPABILITY_HAND_OFF, Request, Response};
use gpui::{App, Entity, TestAppContext};

use super::button::{ButtonState, button_state};
use super::plan::UpdatePlan;
use super::run::RowState;
use super::web_check::WebVersion;
use super::{Updates, click, init_for_test};
use crate::machines::MachineId;
use crate::server_client::ServerClient;
use crate::shell::Shell;

fn listing(id: &str, name: &str, latest: &str, state: InstallState, custom: bool) -> AgentListing {
    AgentListing {
        metadata: RegistryAgentMetadata {
            id: AgentId::new(id),
            name: name.into(),
            description: String::new().into(),
            version: latest.into(),
            repository: None,
            website: None,
            license_url: None,
            icon: None,
        },
        supports_current_platform: true,
        install_state: state,
        custom_command: custom.then(|| AgentCommand {
            path: "/bin/true".into(),
            args: Vec::new(),
            env: Default::default(),
            env_remove: Vec::new(),
        }),
        accounts: None,
    }
}

fn set_registry(client: &Entity<ServerClient>, agents: Vec<AgentListing>, cx: &mut App) {
    let registry = client.read(cx).registry().clone();
    registry.update(cx, |registry, cx| {
        registry.set_snapshot(
            RegistrySnapshot {
                agents,
                is_fetching: false,
                fetch_error: None,
            },
            cx,
        );
    });
}

/// Outdated installed registry agents are included in the plan (ignoring up-to-date and custom
/// agents), and One Update runs agents before servers, waiting for each agent's install state
/// to settle.
#[gpui::test]
fn one_update_runs_agents_before_servers(cx: &mut TestAppContext) {
    let order: Rc<RefCell<Vec<String>>> = Rc::default();
    let client_slot: Rc<RefCell<Option<Entity<ServerClient>>>> = Rc::default();
    cx.update(|cx| {
        crate::init_for_test(cx);
        crate::sidebar::init(cx);
        init_for_test(cx);
        let client = ServerClient::new_for_test(
            MachineId::Local,
            "This Mac".into(),
            SpacesSnapshot::default(),
            cx,
        );
        set_registry(
            &client,
            vec![
                listing(
                    "claude",
                    "Claude Agent",
                    "0.119.0",
                    InstallState::Installed {
                        version: "0.118.1".into(),
                        update_available: true,
                    },
                    false,
                ),
                listing(
                    "codex",
                    "Codex",
                    "2.16.1",
                    InstallState::Installed {
                        version: "2.16.1".into(),
                        update_available: false,
                    },
                    false,
                ),
                listing(
                    "custom",
                    "Custom",
                    "1.0.0",
                    InstallState::Installed {
                        version: "0.9.0".into(),
                        update_available: true,
                    },
                    true,
                ),
            ],
            cx,
        );
        let order_ref = order.clone();
        client.update(cx, |client, cx| {
            client.set_online_for_test(cx);
            client.set_server_version_for_test("0.7.0");
            client.add_capability_for_test(CAPABILITY_HAND_OFF);
            client.set_outdated_for_test(cx);
            client.answer_for_test(move |request| match request {
                Request::InstallAgent(id) => {
                    order_ref.borrow_mut().push(format!("agent:{}", id.0));
                    Some(Response::Ok)
                }
                Request::HandOff { .. } => {
                    order_ref.borrow_mut().push("server".into());
                    Some(Response::Ok)
                }
                _ => None,
            });
        });
        *client_slot.borrow_mut() = Some(client.clone());
        crate::machines::init_for_test(vec![client], cx);
    });
    let (_shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    cx.run_until_parked();

    let plan = cx.update(|_, cx| UpdatePlan::new(Updates::global(cx).read(cx), cx));
    assert_eq!(plan.agent_count(), 1);
    assert_eq!(plan.agents[0].agents[0].name.as_ref(), "Claude Agent");
    assert_eq!(plan.agents[0].agents[0].from.as_ref(), "0.118.1");
    assert_eq!(plan.agents[0].agents[0].to.as_ref(), "0.119.0");
    assert_eq!(plan.servers.len(), 1);
    assert!(plan.can_update());

    click(cx, "update-button");
    click(cx, "update-dialog-update");
    cx.run_until_parked();

    // Agent install was requested first; server hand-off hasn't started yet.
    assert_eq!(*order.borrow(), ["agent:claude"]);
    let client = client_slot.borrow().clone().expect("client");
    cx.update(|_, cx| {
        set_registry(
            &client,
            vec![listing(
                "claude",
                "Claude Agent",
                "0.119.0",
                InstallState::Installed {
                    version: "0.119.0".into(),
                    update_available: false,
                },
                false,
            )],
            cx,
        );
    });
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();

    assert_eq!(*order.borrow(), ["agent:claude", "server"]);
}

/// An agent update failure shows up in `failures()` and blocks restarting the app.
#[gpui::test]
fn failed_agent_update_surfaces_with_retry(cx: &mut TestAppContext) {
    let client_slot: Rc<RefCell<Option<Entity<ServerClient>>>> = Rc::default();
    cx.update(|cx| {
        crate::init_for_test(cx);
        crate::sidebar::init(cx);
        init_for_test(cx);
        let client = ServerClient::new_for_test(
            MachineId::Local,
            "This Mac".into(),
            SpacesSnapshot::default(),
            cx,
        );
        set_registry(
            &client,
            vec![listing(
                "claude",
                "Claude Agent",
                "0.119.0",
                InstallState::Installed {
                    version: "0.118.1".into(),
                    update_available: true,
                },
                false,
            )],
            cx,
        );
        client.update(cx, |client, cx| {
            client.set_online_for_test(cx);
            client.set_server_version_for_test("0.7.1");
            client.answer_for_test(|request| match request {
                Request::InstallAgent(_) => Some(Response::Ok),
                _ => None,
            });
        });
        *client_slot.borrow_mut() = Some(client.clone());
        crate::machines::init_for_test(vec![client], cx);
    });
    let (_shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    cx.run_until_parked();

    click(cx, "update-button");
    click(cx, "update-dialog-update");
    cx.run_until_parked();

    let client = client_slot.borrow().clone().expect("client");
    cx.update(|_, cx| {
        set_registry(
            &client,
            vec![listing(
                "claude",
                "Claude Agent",
                "0.119.0",
                InstallState::Failed("network error".into()),
                false,
            )],
            cx,
        );
    });
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();

    cx.update(|_, cx| {
        let updates = Updates::global(cx);
        let updates = updates.read(cx);
        let run = updates.run().expect("run");
        assert!(run.finished);
        assert!(matches!(run.rows[0].state, RowState::Failed(_)));
        assert_eq!(updates.failures().len(), 1);
    });
}

/// When a newer web deploy is detected, `can_update()` is false and the button switches to
/// `ReloadWeb` so an outdated page can't push updates to machines.
#[gpui::test]
fn outdated_web_build_blocks_machine_updates(cx: &mut TestAppContext) {
    cx.update(|cx| {
        crate::init_for_test(cx);
        crate::sidebar::init(cx);
        init_for_test(cx);
        let client = ServerClient::new_for_test(
            MachineId::Local,
            "This Mac".into(),
            SpacesSnapshot::default(),
            cx,
        );
        client.update(cx, |client, cx| {
            client.set_online_for_test(cx);
            client.set_server_version_for_test("0.7.0");
            client.set_outdated_for_test(cx);
        });
        crate::machines::init_for_test(vec![client], cx);
        let updates = Updates::global(cx);
        let plan = UpdatePlan::new(updates.read(cx), cx);
        assert!(plan.can_update());

        updates.update(cx, |updates, cx| {
            updates.set_web_reload(
                Some(WebVersion {
                    build: "deadbeef".into(),
                    version: Some("0.7.2".into()),
                }),
                cx,
            );
        });
        let plan = UpdatePlan::new(updates.read(cx), cx);
        assert!(!plan.is_empty());
        assert!(!plan.can_update());
        assert_eq!(
            button_state(updates.read(cx), &plan),
            Some(ButtonState::ReloadWeb)
        );
    });
}

/// A remote server already running a newer version than this app (e.g., updated from the web
/// before this app updated) is omitted from the plan even if `is_outdated` is set — neither
/// downgraded while the app update downloads nor shown as a same-version update once ready.
#[gpui::test]
fn newer_server_is_not_downgraded_or_repeated(cx: &mut TestAppContext) {
    cx.update(|cx| {
        crate::init_for_test(cx);
        crate::sidebar::init(cx);
        init_for_test(cx);
        let client = ServerClient::new_for_test(
            MachineId::Remote(1),
            "laptop".into(),
            SpacesSnapshot::default(),
            cx,
        );
        client.update(cx, |client, cx| {
            client.set_online_for_test(cx);
            client.set_server_version_for_test("9.9.9");
            client.set_outdated_for_test(cx);
        });
        crate::machines::init_for_test(vec![client], cx);
        let updates = Updates::global(cx);
        // Before the app update is ready: must not offer a downgrade to VERSION.
        let plan = UpdatePlan::new(updates.read(cx), cx);
        assert!(plan.servers.is_empty());

        // Once the matching app update is ready: must not offer 9.9.9 -> 9.9.9.
        updates.update(cx, |updates, cx| {
            updates.set_app_for_test(
                super::AppUpdate::Ready {
                    version: "9.9.9".into(),
                },
                cx,
            );
        });
        let plan = UpdatePlan::new(updates.read(cx), cx);
        assert!(plan.servers.is_empty());
        assert!(plan.restarts_app());
    });
}
