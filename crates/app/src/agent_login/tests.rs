use super::*;

fn forwards(page: &str) -> Vec<(String, u16)> {
    loopback_forwards(page)
        .into_iter()
        .map(|forward| (forward.host, forward.port))
        .collect()
}

#[test]
fn forwards_the_ports_login_pages_come_back_to() {
    // Devin's, Codex's and Claude Code's pages, which send the browser back to the agent.
    assert_eq!(
        forwards(
            "https://app.devin.ai/auth/cli/continue?redirect_uri=http%3A%2F%2F127.0.0.1%3A43607\
             %2Fcallback&state=49bcf2a7"
        ),
        [("127.0.0.1".to_string(), 43607)]
    );
    assert_eq!(
        forwards(
            "https://auth.openai.com/oauth/authorize?response_type=code&redirect_uri=\
             http%3A%2F%2Flocalhost%3A1455%2Fauth%2Fcallback&scope=openid"
        ),
        [("localhost".to_string(), 1455)]
    );
    // A page served by the agent itself.
    assert_eq!(
        forwards("http://localhost:8085/start"),
        [("localhost".to_string(), 8085)]
    );
    assert_eq!(
        forwards("https://example.com/login?redirect_uri=http%3A%2F%2F%5B%3A%3A1%5D%3A9000%2F"),
        [("::1".to_string(), 9000)]
    );
    // Device logins and manual codes come back to nothing local.
    assert_eq!(forwards("https://auth.openai.com/codex/device"), []);
    assert_eq!(
        forwards(
            "https://claude.ai/oauth/authorize?code=true&redirect_uri=https%3A%2F%2F\
             console.anthropic.com%2Foauth%2Fcode%2Fcallback"
        ),
        []
    );
    assert_eq!(forwards("http://localhost/no-port"), []);
}

/// A login's page that comes back to the agent's `localhost`, as Claude Code's does.
const PAGE: &str = "https://claude.ai/oauth/authorize?code=true&redirect_uri=\
                    http%3A%2F%2Flocalhost%3A54321%2Fcallback&state=s";

/// Where nothing on this computer reaches the agent's `localhost` (a machine reached over the
/// network or the relay), the login step takes the address the browser ended on; This Mac's
/// browser reaches it, and an SSH machine's port is forwarded, so neither asks. A full pasted
/// address goes to the server on its own.
#[gpui::test]
fn only_machines_nothing_forwards_to_take_the_address(cx: &mut gpui::TestAppContext) {
    use crate::machines::MachineId;
    use crate::server_client::{ServerClient, Transport};
    use agentz_protocol::spaces::SpacesSnapshot;
    use agentz_protocol::{ConnectionId, Request};
    use projects::ThreadId;

    let client = cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(
            MachineId::Local,
            "Studio".into(),
            SpacesSnapshot::default(),
            cx,
        );
        client.update(cx, |client, cx| client.set_online_for_test(cx));
        crate::machines::init_for_test(vec![client.clone()], cx);
        client
    });
    for (thread_id, transport, pastes) in [
        (1, Transport::Local, false),
        (2, Transport::Ssh("devbox".into()), false),
        (3, Transport::Network, true),
    ] {
        client.update(cx, |client, _| {
            client.set_transport_for_test(transport.clone())
        });
        let (login, cx) = cx.add_window_view(|_, cx| {
            let thread = AgentThread::shared(&client, ThreadId(thread_id), cx);
            thread.update(cx, |thread, cx| {
                thread.update_state_for_test(
                    |state| {
                        state.auth_methods = vec![acp::AuthMethod::Agent(
                            acp::AuthMethodAgent::new("browser", "Log in with your browser"),
                        )];
                        state.authenticating = Some(acp::AuthMethodId::new("browser"));
                        state.login_page = Some(PAGE.into());
                    },
                    cx,
                )
            });
            AgentLogin::new(thread, LoginLayout::Card, None, cx)
        });
        cx.run_until_parked();
        assert!(
            cx.debug_bounds("login-step-page").is_some(),
            "{transport:?}"
        );
        assert_eq!(
            cx.debug_bounds("login-paste-address").is_some(),
            pastes,
            "{transport:?}"
        );
        if !pastes {
            continue;
        }

        // A partial address waits; the whole one goes.
        let address = "http://localhost:54321/callback?code=c&state=s";
        let sent = |cx: &mut gpui::VisualTestContext| {
            client.read_with(cx, |client, _| {
                client
                    .sent_for_test()
                    .into_iter()
                    .filter(|request| matches!(request, Request::CompleteLoginPage { .. }))
                    .collect::<Vec<_>>()
            })
        };
        login.update(cx, |login, cx| {
            login.address.update(cx, |input, cx| {
                input.set_text("http://localhost:54321/", cx)
            })
        });
        cx.run_until_parked();
        assert_eq!(sent(cx), []);
        login.update(cx, |login, cx| {
            login
                .address
                .update(cx, |input, cx| input.set_text(address, cx))
        });
        cx.run_until_parked();
        assert_eq!(
            sent(cx),
            [Request::CompleteLoginPage {
                connection: ConnectionId::Thread(ThreadId(thread_id)),
                address: address.into(),
            }]
        );
        // The test client isn't connected: its error shows as the server's would.
        assert!(
            login.read_with(cx, |login, _| login.address_error.is_some()),
            "the failed request's error shows"
        );
    }
}
