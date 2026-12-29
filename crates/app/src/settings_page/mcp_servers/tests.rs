//! Settings › MCP Servers' tests: adding, configuring, switching and deleting servers, the
//! accounts that load them, and Shared's servers.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use agentz_protocol::Response;
use agentz_protocol::agents::{InstallState, RegistrySnapshot};
use agentz_protocol::mcp_servers::McpTransport;
use agentz_protocol::withheld::{StandIns, Values, ValuesOf};
use gpui::{Focusable, TestAppContext};

use super::super::Section;
use super::super::tests::listing;
use super::*;
use crate::machines::MachineId;
use crate::server_client::ServerClient;
use crate::settings_page::sharing::MachineScope;

fn installed(id: &str, name: &str) -> agentz_protocol::agents::AgentListing {
    listing(id, name, InstallState::installed("1.0.0"))
}

fn github() -> McpServer {
    McpServer {
        name: "github".into(),
        enabled: true,
        transport: McpTransport::Local {
            command: "npx".into(),
            args: vec!["-y".into(), "@modelcontextprotocol/server-github".into()],
            env: vec![("GITHUB_TOKEN".into(), "secret".into())],
        },
        kept_off: Vec::new(),
        sign_in: None,
        missing_environment: Vec::new(),
    }
}

fn linear() -> McpServer {
    McpServer {
        name: "linear".into(),
        enabled: true,
        transport: McpTransport::Remote {
            url: "https://mcp.linear.app/mcp".into(),
            headers: Vec::new(),
            oauth: None,
        },
        kept_off: Vec::new(),
        sign_in: None,
        missing_environment: Vec::new(),
    }
}

/// Local-only agents get remote servers through agentZ's bridge (design/mcp-auth topic
/// 9), so only agents that ignore ACP's servers are named.
#[test]
fn names_the_agents_that_dont_get_a_server() {
    let agent = |id: &str, name: &str| McpAgent {
        id: AgentId::new(id),
        name: name.into(),
    };
    let agents = [agent("mock", "Mock"), agent("claude-acp", "Claude Agent")];
    assert_eq!(not_given_note(&agents), None);
    let agents = [agent("mock", "Mock"), agent("cline", "Cline")];
    assert_eq!(
        not_given_note(&agents).as_deref(),
        Some("Not given to Cline, which ignores the MCP servers agentZ gives agents.")
    );
}

#[gpui::test]
fn servers_are_added_configured_switched_and_deleted(cx: &mut TestAppContext) {
    let requests: Rc<RefCell<Vec<Request>>> = Rc::default();
    let client = cx.update(|cx| {
        crate::init_for_test(cx);
        super::super::init(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        let registry = client.read(cx).registry().clone();
        registry.update(cx, |registry, cx| {
            registry.set_snapshot(
                RegistrySnapshot {
                    agents: vec![installed("mock", "Mock")],
                    is_fetching: false,
                    fetch_error: None,
                },
                cx,
            )
        });
        let requests = requests.clone();
        client.update(cx, |client, _| {
            client.answer_for_test(move |request| {
                requests.borrow_mut().push(request.clone());
                match request {
                    Request::SaveMcpServer { .. }
                    | Request::DeleteMcpServer(_)
                    | Request::SetMcpServerEnabled { .. } => Some(Response::Ok),
                    _ => None,
                }
            });
        });
        crate::machines::init_for_test(vec![client.clone()], cx);
        client
    });
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    page.update_in(cx, |page, window, cx| {
        page.select(Section::McpServers, window, cx)
    });
    cx.run_until_parked();
    let click = |selector: &'static str, cx: &mut gpui::VisualTestContext| {
        let bounds = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is shown"));
        cx.simulate_click(bounds.center(), gpui::Modifiers::none());
        cx.run_until_parked();
    };
    let sent = |request: &Request| requests.borrow().contains(request);
    let form = |cx: &mut gpui::VisualTestContext| {
        page.read_with(cx, |page, cx| match &page.mcp_servers_page {
            McpServersPage::Form(form) => Some((
                form.server(cx),
                form.mistake.as_ref().map(|mistake| mistake.message.clone()),
            )),
            McpServersPage::List => None,
        })
    };
    assert!(cx.debug_bounds("mcp-servers-empty").is_some());

    // Add Local Server, with Zed's checks before anything is sent.
    page.update_in(cx, |page, window, cx| {
        page.open_mcp_server_form(false, None, window, cx)
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("settings-crumb-mcp-servers").is_some());
    click("mcp-server-save", cx);
    assert_eq!(
        form(cx).and_then(|(_, error)| error).as_deref(),
        Some("Server name is required.")
    );
    page.update_in(cx, |page, window, cx| {
        if let McpServersPage::Form(form) = &page.mcp_servers_page {
            window.focus(&form.name.focus_handle(cx), cx);
        }
    });
    cx.simulate_input("github");
    page.update(cx, |page, cx| {
        if let McpServersPage::Form(form) = &page.mcp_servers_page {
            form.command
                .update(cx, |input, cx| input.set_text("npx", cx));
            form.args.update(cx, |input, cx| {
                input.set_text("-y  @modelcontextprotocol/server-github", cx)
            });
        }
    });
    click("mcp-server-add-env", cx);
    cx.simulate_input("GITHUB_TOKEN");
    page.update(cx, |page, cx| {
        if let McpServersPage::Form(form) = &page.mcp_servers_page {
            form.env[0]
                .value
                .update(cx, |input, cx| input.set_text("secret", cx));
        }
    });
    click("mcp-server-save", cx);
    assert!(sent(&Request::SaveMcpServer {
        replacing: None,
        server: github(),
    }));
    assert!(form(cx).is_none());

    // Listed, a remote one names the agents that only take local ones.
    client.update(cx, |client, cx| {
        client.set_mcp_servers_for_test(vec![github(), linear()], cx)
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("mcp-servers-empty").is_none());
    let first = cx
        .debug_bounds("mcp-server-github")
        .expect("github is listed");
    let second = cx
        .debug_bounds("mcp-server-linear")
        .expect("linear is listed");
    assert!(first.top() < second.top());

    // Configure opens it as it is, and a name another server has is refused.
    click("mcp-server-configure-1", cx);
    assert_eq!(form(cx).map(|(server, _)| server), Some(Ok(linear())));
    page.update(cx, |page, cx| {
        if let McpServersPage::Form(form) = &page.mcp_servers_page {
            form.name
                .update(cx, |input, cx| input.set_text("github", cx));
        }
    });
    click("mcp-server-save", cx);
    assert_eq!(
        form(cx).and_then(|(_, error)| error).as_deref(),
        Some("A server named \"github\" already exists.")
    );
    page.update(cx, |page, cx| {
        if let McpServersPage::Form(form) = &page.mcp_servers_page {
            form.name
                .update(cx, |input, cx| input.set_text("linear", cx));
        }
    });
    click("mcp-server-add-header", cx);
    cx.simulate_input("Authorization");
    click("mcp-server-save", cx);
    assert!(sent(&Request::SaveMcpServer {
        replacing: Some("linear".into()),
        server: McpServer {
            transport: McpTransport::Remote {
                url: "https://mcp.linear.app/mcp".into(),
                headers: vec![("Authorization".into(), String::new())],
                oauth: None,
            },
            ..linear()
        },
    }));

    click("mcp-server-switch-0", cx);
    assert!(sent(&Request::SetMcpServerEnabled {
        name: "github".into(),
        enabled: false,
    }));
    click_and_confirm(&page, "mcp-server-delete-1", cx);
    assert!(sent(&Request::DeleteMcpServer("linear".into())));
}

/// The app has a machine's servers without their values, and the form asks for its own's.
/// Saved without them, those not typed anew go as what stands for them.
#[gpui::test]
fn a_form_asks_for_its_values(cx: &mut TestAppContext) {
    let configured = McpServer {
        transport: McpTransport::Local {
            command: "npx".into(),
            args: Vec::new(),
            env: vec![
                ("GITHUB_TOKEN".into(), "secret".into()),
                ("DEBUG".into(), "1".into()),
            ],
        },
        ..github()
    };
    let mut listed = configured.clone();
    listed.withhold(&StandIns::salted(1));
    let answers: Rc<Cell<bool>> = Rc::default();
    cx.update(|cx| {
        crate::init_for_test(cx);
        super::super::init(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        client.update(cx, |client, cx| {
            let (answers, values) = (answers.clone(), configured.transport.entries().to_vec());
            client.answer_for_test(move |request| {
                let of = ValuesOf::McpServer("github".into());
                (answers.get() && *request == Request::SettingValues(of))
                    .then(|| Response::SettingValues(Values(values.clone())))
            });
            client.set_mcp_servers_for_test(vec![listed.clone()], cx);
        });
        crate::machines::init_for_test(vec![client], cx);
    });
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    let open = |cx: &mut gpui::VisualTestContext| {
        page.update_in(cx, |page, window, cx| {
            page.open_mcp_server_form(false, Some(&listed), window, cx)
        });
        cx.run_until_parked();
    };
    let form = |cx: &mut gpui::VisualTestContext| {
        page.read_with(cx, |page, cx| {
            let McpServersPage::Form(form) = &page.mcp_servers_page else {
                panic!("the form is open");
            };
            (form.server(cx).expect("reads"), form.is_changed(cx))
        })
    };

    open(cx);
    assert_eq!(form(cx), (listed.clone(), false));
    page.update(cx, |page, cx| {
        if let McpServersPage::Form(form) = &page.mcp_servers_page {
            assert_eq!(form.env[0].value.read(cx).text(), "");
            form.env[1]
                .value
                .update(cx, |input, cx| input.set_text("2", cx));
        }
    });
    let (typed, _) = form(cx);
    assert_eq!(typed.transport.entries()[0], listed.transport.entries()[0]);
    assert_eq!(typed.transport.entries()[1].1, "2");

    // Kept as it's left, it asks again as it's opened, and what was typed stays.
    page.update(cx, |page, cx| page.leave_forms(cx));
    answers.set(true);
    open(cx);
    let (filled, is_changed) = form(cx);
    assert_eq!(filled.transport.entries()[0].1, "secret");
    assert_eq!(filled.transport.entries()[1].1, "2");
    assert!(is_changed);

    // Filled in alone, it's as it was opened.
    page.update(cx, |page, _| page.mcp_servers_page = McpServersPage::List);
    open(cx);
    assert_eq!(form(cx), (configured, false));
}

/// Clicks what asks first, which does nothing yet, and agrees.
fn click_and_confirm(
    page: &Entity<SettingsPage>,
    selector: &'static str,
    cx: &mut gpui::VisualTestContext,
) {
    let asked: Rc<RefCell<Option<ConfirmRequest>>> = Rc::default();
    let subscription = cx.update(|_, cx| {
        let asked = asked.clone();
        cx.subscribe(page, move |_, event: &SettingsPageEvent, _| {
            if let SettingsPageEvent::Confirm(request) = event {
                *asked.borrow_mut() = Some(request.clone());
            }
        })
    });
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is shown"));
    cx.simulate_click(bounds.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    drop(subscription);
    let request = asked.borrow_mut().take().expect("it asks first");
    cx.update(|window, cx| (request.on_confirm)(window, cx));
    cx.run_until_parked();
}

#[gpui::test]
fn agentz_is_only_switched(cx: &mut TestAppContext) {
    let requests: Rc<RefCell<Vec<Request>>> = Rc::default();
    let client = cx.update(|cx| {
        crate::init_for_test(cx);
        super::super::init(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        let requests = requests.clone();
        client.update(cx, |client, cx| {
            client.answer_for_test(move |request| {
                requests.borrow_mut().push(request.clone());
                Some(Response::Ok)
            });
            client.set_mcp_servers_for_test(vec![McpServer::agentz(), github()], cx);
        });
        crate::machines::init_for_test(vec![client.clone()], cx);
        client
    });
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    page.update_in(cx, |page, window, cx| {
        page.select(Section::McpServers, window, cx)
    });
    cx.run_until_parked();
    let agentz = cx
        .debug_bounds("mcp-server-agentz")
        .expect("agentz is listed");
    let github = cx
        .debug_bounds("mcp-server-github")
        .expect("github is listed");
    assert!(agentz.top() < github.top());
    assert!(cx.debug_bounds("mcp-server-configure-0").is_none());
    assert!(cx.debug_bounds("mcp-server-delete-0").is_none());
    assert!(cx.debug_bounds("mcp-server-configure-1").is_some());

    let switch = cx
        .debug_bounds("mcp-server-switch-0")
        .expect("agentz has a switch");
    cx.simulate_click(switch.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(requests.borrow().contains(&Request::SetMcpServerEnabled {
        name: "agentz".into(),
        enabled: false,
    }));
    drop(client);
}

#[gpui::test]
fn servers_are_kept_off_accounts_from_their_menu(cx: &mut TestAppContext) {
    let requests: Rc<RefCell<Vec<Request>>> = Rc::default();
    let mock = AgentId::new("mock");
    let claude = AgentId::new("claude-acp");
    let client = cx.update(|cx| {
        crate::init_for_test(cx);
        super::super::init(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        let registry = client.read(cx).registry().clone();
        registry.update(cx, |registry, cx| {
            registry.set_snapshot(
                RegistrySnapshot {
                    agents: vec![
                        installed("mock", "Mock"),
                        installed("claude-acp", "Claude Agent"),
                    ],
                    is_fetching: false,
                    fetch_error: None,
                },
                cx,
            )
        });
        let requests = requests.clone();
        client.update(cx, |client, cx| {
            client.answer_for_test(move |request| {
                requests.borrow_mut().push(request.clone());
                Some(Response::Ok)
            });
            // Mock has two accounts; Claude has one.
            let account = super::super::tests::account;
            client.set_accounts_for_test(
                [
                    (
                        mock.clone(),
                        agentz_protocol::accounts::AgentAccounts {
                            accounts: vec![
                                account(1, Some("Work"), None),
                                account(2, Some("Personal"), None),
                            ],
                            last_id: 2,
                            ..Default::default()
                        },
                    ),
                    (
                        AgentId::new("claude-acp"),
                        agentz_protocol::accounts::AgentAccounts {
                            accounts: vec![account(1, None, None)],
                            last_id: 1,
                            ..Default::default()
                        },
                    ),
                ]
                .into(),
                cx,
            );
            client.set_mcp_servers_for_test(vec![github(), linear()], cx);
        });
        crate::machines::init_for_test(vec![client.clone()], cx);
        client
    });
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    page.update_in(cx, |page, window, cx| {
        page.select(Section::McpServers, window, cx)
    });
    cx.run_until_parked();
    let click = |selector: &'static str, cx: &mut gpui::VisualTestContext| {
        let bounds = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is shown"));
        cx.simulate_click(bounds.center(), gpui::Modifiers::none());
        cx.run_until_parked();
    };
    let kept_off = |accounts: &[(&AgentId, Option<u64>)]| -> Vec<AgentAccount> {
        accounts
            .iter()
            .map(|(agent_id, account)| AgentAccount {
                agent_id: (*agent_id).clone(),
                account: account.map(agentz_protocol::accounts::AccountId),
            })
            .collect()
    };
    let sent = |kept_off: Vec<AgentAccount>| {
        requests.borrow().contains(&Request::SetMcpServerKeptOff {
            name: "github".into(),
            kept_off,
        })
    };

    // Linear reaches Mock, which takes local servers only, through agentZ's bridge
    // (design/mcp-auth topic 9), so its accounts are there to choose too.
    assert!(cx.debug_bounds("mcp-server-accounts-linear").is_some());

    // Github's menu has Mock's two accounts and Claude's one, and stays open as they're
    // unchecked and checked again.
    click("mcp-server-accounts-github", cx);
    let work = "mcp-server-accounts-github-mock-1";
    assert!(
        cx.debug_bounds("mcp-server-accounts-github-mock-2")
            .is_some()
    );
    assert!(
        cx.debug_bounds("mcp-server-accounts-github-claude-acp-1")
            .is_some()
    );
    click(work, cx);
    assert!(sent(kept_off(&[(&mock, Some(1))])));
    assert_eq!(
        client.read_with(cx, |client, _| client.mcp_servers()[0].kept_off.clone()),
        kept_off(&[(&mock, Some(1))])
    );
    click("mcp-server-accounts-github-claude-acp-1", cx);
    assert!(sent(kept_off(&[(&claude, Some(1)), (&mock, Some(1))])));
    click(work, cx);
    assert!(sent(kept_off(&[(&claude, Some(1))])));
}

/// Shared's servers are kept by the app: added, switched and deleted there. A machine
/// that was given one marks it, and it's changed on Shared.
#[gpui::test]
fn shared_servers_are_kept_by_the_app_and_marked_on_a_machine(cx: &mut TestAppContext) {
    use super::super::sharing::tests::{DEVBOX, click, shared, update_shared};

    let (_, devbox) = super::super::tests::machines_with_copies(cx);
    cx.update(|cx| super::super::init(cx));
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    page.update_in(cx, |page, window, cx| {
        page.select(Section::McpServers, window, cx)
    });
    cx.run_until_parked();

    assert!(cx.debug_bounds("mcp-servers-machine").is_some());
    assert!(cx.debug_bounds("mcp-servers-empty").is_some());
    page.update_in(cx, |page, window, cx| {
        page.open_mcp_server_form(false, None, window, cx)
    });
    page.update(cx, |page, cx| {
        if let McpServersPage::Form(form) = &page.mcp_servers_page {
            form.name
                .update(cx, |input, cx| input.set_text("github", cx));
            form.command
                .update(cx, |input, cx| input.set_text("npx", cx));
            form.args.update(cx, |input, cx| {
                input.set_text("-y @modelcontextprotocol/server-github", cx)
            });
        }
    });
    cx.run_until_parked();
    click("mcp-server-add-env", cx);
    cx.simulate_input("GITHUB_TOKEN");
    page.update(cx, |page, cx| {
        if let McpServersPage::Form(form) = &page.mcp_servers_page {
            form.env[0]
                .value
                .update(cx, |input, cx| input.set_text("secret", cx));
        }
    });
    click("mcp-server-save", cx);
    assert_eq!(shared(cx).mcp_servers, [github()]);
    assert!(page.read_with(cx, |page, _| matches!(
        page.mcp_servers_page,
        McpServersPage::List
    )));
    click("mcp-server-switch-0", cx);
    assert!(!shared(cx).mcp_servers[0].enabled);

    // Devbox 1 was given it, so it says so, and only its accounts menu changes it there.
    update_shared(
        |shared| {
            shared
                .sharing_mut(DEVBOX)
                .mcp_servers_given
                .insert("github".into());
        },
        cx,
    );
    devbox.update(cx, |client, cx| {
        client.set_mcp_servers_for_test(vec![McpServer::agentz(), github()], cx)
    });
    page.update(cx, |page, cx| {
        page.show_scope(MachineScope::Machine(DEVBOX), cx)
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("use-shared-mcp-servers").is_some());
    assert!(cx.debug_bounds("mcp-server-github").is_some());
    assert!(cx.debug_bounds("mcp-server-configure-1").is_none());
    assert!(cx.debug_bounds("mcp-server-delete-1").is_none());

    page.update(cx, |page, cx| page.show_scope(MachineScope::Shared, cx));
    cx.run_until_parked();
    click_and_confirm(&page, "mcp-server-delete-0", cx);
    assert!(shared(cx).mcp_servers.is_empty());
    assert!(
        devbox
            .read_with(cx, |client, _| client.sent_for_test())
            .iter()
            .all(|request| !matches!(request, Request::DeleteMcpServer(_)))
    );
}

mod sign_in;
