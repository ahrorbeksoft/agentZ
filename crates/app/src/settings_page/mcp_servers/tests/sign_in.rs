//! Signing MCP servers in from Settings › MCP Servers (design/mcp-auth topics 1, 2, 7, 12–14):
//! each machine's row signs that machine in by itself, Configure's Sign-in section, and
//! Shared's row listing where the server is signed in.

use std::cell::RefCell;
use std::rc::Rc;

use agentz_protocol::mcp_servers::OAuthClient;
use agentz_protocol::mcp_sign_in::{McpSignInRequest, McpSignInState, McpSignInStatus};
use gpui::{Entity, TestAppContext, VisualTestContext};

use super::super::super::sharing::tests::{click, update_shared};
use super::super::super::{Section, SettingsPageEvent};
use super::super::sign_in::SharedSignIn;
use super::*;

fn signed(state: McpSignInState) -> Option<McpSignInStatus> {
    Some(McpSignInStatus::new(state))
}

fn linear_with(state: McpSignInState) -> McpServer {
    McpServer {
        sign_in: signed(state),
        ..linear()
    }
}

/// A server with a static Authorization header, which never signs in (topic 13 A).
fn notion() -> McpServer {
    McpServer {
        name: "notion".into(),
        transport: McpTransport::Remote {
            url: "https://mcp.notion.com/mcp".into(),
            headers: vec![("Authorization".into(), "Bearer key".into())],
            oauth: None,
        },
        sign_in: signed(McpSignInState::NeedsSignIn),
        ..linear()
    }
}

/// This Mac with the servers given, the requests it's sent, and the page's events.
struct Setup {
    client: Entity<ServerClient>,
    page: Entity<SettingsPage>,
    requests: Rc<RefCell<Vec<Request>>>,
    events: Rc<RefCell<Vec<&'static str>>>,
}

fn set_up(servers: Vec<McpServer>, cx: &mut TestAppContext) -> (Setup, &mut VisualTestContext) {
    let requests: Rc<RefCell<Vec<Request>>> = Rc::default();
    let client = cx.update(|cx| {
        crate::init_for_test(cx);
        super::super::super::init(cx);
        crate::mcp_sign_in::init(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        let requests = requests.clone();
        client.update(cx, |client, cx| {
            client.answer_for_test(move |request| {
                requests.borrow_mut().push(request.clone());
                matches!(request, Request::SaveMcpServer { .. }).then_some(Response::Ok)
            });
            client.set_mcp_servers_for_test(servers, cx);
        });
        crate::machines::init_for_test(vec![client.clone()], cx);
        client
    });
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    let events: Rc<RefCell<Vec<&'static str>>> = Rc::default();
    cx.update(|_, cx| {
        let events = events.clone();
        cx.subscribe(&page, move |_, event: &SettingsPageEvent, _| {
            events.borrow_mut().push(match event {
                SettingsPageEvent::OpenMcpSignIn(_) => "sign-in",
                SettingsPageEvent::Confirm(_) => "confirm",
                _ => "other",
            })
        })
        .detach()
    });
    page.update_in(cx, |page, window, cx| {
        page.select(Section::McpServers, window, cx)
    });
    cx.run_until_parked();
    (
        Setup {
            client,
            page,
            requests,
            events,
        },
        cx,
    )
}

impl Setup {
    fn sent(&self, request: &Request) -> bool {
        self.requests.borrow().contains(request)
    }

    fn set_servers(&self, servers: Vec<McpServer>, cx: &mut VisualTestContext) {
        self.client.update(cx, |client, cx| {
            client.set_mcp_servers_for_test(servers, cx)
        });
        cx.run_until_parked();
    }
}

/// The row tags its sign-in, and signs This Mac in or out by itself: Authenticate opens
/// the dialog, which starts the sign-in on this machine, and Log Out asks nothing, since
/// no other machine uses the sign-in. A header means no sign-in; an unset `${NAME}` says so.
#[gpui::test]
fn each_machine_signs_in_from_its_own_row(cx: &mut TestAppContext) {
    let unset = McpServer {
        missing_environment: vec!["GITHUB_TOKEN".into()],
        ..github()
    };
    let (setup, cx) = set_up(
        vec![
            unset.clone(),
            linear_with(McpSignInState::NeedsSignIn),
            notion(),
        ],
        cx,
    );
    assert!(cx.debug_bounds("mcp-server-unset-GITHUB_TOKEN").is_some());
    assert!(cx.debug_bounds("mcp-server-needs-sign-in-linear").is_some());
    assert!(cx.debug_bounds("mcp-server-needs-sign-in-notion").is_none());
    assert!(cx.debug_bounds("mcp-server-authenticate-notion").is_none());

    click("mcp-server-authenticate-linear", cx);
    assert_eq!(*setup.events.borrow(), ["sign-in"]);
    assert!(setup.sent(&Request::McpSignIn(McpSignInRequest::Start {
        server: "linear".into(),
        client_secret: None,
    })));

    setup.set_servers(
        vec![unset, linear_with(McpSignInState::SignedIn), notion()],
        cx,
    );
    assert!(cx.debug_bounds("mcp-server-signed-in-linear").is_some());
    assert!(cx.debug_bounds("mcp-server-authenticate-linear").is_none());
    click("mcp-server-sign-out-linear", cx);
    assert!(setup.sent(&Request::McpSignIn(McpSignInRequest::LogOut {
        server: "linear".into(),
    })));
    assert_eq!(*setup.events.borrow(), ["sign-in"]);

    // One that asked for no sign-in offers none, but where it's configured, in case its answer
    // wasn't for good.
    setup.set_servers(vec![linear_with(McpSignInState::NotAsked)], cx);
    assert!(cx.debug_bounds("mcp-server-needs-sign-in-linear").is_none());
    assert!(cx.debug_bounds("mcp-server-authenticate-linear").is_none());
    click("mcp-server-configure-0", cx);
    assert!(cx.debug_bounds("mcp-sign-in-authenticate").is_some());
}

/// Configure's Sign-in section: Log Out while signed in; Authenticate otherwise, with a
/// client's fields only once the server asked for one, whose ID is kept with the server
/// before the sign-in starts; and an Authorization header added to a signed-in server
/// asks first (topic 13 A).
#[gpui::test]
fn configure_signs_in_and_asks_for_a_client_only_when_needed(cx: &mut TestAppContext) {
    let (setup, cx) = set_up(vec![linear_with(McpSignInState::SignedIn)], cx);
    click("mcp-server-configure-0", cx);
    assert!(cx.debug_bounds("mcp-sign-in-log-out").is_some());
    assert!(cx.debug_bounds("mcp-sign-in-authenticate").is_none());

    setup.set_servers(vec![linear_with(McpSignInState::ClientNeeded)], cx);
    assert!(cx.debug_bounds("mcp-sign-in-log-out").is_none());
    setup.page.update(cx, |page, cx| {
        if let McpServersPage::Form(form) = &page.mcp_servers_page {
            form.client_id
                .update(cx, |input, cx| input.set_text("agentz-client", cx));
            form.client_secret
                .update(cx, |input, cx| input.set_text("s3cret", cx));
        }
    });
    click("mcp-sign-in-authenticate", cx);
    let kept = McpServer {
        transport: McpTransport::Remote {
            url: "https://mcp.linear.app/mcp".into(),
            headers: Vec::new(),
            oauth: Some(OAuthClient {
                client_id: "agentz-client".into(),
            }),
        },
        ..linear_with(McpSignInState::ClientNeeded)
    };
    assert!(setup.sent(&Request::SaveMcpServer {
        replacing: Some("linear".into()),
        server: kept,
    }));
    assert!(setup.sent(&Request::McpSignIn(McpSignInRequest::Start {
        server: "linear".into(),
        client_secret: Some("s3cret".into()),
    })));

    setup.set_servers(vec![linear_with(McpSignInState::SignedIn)], cx);
    setup.events.borrow_mut().clear();
    click("mcp-server-add-header", cx);
    cx.simulate_input("Authorization");
    let saves = |setup: &Setup| {
        setup
            .requests
            .borrow()
            .iter()
            .filter(|request| matches!(request, Request::SaveMcpServer { .. }))
            .count()
    };
    let before = saves(&setup);
    click("mcp-server-save", cx);
    assert_eq!(*setup.events.borrow(), ["confirm"]);
    assert_eq!(saves(&setup), before);
}

/// Shared holds no token: its row lists the machines whose server of that name and
/// address is signed in, each machine's take on hover, and offers This Mac's sign-in
/// while This Mac isn't signed in (topic 12 A, without topics 10 and 11).
#[gpui::test]
fn shared_lists_the_machines_signed_in(cx: &mut TestAppContext) {
    let (local, devbox) = super::super::super::tests::machines_with_copies(cx);
    cx.update(|cx| super::super::super::init(cx));
    for client in [&local, &devbox] {
        client.update(cx, |client, cx| {
            client.set_online_for_test(cx);
            client.set_session_loaded_for_test(cx);
        });
    }
    update_shared(|shared| shared.mcp_servers = vec![linear()], cx);
    local.update(cx, |client, cx| {
        client.set_mcp_servers_for_test(vec![linear_with(McpSignInState::NeedsSignIn)], cx)
    });
    devbox.update(cx, |client, cx| {
        client.set_mcp_servers_for_test(vec![linear_with(McpSignInState::SignedIn)], cx)
    });
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    page.update_in(cx, |page, window, cx| {
        page.select(Section::McpServers, window, cx);
        page.show_scope(MachineScope::Shared, cx);
    });
    cx.run_until_parked();
    let summary = |cx: &mut VisualTestContext| {
        page.read_with(cx, |page, cx| page.shared_mcp_sign_in(&linear(), cx))
    };
    assert_eq!(
        summary(cx),
        Some(SharedSignIn {
            line: "Signed in on Devbox 1".into(),
            tooltip: Some("This Mac · not signed in\nDevbox 1 · signed in".into()),
            authenticate_here: true,
        })
    );
    assert!(cx.debug_bounds("mcp-server-authenticate-linear").is_some());

    // Signed in on both; a machine whose linear points elsewhere isn't counted.
    let elsewhere = McpServer {
        transport: McpTransport::Remote {
            url: "https://other.example/mcp".into(),
            headers: Vec::new(),
            oauth: None,
        },
        ..linear_with(McpSignInState::SignedIn)
    };
    local.update(cx, |client, cx| {
        client.set_mcp_servers_for_test(vec![linear_with(McpSignInState::SignedIn)], cx)
    });
    cx.run_until_parked();
    assert_eq!(
        summary(cx).map(|summary| (summary.line, summary.authenticate_here)),
        Some(("Signed in on This Mac and Devbox 1".to_string(), false))
    );
    assert!(cx.debug_bounds("mcp-server-authenticate-linear").is_none());
    devbox.update(cx, |client, cx| {
        client.set_mcp_servers_for_test(vec![elsewhere], cx)
    });
    cx.run_until_parked();
    assert_eq!(
        summary(cx).map(|summary| summary.line),
        Some("Signed in on This Mac".to_string())
    );

    // A server that asks no machine for a sign-in isn't "not signed in".
    for client in [&local, &devbox] {
        client.update(cx, |client, cx| {
            client.set_mcp_servers_for_test(vec![linear_with(McpSignInState::NotAsked)], cx)
        });
    }
    assert_eq!(summary(cx), None);
}

/// A shared server that needs a client of the user's own is signed in from its Configure on
/// the app's machine: the client is saved there first, then kept with Shared's, so nothing
/// is sent over the sign-in once it runs. The header's question is asked each time.
#[gpui::test]
fn a_shared_server_signs_in_with_a_client_of_the_users(cx: &mut TestAppContext) {
    let (setup, cx) = set_up(vec![linear_with(McpSignInState::ClientNeeded)], cx);
    setup.client.update(cx, |client, cx| {
        client.set_online_for_test(cx);
        client.set_session_loaded_for_test(cx);
    });
    cx.update(|_, cx| {
        crate::app_settings::AppSettingsStore::global(cx).update(cx, |store, cx| {
            store.update(|settings| settings.shared.mcp_servers = vec![linear()], cx)
        })
    });
    setup
        .page
        .update(cx, |page, cx| page.show_scope(MachineScope::Shared, cx));
    cx.run_until_parked();
    click("mcp-server-configure-0", cx);
    assert!(cx.debug_bounds("mcp-client-id").is_some());
    setup.page.update(cx, |page, cx| {
        if let McpServersPage::Form(form) = &page.mcp_servers_page {
            form.client_id
                .update(cx, |input, cx| input.set_text("agentz-client", cx));
        }
    });
    setup.requests.borrow_mut().clear();
    click("mcp-sign-in-authenticate", cx);
    let sent: Vec<&str> = setup
        .requests
        .borrow()
        .iter()
        .filter_map(|request| match request {
            Request::SaveMcpServer { .. } => Some("save"),
            Request::McpSignIn(McpSignInRequest::Start { .. }) => Some("start"),
            _ => None,
        })
        .collect();
    assert_eq!(sent, ["save", "start"]);
    let shared = super::super::super::sharing::tests::shared(cx);
    assert!(matches!(
        &shared.mcp_servers[0].transport,
        McpTransport::Remote { oauth: Some(client), .. } if client.client_id == "agentz-client"
    ));
}

/// Cancel on "Log out of linear?" leaves the question to be asked again, and Tab only goes
/// through the fields that show.
#[gpui::test]
fn a_cancelled_question_is_asked_again(cx: &mut TestAppContext) {
    let (setup, cx) = set_up(vec![linear_with(McpSignInState::SignedIn)], cx);
    click("mcp-server-configure-0", cx);
    assert!(cx.debug_bounds("mcp-client-id").is_none());
    let focused = |cx: &mut VisualTestContext| {
        setup.page.update_in(cx, |page, window, cx| {
            let McpServersPage::Form(form) = &page.mcp_servers_page else {
                panic!("the form is open");
            };
            // The last two don't show.
            [&form.name, &form.url, &form.client_id, &form.client_secret]
                .iter()
                .position(|input| input.focus_handle(cx).is_focused(window))
        })
    };
    assert_eq!(focused(cx), Some(0));
    cx.simulate_keystrokes("tab");
    assert_eq!(focused(cx), Some(1));
    // On through the buttons and round, the fields that show again.
    let mut stops = Vec::new();
    for _ in 0..40 {
        cx.simulate_keystrokes("tab");
        stops.extend(focused(cx));
        if stops.contains(&1) {
            break;
        }
    }
    assert_eq!(stops, [0, 1]);

    click("mcp-server-add-header", cx);
    cx.simulate_input("Authorization");
    setup.events.borrow_mut().clear();
    click("mcp-server-save", cx);
    click("mcp-server-save", cx);
    assert_eq!(*setup.events.borrow(), ["confirm", "confirm"]);
}

/// What Configure's own Log Out fails with shows on that page, not on the list once it's left.
#[gpui::test]
fn a_failed_log_out_shows_where_it_was_clicked(cx: &mut TestAppContext) {
    let (_, cx) = set_up(vec![linear_with(McpSignInState::SignedIn)], cx);
    click("mcp-server-configure-0", cx);
    assert!(cx.debug_bounds("mcp-server-form-error").is_none());
    click("mcp-sign-in-log-out", cx);
    assert!(cx.debug_bounds("mcp-server-form-error").is_some());
    click("mcp-server-cancel", cx);
    assert!(cx.debug_bounds("mcp-server-error").is_none());
}
