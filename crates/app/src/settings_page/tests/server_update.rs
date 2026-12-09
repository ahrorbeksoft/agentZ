//! Settings › Machines' Update Server when the handoff fails.

use super::*;

/// A failed handoff leaves the old server running its terminals and agents (herdr's failed
/// live handoff): the app says so instead of restarting it, and restarts only once asked to,
/// through Restart Server…'s own confirmation.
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
            // Unanswered, the handoff fails as it would on a server that couldn't hand off.
            client.answer_for_test(|_| None);
            client.set_online_for_test(cx);
        });
        crate::machines::init_for_test(vec![client.clone()], cx);
        client
    });
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    let shutdowns = |cx: &mut gpui::VisualTestContext| {
        client.read_with(cx, |client, _| {
            client
                .sent_for_test()
                .iter()
                .filter(|request| matches!(request, Request::Shutdown))
                .count()
        })
    };
    let update = |cx: &mut gpui::VisualTestContext| {
        let client = client.clone();
        page.update_in(cx, |page, window, cx| {
            page.update_server(client, window, cx)
        });
        cx.run_until_parked();
    };

    update(cx);
    let (title, detail) = cx.pending_prompt().expect("the failure is shown");
    assert_eq!(title, "Couldn't update the server");
    assert!(detail.contains("keeps running them"), "{detail}");
    assert_eq!(shutdowns(cx), 0);
    cx.simulate_prompt_answer("OK");
    cx.run_until_parked();
    assert!(!cx.has_pending_prompt());
    assert_eq!(shutdowns(cx), 0);

    // Restart Server… asks first, and restarting stops the server, which the app starts
    // again from the binary installed now.
    update(cx);
    cx.simulate_prompt_answer("Restart Server…");
    cx.run_until_parked();
    let (title, _) = cx.pending_prompt().expect("restarting asks first");
    assert_eq!(title, "Restart the background server?");
    assert_eq!(shutdowns(cx), 0);
    cx.simulate_prompt_answer("Restart");
    cx.run_until_parked();
    assert_eq!(shutdowns(cx), 1);
}
