//! Settings › Instructions' tests: the editor's debounced save on the machine's server,
//! the "each agent's own" switch, and the "Where each agent finds them" rows with their
//! warnings.

use agentz_protocol::accounts::{AccountSupport, AgentAccount};
use agentz_protocol::agents::{InstallState, RegistrySnapshot};
use agentz_protocol::instructions::Instructions;
use gpui::TestAppContext;

use super::*;
use crate::server_client::ServerClient;

/// This Mac's client with Mock installed — an agent with an instructions file — on one
/// account, `Work`, whose own file isn't agentZ's to write.
fn instructions_client(cx: &mut TestAppContext) -> Entity<ServerClient> {
    cx.update(|cx| {
        crate::init_for_test(cx);
        super::super::init(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        let mut mock = listing(
            "mock",
            "Mock",
            InstallState::Installed {
                version: "2.0.0".into(),
                update_available: false,
            },
        );
        mock.accounts = Some(AccountSupport {
            instructions_file: Some(".mock/AGENTS.md".into()),
            ..AccountSupport::default()
        });
        client
            .read(cx)
            .registry()
            .clone()
            .update(cx, |registry, cx| {
                registry.set_snapshot(
                    RegistrySnapshot {
                        agents: vec![mock],
                        is_fetching: false,
                        fetch_error: None,
                    },
                    cx,
                )
            });
        client.update(cx, |client, cx| {
            client.set_online_for_test(cx);
            client.set_session_loaded_for_test(cx);
            client.set_accounts_for_test(
                [(
                    AgentId::new("mock"),
                    AgentAccounts {
                        accounts: vec![account(1, Some("Work"), None)],
                        ..AgentAccounts::default()
                    },
                )]
                .into(),
                cx,
            );
            client.set_instructions_for_test(
                Instructions::default(),
                vec![AgentAccount {
                    agent_id: AgentId::new("mock"),
                    account: Some(AccountId(1)),
                }],
                cx,
            );
        });
        crate::machines::init_for_test(vec![client.clone()], cx);
        client
    })
}

/// The machine sets its own, so the app doesn't give it Shared's over what arrives.
fn keeps_its_own(cx: &mut gpui::VisualTestContext) {
    cx.update(|_, cx| {
        crate::app_settings::AppSettingsStore::global(cx).update(cx, |store, cx| {
            store.update(
                |settings| {
                    settings.shared.set_own(
                        MachineId::Local,
                        crate::shared_settings::SharedSection::Instructions,
                        true,
                    )
                },
                cx,
            )
        })
    });
    cx.run_until_parked();
}

/// Typing saves a moment later on the machine — and Shared's copy too, there being no
/// other machine — the switch writes at once, and loading the machine's text saves nothing.
#[gpui::test]
fn instructions_save_and_switch_on_the_machine(cx: &mut TestAppContext) {
    let client = instructions_client(cx);
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    page.update_in(cx, |page, window, cx| {
        page.select(Section::Instructions, window, cx)
    });
    cx.run_until_parked();
    let sent = |cx: &mut gpui::VisualTestContext| {
        client.read_with(cx, |client, _| {
            client
                .sent_for_test()
                .into_iter()
                .filter_map(|request| match request {
                    Request::SetInstructions(settings) => Some(settings),
                    _ => None,
                })
                .collect::<Vec<_>>()
        })
    };

    // The page shows the editor and where the agent finds them — and warns of Work's file.
    assert!(cx.debug_bounds("instructions-editor").is_some());
    assert!(cx.debug_bounds("instructions-file-mock").is_some());
    assert!(cx.debug_bounds("instructions-warning-mock").is_some());
    assert!(sent(cx).is_empty());

    // Type; the save waits out its pause, so the machine's is sent once, after it.
    let editor = cx
        .debug_bounds("instructions-editor")
        .expect("the editor is shown");
    cx.simulate_click(editor.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    cx.simulate_input("Be kind.");
    cx.run_until_parked();
    assert!(sent(cx).is_empty());
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(700));
    cx.run_until_parked();
    assert_eq!(
        sent(cx),
        [Instructions {
            text: "Be kind.".into(),
            also_agents_own: false,
        }]
    );

    // On this Mac alone Shared is never offered — as titles' — and the switch writes the
    // machine's settings as they now stand: the just-typed text and the toggle, at once.
    assert!(cx.debug_bounds("instructions-machine").is_none());
    let also = cx
        .debug_bounds("instructions-also-own")
        .expect("the switch is shown");
    cx.simulate_click(also.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(
        sent(cx),
        [
            Instructions {
                text: "Be kind.".into(),
                also_agents_own: false,
            },
            Instructions {
                text: "Be kind.".into(),
                also_agents_own: true,
            },
        ]
    );

    keeps_its_own(cx);
    // The machine's own text arriving from the server is shown, and loading it is no save.
    client.update(cx, |client, cx| {
        client.set_instructions_for_test(
            Instructions {
                text: "The server's.".into(),
                also_agents_own: true,
            },
            Vec::new(),
            cx,
        )
    });
    page.update_in(cx, |page, window, cx| {
        page.select(Section::General, window, cx);
        page.select(Section::Instructions, window, cx);
    });
    cx.run_until_parked();
    let text = page.read_with(cx, |page, cx| {
        page.instructions_input.read(cx).text().to_string()
    });
    assert_eq!(text, "The server's.");
    assert_eq!(sent(cx).len(), 2);
}

/// Toggling "each agent's own" while a typed save is still waiting out its pause writes
/// both as they stand — and the pending save doesn't come back to write without the
/// switch.
#[gpui::test]
fn toggling_while_the_save_waits_writes_both(cx: &mut TestAppContext) {
    let client = instructions_client(cx);
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    page.update_in(cx, |page, window, cx| {
        page.select(Section::Instructions, window, cx)
    });
    cx.run_until_parked();
    let sent = |cx: &mut gpui::VisualTestContext| {
        client.read_with(cx, |client, _| {
            client
                .sent_for_test()
                .into_iter()
                .filter_map(|request| match request {
                    Request::SetInstructions(settings) => Some(settings),
                    _ => None,
                })
                .collect::<Vec<_>>()
        })
    };

    let editor = cx
        .debug_bounds("instructions-editor")
        .expect("the editor is shown");
    cx.simulate_click(editor.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    cx.simulate_input("Be kind.");
    cx.run_until_parked();
    assert!(sent(cx).is_empty());
    let also = cx
        .debug_bounds("instructions-also-own")
        .expect("the switch is shown");
    cx.simulate_click(also.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(
        sent(cx),
        [Instructions {
            text: "Be kind.".into(),
            also_agents_own: true,
        }]
    );

    // The pause the toggle consumed writes nothing more.
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(700));
    cx.run_until_parked();
    assert_eq!(sent(cx).len(), 1);
}

/// Enter starts a new line in the editor.
#[gpui::test]
fn enter_starts_a_new_line(cx: &mut TestAppContext) {
    let _client = instructions_client(cx);
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    page.update_in(cx, |page, window, cx| {
        page.select(Section::Instructions, window, cx);
        window.focus(&page.instructions_input.focus_handle(cx), cx);
    });
    cx.simulate_input("Run the tests.");
    cx.simulate_keystrokes("enter");
    cx.simulate_input("Be brief.");
    let text = page.read_with(cx, |page, cx| {
        page.instructions_input.read(cx).text().to_string()
    });
    assert_eq!(text, "Run the tests.\nBe brief.");
}

/// Instructions that arrive while the page is open replace the editor's old text, which the
/// switch would else save over them; the user's own unsaved words stay.
#[gpui::test]
fn the_editor_follows_instructions_changed_elsewhere(cx: &mut TestAppContext) {
    let client = instructions_client(cx);
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    page.update_in(cx, |page, window, cx| {
        page.select(Section::Instructions, window, cx)
    });
    let arrive = |text: &str, cx: &mut gpui::VisualTestContext| {
        client.update(cx, |client, cx| {
            client.set_instructions_for_test(
                Instructions {
                    text: text.into(),
                    also_agents_own: false,
                },
                Vec::new(),
                cx,
            )
        });
        cx.run_until_parked();
        page.read_with(cx, |page, cx| {
            page.instructions_input.read(cx).text().to_string()
        })
    };
    keeps_its_own(cx);
    assert_eq!(arrive("Theirs.", cx), "Theirs.");

    page.update_in(cx, |page, window, cx| {
        window.focus(&page.instructions_input.focus_handle(cx), cx)
    });
    cx.simulate_input("Mine. ");
    let typed = page.read_with(cx, |page, cx| {
        page.instructions_input.read(cx).text().to_string()
    });
    assert_eq!(arrive("Theirs again.", cx), typed);
}

/// A text saved here and then put back elsewhere to what it was shows, once the server's echo
/// of an older save can't be what it is.
#[gpui::test]
fn the_editor_follows_a_text_put_back(cx: &mut TestAppContext) {
    let client = instructions_client(cx);
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    page.update_in(cx, |page, window, cx| {
        page.select(Section::Instructions, window, cx)
    });
    keeps_its_own(cx);
    let text = |cx: &mut gpui::VisualTestContext| {
        page.read_with(cx, |page, cx| {
            page.instructions_input.read(cx).text().to_string()
        })
    };
    let before = text(cx);
    page.update_in(cx, |page, window, cx| {
        window.focus(&page.instructions_input.focus_handle(cx), cx)
    });
    cx.simulate_input("Mine. ");
    let mine = text(cx);
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();

    let put_back = |cx: &mut gpui::VisualTestContext| {
        client.update(cx, |client, cx| {
            client.set_instructions_for_test(
                Instructions {
                    text: before.clone(),
                    also_agents_own: false,
                },
                Vec::new(),
                cx,
            )
        });
        cx.run_until_parked();
    };
    // It may still be an echo.
    put_back(cx);
    assert_eq!(text(cx), mine);
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(20));
    cx.run_until_parked();
    assert_eq!(text(cx), before);
}
