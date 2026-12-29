use super::*;
use crate::form_fields::{ScopeForTest, press_focused};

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
    use agentz_protocol::{ConnectionId, Request};
    use projects::ThreadId;

    let client = cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "Studio".into(), cx);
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
            let address = login.page_callback.read(cx).address().clone();
            address.update(cx, |input, cx| {
                input.set_text("http://localhost:54321/", cx)
            })
        });
        cx.run_until_parked();
        assert_eq!(sent(cx), []);
        login.update(cx, |login, cx| {
            let field = login.page_callback.read(cx).address().clone();
            field.update(cx, |input, cx| input.set_text(address, cx))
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
            login.read_with(cx, |login, cx| {
                login.page_callback.read(cx).address_error().is_some()
            }),
            "the failed request's error shows"
        );
    }
}

/// A login in progress on `client`'s machine, waiting on `page`, in its card.
fn open<'a>(
    client: &Entity<crate::server_client::ServerClient>,
    thread_id: u64,
    page: SharedString,
    cx: &'a mut gpui::TestAppContext,
) -> (Entity<AgentLogin>, &'a mut gpui::VisualTestContext) {
    let client = client.clone();
    let mut opened = None;
    let (_, cx) = cx.add_window_view(|_, cx| {
        let thread = AgentThread::shared(&client, projects::ThreadId(thread_id), cx);
        thread.update(cx, |thread, cx| {
            thread.update_state_for_test(
                |state| {
                    state.auth_methods = vec![acp::AuthMethod::Agent(acp::AuthMethodAgent::new(
                        "browser",
                        "Log in with your browser",
                    ))];
                    state.authenticating = Some(acp::AuthMethodId::new("browser"));
                    state.login_page = Some(page);
                },
                cx,
            )
        });
        let login = cx.new(|cx| AgentLogin::new(thread, LoginLayout::Card, None, cx));
        opened = Some(login.clone());
        ScopeForTest(login.into())
    });
    (opened.expect("the login"), cx)
}

/// A machine reached over the network: the app listens on the port the login's page comes
/// back to, and the browser's request there completes the login over the connection, with a
/// page saying so. Where the port is taken here, the paste field is the way.
#[gpui::test]
fn a_network_machines_login_completes_when_the_browser_comes_back(cx: &mut gpui::TestAppContext) {
    use crate::machines::MachineId;
    use crate::server_client::{ServerClient, Transport};
    use agentz_protocol::{ConnectionId, Request, Response};
    use projects::ThreadId;
    use std::io::{Read as _, Write as _};

    // The browser's request arrives from the listener's runtime, another thread.
    cx.executor().allow_parking();
    let client = cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "Studio".into(), cx);
        client.update(cx, |client, cx| {
            client.set_online_for_test(cx);
            client.set_transport_for_test(Transport::Network);
            client.answer_for_test(|request| {
                matches!(request, Request::CompleteLoginPage { .. }).then_some(Response::Ok)
            });
        });
        crate::machines::init_for_test(vec![client.clone()], cx);
        client
    });
    let free_port = || {
        std::net::TcpListener::bind("127.0.0.1:0")
            .and_then(|listener| listener.local_addr())
            .expect("a free port")
            .port()
    };
    let page = |port: u16| -> SharedString {
        format!(
            "https://claude.ai/oauth/authorize?redirect_uri=\
             http%3A%2F%2Flocalhost%3A{port}%2Fcallback&state=s"
        )
        .into()
    };
    let browse = |port: u16, target: &str| {
        let request = format!("GET {target} HTTP/1.1\r\nHost: localhost:{port}\r\n\r\n");
        std::thread::spawn(move || {
            let mut stream =
                std::net::TcpStream::connect(("127.0.0.1", port)).expect("the app listens");
            stream.write_all(request.as_bytes()).expect("request");
            let mut response = String::new();
            stream.read_to_string(&mut response).expect("response");
            response
        })
    };

    // Opening the page listens on its port, so nothing asks for the address.
    let port = free_port();
    let (login, cx) = open(&client, 1, page(port), cx);
    cx.run_until_parked();
    assert!(cx.debug_bounds("login-paste-address").is_some());
    login.update(cx, |login, cx| {
        login
            .page_callback
            .update(cx, |callback, cx| callback.listen(&page(port), cx))
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("login-paste-address").is_none());

    // A stray request is no callback.
    let stray = browse(port, "/favicon.ico")
        .join()
        .expect("the browser's thread");
    assert!(stray.starts_with("HTTP/1.1 404"), "{stray}");

    // The browser's return goes to the server, and the browser hears it worked.
    let browser = browse(port, "/callback?code=c&state=s");
    for _ in 0..500 {
        if browser.is_finished() {
            break;
        }
        cx.run_until_parked();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let response = browser.join().expect("the browser's thread");
    assert!(response.starts_with("HTTP/1.1 200"), "{response}");
    assert!(response.contains("<h1>Logged in</h1>"), "{response}");
    let sent: Vec<Request> = client.read_with(cx, |client, _| {
        client
            .sent_for_test()
            .into_iter()
            .filter(|request| matches!(request, Request::CompleteLoginPage { .. }))
            .collect()
    });
    assert_eq!(
        sent,
        [Request::CompleteLoginPage {
            connection: ConnectionId::Thread(ThreadId(1)),
            address: format!("http://localhost:{port}/callback?code=c&state=s"),
        }]
    );

    // The listener goes with the login.
    let thread = login.read_with(cx, |login, _| login.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.update_state_for_test(
            |state| {
                state.authenticating = None;
                state.login_page = None;
            },
            cx,
        )
    });
    cx.run_until_parked();
    assert!(!login.read_with(cx, |login, cx| login.page_callback.read(cx).is_listening()));

    // A port taken here leaves the paste field.
    let taken = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
    let port = taken.local_addr().expect("its address").port();
    let (login, cx) = open(&client, 2, page(port), cx);
    login.update(cx, |login, cx| {
        login
            .page_callback
            .update(cx, |callback, cx| callback.listen(&page(port), cx))
    });
    cx.run_until_parked();
    assert!(!login.read_with(cx, |login, cx| login.page_callback.read(cx).is_listening()));
    assert!(cx.debug_bounds("login-paste-address").is_some());
    drop(taken);
}

/// An SSH machine whose port can't be forwarded, as when only the relay reaches it: the app
/// listens for the browser here, and the page opens as it would have. With that port taken
/// here too, it says so and takes the address. A page the machine itself serves isn't opened:
/// its address would reach whatever has the port here.
#[gpui::test]
fn a_login_goes_on_when_its_port_cant_be_forwarded(cx: &mut gpui::TestAppContext) {
    use crate::machines::MachineId;
    use crate::server_client::{ServerClient, Transport};

    let client = cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "Studio".into(), cx);
        client.update(cx, |client, cx| {
            client.set_online_for_test(cx);
            client.set_transport_for_test(Transport::Ssh("devbox".into()));
        });
        crate::machines::init_for_test(vec![client.clone()], cx);
        client
    });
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
    let returning = |port: u16| -> SharedString {
        format!(
            "https://claude.ai/oauth/authorize?redirect_uri=http%3A%2F%2Flocalhost%3A{port}\
             %2Fcallback&state=s"
        )
        .into()
    };
    let served: SharedString = format!("http://localhost:{}/start", port(&taken)).into();
    for (thread_id, page, opens, pastes, says_why) in [
        (1, returning(free), true, false, false),
        (2, returning(port(&taken)), true, true, true),
        (3, served, false, false, true),
    ] {
        cx.update(|cx| cx.open_url("https://example.com/before"));
        let (login, cx) = open(&client, thread_id, page.clone(), cx);
        login.update(cx, |login, cx| {
            login.page_callback.update(cx, |callback, cx| {
                callback.forwarded(page.clone(), Err(anyhow::anyhow!("no route to host")), cx)
            })
        });
        cx.run_until_parked();
        assert_eq!(
            cx.opened_url().as_deref() == Some(page.as_ref()),
            opens,
            "{page}"
        );
        assert_eq!(
            cx.debug_bounds("login-paste-address").is_some(),
            pastes,
            "{page}"
        );
        login.read_with(cx, |login, cx| {
            assert_eq!(
                login.page_callback.read(cx).error().is_some(),
                says_why,
                "{page}"
            );
        });
    }
}

/// Check Again answers, though the login is as it was: that it checks, then what it found,
/// for a moment. Pressed with Enter, it leaves the keys in the card.
#[gpui::test]
fn check_again_says_what_it_found(cx: &mut gpui::TestAppContext) {
    use crate::machines::MachineId;
    use crate::server_client::ServerClient;

    let client = cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "Studio".into(), cx);
        crate::machines::init_for_test(vec![client.clone()], cx);
        client
    });
    let (login, cx) = open(&client, 1, PAGE.into(), cx);
    login.update(cx, |login, cx| {
        login.thread.update(cx, |thread, cx| {
            thread.update_state_for_test(
                |state| {
                    state.authenticating = None;
                    state.login_page = None;
                    state.status = ConnectionStatus::AuthRequired;
                    state.auth_methods = vec![acp::AuthMethod::Terminal(
                        acp::AuthMethodTerminal::new("terminal", "Log in in a terminal"),
                    )];
                },
                cx,
            )
        });
    });
    cx.run_until_parked();
    login.update_in(cx, |login, window, cx| {
        window.focus(&login.focus_handle, cx);
    });
    cx.run_until_parked();
    // Past the one way to log in.
    cx.simulate_keystrokes("tab tab");
    press_focused(cx);
    let check = |cx: &mut gpui::VisualTestContext| login.read_with(cx, |login, _| login.check);
    assert!(check(cx) == Some(LoginCheck::Checking));
    cx.executor().advance_clock(CHECK_SHOWS_FOR);
    cx.run_until_parked();
    assert!(check(cx) == Some(LoginCheck::StillLoggedOut));
    let has_keys = login.update_in(cx, |login, window, cx| {
        login.focus_handle.contains_focused(window, cx)
    });
    assert!(has_keys);
    cx.executor().advance_clock(CHECK_RESULT_SHOWS_FOR);
    cx.run_until_parked();
    assert!(check(cx).is_none());
}

/// A login the machine didn't take never starts: the step says why, with Retry, in place of
/// saying for good that it's logging in. A key it didn't take is there again to be put right.
#[gpui::test]
fn a_login_that_never_starts_says_why(cx: &mut gpui::TestAppContext) {
    use crate::machines::MachineId;
    use crate::server_client::ServerClient;

    let client = cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "Studio".into(), cx);
        crate::machines::init_for_test(vec![client.clone()], cx);
        client
    });
    let browser = acp::AuthMethod::Agent(acp::AuthMethodAgent::new("browser", "Log in"));
    let key = acp::AuthMethod::Agent(
        serde_json::from_value(serde_json::json!({
            "id": "key", "name": "API key", "_meta": {"api-key": {"provider": "mock"}}
        }))
        .expect("a method that takes a key"),
    );
    assert_eq!(login_input(&key), LoginInput::ApiKey);
    let (login, cx) = cx.add_window_view(|_, cx| {
        let thread = AgentThread::shared(&client, projects::ThreadId(1), cx);
        thread.update(cx, |thread, cx| {
            let methods = vec![browser.clone(), key.clone()];
            thread.update_state_for_test(
                move |state| {
                    state.auth_methods = methods;
                    state.status = ConnectionStatus::AuthRequired;
                },
                cx,
            )
        });
        AgentLogin::new(thread, LoginLayout::Card, None, cx)
    });
    // The test's client isn't connected, so its requests fail.
    login.update_in(cx, |login, window, cx| login.choose(browser, window, cx));
    cx.run_until_parked();
    assert!(login.read_with(cx, |login, cx| login.step(cx)) == LoginStep::Failed);
    assert!(cx.debug_bounds("login-try-again").is_some());
    login.update(cx, |login, cx| login.back(cx));
    assert!(login.read_with(cx, |login, cx| login.step(cx)) == LoginStep::Choosing);

    login.update_in(cx, |login, window, cx| {
        login.choose(key, window, cx);
        login
            .api_key
            .update(cx, |input, cx| input.set_text("sk-mistyped", cx));
        login.submit(cx);
        assert!(login.step(cx) == LoginStep::InProgress);
    });
    cx.run_until_parked();
    login.read_with(cx, |login, cx| {
        assert!(login.step(cx) == LoginStep::Entering { can_submit: true });
        assert_eq!(login.api_key.read(cx).text(), "sk-mistyped");
        assert!(login.input_error.is_some());
    });
}
