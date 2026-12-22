//! The sidebar's workspace rows: how they're grouped, named and detailed, and the empty state.

use agentz_protocol::spaces::SpaceFolder;

use super::*;
use crate::project_store::ThreadStatus;
use crate::sidebar::DETAILS_DELAY;
use crate::spaces_view::actions::renamed_to;
use crate::spaces_view::agents::rolled_up;
use crate::spaces_view::panes::new_shell;
use crate::spaces_view::sidebar::{GroupRole, SpaceEntry, space_entries};
use crate::spaces_view::space_details::contents_label;

#[gpui::test]
fn with_no_workspaces_the_view_lists_the_keys_to_get_going(cx: &mut TestAppContext) {
    cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(
            MachineId::Local,
            "This Mac".into(),
            SpacesSnapshot::default(),
            cx,
        );
        crate::machines::init_for_test(vec![client], cx);
    });
    let (view, cx) = cx.add_window_view(|window, cx| SpacesView::new(window, cx));
    view.update_in(cx, |view, window, cx| view.set_visible(true, window, cx));
    cx.run_until_parked();

    let new_workspace = cx
        .debug_bounds("welcome-New Workspace…")
        .expect("New Workspace is listed");
    let go_to = cx.debug_bounds("welcome-Go To…").expect("Go To is listed");
    let palette = cx
        .debug_bounds("welcome-Command Palette")
        .expect("the command palette is listed");
    let shortcuts = cx
        .debug_bounds("welcome-Shortcuts")
        .expect("the shortcuts are listed");
    assert!(new_workspace.top() < go_to.top());
    assert!(go_to.top() < palette.top());
    assert!(palette.top() < shortcuts.top());
    // The sidebar says so once, over its own button, and has no Agents section.
    assert!(cx.debug_bounds("no-workspaces").is_some());
    assert!(cx.debug_bounds("workspace-agents").is_none());

    cx.simulate_click(new_workspace.center(), gpui::Modifiers::none());
    assert!(view.read_with(cx, |view, _| view.new_space_handle.is_deployed()));
}

#[gpui::test]
fn choosing_a_folder_with_a_workspace_opens_another(cx: &mut TestAppContext) {
    let requests = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), spaces(), cx);
        let requests = requests.clone();
        client.update(cx, |client, _| {
            client.answer_for_test(move |request| {
                requests.borrow_mut().push(request.clone());
                None
            })
        });
        crate::machines::init_for_test(vec![client], cx);
    });
    let (view, cx) = cx.add_window_view(|window, cx| SpacesView::new(window, cx));
    view.update_in(cx, |view, window, cx| view.set_visible(true, window, cx));
    view.update_in(cx, |view, window, cx| {
        view.new_space_handle.show(window, cx)
    });
    cx.run_until_parked();
    // The workspace on screen is first, under Recent.
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let created: Vec<Request> = requests
        .borrow()
        .iter()
        .filter(|request| matches!(request, Request::Spaces(_)))
        .cloned()
        .collect();
    assert_eq!(
        created,
        [Request::Spaces(SpaceRequest::CreateSpace {
            folder: PathBuf::from("/tmp/demo"),
            project_id: None,
            content: new_shell(),
        })]
    );
}

#[test]
fn rolled_up_state_follows_herdr() {
    use ThreadStatus::*;
    assert_eq!(rolled_up([Working, Completed].into_iter()), Some(Completed));
    assert_eq!(
        rolled_up([Completed, PendingApproval, Working].into_iter()),
        Some(PendingApproval)
    );
    let failed = Failed(projects::TurnFailure::ConnectionLost);
    assert_eq!(
        rolled_up([Completed, failed, Working].into_iter()),
        Some(failed)
    );
    assert_eq!(rolled_up([Working].into_iter()), Some(Working));
    assert_eq!(rolled_up(std::iter::empty()), None);
}

#[gpui::test]
fn a_workspace_shows_its_current_folder_and_details_on_hover(cx: &mut TestAppContext) {
    let mut state = spaces();
    for pane in state.spaces[0].tabs[0].panes.iter_mut().take(2) {
        pane.content = new_shell();
    }
    state.spaces[0].current = Some(SpaceFolder {
        path: PathBuf::from("/tmp/other"),
        display_path: "/tmp/other".to_string(),
    });
    cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), state, cx);
        crate::machines::init_for_test(vec![client], cx);
    });
    let (view, cx) = cx.add_window_view(|window, cx| SpacesView::new(window, cx));
    view.update_in(cx, |view, window, cx| view.set_visible(true, window, cx));
    cx.run_until_parked();

    let key = SpaceKey {
        machine: MachineId::Local,
        space: SpaceId(1),
    };
    // Three panes: two terminals, and one running an agent.
    let (space, contents) = view.read_with(cx, |view, cx| {
        let space = view.space(key, cx).expect("the workspace");
        let contents = view.space_contents(MachineId::Local, &space, cx);
        (space, contents)
    });
    assert_eq!(space.label(), "other");
    assert_eq!(contents, (2, 1));

    let row = cx
        .debug_bounds("workspace-local-1")
        .expect("the workspace row is drawn");
    cx.simulate_mouse_move(row.center(), None, gpui::Modifiers::none());
    assert_eq!(view.read_with(cx, |view, _| view.details_space), None);
    cx.executor().advance_clock(DETAILS_DELAY * 2);
    cx.run_until_parked();
    assert_eq!(view.read_with(cx, |view, _| view.details_space), Some(key));

    // Over the counts, their tooltip shows instead.
    let counts = cx
        .debug_bounds("workspace-local-1-contents")
        .expect("the counts are drawn");
    cx.simulate_mouse_move(counts.center(), None, gpui::Modifiers::none());
    cx.executor().advance_clock(DETAILS_DELAY * 2);
    cx.run_until_parked();
    assert_eq!(view.read_with(cx, |view, _| view.details_space), None);
    cx.simulate_mouse_move(row.center(), None, gpui::Modifiers::none());
    cx.executor().advance_clock(DETAILS_DELAY * 2);
    cx.run_until_parked();
    assert_eq!(view.read_with(cx, |view, _| view.details_space), Some(key));

    cx.simulate_mouse_move(
        gpui::point(px(900.), px(600.)),
        None,
        gpui::Modifiers::none(),
    );
    cx.run_until_parked();
    assert_eq!(view.read_with(cx, |view, _| view.details_space), None);
}

#[test]
fn a_rename_left_as_it_started_changes_nothing() {
    assert_eq!(renamed_to("projects", "projects"), None);
    assert_eq!(renamed_to("projects", " projects "), None);
    assert_eq!(
        renamed_to("projects", "Work"),
        Some(Some("Work".to_string()))
    );
    assert_eq!(renamed_to("Work", ""), Some(None));
}

#[test]
fn contents_leave_out_what_is_zero() {
    assert_eq!(contents_label(0, 0), None);
    assert_eq!(contents_label(1, 0).as_deref(), Some("1 terminal"));
    assert_eq!(contents_label(0, 2).as_deref(), Some("2 agents"));
    assert_eq!(
        contents_label(3, 1).as_deref(),
        Some("3 terminals · 1 agent")
    );
}

#[test]
fn worktrees_sit_under_their_main_checkout_as_herdr_groups_them() {
    let space = |id: u64, name: &str| Space {
        id: SpaceId(id),
        name: Some(name.to_string()),
        ..spaces().spaces.remove(0)
    };
    // The worktree comes before its parent and another repository sits between them.
    let spaces: Vec<(MachineId, Space)> = vec![
        (MachineId::Local, space(1, "feature")),
        (MachineId::Local, space(2, "other")),
        (MachineId::Local, space(3, "main")),
        (MachineId::Local, space(4, "lonely-worktree")),
    ];
    let membership = |_: MachineId, space: &Space| match space.id.0 {
        1 => Some((PathBuf::from("/repo"), GroupRole::Child)),
        3 => Some((PathBuf::from("/repo"), GroupRole::Parent)),
        // A worktree whose main checkout has no workspace stays where it is.
        4 => Some((PathBuf::from("/elsewhere"), GroupRole::Child)),
        _ => None,
    };
    let order = |entries: Vec<SpaceEntry>| {
        entries
            .into_iter()
            .map(|entry| (entry.space.id.0, entry.child, entry.group.is_some()))
            .collect::<Vec<_>>()
    };
    let group = (MachineId::Local, PathBuf::from("/repo"));
    assert_eq!(
        order(space_entries(
            spaces.clone(),
            membership,
            &HashSet::default(),
            None
        )),
        [
            (3, None, true),
            (1, Some(true), false),
            (2, None, false),
            (4, None, false)
        ]
    );
    // Folded, only the active worktree stays under its parent.
    let collapsed = HashSet::from_iter([group]);
    assert_eq!(
        order(space_entries(spaces.clone(), membership, &collapsed, None)),
        [(3, None, true), (2, None, false), (4, None, false)]
    );
    let active = SpaceKey {
        machine: MachineId::Local,
        space: SpaceId(1),
    };
    assert_eq!(
        order(space_entries(spaces, membership, &collapsed, Some(active))),
        [
            (3, None, true),
            (1, Some(true), false),
            (2, None, false),
            (4, None, false)
        ]
    );
}
