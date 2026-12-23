//! Panes of threads' terminals on another machine, whose server doesn't close them.

use agentz_protocol::spaces::PaneDrawerTerminal;

use super::*;
use crate::server_client::MachineStatus;
use crate::thread_terminals::list_for_test;

/// A shell on another machine that ends closes its pane here. One of the workspace's own
/// machine is its server's to close, and one not listed yet stays.
#[gpui::test]
fn another_machines_ended_terminal_closes_its_pane(cx: &mut TestAppContext) {
    let terminal = |machine: Option<&str>| {
        PaneContent::DrawerTerminal(PaneDrawerTerminal {
            machine: machine.map(str::to_string),
            thread: projects::ThreadId(5),
            number: 1,
        })
    };
    let panes = spaces_of([terminal(None), terminal(Some("devbox")), new_shell()]);
    let (client, devbox) = cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), panes, cx);
        let devbox = ServerClient::new_for_test(
            MachineId::Remote(1),
            "Devbox 1".into(),
            SpacesSnapshot::default(),
            cx,
        );
        for client in [&client, &devbox] {
            client.update(cx, |client, cx| {
                client.set_status_for_test(MachineStatus::Online, cx)
            });
        }
        devbox.update(cx, |devbox, _| devbox.set_machine_id(Some("devbox".into())));
        crate::machines::init_for_test(vec![client.clone(), devbox.clone()], cx);
        (client, devbox)
    });
    let (view, cx) = cx.add_window_view(|window, cx| SpacesView::new(window, cx));
    view.update_in(cx, |view, window, cx| view.set_visible(true, window, cx));
    let list = |client: &Entity<ServerClient>,
                terminals: &[(u32, Option<&str>)],
                cx: &mut gpui::VisualTestContext| {
        cx.update(|_, cx| list_for_test(client, projects::ThreadId(5), terminals, cx));
        cx.run_until_parked();
    };
    list(&devbox, &[], cx);
    list(&client, &[(1, None)], cx);
    list(&devbox, &[(1, None), (2, None)], cx);
    list(&client, &[], cx);
    list(&devbox, &[(1, None)], cx);
    assert!(sent_space_requests(&client, cx).is_empty());
    list(&devbox, &[], cx);
    assert_eq!(
        sent_space_requests(&client, cx),
        [Request::Spaces(SpaceRequest::ClosePane(PaneId(4)))]
    );
}
