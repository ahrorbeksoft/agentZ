//! Unified updates (agents first, then servers, then app) and web self-update reload gate.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use agentz_protocol::agents::{
    AgentCommand, AgentId, AgentListing, InstallState, RegistryAgentMetadata, RegistrySnapshot,
};
use agentz_protocol::{CAPABILITY_HAND_OFF, Request, Response};
use gpui::{App, Entity, TestAppContext, VisualTestContext};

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
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        set_registry(
            &client,
            vec![
                listing(
                    "claude",
                    "Claude Agent",
                    "0.119.0",
                    InstallState::outdated("0.118.1"),
                    false,
                ),
                listing(
                    "codex",
                    "Codex",
                    "2.16.1",
                    InstallState::installed("2.16.1"),
                    false,
                ),
                listing(
                    "custom",
                    "Custom",
                    "1.0.0",
                    InstallState::outdated("0.9.0"),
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
                InstallState::installed("0.119.0"),
                false,
            )],
            cx,
        );
    });
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();

    assert_eq!(*order.borrow(), ["agent:claude", "server"]);
}

/// This Mac's server on 0.7.1, with Claude Agent and Codex outdated, in an open window.
fn open_with_outdated_agents(
    cx: &mut TestAppContext,
) -> (
    Entity<ServerClient>,
    Rc<RefCell<Vec<String>>>,
    &mut VisualTestContext,
) {
    let asked: Rc<RefCell<Vec<String>>> = Rc::default();
    let client = cx.update(|cx| {
        crate::init_for_test(cx);
        crate::sidebar::init(cx);
        init_for_test(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        let outdated = || InstallState::outdated("1.0.0");
        set_agents(&client, outdated(), outdated(), cx);
        client.update(cx, |client, cx| {
            client.set_online_for_test(cx);
            client.set_server_version_for_test("0.7.1");
            client.add_capability_for_test(CAPABILITY_HAND_OFF);
            let asked = asked.clone();
            client.answer_for_test(move |request| match request {
                Request::InstallAgent(id) => {
                    asked.borrow_mut().push(id.to_string());
                    Some(Response::Ok)
                }
                Request::HandOff { .. } => Some(Response::Ok),
                _ => None,
            });
        });
        crate::machines::init_for_test(vec![client.clone()], cx);
        client
    });
    let (_shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    cx.run_until_parked();
    (client, asked, cx)
}

fn set_agents(
    client: &Entity<ServerClient>,
    claude: InstallState,
    codex: InstallState,
    cx: &mut App,
) {
    set_registry(
        client,
        vec![
            listing("claude", "Claude Agent", "2.0.0", claude, false),
            listing("codex", "Codex", "2.0.0", codex, false),
        ],
        cx,
    );
}

/// Claude Agent as the server has it after an update that failed: installed still.
fn failed_update() -> InstallState {
    InstallState::Installed {
        version: "1.0.0".into(),
        update_available: true,
        is_updating: false,
        update_error: Some("network error".into()),
    }
}

/// A machine's agents update at once, and one that fails says why as soon as the server does,
/// with Retry.
#[gpui::test]
fn failed_agent_update_surfaces_with_retry(cx: &mut TestAppContext) {
    let (client, asked, cx) = open_with_outdated_agents(cx);
    click(cx, "update-button");
    click(cx, "update-dialog-update");
    assert_eq!(*asked.borrow(), ["claude", "codex"]);

    cx.update(|_, cx| {
        let updating = InstallState::Installed {
            version: "1.0.0".into(),
            update_available: true,
            is_updating: true,
            update_error: None,
        };
        set_agents(&client, failed_update(), updating, cx)
    });
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    let rows = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let updates = Updates::global(cx);
            let run = updates.read(cx).run().expect("run");
            (run.finished, run.rows[0].state.clone())
        })
    };
    assert_eq!(
        rows(cx),
        (false, RowState::Working("updating 2 agents (1/2)".into()))
    );

    cx.update(|_, cx| {
        set_agents(
            &client,
            failed_update(),
            InstallState::installed("2.0.0"),
            cx,
        )
    });
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    assert_eq!(
        rows(cx),
        (true, RowState::Failed("Claude Agent: network error".into()))
    );
    assert_eq!(
        cx.update(|_, cx| Updates::global(cx).read(cx).failures().len()),
        1
    );

    asked.borrow_mut().clear();
    cx.update(|window, cx| {
        let window = window.window_handle();
        Updates::global(cx).update(cx, |updates, cx| updates.retry(window, cx))
    });
    cx.run_until_parked();
    assert_eq!(*asked.borrow(), ["claude"]);
}

/// npm installs an older version where a policy hides the newest: the update ends there, saying
/// so, rather than wait ten minutes for a version that won't come.
#[gpui::test]
fn an_agent_that_settles_at_another_version_ends_its_update(cx: &mut TestAppContext) {
    let (client, _, cx) = open_with_outdated_agents(cx);
    click(cx, "update-button");
    click(cx, "update-dialog-update");
    let states = [
        InstallState::Installed {
            version: "1.0.0".into(),
            update_available: true,
            is_updating: true,
            update_error: None,
        },
        InstallState::outdated("1.9.0"),
    ];
    for claude in states {
        cx.update(|_, cx| set_agents(&client, claude, InstallState::installed("2.0.0"), cx));
        cx.executor().advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
    }
    let state = cx.update(|_, cx| {
        let run = Updates::global(cx).read(cx).run().expect("run");
        run.rows[0].state.clone()
    });
    assert_eq!(
        state,
        RowState::Failed("Claude Agent: 1.9.0 was installed, not 2.0.0".into())
    );
}

/// An agent that can't be updated doesn't keep the app from the update installed in its place.
#[gpui::test]
fn the_app_restarts_though_an_agent_failed(cx: &mut TestAppContext) {
    let (client, _, cx) = open_with_outdated_agents(cx);
    cx.update(|_, cx| {
        Updates::global(cx).update(cx, |updates, cx| {
            updates.set_app_for_test(
                super::AppUpdate::Ready {
                    version: "9.9.9".into(),
                },
                cx,
            )
        })
    });
    cx.run_until_parked();
    click(cx, "update-button");
    click(cx, "update-dialog-update");
    cx.update(|_, cx| {
        set_agents(
            &client,
            failed_update(),
            InstallState::installed("2.0.0"),
            cx,
        )
    });
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    let restarted = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| Updates::global(cx).read(cx).restarted_for_test())
    };
    assert!(!restarted(cx), "the server moves first");

    client.update(cx, |client, _| client.set_server_version_for_test("9.9.9"));
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    assert!(restarted(cx));
}

/// When a newer web deploy is detected, `can_update()` is false and the button switches to
/// `ReloadWeb` so an outdated page can't push updates to machines.
#[gpui::test]
fn outdated_web_build_blocks_machine_updates(cx: &mut TestAppContext) {
    cx.update(|cx| {
        crate::init_for_test(cx);
        crate::sidebar::init(cx);
        init_for_test(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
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
                    version: "0.7.2".into(),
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
        let client = ServerClient::new_for_test(MachineId::Remote(1), "laptop".into(), cx);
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
