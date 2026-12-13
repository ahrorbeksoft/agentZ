//! Settings › Machines' Update Server: when the handoff fails, and for a server too old to
//! connect to.

use std::rc::Rc;

use crate::confirm_dialog::ConfirmRequest;
use crate::server_client::MachineStatus;

use super::*;

/// A failed handoff leaves the old server running its terminals and agents (herdr's failed
/// live handoff): the app asks at once whether to restart it, saying what it still runs and
/// why it couldn't hand over, and restarts only once asked to, through Restart Server…'s own
/// confirmation.
#[gpui::test]
fn a_failed_handoff_keeps_the_old_server(cx: &mut TestAppContext) {
    let client = cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(
            MachineId::Local,
            "This Mac".into(),
            SpacesSnapshot::default(),
            cx,
        );
        client.update(cx, |client, cx| {
            client.add_capability_for_test(agentz_protocol::CAPABILITY_HAND_OFF);
            client.set_server_version_for_test("0.4.2");
            // Unanswered, the handoff fails as it would on a server that couldn't hand off.
            client.answer_for_test(|_| None);
            client.set_online_for_test(cx);
        });
        crate::machines::init_for_test(vec![client.clone()], cx);
        client
    });
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    let confirms: Rc<RefCell<Vec<ConfirmRequest>>> = Rc::default();
    cx.update(|_, cx| {
        let confirms = confirms.clone();
        cx.subscribe(&page, move |_, event: &SettingsPageEvent, _| {
            if let SettingsPageEvent::Confirm(request) = event {
                confirms.borrow_mut().push(request.clone());
            }
        })
        .detach();
    });
    let shutdowns = |cx: &mut gpui::VisualTestContext| {
        client.read_with(cx, |client, _| {
            client
                .sent_for_test()
                .iter()
                .filter(|request| matches!(request, Request::Shutdown))
                .count()
        })
    };

    page.update_in(cx, |page, window, cx| {
        page.update_server(client.clone(), window, cx)
    });
    cx.run_until_parked();
    assert!(!cx.has_pending_prompt());
    let request = confirms
        .borrow_mut()
        .pop()
        .expect("the failure is asked about");
    assert_eq!(
        request.title.as_ref(),
        "Couldn't hand over to the new server"
    );
    assert_eq!(
        request.message.as_ref(),
        format!(
            "The server on This Mac is still v0.4.2, so nothing stopped. Restarting starts \
             v{}.",
            crate::server_client::VERSION
        )
    );
    assert!(request.detail.is_some(), "the error is shown");
    assert_eq!(request.confirm_label.as_ref(), "Restart Server…");
    assert_eq!(request.cancel_label.as_ref(), "Keep Running");
    // Keep Running only closes the dialog.
    assert_eq!(shutdowns(cx), 0);

    // Restart Server… asks first, and restarting stops the server, which the app starts
    // again from the binary installed now.
    cx.update(|window, cx| (request.on_confirm)(window, cx));
    cx.run_until_parked();
    let (title, _) = cx.pending_prompt().expect("restarting asks first");
    assert_eq!(title, "Restart the background server?");
    assert_eq!(shutdowns(cx), 0);
    cx.simulate_prompt_answer("Restart");
    cx.run_until_parked();
    assert_eq!(shutdowns(cx), 1);
}

/// The dialog counts what restarting would stop, in words.
#[test]
fn the_failed_handoff_says_what_restarting_stops() {
    let version = crate::server_client::VERSION;
    let message = |machine, running, turns, terminals| {
        super::super::machines_page::handoff_failed_message(machine, running, turns, terminals)
    };
    assert_eq!(
        message("This Mac", Some("0.4.2"), 2, 5),
        format!(
            "The server on This Mac is still v0.4.2, so nothing stopped. Restarting starts \
             v{version} and stops 2 running turns and 5 terminals."
        )
    );
    assert!(message("devbox1", None, 1, 0).ends_with(" and stops 1 running turn."));
    assert!(message("devbox1", None, 0, 1).ends_with(" and stops 1 terminal."));
    assert!(message("devbox1", None, 0, 0).ends_with(&format!("Restarting starts v{version}.")));
    assert!(message("devbox1", None, 0, 0).starts_with("The server on devbox1 is still running,"));
}

/// A server too old to connect to (round topic 9 A) shows as needing an update, which Update
/// Server and Update All offer, and its threads' machine reads "Update required".
#[gpui::test]
fn a_server_too_old_to_connect_to_needs_an_update(cx: &mut TestAppContext) {
    let client = cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(
            MachineId::Local,
            "This Mac".into(),
            SpacesSnapshot::default(),
            cx,
        );
        client.update(cx, |client, cx| {
            client.set_status_for_test(
                MachineStatus::NeedsUpdate {
                    server_version: "0.4.2".into(),
                },
                cx,
            )
        });
        crate::machines::init_for_test(vec![client.clone()], cx);
        client
    });
    cx.update(|cx| {
        let line = super::super::machines_page::connection_line(&client, cx);
        assert_eq!(line.status, "Needs an update to connect");
        assert_eq!(line.server_version.as_deref(), Some("runs 0.4.2"));
        assert!(!line.is_error);
        let client = client.read(cx);
        assert!(client.needs_update());
        assert!(client.can_update_server());
        assert!(!client.is_online());
        assert_eq!(client.server_version(), Some("0.4.2"));
        assert_eq!(
            crate::sheet_header::machine_state(MachineId::Local, cx),
            Some(("Update required".into(), Color::Warning))
        );
    });
}

/// Workspace panes running agent CLIs, which a restart stops and brings back.
fn panes_running_agents(count: u64) -> SpacesSnapshot {
    use agentz_protocol::layout::{Node, PaneId};
    use agentz_protocol::spaces::{
        Pane, PaneAgent, PaneAgentState, PaneContent, PaneTerminal, Space, SpaceId, Tab, TabId,
    };
    let folder = std::path::PathBuf::from("/tmp/demo");
    let panes: Vec<Pane> = (0..count)
        .map(|index| Pane {
            id: PaneId(10 + index),
            content: PaneContent::Terminal(PaneTerminal {
                folder: folder.clone(),
                command: None,
            }),
            agent: Some(PaneAgent {
                registry_agent: None,
                name: "Codex".to_string(),
                state: PaneAgentState::Working,
            }),
            folder: None,
            program: None,
            command_line: None,
        })
        .collect();
    SpacesSnapshot {
        spaces: vec![Space {
            id: SpaceId(1),
            name: None,
            folder,
            project_id: None,
            tabs: vec![Tab {
                id: TabId(2),
                name: None,
                root: Node::Pane(PaneId(10)),
                panes,
            }],
            git: None,
            current: None,
        }],
    }
}

/// A server that can't hand off (round topic 8 A in `design/windows/`) updates by restarting:
/// Update Server asks first, naming what stops there, and only once asked to does it have the
/// server restart, telling it to stop what runs.
#[gpui::test]
fn a_server_that_cant_hand_off_asks_before_restarting(cx: &mut TestAppContext) {
    // Each update asked of the server: whether it said to stop what runs.
    let asked: Rc<RefCell<Vec<bool>>> = Rc::default();
    let client = cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(
            MachineId::Local,
            "This Mac".into(),
            panes_running_agents(2),
            cx,
        );
        client.update(cx, |client, cx| {
            client.set_server_version_for_test("0.4.2");
            let asked = asked.clone();
            client.answer_for_test(move |request| match request {
                Request::HandOff {
                    stop_running_turns, ..
                } => {
                    asked.borrow_mut().push(*stop_running_turns);
                    Some(Response::Ok)
                }
                _ => None,
            });
            client.set_online_for_test(cx);
        });
        crate::machines::init_for_test(vec![client.clone()], cx);
        client
    });
    assert!(client.read_with(cx, |client, _| client.restarts_to_update()));
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    let confirms: Rc<RefCell<Vec<ConfirmRequest>>> = Rc::default();
    cx.update(|_, cx| {
        let confirms = confirms.clone();
        cx.subscribe(&page, move |_, event: &SettingsPageEvent, _| {
            if let SettingsPageEvent::Confirm(request) = event {
                confirms.borrow_mut().push(request.clone());
            }
        })
        .detach();
    });
    page.update_in(cx, |page, window, cx| {
        page.update_server(client.clone(), window, cx)
    });
    cx.run_until_parked();
    let request = confirms.borrow_mut().pop().expect("restarting asks first");
    assert_eq!(
        request.title.as_ref(),
        "Restart the server on This Mac to update?"
    );
    assert_eq!(
        request.message.as_ref(),
        "It can't hand over live, so updating restarts it, which stops 2 terminals. Turns \
         continue where they left off, agent CLIs in terminals come back with their sessions, \
         and shells start fresh."
    );
    assert_eq!(request.confirm_label.as_ref(), "Restart and Update");
    assert_eq!(request.cancel_label.as_ref(), "Cancel");
    // Nothing is asked of the server until the user says so.
    assert!(asked.borrow().is_empty());

    cx.update(|window, cx| (request.on_confirm)(window, cx));
    cx.run_until_parked();
    assert_eq!(*asked.borrow(), vec![true]);
}

/// The confirmation counts what restarting stops on each machine, in words.
#[test]
fn restarting_to_update_says_what_stops() {
    use crate::settings_page::{RestartStops, restart_update_message};
    let stops = |machine: &str, turns, terminals| RestartStops {
        machine: machine.to_string().into(),
        turns,
        terminals,
    };
    let (title, message) = restart_update_message(&[stops("win", 2, 5)]);
    assert_eq!(title, "Restart the server on win to update?");
    assert!(
        message.contains("which stops 2 running turns and 5 terminals. Turns continue"),
        "{message}"
    );
    let (_, message) = restart_update_message(&[stops("win", 0, 0)]);
    assert_eq!(
        message,
        "It can't hand over live, so updating restarts it. Nothing runs there now."
    );
    let (title, message) = restart_update_message(&[stops("win", 1, 0), stops("box", 0, 0)]);
    assert_eq!(title, "Restart 2 servers to update?");
    assert!(
        message.starts_with(
            "They can't hand over live, so each restarts in turn: win stops 1 running turn; \
             nothing runs on box."
        ),
        "{message}"
    );
}
