//! Settings › Agents' tests: the installed agents and the registry, custom agents and the
//! Threads tab.

use super::*;

#[gpui::test]
fn installed_agents_open_their_own_page_and_the_registry_lists_the_rest(cx: &mut TestAppContext) {
    cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        let registry = client.read(cx).registry().clone();
        registry.update(cx, |registry, cx| {
            registry.set_snapshot(
                RegistrySnapshot {
                    agents: vec![
                        listing(
                            "codex",
                            "Codex",
                            InstallState::Installed {
                                version: "1.0.0".into(),
                                update_available: true,
                            },
                        ),
                        listing(
                            "claude",
                            "Claude Agent",
                            InstallState::Installed {
                                version: "2.0.0".into(),
                                update_available: false,
                            },
                        ),
                        listing("gemini", "Gemini CLI", InstallState::NotInstalled),
                    ],
                    is_fetching: false,
                    fetch_error: None,
                },
                cx,
            )
        });
        crate::machines::init_for_test(vec![client], cx);
    });
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    page.update_in(cx, |page, window, cx| page.show_agents(window, cx));
    cx.run_until_parked();

    // Only the installed agents are listed, sorted by name.
    let claude = cx
        .debug_bounds("agent-row-claude")
        .expect("Claude is listed");
    let codex = cx.debug_bounds("agent-row-codex").expect("Codex is listed");
    assert!(claude.top() < codex.top());
    assert!(cx.debug_bounds("agent-row-gemini").is_none());

    // A row opens the agent's page at its account, and the tabs switch what it shows.
    cx.simulate_click(claude.center(), gpui::Modifiers::none());
    assert_eq!(agent_page_id(&page, cx).as_deref(), Some("claude"));
    assert!(cx.debug_bounds("agent-row-codex").is_none());
    assert!(cx.debug_bounds("account-card").is_some());
    let defaults = cx
        .debug_bounds("agent-tab-defaults")
        .expect("the page has tabs");
    cx.simulate_click(defaults.center(), gpui::Modifiers::none());
    assert!(cx.debug_bounds("account-card").is_none());
    let account = cx
        .debug_bounds("agent-tab-account")
        .expect("the page has tabs");
    cx.simulate_click(account.center(), gpui::Modifiers::none());
    assert!(cx.debug_bounds("account-card").is_some());
    let back = cx
        .debug_bounds("settings-crumb-agents")
        .expect("a sub-page links back to Agents");
    cx.simulate_click(back.center(), gpui::Modifiers::none());
    assert_eq!(agent_page_id(&page, cx), None);
    assert!(cx.debug_bounds("agent-row-codex").is_some());

    // The registry lists every agent, and typing there searches it.
    page.update_in(cx, |page, window, cx| {
        page.show_agents_page(AgentsPage::Registry, window, cx)
    });
    cx.run_until_parked();
    for card in [
        "registry-card-claude",
        "registry-card-codex",
        "registry-card-gemini",
    ] {
        assert!(cx.debug_bounds(card).is_some(), "{card} is listed");
    }
    cx.simulate_input("gem");
    cx.run_until_parked();
    assert!(cx.debug_bounds("registry-card-gemini").is_some());
    assert!(cx.debug_bounds("registry-card-claude").is_none());

    // Not Installed hides the installed agents even without a search.
    page.update_in(cx, |page, window, cx| {
        page.show_agents_page(AgentsPage::Registry, window, cx);
        page.set_registry_filter(RegistryFilter::NotInstalled, cx);
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("registry-card-gemini").is_some());
    assert!(cx.debug_bounds("registry-card-codex").is_none());

    // Leaving Agents and coming back starts at the installed agents again.
    page.update_in(cx, |page, window, cx| {
        page.select(Section::General, window, cx);
        page.select(Section::Agents, window, cx);
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("agent-row-claude").is_some());
}

#[gpui::test]
fn the_registry_builds_only_the_cards_in_view(cx: &mut TestAppContext) {
    cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        let registry = client.read(cx).registry().clone();
        registry.update(cx, |registry, cx| {
            registry.set_snapshot(
                RegistrySnapshot {
                    agents: (100..300)
                        .map(|number| {
                            listing(
                                &format!("agent-{number}"),
                                &format!("Agent {number}"),
                                InstallState::NotInstalled,
                            )
                        })
                        .collect(),
                    is_fetching: false,
                    fetch_error: None,
                },
                cx,
            )
        });
        crate::machines::init_for_test(vec![client], cx);
    });
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    page.update_in(cx, |page, window, cx| {
        page.show_agents(window, cx);
        page.show_agents_page(AgentsPage::Registry, window, cx);
    });
    cx.run_until_parked();

    // Scrolling re-renders the page every frame, so building all 200 cards made it lag.
    assert!(cx.debug_bounds("registry-card-agent-100").is_some());
    assert!(cx.debug_bounds("registry-card-agent-299").is_none());
}

#[gpui::test]
fn custom_agents_are_added_and_configured_from_a_form(cx: &mut TestAppContext) {
    let mut custom = listing(
        "custom-opencode",
        "OpenCode 2",
        InstallState::Installed {
            version: "2.0.21".into(),
            update_available: false,
        },
    );
    custom.custom_command = Some(AgentCommand {
        path: "/opt/opencode/bin/opencode".into(),
        args: vec!["acp".into(), "--quiet".into()],
        env: [("OPENCODE_LOG".to_string(), "debug".to_string())]
            .into_iter()
            .collect(),
        env_remove: Vec::new(),
    });
    cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        let registry = client.read(cx).registry().clone();
        registry.update(cx, |registry, cx| {
            registry.set_snapshot(
                RegistrySnapshot {
                    agents: vec![
                        listing(
                            "claude",
                            "Claude Agent",
                            InstallState::Installed {
                                version: "2.0.0".into(),
                                update_available: false,
                            },
                        ),
                        custom,
                    ],
                    is_fetching: false,
                    fetch_error: None,
                },
                cx,
            )
        });
        crate::machines::init_for_test(vec![client], cx);
    });
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    page.update_in(cx, |page, window, cx| page.show_agents(window, cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("agents-add").is_some());
    assert!(cx.debug_bounds("agent-row-custom-opencode").is_some());
    let form_error = |page: &Entity<SettingsPage>, cx: &mut gpui::VisualTestContext| {
        page.read_with(cx, |page, _| match &page.agents_page {
            AgentsPage::CustomAgent(form) => form.error.as_ref().map(|error| error.to_string()),
            _ => None,
        })
    };

    // Add Custom Agent starts on the name, which may stay blank, but needs a command.
    page.update_in(cx, |page, window, cx| {
        page.open_custom_agent_form(None, window, cx)
    });
    cx.run_until_parked();
    cx.simulate_input("My Agent");
    page.read_with(cx, |page, cx| {
        let AgentsPage::CustomAgent(form) = &page.agents_page else {
            panic!("the form is open");
        };
        assert_eq!(form.name.read(cx).text().as_ref(), "My Agent");
    });
    let save = cx
        .debug_bounds("custom-agent-save")
        .expect("the form has Save");
    cx.simulate_click(save.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(
        form_error(&page, cx).as_deref(),
        Some("Command is required.")
    );
    assert!(cx.debug_bounds("custom-agent-error").is_some());

    // The server starts the agent to check it; its answer shows in the form.
    page.update(cx, |page, cx| {
        if let AgentsPage::CustomAgent(form) = &page.agents_page {
            form.command
                .update(cx, |input, cx| input.set_text("/bin/agent", cx));
        }
    });
    cx.run_until_parked();
    // The error moved it down.
    let save = cx
        .debug_bounds("custom-agent-save")
        .expect("the form has Save");
    cx.simulate_click(save.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(
        form_error(&page, cx).is_some_and(|error| error.contains("not connected")),
        "a failed save says why"
    );
    let back = cx
        .debug_bounds("settings-crumb-agents")
        .expect("the form links back to Agents");
    cx.simulate_click(back.center(), gpui::Modifiers::none());
    assert!(cx.debug_bounds("agent-row-claude").is_some());

    // The ACP Registry lists only the registry's agents.
    page.update_in(cx, |page, window, cx| {
        page.show_agents_page(AgentsPage::Registry, window, cx)
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("registry-card-claude").is_some());
    assert!(cx.debug_bounds("registry-card-custom-opencode").is_none());

    // Configuring a custom agent fills the form in from it, and Cancel goes back to its page.
    page.update_in(cx, |page, window, cx| {
        page.show_agents_page(AgentsPage::Installed, window, cx)
    });
    cx.run_until_parked();
    let row = cx
        .debug_bounds("agent-row-custom-opencode")
        .expect("the custom agent is listed");
    cx.simulate_click(row.center(), gpui::Modifiers::none());
    assert_eq!(agent_page_id(&page, cx).as_deref(), Some("custom-opencode"));
    page.update_in(cx, |page, window, cx| {
        let listing = page
            .registry(cx)
            .read(cx)
            .agent(&AgentId::new("custom-opencode".to_string()))
            .cloned();
        page.open_custom_agent_form(listing.as_ref(), window, cx)
    });
    cx.run_until_parked();
    page.read_with(cx, |page, cx| {
        let AgentsPage::CustomAgent(form) = &page.agents_page else {
            panic!("the form is open");
        };
        assert_eq!(
            form.agent_id.as_ref().map(|id| id.0.as_ref()),
            Some("custom-opencode")
        );
        assert_eq!(form.name.read(cx).text().as_ref(), "OpenCode 2");
        assert_eq!(
            form.command.read(cx).text().as_ref(),
            "/opt/opencode/bin/opencode"
        );
        assert_eq!(form.args.read(cx).text().as_ref(), "acp --quiet");
        let env: Vec<(String, String)> = form
            .env
            .iter()
            .map(|row| {
                (
                    row.key.read(cx).text().to_string(),
                    row.value.read(cx).text().to_string(),
                )
            })
            .collect();
        assert_eq!(env, [("OPENCODE_LOG".to_string(), "debug".to_string())]);
    });
    let cancel = cx
        .debug_bounds("custom-agent-cancel")
        .expect("the form has Cancel");
    cx.simulate_click(cancel.center(), gpui::Modifiers::none());
    assert_eq!(agent_page_id(&page, cx).as_deref(), Some("custom-opencode"));
}

fn agent_session(id: &str, project_id: Option<ProjectId>, hours_ago: u64) -> AgentSession {
    AgentSession {
        session_id: id.to_string(),
        cwd: "/tmp/somewhere".into(),
        title: Some(format!("Session {id}")),
        updated_at: Some(crate::clock::now() - Duration::from_secs(hours_ago * 3600)),
        project_id,
        workspace: None,
        thread_id: None,
    }
}

#[gpui::test]
fn the_threads_tab_shows_a_projects_sessions_to_import_or_open(cx: &mut TestAppContext) {
    let empty_dir = tempfile::tempdir().expect("temp dir");
    let project_dir = tempfile::tempdir().expect("temp dir");
    let mut store = projects::ProjectStore::load(None).expect("loads");
    let empty = store.add_project(empty_dir.path().to_path_buf());
    let project = store.add_project(project_dir.path().to_path_buf());
    let thread = store
        .add_imported_thread(ImportedSession {
            project_id: project,
            workspace: None,
            agent_id: "mock".into(),
            account: None,
            session_id: "s-03".into(),
            title: "Session s-03".into(),
            updated_at: None,
            archived: true,
        })
        .expect("a thread");
    let snapshot = store.snapshot();
    cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        client
            .read(cx)
            .registry()
            .clone()
            .update(cx, |registry, cx| {
                registry.set_snapshot(
                    RegistrySnapshot {
                        agents: vec![listing(
                            "mock",
                            "Mock",
                            InstallState::Installed {
                                version: "2.0.0".into(),
                                update_available: false,
                            },
                        )],
                        is_fetching: false,
                        fetch_error: None,
                    },
                    cx,
                )
            });
        client
            .read(cx)
            .projects()
            .clone()
            .update(cx, |store, cx| store.set_snapshot(snapshot, cx));
        crate::machines::init_for_test(vec![client], cx);
    });
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    let opened = Rc::new(std::cell::RefCell::new(Vec::new()));
    cx.update(|_, cx| {
        let opened = opened.clone();
        cx.subscribe(&page, move |_, event: &SettingsPageEvent, _| {
            if let SettingsPageEvent::OpenThread(thread) = event {
                opened.borrow_mut().push(*thread);
            }
        })
        .detach();
    });
    page.update_in(cx, |page, window, cx| page.show_agents(window, cx));
    cx.run_until_parked();
    let row = cx
        .debug_bounds("agent-row-mock")
        .expect("the agent is listed");
    cx.simulate_click(row.center(), gpui::Modifiers::none());
    let tab = cx
        .debug_bounds("agent-tab-threads")
        .expect("the page has a Threads tab");
    cx.simulate_click(tab.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    // Opening the tab lists the sessions, which fails without a server.
    let sessions = |page: &Entity<SettingsPage>, cx: &mut gpui::VisualTestContext| {
        page.read_with(cx, |page, _| {
            match page.agent_panel()?.sessions.as_ref()? {
                SessionList::Listing { .. } => Some("listing"),
                SessionList::Listed(_) => Some("listed"),
                SessionList::Failed(_) => Some("failed"),
            }
        })
    };
    assert_eq!(sessions(&page, cx), Some("failed"));

    // Listed oldest first, and one in a folder that isn't a project.
    let mut listed: Vec<AgentSession> = (0..14)
        .rev()
        .map(|number| agent_session(&format!("s-{number:02}"), Some(project), number))
        .collect();
    listed.push(agent_session("elsewhere", None, 0));
    page.update(cx, |page, cx| {
        if let Some(panel) = page.agent_panel_mut() {
            panel.sessions = Some(SessionList::Listed(AgentSessions::Listed(listed)));
        }
        cx.notify();
    });
    cx.run_until_parked();

    // The first project with sessions shows, newest first, ten at a time.
    let newest = cx
        .debug_bounds("agent-session-s-00")
        .expect("the newest session shows");
    let next = cx
        .debug_bounds("agent-session-s-01")
        .expect("the next one shows");
    assert!(newest.top() < next.top());
    assert!(cx.debug_bounds("agent-session-s-09").is_some());
    assert!(cx.debug_bounds("agent-session-s-10").is_none());
    assert!(cx.debug_bounds("agent-session-elsewhere").is_none());
    let more = cx
        .debug_bounds("sessions-show-more")
        .expect("the rest are a click away");
    cx.simulate_click(more.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("agent-session-s-13").is_some());
    assert!(cx.debug_bounds("sessions-show-more").is_none());

    // A session agentZ has opens its thread; the others import.
    assert!(cx.debug_bounds("session-import-s-00").is_some());
    let open = cx
        .debug_bounds("session-open-s-03")
        .expect("the imported session opens");
    cx.simulate_click(open.center(), gpui::Modifiers::none());
    assert_eq!(
        *opened.borrow(),
        [ThreadKey {
            machine: MachineId::Local,
            thread,
        }]
    );
    let import = cx
        .debug_bounds("session-import-s-00")
        .expect("the session imports");
    cx.simulate_click(import.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    let import_error = page.read_with(cx, |page, _| {
        page.agent_panel()
            .and_then(|panel| panel.import_error.clone())
    });
    assert!(
        import_error.is_some_and(|error| error.contains("not connected")),
        "a failed import says why"
    );
    assert!(cx.debug_bounds("session-import-s-00").is_some());

    // Another project shows its own sessions.
    page.update(cx, |page, cx| {
        if let Some(panel) = page.agent_panel_mut() {
            panel.sessions_project = Some(empty);
        }
        cx.notify();
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("agent-session-s-00").is_none());
}

/// A machine that hasn't connected yet hasn't told what it has, so its page doesn't say it has
/// no agents, nor offer the registry's as if it had none.
#[gpui::test]
fn a_machine_that_isnt_connected_isnt_said_to_have_no_agents(cx: &mut TestAppContext) {
    let client = cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        crate::machines::init_for_test(vec![client.clone()], cx);
        client
    });
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    page.update_in(cx, |page, window, cx| page.show_agents(window, cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("agents-not-connected").is_some());

    client.update(cx, |client, cx| {
        client.set_online_for_test(cx);
        client.set_session_loaded_for_test(cx);
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("agents-not-connected").is_none());
}
