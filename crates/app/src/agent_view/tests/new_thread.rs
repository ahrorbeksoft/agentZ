//! Tests of the new thread screen: its card and panel, its headline, the worktree it plans,
//! and the agent and account it's made with.

use super::*;
use crate::thread_inspector::rows;

/// A draft picks its agent in the card, beside +. Where it will work (the machine, the
/// checkout and the branch) is in the panel at its right, as the sent thread's rows, and
/// the composer has no strip under it (`design/thread-panel`, topic 4 A;
/// `design/thread-panel-2`, topic 2 A).
#[gpui::test]
fn a_drafts_agent_is_in_the_card_and_where_it_works_in_the_panel(cx: &mut TestAppContext) {
    let mut snapshot = snapshot(Some("Fix the login"));
    snapshot.git_heads = vec![(
        "/tmp/demo".into(),
        projects::GitHead {
            branch: "main".into(),
            worktree: None,
        },
    )];
    let (_, cx) = open_in(snapshot, 1, false, cx);
    crate::agent_view::show_every_block(cx);
    cx.simulate_resize(gpui::size(px(1000.), px(700.)));
    cx.run_until_parked();
    let bounds = |selector: &'static str, cx: &mut VisualTestContext| {
        cx.debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is shown"))
    };
    let footer = bounds("composer-footer", cx);
    let agent = bounds("who-answers", cx);
    assert!(footer.contains(&agent.center()));
    assert!(agent.left() < bounds("composer-controls", cx).left());

    assert!(cx.debug_bounds("composer-strip").is_none());
    let panel = bounds("thread-inspector", cx);
    let checkout = bounds("new-thread-checkout", cx);
    let machine = bounds("new-thread-machine", cx);
    let branch = bounds("inspector-branch", cx);
    for part in [checkout, machine, branch] {
        assert!(panel.contains(&part.center()));
    }
    assert!(footer.right() < panel.left());
    // As a sent thread's rows (`design/thread-panel-2`, topic 2 A): the machine, the
    // checkout and Open in, then the branch; the terminal is the header's.
    let open_in = bounds("panel-open", cx);
    assert!(machine.bottom() <= checkout.top());
    assert!(checkout.bottom() <= open_in.top());
    assert!(open_in.bottom() <= branch.top());
    assert!(cx.debug_bounds("new-thread-branch").is_none());
    assert!(cx.debug_bounds("panel-terminal").is_none());
    click_on("inspector-branch", cx);
    assert!(cx.debug_bounds("inspector-branch-menu").is_some());
    // Its rows are as wide as the panel's, not chips.
    assert!(checkout.size.width > panel.size.width * 0.8);
    // A row that opens a picker and one that doesn't are as far in as the others: the
    // padding, a 16 px icon and the gap, which is the padding's size.
    let label = open_in.left() + rows::ROW_PADDING * 2. + px(16.);
    assert_eq!(bounds("panel-row-label-This Mac", cx).left(), label);
    assert_eq!(bounds("panel-row-label-Local", cx).left(), label);
}

/// In a small pane (one of several groups of tabs) the new thread screen shrinks its
/// headline and gaps, wraps what's under the composer, and starts at its top when it
/// doesn't fit, rather than being cut off above.
#[gpui::test]
fn the_new_thread_screen_fits_a_small_pane(cx: &mut TestAppContext) {
    // Its small window stands for a narrow pane of a desktop window.
    crate::responsive::stand_in_for_a_desktop_pane();

    let (_, cx) = open(1, false, cx);
    let bounds = |selector: &'static str, cx: &mut VisualTestContext| {
        cx.debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is shown"))
    };
    cx.simulate_resize(gpui::size(px(1000.), px(800.)));
    cx.run_until_parked();
    let roomy_gap = bounds("composer", cx).top() - bounds("new-thread-headline", cx).bottom();

    for (width, height) in [(300., 220.), (420., 300.), (330., 160.)] {
        cx.simulate_resize(gpui::size(px(width), px(height)));
        cx.run_until_parked();
        let screen = bounds("new-thread", cx);
        let headline = bounds("new-thread-headline", cx);
        assert!(
            headline.top() >= screen.top(),
            "{width}×{height}: the headline is cut off above the screen"
        );
        let controls = bounds("composer-controls", cx);
        assert!(
            controls.right() <= screen.right(),
            "{width}×{height}: the composer's controls overflow"
        );
        assert!(
            bounds("composer", cx).top() - headline.bottom() < roomy_gap,
            "{width}×{height}: the gaps shrink"
        );
    }
}

#[gpui::test]
fn a_workspaces_draft_works_in_its_folder(cx: &mut TestAppContext) {
    let (view, cx) = open(4, false, cx);
    assert!(cx.debug_bounds("thread-header-folder").is_some());
    assert!(cx.debug_bounds("new-thread-folder").is_some());
    assert!(cx.debug_bounds("new-thread-folder-menu").is_none());
    // In git, it can start in a new worktree or pasture instead.
    view.update(cx, |view, cx| {
        view.draft_git = Some(ProjectGit {
            is_repository: true,
            ..Default::default()
        });
        cx.notify();
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("new-thread-folder").is_none());
    assert!(cx.debug_bounds("new-thread-folder-menu").is_some());
}

/// The demo snapshot with a second project and a chat draft (5).
fn snapshot_with_chat() -> ProjectsSnapshot {
    let mut snapshot = snapshot(Some("Fix the login"));
    snapshot.projects.push(Project {
        share_project_skills: false,
        kept_off_skills: Vec::new(),
        id: ProjectId(2),
        path: "/tmp/api".into(),
        custom_name: None,
        icon: None,
        workspaces: Vec::new(),
        repository: None,
    });
    let mut chat = thread(5, None);
    chat.project_id = ProjectId::CHATS;
    chat.is_draft = true;
    snapshot.threads.push(chat);
    snapshot
}

/// A project's draft names its project in its headline. The name's menu, and "or start a
/// chat" under it, make the draft again in another project or as a chat.
#[gpui::test]
fn a_drafts_headline_moves_it_to_a_chat_or_another_project(cx: &mut TestAppContext) {
    use std::cell::RefCell;

    let (view, cx) = open_in(snapshot_with_chat(), 1, false, cx);
    let requests: Rc<RefCell<Vec<Request>>> = Rc::default();
    let client = view.read_with(cx, |view, _| view.client.clone());
    client.update(cx, |client, _| {
        let requests = requests.clone();
        client.answer_for_test(move |request| {
            requests.borrow_mut().push(request.clone());
            match request {
                Request::CreateThread { .. } => Some(Response::ThreadCreated(ThreadId(9))),
                _ => None,
            }
        });
    });
    let store = view.read_with(cx, |view, _| view.store.clone());
    let created_in = |project: ProjectId, requests: &RefCell<Vec<Request>>| {
        requests.borrow().iter().any(|request| {
            matches!(request, Request::CreateThread { project_id, .. } if *project_id == project)
        })
    };

    click_on("new-thread-start-chat", cx);
    assert!(created_in(ProjectId::CHATS, &requests));

    store.update(cx, |store, cx| store.set_snapshot(snapshot_with_chat(), cx));
    cx.run_until_parked();
    requests.borrow_mut().clear();
    click_on("new-thread-project", cx);
    assert!(cx.debug_bounds("MENU_ITEM-Chat").is_some());
    assert!(cx.debug_bounds("MENU_ITEM-Add Project…").is_some());
    click_on("headline-project-api", cx);
    assert!(created_in(ProjectId(2), &requests));

    // Its own project makes nothing, and is what the menu opens on.
    store.update(cx, |store, cx| store.set_snapshot(snapshot_with_chat(), cx));
    cx.run_until_parked();
    requests.borrow_mut().clear();
    click_on("new-thread-project", cx);
    click_on("headline-project-demo", cx);
    assert!(requests.borrow().is_empty());
    click_on("new-thread-project", cx);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(cx.debug_bounds("headline-project-demo").is_none());
    assert!(requests.borrow().is_empty());

    // Off, chats aren't offered.
    cx.update(|_, cx| {
        crate::app_settings::AppSettingsStore::global(cx).update(cx, |store, cx| {
            store.update(|settings| settings.chats = false, cx)
        })
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("new-thread-start-chat").is_none());
}

/// A chat asks what to talk about. It has no project to pick, no checkout or branch, and
/// its header has Chat where the project is, and no Changes or Terminal.
#[gpui::test]
fn a_chat_has_no_project_or_checkout(cx: &mut TestAppContext) {
    let (view, cx) = open_in(snapshot_with_chat(), 5, false, cx);
    assert!(cx.debug_bounds("new-thread-headline").is_some());
    assert!(cx.debug_bounds("new-thread-project").is_none());
    assert!(cx.debug_bounds("new-thread-start-chat").is_none());
    assert!(cx.debug_bounds("new-thread-checkout-menu").is_none());
    assert!(cx.debug_bounds("new-thread-branch").is_none());
    assert!(cx.debug_bounds("thread-header-chat").is_some());
    assert_eq!(
        view.read_with(cx, |view, cx| view.header_title(cx)),
        "New chat"
    );
    assert!(cx.debug_bounds("thread-header-project").is_none());
    assert!(cx.debug_bounds("thread-header-folder").is_none());
    cx.update(|window, cx| view.update(cx, |view, cx| view.toggle_terminal_drawer(window, cx)));
    assert!(view.read_with(cx, |view, _| !view.is_drawer_open));
}

/// A draft in its project's folder only plans its new worktree, from what's checked out
/// unless another branch is picked in its From list, where Fetch brings origin's new
/// ones. Local checkout drops the plan.
#[gpui::test]
fn a_new_worktree_is_planned_from_the_branch_picked(cx: &mut TestAppContext) {
    use agentz_protocol::workspace::GitBranch;
    use std::cell::RefCell;

    let (view, cx) = open(1, false, cx);
    let branch = |name: &str, is_remote: bool| GitBranch {
        name: name.into(),
        is_remote,
        is_checked_out: name == "login-fix",
    };
    let git = ProjectGit {
        is_repository: true,
        branch: Some("login-fix".into()),
        default_branch: Some("main".into()),
        has_origin: true,
        branches: vec![
            branch("login-fix", false),
            branch("main", false),
            branch("origin/main", true),
        ],
        ..Default::default()
    };
    let mut fetched = git.clone();
    fetched.branches.push(branch("origin/teammate", true));
    let requests: Rc<RefCell<Vec<Request>>> = Rc::default();
    let client = view.read_with(cx, |view, _| view.client.clone());
    client.update(cx, |client, _| {
        let requests = requests.clone();
        client.answer_for_test(move |request| {
            requests.borrow_mut().push(request.clone());
            match request {
                Request::PlanWorkspace { .. } => Some(Response::Ok),
                Request::FetchOrigin(_) => Some(Response::ProjectGit(fetched.clone())),
                _ => None,
            }
        });
    });
    view.update(cx, |view, cx| {
        view.draft_git = Some(git);
        cx.notify();
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("new-thread-base").is_none());
    let planned = |base: Option<&str>| Request::PlanWorkspace {
        thread_id: ThreadId(1),
        plan: Some(PlannedWorkspace {
            kind: WorkspaceKind::Worktree,
            base: base.map(str::to_string),
            branch: None,
        }),
    };

    click_on("new-thread-checkout-menu", cx);
    click_on("MENU_ITEM-New worktree", cx);
    assert_eq!(*requests.borrow(), vec![planned(None)]);
    let base = cx
        .debug_bounds("new-thread-base")
        .expect("From shows for the new worktree");
    let checkout = cx
        .debug_bounds("new-thread-checkout-menu")
        .expect("the checkout picker stays");
    assert!(checkout.bottom() <= base.top());

    click_on("new-thread-base", cx);
    assert!(cx.debug_bounds("branch-picker").is_some());
    assert!(cx.debug_bounds("branch-origin/teammate").is_none());
    click_on("branch-picker-fetch", cx);
    assert!(
        requests
            .borrow()
            .contains(&Request::FetchOrigin("/tmp/demo".into()))
    );
    click_on("branch-origin/teammate", cx);
    assert!(cx.debug_bounds("branch-picker").is_none());
    assert_eq!(
        requests.borrow().last(),
        Some(&planned(Some("origin/teammate")))
    );
    // The fetched branches stay for the next time it opens.
    click_on("new-thread-base", cx);
    assert!(cx.debug_bounds("branch-origin/teammate").is_some());
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();

    click_on("new-thread-checkout-menu", cx);
    click_on("MENU_ITEM-Local checkout", cx);
    assert_eq!(
        requests.borrow().last(),
        Some(&Request::PlanWorkspace {
            thread_id: ThreadId(1),
            plan: None,
        })
    );
    assert!(cx.debug_bounds("new-thread-base").is_none());
}

/// A pasture planned on another machine or in another project is fitted to what this one's
/// repository can do once that's read, and one picked here is left alone.
#[gpui::test]
fn a_carried_plan_is_fitted_to_the_repository(cx: &mut TestAppContext) {
    use agentz_protocol::workspace::{GitBranch, PastureSupport};

    let mut planned = snapshot(None);
    planned.threads[0].planned_workspace = Some(PlannedWorkspace {
        kind: WorkspaceKind::Pasture,
        base: Some("payments".into()),
        branch: None,
    });
    let (view, cx) = open_in(planned.clone(), 1, false, cx);
    let git: Rc<RefCell<ProjectGit>> = Rc::new(RefCell::new(ProjectGit {
        is_repository: true,
        branches: vec![GitBranch {
            name: "main".into(),
            is_remote: false,
            is_checked_out: true,
        }],
        pastures: PastureSupport::Unsupported("no copy-on-write here".into()),
        ..Default::default()
    }));
    let plans: Rc<RefCell<Vec<Option<PlannedWorkspace>>>> = Rc::default();
    let client = view.read_with(cx, |view, _| view.client.clone());
    client.update(cx, |client, _| {
        let (git, plans) = (git.clone(), plans.clone());
        client.answer_for_test(move |request| match request {
            Request::ProjectGit(_) => Some(Response::ProjectGit(git.borrow().clone())),
            Request::PlanWorkspace { plan, .. } => {
                plans.borrow_mut().push(plan.clone());
                Some(Response::Ok)
            }
            _ => None,
        })
    });
    let store = view.read_with(cx, |view, _| view.store.clone());
    let read = |is_carried: bool, cx: &mut VisualTestContext| {
        store.update(cx, |store, cx| store.set_snapshot(planned.clone(), cx));
        view.update(cx, |view, cx| {
            view._draft_git_load = None;
            view.has_carried_plan = is_carried;
            view.load_new_thread_git(cx);
        });
        cx.run_until_parked();
    };

    read(false, cx);
    assert!(plans.borrow().is_empty());
    read(true, cx);
    let worktree = PlannedWorkspace {
        kind: WorkspaceKind::Worktree,
        base: None,
        branch: None,
    };
    assert_eq!(*plans.borrow(), [Some(worktree)]);
    git.borrow_mut().is_repository = false;
    read(true, cx);
    assert_eq!(plans.borrow().last(), Some(&None));
}

/// While its worktree is made, the first message shows above the steps making it, and
/// messages typed meanwhile wait in the queue. A failed step offers Retry and Use Local.
#[gpui::test]
fn a_first_message_waits_for_its_new_worktree(cx: &mut TestAppContext) {
    let (view, cx) = open(1, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let client = view.read_with(cx, |view, _| view.client.clone());
    let mut setup = WorkspaceSetup::new(
        WorkspaceKind::Worktree,
        "origin/main".into(),
        "Fix the login".into(),
        false,
    );
    assert_eq!(
        setup
            .steps
            .iter()
            .map(|step| setup_step_label(&setup, &step.kind, step.state))
            .collect::<Vec<_>>(),
        ["Fetch main from origin", "Check out"]
    );
    setup.steps[0].state = SetupStepState::Done;
    setup.steps[0].took = Some(Duration::from_millis(1200));
    setup.steps[1].state = SetupStepState::Running;
    thread.update(cx, |thread, cx| {
        thread.update_state_for_test(|state| state.workspace_setup = Some(setup.clone()), cx)
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("new-thread").is_none());
    assert!(cx.debug_bounds("workspace-setup").is_some());
    assert!(cx.debug_bounds("workspace-setup-retry").is_none());
    // The second half of a double click on Send, whose place Stop took, stops nothing.
    let stop = cx.debug_bounds("stop-generation").expect("Stop").center();
    cx.simulate_event(gpui::MouseDownEvent {
        position: stop,
        button: gpui::MouseButton::Left,
        click_count: 2,
        ..Default::default()
    });
    cx.simulate_event(gpui::MouseUpEvent {
        position: stop,
        button: gpui::MouseButton::Left,
        click_count: 2,
        ..Default::default()
    });
    cx.run_until_parked();
    let stops = Request::Cancel(agentz_protocol::ConnectionId::Thread(ThreadId(1)));
    assert!(!sent(&client, cx).contains(&stops));
    click_on("stop-generation", cx);
    assert!(
        sent(&client, cx).contains(&Request::Cancel(agentz_protocol::ConnectionId::Thread(
            ThreadId(1)
        )))
    );

    let focus = view.read_with(cx, |view, cx| view.composer.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    cx.simulate_input("Then the docs");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let queued = sent(&client, cx);
    assert!(queued.iter().any(|request| matches!(request,
        Request::QueueMessage { prompt, .. } if *prompt == PromptPart::text("Then the docs"))));
    assert!(
        !queued
            .iter()
            .any(|request| matches!(request, Request::Prompt { .. }))
    );

    setup.steps[1].state = SetupStepState::Failed;
    setup.error = Some("fatal: invalid reference: origin/main".into());
    thread.update(cx, |thread, cx| {
        thread.update_state_for_test(|state| state.workspace_setup = Some(setup), cx)
    });
    cx.run_until_parked();
    click_on("workspace-setup-retry", cx);
    click_on("workspace-setup-use-local", cx);
    assert!(cx.debug_bounds("stop-generation").is_none());
    let sent = sent(&client, cx);
    assert!(sent.contains(&Request::RetryWorkspaceSetup(ThreadId(1))));
    assert!(sent.contains(&Request::UseLocal(ThreadId(1))));
}

/// The project's own setup commands are steps of the card, each named. One longer than the card
/// stays on its line, whole in its tooltip.
#[gpui::test]
fn a_new_pastures_setup_commands_are_steps_of_its_card(cx: &mut TestAppContext) {
    let (view, cx) = open(1, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let mut setup = WorkspaceSetup::new(
        WorkspaceKind::Pasture,
        "main".into(),
        "Fix the login".into(),
        false,
    );
    setup.set_commands(vec![
        "npm ci".into(),
        format!(
            "npm run build --\n  {}",
            "--workspace=packages/web ".repeat(8)
        ),
    ]);
    setup.steps[0].state = SetupStepState::Done;
    setup.steps[1].state = SetupStepState::Running;
    let labels: Vec<String> = setup
        .steps
        .iter()
        .take(2)
        .map(|step| setup_step_label(&setup, &step.kind, step.state))
        .collect();
    assert_eq!(labels, ["Copied the project", "Running npm ci"]);
    thread.update(cx, |thread, cx| {
        thread.update_state_for_test(|state| state.workspace_setup = Some(setup), cx)
    });
    cx.run_until_parked();

    let card = cx.debug_bounds("workspace-setup").expect("the card");
    let short = cx
        .debug_bounds("workspace-setup-step-label-1")
        .expect("the first command's name");
    let long = cx
        .debug_bounds("workspace-setup-step-label-2")
        .expect("the second command's name");
    assert!(short.size.width > px(0.));
    assert!(long.right() <= card.right());
    assert_eq!(long.size.height, short.size.height);

    assert!(cx.debug_bounds("workspace-setup-command").is_none());
    cx.simulate_mouse_move(long.center(), None, gpui::Modifiers::none());
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    assert!(cx.debug_bounds("workspace-setup-command").is_some());
}

/// A message waiting for its worktree is drawn as its entry will be, mentions as links and in
/// Markdown, and the entry goes on with that Markdown, so nothing moves as it takes its place.
#[gpui::test]
fn a_waiting_message_becomes_its_entry_unchanged(cx: &mut TestAppContext) {
    let (view, cx) = open(1, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let message = "Fix [@login.rs](file:///tmp/demo/login.rs):\n\n- **first** this\n- then that";
    let setup = WorkspaceSetup::new(
        WorkspaceKind::Worktree,
        "main".into(),
        message.into(),
        false,
    );
    thread.update(cx, |thread, cx| {
        thread.update_state_for_test(|state| state.workspace_setup = Some(setup), cx)
    });
    cx.run_until_parked();
    let markdown = |view: &AgentView| view.markdowns.get(&(0, 0)).cloned();
    let waiting = view
        .read_with(cx, |view, _| markdown(view))
        .expect("the message's Markdown");
    waiting.read_with(cx, |waiting, _| {
        assert_eq!(waiting.source().to_string(), message)
    });
    let bubble = cx.debug_bounds("user-bubble-0").expect("its bubble");

    thread.update(cx, |thread, cx| {
        thread.update_state_for_test(|state| state.workspace_setup = None, cx);
        thread.set_entries_for_test(vec![Entry::UserMessage(message.into())], cx);
    });
    cx.run_until_parked();
    assert!(view.read_with(cx, |view, _| markdown(view)) == Some(waiting));
    let entry = cx.debug_bounds("user-bubble-0").expect("the entry's");
    assert_eq!(entry.size, bubble.size);
    assert_eq!(entry.origin.x, bubble.origin.x);
}

/// A worktree a cleanup removed is made again on its branch before the message goes: an
/// activity row says so, and a failure offers Retry but not Use Local.
#[gpui::test]
fn a_removed_worktree_is_made_again_before_the_message(cx: &mut TestAppContext) {
    let (view, cx) = open(1, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let client = view.read_with(cx, |view, _| view.client.clone());
    let mut setup = WorkspaceSetup::remake(
        WorkspaceKind::Worktree,
        "agentz/fix-login".into(),
        "Go on".into(),
        false,
    );
    setup.steps[0].state = SetupStepState::Running;
    assert_eq!(
        setup_step_label(&setup, &setup.steps[0].kind, SetupStepState::Running),
        "Checking out agentz/fix-login"
    );
    thread.update(cx, |thread, cx| {
        thread.update_state_for_test(|state| state.workspace_setup = Some(setup.clone()), cx)
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("workspace-remake").is_some());
    assert!(cx.debug_bounds("workspace-setup").is_none());
    assert!(cx.debug_bounds("workspace-setup-retry").is_none());

    setup.steps[0].state = SetupStepState::Failed;
    setup.error = Some("fatal: 'agentz/fix-login' is already used by a worktree".into());
    thread.update(cx, |thread, cx| {
        thread.update_state_for_test(|state| state.workspace_setup = Some(setup), cx)
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("workspace-remake").is_some());
    assert!(cx.debug_bounds("workspace-setup-use-local").is_none());
    click_on("workspace-setup-retry", cx);
    assert!(sent(&client, cx).contains(&Request::RetryWorkspaceSetup(ThreadId(1))));
}

/// With two accounts, each is a cascade row of its own. Picking a model beside one makes the
/// draft again on that account, carrying the model into its first session; another checkout
/// keeps the account.
#[gpui::test]
fn the_model_picker_picks_the_new_threads_agent_and_account(cx: &mut TestAppContext) {
    use agentz_protocol::accounts::{AccountStatus, AgentAccounts, LimitWindow, StatusRead};
    use std::cell::RefCell;

    let model_options = || {
        serde_json::from_value::<Vec<acp::SessionConfigOption>>(serde_json::json!([
            {"id": "model", "name": "Model", "category": "model", "type": "select",
             "currentValue": "sonnet",
             "options": [{"value": "sonnet", "name": "Sonnet 4.6"}]},
        ]))
        .expect("options")
    };
    let (view, cx) = open(1, false, cx);
    let client = view.read_with(cx, |view, _| view.client.clone());
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.update_state_for_test(|state| state.config_options = model_options(), cx)
    });
    cx.update(|_, cx| install_agents(&client, &[("mock", "Mock"), ("other", "Other")], cx));
    cx.run_until_parked();
    click_on("who-answers", cx);
    assert!(cx.debug_bounds("picker-target-mock-1").is_some());
    assert!(cx.debug_bounds("picker-target-mock-2").is_none());
    dismiss_menu(cx);

    let mock = AgentId::new("mock");
    let mut accounts = AgentAccounts::default();
    let personal = accounts.add();
    if let Some(account) = accounts.account_mut(personal) {
        account.logged_in = Some(true);
        account.settings.known_config_options = model_options();
        account.status = Some(StatusRead {
            status: AccountStatus {
                email: Some("alex@hey.com".into()),
                plan: Some("Max 5x".into()),
                windows: vec![LimitWindow {
                    label: "5-hour".into(),
                    used_percent: 38.,
                    resets_at: None,
                    length: None,
                }],
                ..AccountStatus::default()
            },
            read_at: crate::clock::now(),
        });
    }
    let work = accounts.add();
    if let Some(account) = accounts.account_mut(work) {
        account.choices.label = Some("Work".into());
        account.logged_in = Some(true);
        account.settings.known_config_options = model_options();
    }
    let mut other_accounts = first_account(None);
    if let Some(account) = other_accounts.account_mut(AccountId(1)) {
        account.settings.known_config_options = model_options();
    }
    let requests: Rc<RefCell<Vec<Request>>> = Rc::default();
    client.update(cx, |client, cx| {
        let requests = requests.clone();
        client.answer_for_test(move |request| {
            requests.borrow_mut().push(request.clone());
            match request {
                Request::CreateThread { .. } => Some(Response::ThreadCreated(ThreadId(9))),
                Request::PlanWorkspace { .. } => Some(Response::Ok),
                _ => None,
            }
        });
        client.set_accounts_for_test(
            [
                (mock.clone(), accounts),
                (AgentId::new("other"), other_accounts),
            ]
            .into(),
            cx,
        );
    });
    cx.run_until_parked();
    let created = |account: AccountChoice,
                   workspace: WorkspaceChoice,
                   agent_id: AgentId,
                   model: &str| Request::CreateThread {
        project_id: ProjectId(1),
        agent_id,
        workspace,
        account,
        config_options: vec![("model".to_string(), model.into())],
    };

    // In the order they were added, Personal first and Work second.
    click_on("who-answers", cx);
    let on_personal = cx
        .debug_bounds("picker-target-mock-1")
        .expect("the first account is offered");
    let on_work = cx
        .debug_bounds("picker-target-mock-2")
        .expect("Work is offered");
    assert!(on_personal.top() < on_work.top());
    let work_row = on_work.center();
    cx.simulate_click(work_row, gpui::Modifiers::none());
    cx.run_until_parked();
    click_selector_for_test("picker-model-1-sonnet", cx);
    assert!(requests.borrow().contains(&created(
        AccountChoice::Account(work),
        WorkspaceChoice::Checkout,
        mock.clone(),
        "sonnet",
    )));

    // A draft on Work only plans its new worktree, and stays on Work.
    let store = view.read_with(cx, |view, _| view.store.clone());
    let mut on_work = snapshot(Some("Fix the login"));
    on_work.threads[0].account = Some(work);
    store.update(cx, |store, cx| store.set_snapshot(on_work.clone(), cx));
    cx.run_until_parked();
    requests.borrow_mut().clear();
    let worktree = WorkspaceChoice::New {
        kind: WorkspaceKind::Worktree,
        base: None,
        branch: None,
    };
    view.update(cx, |view, cx| {
        view.change_new_thread_checkout(worktree.clone(), cx)
    });
    cx.run_until_parked();
    let plan = PlannedWorkspace {
        kind: WorkspaceKind::Worktree,
        base: None,
        branch: None,
    };
    assert_eq!(
        *requests.borrow(),
        vec![Request::PlanWorkspace {
            thread_id: ThreadId(1),
            plan: Some(plan.clone()),
        }]
    );
    // The server's next snapshot carries the plan, as the optimistic copy here already does.
    on_work.threads[0].planned_workspace = Some(plan);

    // Personal's model makes the draft again with its plan, on Personal.
    requests.borrow_mut().clear();
    // The picker stays open after a pick; Escape closes it before it's opened again.
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    click_on("who-answers", cx);
    let personal_row = cx
        .debug_bounds("picker-target-mock-1")
        .expect("Personal is offered")
        .center();
    cx.simulate_click(personal_row, gpui::Modifiers::none());
    cx.run_until_parked();
    click_selector_for_test("picker-model-0-sonnet", cx);
    assert!(requests.borrow().contains(&created(
        AccountChoice::Account(personal),
        worktree.clone(),
        mock.clone(),
        "sonnet",
    )));

    // Another agent's account row picks that agent and account together.
    store.update(cx, |store, cx| store.set_snapshot(on_work, cx));
    cx.run_until_parked();
    requests.borrow_mut().clear();
    // The picker stays open after a pick; Escape closes it before it's opened again.
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    click_on("who-answers", cx);
    let other_row = cx
        .debug_bounds("picker-target-other-1")
        .expect("Other is offered")
        .center();
    cx.simulate_click(other_row, gpui::Modifiers::none());
    cx.run_until_parked();
    click_selector_for_test("picker-model-2-sonnet", cx);
    assert!(requests.borrow().contains(&created(
        AccountChoice::Account(AccountId(1)),
        worktree,
        AgentId::new("other"),
        "sonnet",
    )));
}

fn click_selector_for_test(selector: &'static str, cx: &mut VisualTestContext) {
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is shown"));
    cx.simulate_click(bounds.center(), gpui::Modifiers::none());
    cx.run_until_parked();
}

/// The cascade's rail offers one Terminal tile on a project draft (design/skills-sharing
/// topic 4 A), never one per agent; a click asks the server for a terminal thread, the
/// user's shell, which replaces the draft. A sent thread's picker has none.
#[gpui::test]
fn the_picker_offers_one_terminal(cx: &mut TestAppContext) {
    use std::cell::RefCell;
    use std::rc::Rc;

    use agentz_protocol::accounts::AccountSupport;
    use agentz_protocol::agents::{AgentListing, RegistryAgentMetadata, RegistrySnapshot};

    let (view, cx) = open(3, false, cx);
    let client = view.read_with(cx, |view, _| view.client.clone());
    cx.update(|_, cx| {
        let registry = client.read(cx).registry().clone();
        registry.update(cx, |registry, cx| {
            registry.set_snapshot(
                RegistrySnapshot {
                    agents: vec![AgentListing {
                        metadata: RegistryAgentMetadata {
                            id: AgentId::new("mock"),
                            name: "Mock".into(),
                            description: "For tests".into(),
                            version: "1.0.0".into(),
                            repository: None,
                            website: None,
                            license_url: None,
                            icon: None,
                        },
                        supports_current_platform: true,
                        install_state: InstallState::installed("1.0.0"),
                        custom_command: None,
                        accounts: Some(AccountSupport::default()),
                    }],
                    is_fetching: false,
                    fetch_error: None,
                },
                cx,
            )
        });
    });
    let created: Rc<RefCell<Vec<Request>>> = Rc::default();
    client.update(cx, |client, cx| {
        client.set_accounts_for_test([(AgentId::new("mock"), first_account(None))].into(), cx);
        let created = created.clone();
        client.answer_for_test(move |request| {
            if matches!(request, Request::CreateTerminalThread { .. }) {
                created.borrow_mut().push(request.clone());
            }
            match request {
                Request::CreateTerminalThread { .. } => Some(Response::ThreadCreated(ThreadId(9))),
                _ => None,
            }
        });
    });

    click_on("who-answers", cx);
    // One Terminal tile, not one per agent with a CLI; a click starts the user's shell.
    assert!(cx.debug_bounds("picker-terminal").is_some());
    click_on("picker-terminal", cx);
    assert!(created.borrow().iter().any(|request| matches!(
        request,
        Request::CreateTerminalThread {
            project_id: ProjectId(1),
            command,
            ..
        } if command.command.is_none()
    )));

    // A sent thread's picker is for the thread's agent only: no terminals.
    let (sent_view, cx) = open(1, false, cx);
    let sent_client = sent_view.read_with(cx, |view, _| view.client.clone());
    click_on("who-answers", cx);
    assert!(cx.debug_bounds("picker-terminal").is_none());
    assert!(
        !sent(&sent_client, cx)
            .iter()
            .any(|request| matches!(request, Request::CreateTerminalThread { .. }))
    );
}

/// An agent with no account yet (one just installed) asks for its first over the composer, in
/// place of the server's error, and its panel has no usage to wait for.
#[gpui::test]
fn an_agent_without_an_account_asks_for_one(cx: &mut TestAppContext) {
    use std::cell::RefCell;
    use std::rc::Rc;

    let (view, cx) = open(3, false, cx);
    let client = view.read_with(cx, |view, _| view.client.clone());
    let set_account = |accounts, account, cx: &mut VisualTestContext| {
        client.update(cx, |client, cx| {
            client.set_accounts_for_test([(AgentId::new("mock"), accounts)].into(), cx);
            let mut snapshot = snapshot(None);
            for thread in &mut snapshot.threads {
                thread.account = account;
            }
            client
                .projects()
                .clone()
                .update(cx, |store, cx| store.set_snapshot(snapshot, cx))
        });
        cx.run_until_parked();
    };
    cx.update(|_, cx| {
        install_agents(&client, &[("mock", "Mock")], cx);
        let registry = client.read(cx).registry().clone();
        registry.update(cx, |registry, cx| {
            let mut snapshot = (**registry).clone();
            snapshot.agents[0].accounts = Some(Default::default());
            registry.set_snapshot(snapshot, cx);
        });
        let thread = view.read(cx).thread.clone();
        thread.update(cx, |thread, cx| {
            thread.set_status_for_test(ConnectionStatus::Failed("no account".into()), cx)
        });
    });
    set_account(Default::default(), None, cx);
    let asked: Rc<RefCell<Vec<AgentId>>> = Rc::default();
    let _subscription = cx.update(|_, cx| {
        let asked = asked.clone();
        cx.subscribe(&view, move |_, event, _| {
            if let AgentViewEvent::AddAccount { agent_id } = event {
                asked.borrow_mut().push(agent_id.clone());
            }
        })
    });
    assert!(cx.debug_bounds("error-text").is_none());
    click_on("account-notice-add", cx);
    assert_eq!(*asked.borrow(), [AgentId::new("mock")]);

    // On an account, what fails is an error again.
    set_account(first_account(None), Some(AccountId(1)), cx);
    assert!(cx.debug_bounds("account-notice-add").is_none());
    assert!(cx.debug_bounds("error-text").is_some());
}
