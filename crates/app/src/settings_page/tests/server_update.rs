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
