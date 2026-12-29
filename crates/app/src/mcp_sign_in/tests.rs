use agentz_protocol::Response;
use gpui::TestAppContext;

use super::*;
use crate::machines::MachineId;
use crate::server_client::Transport;

/// The dialog asks for the address the browser lands on only where nothing here takes it
/// back: not on This Mac, nor where the app listens itself, but where that port is taken
/// here. The field has the keys then.
#[gpui::test]
fn the_address_is_asked_for_only_where_nothing_takes_it_back(cx: &mut TestAppContext) {
    let taken = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
    let port = |listener: &std::net::TcpListener| {
        listener
            .local_addr()
            .expect("the listener's address")
            .port()
    };
    let free = {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
        port(&listener)
    };
    cx.update(crate::init_for_test);
    for (transport, port, pastes) in [
        (Transport::Local, port(&taken), false),
        (Transport::Network, free, false),
        (Transport::Network, port(&taken), true),
    ] {
        let page = format!(
            "https://linear.app/oauth?redirect_uri=http%3A%2F%2F127.0.0.1%3A{port}%2Fcallback"
        );
        let client = cx.update(|cx| {
            let client = ServerClient::new_for_test(MachineId::Local, "Studio".into(), cx);
            client.update(cx, |client, cx| {
                client.set_online_for_test(cx);
                client.set_transport_for_test(transport.clone());
                let page = page.clone();
                client.answer_for_test(move |request| {
                    matches!(request, Request::McpSignIn(McpSignInRequest::Start { .. })).then(
                        || Response::McpSignInStarted {
                            authorization_url: page.clone(),
                        },
                    )
                });
            });
            client
        });
        let (dialog, cx) = cx.add_window_view(|window, cx| {
            let dialog = McpSignInDialog::new(client, "linear".into(), None, cx);
            window.focus(&dialog.focus_handle, cx);
            dialog
        });
        cx.run_until_parked();
        assert_eq!(cx.opened_url().as_deref(), Some(page.as_str()));
        assert!(cx.debug_bounds("mcp-sign-in-open").is_some());
        let shown = cx.debug_bounds("mcp-sign-in-callback").is_some();
        assert_eq!(shown, pastes, "{transport:?} {port}");
        let has_keys = dialog.update_in(cx, |dialog, window, cx| {
            dialog.callback.focus_handle(cx).is_focused(window)
        });
        assert_eq!(has_keys, pastes, "{transport:?} {port}");
    }
}
