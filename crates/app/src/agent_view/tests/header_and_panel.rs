//! Tests of the header and the thread's panel: their buttons, the details card, opening the
//! thread's folder and files in an editor, and the narrow layouts.

use super::*;

/// The header keeps the title and the panel's toggle (`design/thread-panel`, topic 2;
/// `design/thread-panel-2`, topic 1 A): the rest, the terminals too, is in the panel docked at
/// the right, which floats from the toggle where it would leave the conversation too narrow,
/// and closes on a click outside it (topic 5 A). As the thread narrows the title keeps at least
/// 120 px, and at 360 and under the project shows only its icon.
#[gpui::test]
fn the_header_keeps_the_title_and_the_panel_has_the_rest(cx: &mut TestAppContext) {
    // Its small window stands for a narrow pane of a desktop window.
    crate::responsive::stand_in_for_a_desktop_pane();

    let mut snapshot = snapshot(Some("Fix the login"));
    snapshot.git_heads = vec![(
        "/tmp/demo".into(),
        projects::GitHead {
            branch: "agentz/fix-login-redirect".into(),
            worktree: None,
        },
    )];
    snapshot.drawer_terminals = vec![(ThreadId(2), 1, Some("cargo test".into()))];
    let (view, cx) = open_in(snapshot, 2, false, cx);
    crate::agent_view::show_every_block(cx);
    view.update(cx, |view, cx| {
        view.title = "Fix the login redirect loop after OAuth sign-in".into();
        cx.notify();
    });
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(vec![Entry::UserMessage("Fix the login".into())], cx)
    });
    let resize = |width: f32, cx: &mut VisualTestContext| {
        cx.simulate_resize(gpui::size(px(width), px(700.)));
        cx.run_until_parked();
    };
    let width_of = |selector: &'static str, cx: &mut VisualTestContext| {
        cx.debug_bounds(selector).map(|bounds| bounds.size.width)
    };
    let bounds = |selector: &'static str, cx: &mut VisualTestContext| {
        cx.debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is shown"))
    };
    let click = |selector: &'static str, cx: &mut VisualTestContext| {
        let bounds = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is shown"));
        cx.simulate_click(bounds.center(), gpui::Modifiers::none());
        cx.run_until_parked();
    };

    // Wide enough for the panel beside the conversation, down the view's right.
    resize(1000., cx);
    let project_name = width_of("thread-header-project-name", cx).expect("the name is shown");
    assert!(cx.debug_bounds("composer-strip").is_none());
    let panel = bounds("thread-inspector", cx);
    let conversation = bounds("agent-conversation", cx);
    assert!(conversation.right() <= panel.left());
    assert!(panel.right() >= px(999.));
    for row in [
        "inspector-machine",
        "panel-open",
        "inspector-branch",
        "inspector-commit",
        "inspector-changes",
        "panel-terminal-1",
    ] {
        assert!(panel.contains(&bounds(row, cx).center()), "{row}");
    }
    assert!(bounds("inspector-machine", cx).bottom() <= bounds("panel-open", cx).top());
    assert!(bounds("panel-open", cx).bottom() <= bounds("inspector-branch", cx).top());
    // No agent rows: the agent's options are the title's menu's.
    for gone in ["panel-agent", "thread-options"] {
        assert!(cx.debug_bounds(gone).is_none(), "{gone}");
    }
    // The header: no Open, changes, Terminal or ⋯, only the panel's toggle.
    for gone in [
        "thread-header-open",
        "thread-header-changes",
        "thread-header-branch",
        "thread-header-terminal",
    ] {
        assert!(cx.debug_bounds(gone).is_none(), "{gone}");
    }

    // Narrower, the docked panel gives way to its 240 px minimum first.
    resize(820., cx);
    assert_eq!(width_of("thread-inspector", cx), Some(px(260.)));
    // Too narrow even for that beside the conversation, the panel hides until its button
    // floats it, and a click outside closes it.
    resize(790., cx);
    assert!(cx.debug_bounds("thread-inspector").is_none());
    click("thread-header-details", cx);
    let panel = bounds("thread-inspector", cx);
    assert!(bounds("agent-conversation", cx).contains(&panel.center()));
    click("inspector-branch", cx);
    assert!(cx.debug_bounds("thread-inspector").is_some());
    let conversation = bounds("agent-conversation", cx);
    cx.simulate_click(
        gpui::point(conversation.left() + px(20.), conversation.top() + px(20.)),
        gpui::Modifiers::none(),
    );
    cx.run_until_parked();
    assert!(cx.debug_bounds("thread-inspector").is_none());
    click("thread-header-details", cx);
    click("thread-header-details", cx);
    assert!(cx.debug_bounds("thread-inspector").is_none());

    resize(440., cx);
    assert!(cx.debug_bounds("thread-header-details").is_some());
    assert_eq!(
        width_of("thread-header-project-name", cx),
        Some(project_name)
    );
    assert!(
        width_of("thread-header-title-slot", cx)
            .is_some_and(|width| width >= MIN_HEADER_TITLE_WIDTH)
    );
    for width in [400., 360., 320.] {
        resize(width, cx);
        let project = bounds("thread-header-project", cx);
        let title = bounds("thread-header-title-slot", cx);
        assert!(cx.debug_bounds("thread-header-project-name").is_none());
        // Its icon doesn't shrink under the "/" and the title.
        assert!(project.size.width >= px(20.), "{project:?}");
        assert!(project.right() < title.left());
        assert!(title.size.width >= MIN_HEADER_TITLE_WIDTH);
    }
}

/// Without a composer (an archived thread), the branch is in the details card too.
#[gpui::test]
fn an_archived_thread_keeps_its_branch_in_the_details_card(cx: &mut TestAppContext) {
    let mut snapshot = snapshot(Some("Fix the login"));
    snapshot.git_heads = vec![(
        "/tmp/demo".into(),
        projects::GitHead {
            branch: "agentz/fix-login-redirect".into(),
            worktree: None,
        },
    )];
    let (_, cx) = open_in(snapshot, 2, true, cx);
    cx.simulate_resize(gpui::size(px(1000.), px(700.)));
    cx.run_until_parked();
    assert!(cx.debug_bounds("composer-strip").is_none());
    assert!(cx.debug_bounds("thread-header-branch").is_none());
    assert!(cx.debug_bounds("inspector-branch").is_some());
}

/// A chat's panel says which machine it runs on but has no folder to reveal: chats aren't
/// files in its project.
#[gpui::test]
fn a_chats_panel_has_no_folder(cx: &mut TestAppContext) {
    let mut snapshot = snapshot(Some("Fix the login"));
    let mut chat = thread(6, Some("chat-session"));
    chat.project_id = ProjectId::CHATS;
    chat.workspace = Some("/tmp/chats/chat-session".into());
    snapshot.threads.push(chat);
    let (view, cx) = open_in(snapshot, 6, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(vec![Entry::UserMessage("Hello".into())], cx)
    });
    cx.simulate_resize(gpui::size(px(1000.), px(700.)));
    cx.run_until_parked();
    assert!(cx.debug_bounds("inspector-machine").is_some());
    assert!(cx.debug_bounds("inspector-reveal-folder").is_none());
}

const SHOW_FOLDER: &str = if cfg!(target_os = "macos") {
    "MENU_ITEM-Show in Finder"
} else if cfg!(target_os = "windows") {
    "MENU_ITEM-Show in File Explorer"
} else {
    "MENU_ITEM-Show in Files"
};

fn click_selector(selector: &'static str, cx: &mut VisualTestContext) {
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is shown"));
    cx.simulate_click(bounds.center(), gpui::Modifiers::none());
    cx.run_until_parked();
}

/// Answers what this Mac's server does for Open in Editor, recording what it's asked.
fn answer_editors(
    client: &Entity<ServerClient>,
    installed: &'static [&'static str],
    cx: &mut VisualTestContext,
) -> Rc<std::cell::RefCell<Vec<Request>>> {
    let requests: Rc<std::cell::RefCell<Vec<Request>>> = Rc::default();
    client.update(cx, |client, cx| {
        client.set_editors_for_test(installed, cx);
        let requests = requests.clone();
        client.answer_for_test(move |request| match request {
            Request::ListEditors => Some(Response::Editors(
                installed.iter().map(|id| id.to_string()).collect(),
            )),
            Request::OpenInEditor { .. } => {
                requests.borrow_mut().push(request.clone());
                Some(Response::Ok)
            }
            _ => None,
        });
    });
    cx.run_until_parked();
    requests
}

/// The panel's Open in Editor (`design/thread-panel`, topic 3 A; `design/open-in-editor`,
/// 2B): with none found "Open In…", whose chevron lists Show in Files and Copy Path; else
/// "Open in" the last used editor, which opens the folder there, and a chevron with the
/// editors, the last used first. A chat has no folder to open.
#[gpui::test]
fn the_panel_opens_the_folder_in_the_last_used_editor(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    crate::agent_view::show_every_block(cx);
    cx.simulate_resize(gpui::size(px(1000.), px(700.)));
    cx.run_until_parked();
    let client = view.read_with(cx, |view, _| view.client.clone());

    assert!(cx.debug_bounds("panel-open").is_some());
    click_selector("panel-open-menu", cx);
    assert!(cx.debug_bounds("MENU_ITEM-No editor found").is_some());
    assert!(cx.debug_bounds(SHOW_FOLDER).is_some());
    assert!(cx.debug_bounds("MENU_ITEM-Copy Path").is_some());
    dismiss_menu(cx);

    let requests = answer_editors(&client, &["cursor", "vscode", "zed"], cx);
    click_selector("panel-open", cx);
    assert_eq!(*requests.borrow(), [opened("cursor", "/tmp/demo")]);

    // The chevron lists them with the last used first, then the folder's own.
    click_selector("panel-open-menu", cx);
    let top = |selector: &'static str, cx: &mut VisualTestContext| {
        cx.debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is listed"))
            .top()
    };
    assert!(top("MENU_ITEM-Cursor", cx) < top("MENU_ITEM-VS Code", cx));
    assert!(top("MENU_ITEM-VS Code", cx) < top("MENU_ITEM-Zed", cx));
    assert!(top("MENU_ITEM-Zed", cx) < top(SHOW_FOLDER, cx));
    assert!(top(SHOW_FOLDER, cx) < top("MENU_ITEM-Copy Path", cx));
    click_selector("MENU_ITEM-Zed", cx);
    assert_eq!(requests.borrow().last(), Some(&opened("zed", "/tmp/demo")));
    assert_eq!(
        cx.update(|_, cx| crate::app_settings::AppSettingsStore::global(cx)
            .read(cx)
            .settings()
            .last_editor
            .clone()),
        Some("zed".to_string())
    );

    // Zed is now first, and what the row and Cmd-Shift-O open.
    click_selector("panel-open-menu", cx);
    assert!(top("MENU_ITEM-Zed", cx) < top("MENU_ITEM-Cursor", cx));
    dismiss_menu(cx);
    view.update_in(cx, |view, window, cx| {
        view.open_in_editor(&OpenInEditor, window, cx)
    });
    cx.run_until_parked();
    assert_eq!(requests.borrow().len(), 3);
    assert_eq!(requests.borrow().last(), Some(&opened("zed", "/tmp/demo")));
}

#[gpui::test]
fn a_chat_has_no_folder_to_open(cx: &mut TestAppContext) {
    let mut snapshot = snapshot(Some("Fix the login"));
    snapshot.threads[1].project_id = ProjectId::CHATS;
    let (view, cx) = open_in(snapshot, 2, false, cx);
    let client = view.read_with(cx, |view, _| view.client.clone());
    let requests = answer_editors(&client, &["vscode"], cx);
    cx.simulate_resize(gpui::size(px(900.), px(700.)));
    cx.run_until_parked();
    assert!(cx.debug_bounds("panel-open").is_none());
    view.update_in(cx, |view, window, cx| {
        view.open_in_editor(&OpenInEditor, window, cx)
    });
    cx.run_until_parked();
    assert!(requests.borrow().is_empty());
}

/// Beside the thread, a file link opens the file as a tab of the tabbed panel, at its line
/// (`design/panels`, topic 6 E); a folder's link and a web link don't.
#[gpui::test]
fn a_file_link_opens_as_a_tab(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let opened: Rc<std::cell::RefCell<Vec<(PathBuf, Option<u32>)>>> = Rc::default();
    cx.update(|_, cx| {
        let opened = opened.clone();
        cx.subscribe(&view, move |_, event: &AgentViewEvent, _| {
            if let AgentViewEvent::OpenFile { path, line } = event {
                opened.borrow_mut().push((path.clone(), *line));
            }
        })
        .detach();
    });
    view.update_in(cx, |view, _, cx| {
        view.open_link("src/main.rs:12", cx);
        view.open_link("src/", cx);
        view.open_link("https://example.com/a.rs", cx);
    });
    cx.run_until_parked();
    assert_eq!(
        *opened.borrow(),
        [(PathBuf::from("/tmp/demo/src/main.rs"), Some(12))]
    );
    assert_eq!(cx.opened_path(), Some(PathBuf::from("/tmp/demo/src")));
    assert_eq!(cx.opened_url().as_deref(), Some("https://example.com/a.rs"));
}

/// So does a file sent with a message, by a click on its mention.
#[gpui::test]
fn a_sent_file_mention_opens_as_a_tab(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let opened: Rc<std::cell::RefCell<Vec<PathBuf>>> = Rc::default();
    cx.update(|_, cx| {
        let opened = opened.clone();
        cx.subscribe(&view, move |_, event: &AgentViewEvent, _| {
            if let AgentViewEvent::OpenFile { path, .. } = event {
                opened.borrow_mut().push(path.clone());
            }
        })
        .detach();
    });
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![Entry::UserMessage(
                "[@Screen Recording 1.mov](file:///Users/me/Desktop/Screen%20Recording%201.mov)"
                    .into(),
            )],
            cx,
        );
    });
    cx.run_until_parked();
    let text = cx.debug_bounds("inner").expect("the message's text");
    cx.simulate_click(
        gpui::point(text.left() + px(12.), text.top() + px(10.)),
        gpui::Modifiers::none(),
    );
    cx.run_until_parked();
    assert_eq!(
        *opened.borrow(),
        [PathBuf::from("/Users/me/Desktop/Screen Recording 1.mov")]
    );
    assert_eq!(cx.opened_path(), None);
}

/// A folder's link in a remote SSH thread opens over SSH in a remote-capable editor (since the
/// local OS cannot open remote paths directly), or reports an error when none is installed.
#[gpui::test]
fn a_remote_folder_link_opens_over_ssh_in_an_editor(cx: &mut TestAppContext) {
    let (mac, devbox) = two_machines(cx);
    devbox.update(cx, |client, _| {
        client.set_transport_for_test(crate::server_client::Transport::Ssh("devbox1".into()))
    });
    let (view, cx) = open_on(&devbox, 2, cx);
    let _requests = answer_editors(&mac, &["vscode"], cx);

    view.update_in(cx, |view, _, cx| {
        view.open_link("src/", cx);
    });
    cx.run_until_parked();
    assert_eq!(
        cx.opened_url().as_deref(),
        Some("vscode://vscode-remote/ssh-remote+devbox1/tmp/demo/src/")
    );
    assert_eq!(cx.opened_path(), None);

    let _requests = answer_editors(&mac, &["webstorm"], cx);
    view.update_in(cx, |view, _, cx| {
        view.open_link("src/", cx);
    });
    cx.run_until_parked();
    let error = view.read_with(cx, |view, _| view.continue_error.clone());
    assert!(
        error
            .as_deref()
            .is_some_and(|text| text.contains("no editor here opens files on another machine")),
        "{error:?}"
    );
    assert_eq!(cx.opened_path(), None);
}

/// Narrow, the floating panel opens the folder in an editor too.
#[gpui::test]
fn a_narrow_thread_opens_in_an_editor_from_its_floating_panel(cx: &mut TestAppContext) {
    // Its small window stands for a narrow pane of a desktop window.
    crate::responsive::stand_in_for_a_desktop_pane();

    let (view, cx) = open(2, false, cx);
    crate::agent_view::show_every_block(cx);
    let client = view.read_with(cx, |view, _| view.client.clone());
    let requests = answer_editors(&client, &["vscode", "zed"], cx);
    cx.simulate_resize(gpui::size(px(440.), px(700.)));
    cx.run_until_parked();
    assert!(cx.debug_bounds("panel-open").is_none());
    click_selector("thread-header-details", cx);
    click_selector("panel-open-menu", cx);
    click_selector("MENU_ITEM-Zed", cx);
    assert_eq!(*requests.borrow(), [opened("zed", "/tmp/demo")]);
}

/// A thread on an SSH machine opens in an editor on this Mac, over SSH
/// (`design/open-in-editor`, topic 3C): only those with a link for it are listed, with a
/// first line about the key until one has opened, and no file manager.
#[gpui::test]
fn a_thread_on_another_machine_opens_over_ssh(cx: &mut TestAppContext) {
    let (mac, devbox) = two_machines(cx);
    devbox.update(cx, |client, _| {
        client.set_transport_for_test(crate::server_client::Transport::Ssh("devbox1".into()))
    });
    let (_view, cx) = open_on(&devbox, 2, cx);
    crate::agent_view::show_every_block(cx);
    let requests = answer_editors(&mac, &["webstorm", "vscode", "zed"], cx);
    cx.simulate_resize(gpui::size(px(1000.), px(700.)));
    cx.run_until_parked();

    let note = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| Choices::of(MachineId::Remote(1), cx).ssh_note())
    };
    assert_eq!(
        note(cx).as_deref(),
        Some("Opens over SSH. Needs your key on Devbox 1")
    );
    click_selector("panel-open-menu", cx);
    assert!(cx.debug_bounds("MENU_ITEM-VS Code").is_some());
    assert!(cx.debug_bounds("MENU_ITEM-Zed").is_some());
    assert!(cx.debug_bounds("MENU_ITEM-WebStorm").is_none());
    assert!(cx.debug_bounds(SHOW_FOLDER).is_none());
    assert!(cx.debug_bounds("MENU_ITEM-Copy Path").is_some());
    dismiss_menu(cx);

    click_selector("panel-open", cx);
    assert_eq!(
        cx.opened_url().as_deref(),
        Some("vscode://vscode-remote/ssh-remote+devbox1/tmp/demo")
    );
    // The server on this Mac isn't asked to start anything.
    assert!(requests.borrow().is_empty());
    let has_opened = cx.update(|_, cx| {
        crate::app_settings::AppSettingsStore::global(cx)
            .read(cx)
            .settings()
            .opened_over_ssh
    });
    assert!(has_opened);
    assert_eq!(note(cx), None);
}

/// A thread on a machine paired over the network opens in no editor here: this Mac's server
/// would open its own copy of the path. The row opens the menu, which says what's missing.
#[gpui::test]
fn a_thread_on_a_paired_machine_opens_in_no_editor(cx: &mut TestAppContext) {
    let (mac, devbox) = two_machines(cx);
    devbox.update(cx, |client, _| {
        client.set_transport_for_test(crate::server_client::Transport::Network)
    });
    let (view, cx) = open_on(&devbox, 2, cx);
    crate::agent_view::show_every_block(cx);
    let requests = answer_editors(&mac, &["vscode", "zed"], cx);
    cx.simulate_resize(gpui::size(px(1000.), px(700.)));
    cx.run_until_parked();

    click_selector("panel-open", cx);
    assert!(
        cx.debug_bounds("MENU_ITEM-Needs an SSH target for Devbox 1")
            .is_some()
    );
    assert!(cx.debug_bounds("MENU_ITEM-Copy Path").is_some());
    dismiss_menu(cx);
    view.update_in(cx, |view, window, cx| {
        view.open_in_editor(&crate::OpenInEditor, window, cx)
    });
    cx.run_until_parked();
    assert!(requests.borrow().is_empty());
    assert_eq!(cx.opened_url(), None);
}

/// The agent and account are in the card, beside +; the machine is in the details card.
/// The footer stays one line in a 400 px side panel: the chip truncates its model and
/// effort rather than the buttons changing size (`design/thread-narrow`,
/// topic 3 B, narrowed by the side-panel audit).
#[gpui::test]
fn a_side_panel_composer_keeps_its_model_and_buttons_on_one_line(cx: &mut TestAppContext) {
    // Its small window stands for a narrow pane of a desktop window.
    crate::responsive::stand_in_for_a_desktop_pane();

    let (view, cx) = open(2, false, cx);
    let mut accounts = first_account(None);
    let work = accounts.add();
    if let Some(account) = accounts.account_mut(work) {
        account.choices.label = Some("Work".into());
        account.logged_in = Some(true);
    }
    let client = view.read_with(cx, |view, _| view.client.clone());
    client.update(cx, |client, cx| {
        client.set_accounts_for_test([(AgentId::new("mock"), accounts)].into(), cx)
    });
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let options: Vec<acp::SessionConfigOption> = serde_json::from_value(serde_json::json!([
        {"id": "mode", "name": "Mode", "category": "mode", "type": "select",
         "currentValue": "default",
         "options": [{"value": "default", "name": "Default"}, {"value": "plan", "name": "Plan"}]},
        {"id": "model", "name": "Model", "category": "model", "type": "select",
         "currentValue": "sonnet",
         "options": [{"value": "sonnet", "name": "Sonnet 4.6"}, {"value": "opus", "name": "Opus 5.5"}]},
        {"id": "effort", "name": "Effort", "category": "thought_level", "type": "select",
         "currentValue": "medium",
         "options": [{"value": "low", "name": "Low"}, {"value": "medium", "name": "Medium"}]},
        {"id": "fast", "name": "Fast", "category": "other", "type": "boolean", "currentValue": true},
    ]))
    .expect("options");
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(vec![Entry::UserMessage("Fix the login".into())], cx);
        thread.update_state_for_test(|state| state.config_options = options.clone(), cx);
    });
    let resize = |width: f32, cx: &mut VisualTestContext| {
        cx.simulate_resize(gpui::size(px(width), px(700.)));
        cx.run_until_parked();
    };
    let bounds_of = |selector: &'static str, cx: &mut VisualTestContext| {
        cx.debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is shown"))
    };
    let footer = bounds_of("composer-footer", cx);
    assert!(footer.contains(&bounds_of("who-answers", cx).center()));
    assert!(cx.debug_bounds("thread-account").is_none());
    // The machine is in the details card, not in a strip under the composer.
    assert!(cx.debug_bounds("composer-strip").is_none());

    // The width of a subthread opened beside its parent. The model is still named and
    // Stop stays on the row.
    resize(400., cx);
    thread.update(cx, |thread, cx| thread.set_working_for_test(true, cx));
    cx.run_until_parked();
    let footer = bounds_of("composer-footer", cx);
    let chip = bounds_of("who-answers", cx);
    let model = bounds_of("who-answers-label", cx);
    assert!(cx.debug_bounds("ICON-Stop").is_some());
    let stop = bounds_of("send-box", cx);
    assert!(model.size.width > px(35.), "{model:?}");
    assert!(model.right() <= chip.right(), "{model:?} {chip:?}");
    assert!(
        chip.right() <= bounds_of("composer-controls", cx).left(),
        "{chip:?} overlaps the controls"
    );
    assert!(
        (chip.center().y - stop.center().y).abs() < px(1.),
        "{chip:?} {stop:?}"
    );
    assert!(footer.contains(&stop.center()), "{footer:?} {stop:?}");

    // Where the controls may wrap, they stay on the chip's line while they fit there.
    thread.update(cx, |thread, cx| {
        thread.update_state_for_test(
            |state| {
                state
                    .config_options
                    .retain(|option| &*option.id.0 == "model")
            },
            cx,
        )
    });
    resize(350., cx);
    let chip = bounds_of("who-answers", cx);
    let stop = bounds_of("send-box", cx);
    assert!(
        (chip.center().y - stop.center().y).abs() < px(1.),
        "{chip:?} {stop:?}"
    );

    // Under a small pane's width even the shortened chip can't leave the buttons room,
    // so they wrap to a line of their own, still at the right.
    thread.update(cx, |thread, cx| {
        thread.update_state_for_test(|state| state.config_options = options, cx)
    });
    resize(240., cx);
    let footer = bounds_of("composer-footer", cx);
    let chip = bounds_of("who-answers", cx);
    let controls = bounds_of("composer-controls", cx);
    assert!(controls.top() >= chip.bottom(), "{chip:?} {controls:?}");
    assert!(
        (footer.right() - controls.right()).abs() < px(1.),
        "{footer:?} {controls:?}"
    );
}

/// A thread with its panel's foot: Context, and its account's 5-hour window as its usage.
fn open_with_meters(cx: &mut TestAppContext) -> (Entity<AgentView>, &mut VisualTestContext) {
    use agentz_protocol::accounts::{AccountStatus, StatusRead};

    let (view, cx) = open(2, false, cx);
    cx.simulate_resize(gpui::size(px(1200.), px(800.)));
    let now = crate::clock::now();
    let hour = Duration::from_secs(60 * 60);
    let accounts = first_account(Some(StatusRead {
        status: AccountStatus {
            windows: vec![LimitWindow {
                label: "5-hour".into(),
                used_percent: 37.,
                resets_at: Some(now + 2 * hour),
                length: Some(5 * hour),
            }],
            ..AccountStatus::default()
        },
        read_at: now,
    }));
    let client = view.read_with(cx, |view, _| view.client.clone());
    client.update(cx, |client, cx| {
        client.set_accounts_for_test([(AgentId::new("mock"), accounts)].into(), cx)
    });
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(vec![Entry::UserMessage("Fix the login".into())], cx);
        thread.update_state_for_test(
            |state| {
                state.usage = Some(agentz_protocol::thread::ContextUsage {
                    used: 229_000,
                    size: 1_000_000,
                })
            },
            cx,
        );
    });
    cx.run_until_parked();
    (view, cx)
}

/// Sends the panel's machine its first load sample.
fn sample_machine_load(view: &Entity<AgentView>, cx: &mut VisualTestContext) {
    let client = view.read_with(cx, |view, _| view.client.clone());
    let feed = client
        .read_with(cx, |client, _| client.machine_load_feed_for_test())
        .expect("the panel follows its machine's load");
    feed.update(cx, |feed, cx| {
        feed.set_load_for_test(
            agentz_protocol::machine_load::MachineLoad {
                cpu_utilization: Some(0.05),
                cpu_count: 8,
                available_memory_bytes: 38 << 30,
                total_memory_bytes: 62 << 30,
                used_swap_bytes: 3 << 30,
                disk_free_bytes: Some(700 << 30),
                disk_total_bytes: Some(1_536 << 30),
                ..Default::default()
            },
            cx,
        )
    })
    .expect("the feed");
    cx.run_until_parked();
}

/// The foot's Context, usage and machine load bars start at one place, and those with a
/// percentage end at one too.
#[gpui::test]
fn the_panels_meters_line_up(cx: &mut TestAppContext) {
    let (view, cx) = open_with_meters(cx);
    let context = cx
        .debug_bounds("inspector-context-track")
        .expect("the context's track");
    let first_usage = cx
        .debug_bounds("panel-usage-0-track")
        .expect("the usage's track");
    assert_eq!(
        context.left(),
        first_usage.left(),
        "{context:?} and {first_usage:?}"
    );
    assert!(first_usage.bottom() <= context.top());
    let fill = cx
        .debug_bounds("inspector-context-fill")
        .expect("the context's fill");
    assert!(fill.size.width < context.size.width * 0.3, "229k of 1M");

    // The machine's load, under the machine's name once its server sent a sample, its bars
    // starting with theirs.
    assert!(cx.debug_bounds("panel-machine-load").is_none());
    sample_machine_load(&view, cx);
    let cpu = cx
        .debug_bounds("panel-machine-load-cpu-track")
        .expect("the CPU's track");
    let disk = cx
        .debug_bounds("panel-machine-load-disk-track")
        .expect("the disk's track");
    let usage = cx
        .debug_bounds("panel-usage-0-track")
        .expect("the usage's track");
    assert!(disk.bottom() <= usage.top(), "{disk:?} and {usage:?}");
    assert_eq!(cpu.left(), usage.left(), "{cpu:?} and {usage:?}");
    assert!(cpu.top() < disk.top());
    assert_eq!(usage.right(), cpu.right(), "{usage:?} and {cpu:?}");
    assert_eq!(usage.right(), disk.right(), "{usage:?} and {disk:?}");
    // No wide gap before a percentage: its bar ends a column's gap and a "100%"'s room from
    // it (a 100 px column left ~90 px).
    let value = cx
        .debug_bounds("panel-usage-0-value")
        .expect("the usage's value");
    assert!(
        value.left() - usage.right() < px(40.),
        "{usage:?} {value:?}"
    );
}

/// Up to text size 18 the panel grows with the text to 360 px, its foot's labels and values
/// growing whole; past it the panel stays 360 px, Context's value shortens ("229k/1M") and
/// every row still fits, its bar taking what's left (`design/next-ideas`, topic 13 C).
#[gpui::test]
fn the_panel_grows_to_360_px_then_its_values_shorten(cx: &mut TestAppContext) {
    let (view, cx) = open_with_meters(cx);
    sample_machine_load(&view, cx);
    let rows = [
        "panel-usage-0",
        "panel-machine-load-cpu",
        "panel-machine-load-memory",
        "panel-machine-load-disk",
    ];
    let widths = |cx: &mut VisualTestContext| {
        rows.map(|row| {
            let label = cx
                .debug_bounds(format!("{row}-label").leak())
                .unwrap_or_else(|| panic!("{row}'s label"));
            let value = cx
                .debug_bounds(format!("{row}-value").leak())
                .unwrap_or_else(|| panic!("{row}'s value"));
            (label.size.width, value.size.width)
        })
    };
    let panel_width = |cx: &mut VisualTestContext| {
        cx.debug_bounds("thread-inspector")
            .expect("the panel")
            .size
            .width
    };
    // The window's rem follows the text size (`text_size::apply`).
    let set_text_size = |size: f32, cx: &mut VisualTestContext| {
        cx.update(|window, _| {
            window.set_rem_size(px(16. * size / 14.));
            window.refresh();
        });
        cx.run_until_parked();
    };
    let assert_fits = |cx: &mut VisualTestContext| {
        let panel = cx.debug_bounds("thread-inspector").expect("the panel");
        for row in rows {
            let label = cx
                .debug_bounds(format!("{row}-label").leak())
                .expect("the label");
            let track = cx
                .debug_bounds(format!("{row}-track").leak())
                .expect("the track");
            let value = cx
                .debug_bounds(format!("{row}-value").leak())
                .expect("the value");
            assert!(label.right() <= track.left(), "{row}: {label:?} {track:?}");
            assert!(track.size.width > px(0.), "{row}'s bar: {track:?}");
            assert!(track.right() <= value.left(), "{row}: {track:?} {value:?}");
            assert!(
                value.right() <= panel.right(),
                "{row}: {value:?} in {panel:?}"
            );
        }
    };
    let context_width = |cx: &mut VisualTestContext| {
        cx.debug_bounds("inspector-context-value")
            .expect("the context's value")
            .size
            .width
    };
    let default_widths = widths(cx);
    assert_eq!(panel_width(cx), px(280.));

    // At 18 it's 360 px, and nothing is cut or shortened: it grew with the text.
    set_text_size(18., cx);
    let scale = 18. / 14.;
    assert_eq!(panel_width(cx), px(360.));
    for (row, ((label_width, value_width), (label, value))) in rows
        .into_iter()
        .zip(default_widths.into_iter().zip(widths(cx)))
    {
        assert!(
            label >= label_width * scale - px(1.),
            "{row}'s label: {label:?}"
        );
        assert!(
            value >= value_width * scale - px(1.),
            "{row}'s value: {value:?}"
        );
    }
    assert_fits(cx);
    let context_at_18 = context_width(cx);

    // At 24, the largest, it stays 360 px, and Context's value grew less than its text, as it
    // shortened.
    set_text_size(24., cx);
    assert_eq!(panel_width(cx), px(360.));
    assert_fits(cx);
    let context_at_24 = context_width(cx);
    assert!(
        context_at_24 < context_at_18 * (24. / 18.) - px(1.),
        "{context_at_24:?} at 24, {context_at_18:?} at 18"
    );
}

/// The details card beside the conversation (t3code's): the machine and folder, the branch,
/// Commit, the changes against the base and the lineage (`design/thread-panel-2`). `/btw` starts a subchat with its question.
#[gpui::test]
fn the_details_card_has_the_threads_place_and_lineage(cx: &mut TestAppContext) {
    use std::cell::RefCell;

    let mut snapshot = subthreads_snapshot(&[10]);
    snapshot.git_heads = vec![(
        "/tmp/demo".into(),
        projects::GitHead {
            branch: "main".into(),
            worktree: None,
        },
    )];
    let mut subchat = thread(12, Some("side"));
    subchat.title = "A tangent".into();
    subchat.subchat = Some(projects::Subchat {
        parent: ThreadId(2),
        entries: 1,
    });
    snapshot.threads.push(subchat);
    let (view, cx) = open_parent(snapshot, cx);
    cx.simulate_resize(gpui::size(px(1200.), px(800.)));
    let client = view.read_with(cx, |view, _| view.client.clone());
    let requests: Rc<RefCell<Vec<Request>>> = Rc::default();
    client.update(cx, |client, _| {
        let requests = requests.clone();
        client.answer_for_test(move |request| {
            requests.borrow_mut().push(request.clone());
            match request {
                Request::ListBranches { .. } => Some(Response::Branches {
                    current: Some("main".into()),
                    base_ref: Some("origin/main".into()),
                    branches: ["main".into(), "fix-login".into()]
                        .into_iter()
                        .chain((2..300).map(|number| format!("old-{number}")))
                        .collect(),
                }),
                Request::SwitchBranch { .. } => Some(Response::Ok),
                Request::GitCommit { .. } => Some(Response::GitCommitted {
                    sha: "abcdef1234".into(),
                    pushed: false,
                }),
                Request::ForkSubchat { .. } => Some(Response::ThreadCreated(ThreadId(13))),
                _ => None,
            }
        });
    });
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.update_state_for_test(
            |state| {
                state.usage = Some(agentz_protocol::thread::ContextUsage {
                    used: 170_000,
                    size: 1_000_000,
                })
            },
            cx,
        )
    });
    let inspector = view
        .read_with(cx, |view, _| view.inspector.clone())
        .expect("the card");
    inspector.update(cx, |inspector, cx| {
        inspector.set_base_changes_for_test(Some("origin/main"), 12, 3, cx)
    });
    cx.run_until_parked();
    // The ended one is in Previous agents, folded until it's opened.
    assert!(cx.debug_bounds("inspector-subthread-11").is_none());
    click_on("inspector-previous", cx);

    let card = cx.debug_bounds("thread-inspector").expect("the card");
    for row in [
        "inspector-machine",
        "inspector-reveal-folder",
        "inspector-branch",
        "inspector-commit",
        "inspector-changes",
        "inspector-changes-stat",
        "inspector-lineage",
        "inspector-subthread-10",
        "inspector-subthread-stop-10",
        "inspector-subthread-11",
        "inspector-chats",
        "inspector-subchat-12",
    ] {
        let bounds = cx
            .debug_bounds(row)
            .unwrap_or_else(|| panic!("{row} is shown"));
        assert!(card.contains(&bounds.center()), "{row} is in the card");
    }
    // The card sits beside the conversation, which centers in what it leaves.
    let conversation = cx
        .debug_bounds("agent-conversation")
        .expect("the conversation");
    assert!(conversation.right() <= card.left());
    // The context's bar is in the foot, at the panel's bottom under the lineage.
    let foot = cx.debug_bounds("thread-panel-foot").expect("the foot");
    let context = cx.debug_bounds("inspector-context").expect("the context");
    assert!(foot.contains(&context.center()));
    assert!(
        cx.debug_bounds("inspector-lineage")
            .expect("the lineage")
            .bottom()
            <= foot.top()
    );
    assert!(cx.debug_bounds("inspector-new-subchat").is_none());
    // The running subthread is over the ended one; the subchat is in Chats, a section of its
    // own.
    assert!(
        cx.debug_bounds("inspector-subthread-10")
            .expect("the running one")
            .top()
            < cx.debug_bounds("inspector-subthread-11")
                .expect("the finished one")
                .top()
    );
    assert!(
        cx.debug_bounds("inspector-lineage")
            .expect("the lineage")
            .bottom()
            <= cx.debug_bounds("inspector-chats").expect("the chats").top()
    );
    // Its card shows at the row's left once the pointer stays on it (t3code's `side="left"`).
    let row = cx
        .debug_bounds("inspector-subthread-11")
        .expect("the finished subthread");
    cx.simulate_mouse_move(row.center(), None, gpui::Modifiers::none());
    assert!(cx.debug_bounds("inspector-lineage-card").is_none());
    cx.executor().advance_clock(crate::sidebar::DETAILS_DELAY);
    cx.run_until_parked();
    let card_bounds = cx
        .debug_bounds("inspector-lineage-card")
        .expect("the card beside the row");
    assert!(card_bounds.right() <= row.left() + px(1.));
    assert!((card_bounds.top() - row.top()).abs() < px(1.));
    cx.simulate_mouse_move(
        gpui::point(row.left() - px(400.), row.top() - px(200.)),
        None,
        gpui::Modifiers::none(),
    );
    cx.run_until_parked();
    assert!(cx.debug_bounds("inspector-lineage-card").is_none());

    // The branch's menu lists the branches and has the keys: Escape closes it, and the arrows
    // go through them, where Enter switches.
    click_on("inspector-branch", cx);
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("inspector-branch-menu").is_none());
    click_on("inspector-branch", cx);
    cx.simulate_keystrokes("down down enter");
    cx.run_until_parked();
    assert!(requests.borrow_mut().drain(..).any(|request| matches!(
        request,
        Request::SwitchBranch { branch, create: false, .. } if branch == "fix-login"
    )));
    // Only the rows in view are drawn, wherever the arrows go: up from the first is the last.
    click_on("inspector-branch", cx);
    assert!(cx.debug_bounds("inspector-branch-299").is_none());
    cx.simulate_keystrokes("up");
    cx.run_until_parked();
    let menu = cx.debug_bounds("inspector-branch-menu").expect("the menu");
    let last = cx.debug_bounds("inspector-branch-299").expect("the last");
    assert!(menu.contains(&last.center()), "{last:?} in {menu:?}");
    assert!(cx.debug_bounds("inspector-branch-1").is_none());
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    // A click picks one too.
    click_on("inspector-branch", cx);
    click_on("inspector-branch-1", cx);
    assert!(requests.borrow().iter().any(|request| matches!(
        request,
        Request::SwitchBranch { branch, create: false, .. } if branch == "fix-login"
    )));
    assert!(cx.debug_bounds("inspector-git-outcome").is_some());

    // Commit takes a message.
    click_on("inspector-commit", cx);
    cx.simulate_input("Fix the login");
    click_on("inspector-commit-confirm", cx);
    assert!(requests.borrow().iter().any(|request| matches!(
        request,
        Request::GitCommit { message, push: false, .. } if message == "Fix the login"
    )));

    // ⌘-click opens the lineage's threads in the thread's place, and `/btw` opens a subchat with the
    // question as a tab beside the thread (`design/panels`, topic 6 C), leaving the composer
    // empty.
    let opened = opened_threads(&view, cx);
    let in_panel = opened_in_panel(&view, cx);
    click_for_other_place("inspector-subchat-12", cx);
    click_for_other_place("inspector-subthread-10", cx);
    client.update(cx, |client, cx| client.set_online_for_test(cx));
    view.update(cx, |view, cx| {
        view.composer.update(cx, |composer, cx| {
            composer.set_text("/btw why so slow?", cx)
        });
        view.send_message(cx);
    });
    cx.run_until_parked();
    assert_eq!(*opened.borrow(), vec![ThreadId(12), ThreadId(10)]);
    assert_eq!(*in_panel.borrow(), vec![ThreadId(13)]);
    assert!(requests.borrow().iter().any(|request| matches!(
        request,
        Request::ForkSubchat { prompt: Some(prompt), .. } if prompt == "why so slow?"
    )));
    assert!(
        !requests
            .borrow()
            .iter()
            .any(|request| matches!(request, Request::Prompt { .. }))
    );
    assert!(view.read_with(cx, |view, cx| {
        view.composer.read(cx).plain_text().is_empty()
    }));

    // One no subchat could be made for comes back to the composer, with why above it.
    client.update(cx, |client, _| client.answer_for_test(|_| None));
    view.update(cx, |view, cx| {
        view.composer.update(cx, |composer, cx| {
            composer.set_text("/btw and why now?", cx)
        });
        view.send_message(cx);
    });
    cx.run_until_parked();
    view.read_with(cx, |view, cx| {
        assert_eq!(view.composer.read(cx).plain_text(), "/btw and why now?");
        assert!(view.continue_error.is_some());
    });

    // The header's button hides it, and the conversation takes the room.
    click_on("thread-header-details", cx);
    assert!(cx.debug_bounds("thread-inspector").is_none());
    let wider = cx
        .debug_bounds("agent-conversation")
        .expect("the conversation");
    assert!(wider.size.width > conversation.size.width);
}

/// A subchat in the thread's place has t3code's breadcrumb: its parent, which a click goes back
/// to, then its own title marked Subchat; it keeps its composer.
#[gpui::test]
fn a_subchats_breadcrumb_goes_back_to_its_parent(cx: &mut TestAppContext) {
    let mut snapshot = subthreads_snapshot(&[]);
    let mut subchat = thread(12, Some("side"));
    subchat.title = "A tangent".into();
    subchat.subchat = Some(projects::Subchat {
        parent: ThreadId(2),
        entries: 1,
    });
    snapshot.threads.push(subchat);
    let (view, cx) = open_in(snapshot, 12, false, cx);
    view.update(cx, |view, cx| {
        view.title = "A tangent".into();
        cx.notify();
    });
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(vec![Entry::UserMessage("What about this?".into())], cx)
    });
    cx.run_until_parked();
    for selector in [
        "thread-lineage-crumbs",
        "thread-header-parent",
        "thread-header-child-title",
        "thread-header-child-kind-Subchat",
        "composer",
    ] {
        assert!(cx.debug_bounds(selector).is_some(), "{selector} is shown");
    }
    // The "/" sits halfway between the two titles, as the project's does.
    let bounds = |selector: &'static str, cx: &mut VisualTestContext| {
        cx.debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is shown"))
    };
    let parent = bounds("thread-header-parent-label", cx);
    let slash = bounds("thread-header-crumb-slash", cx);
    let child = bounds("thread-header-title-label", cx);
    assert_eq!(
        slash.left() - parent.right(),
        child.left() - slash.right(),
        "the gaps around the slash"
    );
    let opened = opened_threads(&view, cx);
    click_on("thread-header-parent", cx);
    assert_eq!(*opened.borrow(), vec![ThreadId(2)]);
}

/// t3code's Servers: what the thread's agent left listening shows in its panel, and Stop asks
/// the server to stop it.
#[gpui::test]
fn the_panel_lists_the_servers_the_thread_started(cx: &mut TestAppContext) {
    use std::cell::RefCell;

    let mut snapshot = snapshot(Some("Fix the login"));
    snapshot.local_servers = vec![(
        ThreadId(2),
        projects::LocalServer {
            port: 3000,
            pid: 4242,
        },
    )];
    let (view, cx) = open_in(snapshot, 2, false, cx);
    cx.simulate_resize(gpui::size(px(1000.), px(700.)));
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(vec![Entry::UserMessage("Run the site".into())], cx)
    });
    let client = view.read_with(cx, |view, _| view.client.clone());
    let requests: Rc<RefCell<Vec<Request>>> = Rc::default();
    client.update(cx, |client, _| {
        let requests = requests.clone();
        client.answer_for_test(move |request| {
            requests.borrow_mut().push(request.clone());
            matches!(request, Request::StopLocalServer { .. }).then_some(Response::Ok)
        });
    });
    cx.run_until_parked();

    let panel = cx.debug_bounds("thread-inspector").expect("the panel");
    let row = cx
        .debug_bounds("inspector-server-0")
        .expect("the server's row");
    assert!(panel.contains(&row.center()));
    // The servers sit right under where the thread works, in a section of their own, above its
    // agents and chats.
    let servers = cx.debug_bounds("inspector-servers").expect("the servers");
    let place = cx
        .debug_bounds("panel-block-machine")
        .expect("the thread's place");
    assert!(servers.top() >= place.bottom());
    assert!(
        servers.top() - place.bottom() < px(12.),
        "{servers:?} {place:?}"
    );
    if let Some(lineage) = cx.debug_bounds("thread-panel-lineage") {
        assert!(servers.bottom() <= lineage.top() + px(1.));
    }
    let stop = cx
        .debug_bounds("inspector-server-stop-0")
        .expect("the server's Stop");
    // The scrollbar, which reaches 10 px in from the list's edge, is clear of it.
    let list = cx
        .debug_bounds("thread-panel-servers-list")
        .expect("the servers' list");
    assert!(
        stop.right() <= list.right() - px(10.),
        "{stop:?} in {list:?}"
    );
    assert!(list.right() <= panel.right(), "{list:?} in {panel:?}");
    cx.simulate_click(stop.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(
        requests
            .borrow()
            .iter()
            .any(|request| matches!(request, Request::StopLocalServer { pid: 4242 }))
    );
}

/// A subchat's row in Chats is where it's deleted: right-click, Delete…, then the same
/// question the sidebar asks.
#[gpui::test]
fn a_subchat_is_deleted_from_its_row(cx: &mut TestAppContext) {
    use std::cell::RefCell;

    let mut snapshot = subthreads_snapshot(&[10]);
    let mut subchat = thread(12, Some("side"));
    subchat.title = "A tangent".into();
    subchat.subchat = Some(projects::Subchat {
        parent: ThreadId(2),
        entries: 1,
    });
    snapshot.threads.push(subchat);
    let (view, cx) = open_parent(snapshot, cx);
    cx.simulate_resize(gpui::size(px(1200.), px(800.)));
    let client = view.read_with(cx, |view, _| view.client.clone());
    let requests: Rc<RefCell<Vec<Request>>> = Rc::default();
    client.update(cx, |client, _| {
        let requests = requests.clone();
        client.answer_for_test(move |request| {
            requests.borrow_mut().push(request.clone());
            matches!(request, Request::DeleteThread(_)).then_some(Response::Ok)
        });
    });
    cx.run_until_parked();

    let row = cx
        .debug_bounds("inspector-subchat-12")
        .expect("the subchat's row");
    cx.simulate_mouse_down(
        row.center(),
        gpui::MouseButton::Right,
        gpui::Modifiers::none(),
    );
    cx.simulate_mouse_up(
        row.center(),
        gpui::MouseButton::Right,
        gpui::Modifiers::none(),
    );
    cx.run_until_parked();
    let delete = cx.debug_bounds("MENU_ITEM-Delete…").expect("Delete…");
    cx.simulate_click(delete.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    cx.simulate_prompt_answer("Delete");
    cx.run_until_parked();
    assert!(
        requests
            .borrow()
            .iter()
            .any(|request| matches!(request, Request::DeleteThread(ThreadId(12)))),
        "{:?}",
        requests.borrow()
    );
}
