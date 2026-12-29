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
            let address = dialog.page_callback.read(cx).address().clone();
            address.focus_handle(cx).is_focused(window)
        });
        assert_eq!(has_keys, pastes, "{transport:?} {port}");
    }
}

/// A sign-in that can't start says so alone, with Retry, where it told to approve in a browser
/// no page had opened in; closed while the server still starts one, it's cancelled there too,
/// where it waited for a browser until it expired.
#[gpui::test]
fn a_sign_in_that_fails_is_tried_again_and_one_starting_is_cancelled(cx: &mut TestAppContext) {
    let client = cx.update(|cx| {
        crate::init_for_test(cx);
        ServerClient::new_for_test(MachineId::Local, "Studio".into(), cx)
    });
    let sent =
        |cx: &mut gpui::VisualTestContext| client.read_with(cx, |client, _| client.sent_for_test());
    let start = Request::McpSignIn(McpSignInRequest::Start {
        server: "linear".into(),
        client_secret: Some("secret".into()),
    });
    let (dialog, cx) = cx.add_window_view(|window, cx| {
        let secret = Some("secret".into());
        let dialog = McpSignInDialog::new(client.clone(), "linear".into(), secret, cx);
        window.focus(&dialog.focus_handle, cx);
        dialog
    });
    cx.run_until_parked();
    // The test's client isn't connected, so its request fails.
    assert!(cx.debug_bounds("mcp-sign-in-failed").is_some());
    assert!(cx.debug_bounds("mcp-sign-in-open").is_none());
    assert_eq!(sent(cx), std::slice::from_ref(&start));

    client.update(cx, |client, _| client.hold_unanswered_for_test());
    let retry = cx.debug_bounds("mcp-sign-in-retry").expect("Retry");
    cx.simulate_click(retry.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(sent(cx), [start.clone(), start.clone()]);
    assert!(cx.debug_bounds("mcp-sign-in-failed").is_none());

    dialog.update(cx, |dialog, cx| dialog.dismiss(cx));
    let cancel = Request::McpSignIn(McpSignInRequest::Cancel {
        server: "linear".into(),
    });
    assert_eq!(sent(cx), [start.clone(), start, cancel]);
}

/// While the server keeps the sign-in it has for others, this one's may read as over just before
/// it lands: the dialog closes then all the same. Tab goes round what's in it.
#[gpui::test]
fn a_sign_in_that_lands_after_all_closes_the_dialog(cx: &mut TestAppContext) {
    use agentz_protocol::mcp_servers::{McpServer, McpTransport};
    use agentz_protocol::mcp_sign_in::McpSignInStatus;

    let client = cx.update(|cx| {
        crate::init_for_test(cx);
        super::init(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "Studio".into(), cx);
        client.update(cx, |client, _| {
            client.answer_for_test(|request| {
                matches!(request, Request::McpSignIn(McpSignInRequest::Start { .. })).then(|| {
                    Response::McpSignInStarted {
                        authorization_url: "https://linear.app/oauth".into(),
                    }
                })
            })
        });
        client
    });
    let mut opened = None;
    let (_, cx) = cx.add_window_view(|window, cx| {
        let dialog = cx.new(|cx| McpSignInDialog::new(client.clone(), "linear".into(), None, cx));
        window.focus(&dialog.read(cx).focus_handle.clone(), cx);
        opened = Some(dialog.clone());
        crate::form_fields::ScopeForTest(dialog.into())
    });
    let dialog = opened.expect("the dialog");
    let closed = std::rc::Rc::new(std::cell::Cell::new(false));
    cx.update(|_, cx| {
        let closed = closed.clone();
        cx.subscribe(&dialog, move |_, _: &DismissEvent, _| closed.set(true))
            .detach();
    });
    let report = |state: McpSignInState, cx: &mut gpui::VisualTestContext| {
        client.update(cx, |client, cx| {
            let server = McpServer {
                name: "linear".into(),
                enabled: true,
                transport: McpTransport::Remote {
                    url: "https://mcp.linear.app/mcp".into(),
                    headers: Vec::new(),
                    oauth: None,
                },
                kept_off: Vec::new(),
                sign_in: Some(McpSignInStatus::new(state)),
                missing_environment: Vec::new(),
            };
            client.set_mcp_servers_for_test(vec![server], cx)
        });
        cx.run_until_parked();
    };
    report(McpSignInState::Authenticating, cx);
    let is_on_dialog = |cx: &mut gpui::VisualTestContext| {
        dialog.update_in(cx, |dialog, window, _| {
            dialog.focus_handle.is_focused(window)
        })
    };
    assert!(is_on_dialog(cx));
    cx.simulate_keystrokes("tab");
    cx.run_until_parked();
    assert!(!is_on_dialog(cx));

    report(McpSignInState::NeedsSignIn, cx);
    assert!(cx.debug_bounds("mcp-sign-in-failed").is_some());
    assert!(!closed.get());
    report(McpSignInState::SignedIn, cx);
    assert!(closed.get());
}
