//! Laying out, splitting and closing panes, and what they say about themselves.

use agentz_protocol::spaces::SpaceFolder;

use super::*;
use crate::spaces_view::panes::{new_shell, pane_folder_label};
use crate::spaces_view::requests::still_running;

#[gpui::test]
fn panes_are_laid_out_as_their_tree_says(cx: &mut TestAppContext) {
    cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), spaces(), cx);
        crate::machines::init_for_test(vec![client], cx);
    });
    let (view, cx) = cx.add_window_view(|window, cx| SpacesView::new(window, cx));
    view.update_in(cx, |view, window, cx| view.set_visible(true, window, cx));
    cx.run_until_parked();

    let bounds = |cx: &mut gpui::VisualTestContext, name: &'static str| cx.debug_bounds(name);
    let left = bounds(cx, "pane-3").expect("the left pane is drawn");
    let top = bounds(cx, "pane-4").expect("the top pane is drawn");
    let bottom = bounds(cx, "pane-5").expect("the bottom pane is drawn");
    let width = f32::from(top.right() - left.left());
    assert_close(f32::from(left.size.width) / width, 0.25);
    assert!(top.left() > left.right());
    assert_eq!(top.left(), bottom.left());
    assert_eq!(top.size.width, bottom.size.width);
    assert!(bottom.top() > top.bottom());
    let height = f32::from(bottom.bottom() - top.top());
    assert_close(f32::from(top.size.height) / height, 0.5);
    assert_eq!(left.top(), top.top());
    assert_eq!(left.bottom(), bottom.bottom());

    assert!(bounds(cx, "welcome-New Workspace…").is_none());
    assert!(bounds(cx, "no-workspaces").is_none());
    // The agent in the bottom pane is listed, and clicking it focuses its pane.
    let row = bounds(cx, "agent-row-0").expect("the agent is listed");
    assert!(bounds(cx, "agent-row-1").is_none());
    cx.simulate_click(row.center(), gpui::Modifiers::none());
    let focused = view.read_with(cx, |view, cx| view.focused_pane(cx));
    assert_eq!(
        focused,
        Some(PaneKey {
            machine: MachineId::Local,
            pane: PaneId(5),
        })
    );

    // Zoomed, the focused pane fills the tab alone. The keys reach the view past the
    // focused terminal.
    cx.simulate_keystrokes(crate::platform_keys("cmd-shift-enter", "ctrl-shift-enter"));
    cx.run_until_parked();
    assert!(bounds(cx, "pane-3").is_none());
    assert!(bounds(cx, "pane-4").is_none());
    let zoomed = bounds(cx, "pane-5").expect("the zoomed pane is drawn");
    assert_eq!(zoomed.left(), left.left());
    assert_eq!(zoomed.top(), left.top());
    assert_eq!(zoomed.right(), top.right());
    assert_eq!(zoomed.bottom(), bottom.bottom());

    // Back from zoom, the left pane is to the left of the focused one.
    cx.simulate_keystrokes(crate::platform_keys(
        "cmd-shift-enter cmd-alt-left",
        "ctrl-shift-enter ctrl-alt-left",
    ));
    cx.run_until_parked();
    let focused = view.read_with(cx, |view, cx| view.focused_pane(cx));
    assert_eq!(focused.map(|pane| pane.pane), Some(PaneId(3)));
}

#[gpui::test]
fn each_split_button_splits_its_own_way(cx: &mut TestAppContext) {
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
    cx.run_until_parked();
    let focused = view.read_with(cx, |view, cx| view.focused_pane(cx));
    assert_eq!(focused.map(|pane| pane.pane), Some(PaneId(3)));
    // A focused pane's buttons show without the pointer over it.
    view.update_in(cx, |view, window, cx| view.focus_active(window, cx));
    cx.run_until_parked();
    let spaces_requests = || {
        requests
            .borrow_mut()
            .drain(..)
            .filter(|request| matches!(request, Request::Spaces(_)))
            .collect::<Vec<_>>()
    };

    for (button, direction) in [
        ("pane-split-right-3", Direction::Horizontal),
        ("pane-split-down-3", Direction::Vertical),
    ] {
        let bounds = cx
            .debug_bounds(button)
            .expect("the focused pane has the button");
        cx.simulate_click(bounds.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        // A popover menu takes focus two frames after it opens.
        for _ in 0..2 {
            cx.update(|window, cx| window.simulate_next_frame(cx));
            cx.run_until_parked();
        }
        // The menu's first entry is Shell.
        cx.dispatch_action(menu::SelectFirst);
        cx.dispatch_action(menu::Confirm);
        cx.run_until_parked();
        assert_eq!(
            spaces_requests(),
            [Request::Spaces(SpaceRequest::SplitPane {
                pane: PaneId(3),
                direction,
                content: new_shell(),
            })]
        );
    }
}

#[gpui::test]
fn a_new_thread_in_a_pane_works_where_the_pane_is(cx: &mut TestAppContext) {
    // A shell that went to src, the agent in /tmp/demo, and an unknown pane.
    let mut state = spaces();
    state.spaces[0].folder = PathBuf::from("/tmp/workspace");
    let panes = &mut state.spaces[0].tabs[0].panes;
    panes[0].content = new_shell();
    panes[0].folder = Some(SpaceFolder {
        path: PathBuf::from("/tmp/workspace/src"),
        display_path: "/tmp/workspace/src".to_string(),
    });
    cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), state, cx);
        crate::machines::init_for_test(vec![client], cx);
    });
    let (view, cx) = cx.add_window_view(|window, cx| SpacesView::new(window, cx));
    let folder = |pane: u64, cx: &mut gpui::VisualTestContext| {
        view.read_with(cx, |view, cx| {
            view.pane_folder(
                PaneKey {
                    machine: MachineId::Local,
                    pane: PaneId(pane),
                },
                cx,
            )
        })
    };
    assert_eq!(folder(3, cx), Some(PathBuf::from("/tmp/workspace/src")));
    assert_eq!(folder(5, cx), Some(PathBuf::from("/tmp/demo")));
    assert_eq!(folder(4, cx), Some(PathBuf::from("/tmp/workspace")));
}

#[gpui::test]
fn closing_asks_first_only_while_something_runs(cx: &mut TestAppContext) {
    // An idle shell, a server, and Claude Code.
    let mut state = spaces();
    let panes = &mut state.spaces[0].tabs[0].panes;
    panes[0].content = new_shell();
    panes[1].content = new_shell();
    panes[1].program = Some("npm".to_string());
    panes[2].program = Some("claude".to_string());
    let client = cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), state, cx);
        crate::machines::init_for_test(vec![client.clone()], cx);
        client
    });
    let (view, cx) = cx.add_window_view(|window, cx| SpacesView::new(window, cx));
    view.update_in(cx, |view, window, cx| view.set_visible(true, window, cx));
    cx.run_until_parked();
    let sent = |cx: &mut gpui::VisualTestContext| -> Vec<Request> {
        client.read_with(cx, |client, _| {
            client
                .sent_for_test()
                .into_iter()
                .filter(|request| matches!(request, Request::Spaces(_)))
                .collect()
        })
    };
    let pane = |id: u64| PaneKey {
        machine: MachineId::Local,
        pane: PaneId(id),
    };
    let close_pane = |id: u64| Request::Spaces(SpaceRequest::ClosePane(PaneId(id)));

    view.update_in(cx, |view, window, cx| view.close_pane(pane(3), window, cx));
    cx.run_until_parked();
    assert!(!cx.has_pending_prompt());
    assert_eq!(sent(cx), [close_pane(3)]);

    // Cmd-W on Claude Code asks first, even while it only waits at its prompt.
    view.update_in(cx, |view, window, cx| view.focus_pane(pane(5), window, cx));
    cx.simulate_keystrokes(crate::platform_keys("cmd-w", "ctrl-shift-w"));
    assert_eq!(
        cx.pending_prompt(),
        Some((
            "Close “Claude Code”?".to_string(),
            "It's still running, and closing the pane ends it.".to_string()
        ))
    );
    cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();
    assert_eq!(sent(cx), [close_pane(3)]);
    cx.simulate_keystrokes(crate::platform_keys("cmd-w", "ctrl-shift-w"));
    cx.simulate_prompt_answer("Close");
    cx.run_until_parked();
    assert_eq!(sent(cx), [close_pane(3), close_pane(5)]);

    let tab = TabKey {
        machine: MachineId::Local,
        tab: TabId(2),
    };
    view.update_in(cx, |view, window, cx| view.close_tab(tab, window, cx));
    assert_eq!(
        cx.pending_prompt().map(|(_, detail)| detail),
        Some("npm and Claude Code are still running in it, and closing it ends them.".to_string())
    );
    cx.simulate_prompt_answer("Close");
    cx.run_until_parked();
    assert_eq!(
        sent(cx).last(),
        Some(&Request::Spaces(SpaceRequest::CloseTab(TabId(2))))
    );

    let space = SpaceKey {
        machine: MachineId::Local,
        space: SpaceId(1),
    };
    view.update_in(cx, |view, window, cx| view.close_space(space, window, cx));
    assert_eq!(
        cx.pending_prompt(),
        Some((
            "Close “demo”?".to_string(),
            "npm and Claude Code are still running in it, and closing it ends them. \
             Its threads stay in the Threads list."
                .to_string()
        ))
    );
    cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();
    assert_eq!(sent(cx).len(), 3);
}

#[test]
fn still_running_lists_every_program() {
    let programs =
        |names: &[&str]| -> Vec<String> { names.iter().map(|name| name.to_string()).collect() };
    assert_eq!(
        still_running(&programs(&["npm"]), "it"),
        "npm is still running in it, and closing it ends it."
    );
    assert_eq!(
        still_running(&programs(&["npm", "Codex", "Claude Code"]), "them"),
        "npm, Codex and Claude Code are still running in them, and closing them ends them."
    );
}

#[test]
fn panes_say_where_they_are_within_their_workspace() {
    let folder = |path: &str, display_path: &str| SpaceFolder {
        path: PathBuf::from(path),
        display_path: display_path.to_string(),
    };
    let mut space = spaces().spaces.remove(0);
    space.current = Some(folder("/Users/me/w/storefront", "~/w/storefront"));
    let label = |path, display| pane_folder_label(&space, &folder(path, display));
    assert_eq!(
        label("/Users/me/w/storefront", "~/w/storefront"),
        "storefront"
    );
    assert_eq!(
        label("/Users/me/w/storefront/src/app", "~/w/storefront/src/app"),
        "storefront/src/app"
    );
    assert_eq!(label("/Users/me/w/api", "~/w/api"), "~/w/api");
    // Everything is inside home, so a home workspace shows paths.
    space.current = Some(folder("/Users/me", "~"));
    let label = |path, display| pane_folder_label(&space, &folder(path, display));
    assert_eq!(label("/Users/me/docs", "~/docs"), "~/docs");
}

/// Closing the focused pane gives focus to the pane that takes its place, so the keys keep
/// working; the window was left with nothing focused.
#[gpui::test]
fn closing_the_focused_pane_focuses_the_next(cx: &mut TestAppContext) {
    let mut state = spaces();
    for pane in &mut state.spaces[0].tabs[0].panes {
        pane.content = new_shell();
    }
    let (view, client, cx) = sidebar_with(state.clone(), cx);
    let key = |id: u64| PaneKey {
        machine: MachineId::Local,
        pane: PaneId(id),
    };
    view.update_in(cx, |view, window, cx| view.focus_pane(key(3), window, cx));
    cx.run_until_parked();
    let is_focused = |id: u64, cx: &mut gpui::VisualTestContext| {
        view.update_in(cx, |view, window, cx| {
            view.panes
                .get(&key(id))
                .is_some_and(|open| open.view.focus_handle(cx).contains_focused(window, cx))
        })
    };
    assert!(is_focused(3, cx));

    // The server closes it, as Cmd-W asks.
    let tab = &mut state.spaces[0].tabs[0];
    tab.root = Node::Split {
        direction: Direction::Vertical,
        ratio: 0.5,
        first: Box::new(Node::Pane(PaneId(4))),
        second: Box::new(Node::Pane(PaneId(5))),
    };
    tab.panes.retain(|pane| pane.id != PaneId(3));
    client.update(cx, |client, cx| client.set_spaces_for_test(state, cx));
    cx.run_until_parked();
    assert_eq!(
        view.read_with(cx, |view, cx| view.focused_pane(cx)),
        Some(key(4))
    );
    assert!(is_focused(4, cx), "the pane in its place has the keys");
    // And they work: Cmd-W closes it in turn.
    cx.simulate_keystrokes(crate::platform_keys("cmd-w", "ctrl-shift-w"));
    assert_eq!(
        sent_space_requests(&client, cx),
        [Request::Spaces(SpaceRequest::ClosePane(PaneId(4)))]
    );
}

/// A border dragged from a tab's left and let go level with the title bar above the view, where
/// nothing takes a drop: it stays where it was dragged, and holds there while the server has
/// other news, until the server has moved it.
#[gpui::test]
fn a_dragged_border_stays_where_it_is_let_go(cx: &mut TestAppContext) {
    let client = cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), spaces(), cx);
        crate::machines::init_for_test(vec![client.clone()], cx);
        client
    });
    let (view, cx) = cx.add_window_view(|window, cx| UnderATitleBar {
        view: cx.new(|cx| SpacesView::new(window, cx)),
    });
    let view = view.read_with(cx, |window, _| window.view.clone());
    view.update_in(cx, |view, window, cx| view.set_visible(true, window, cx));
    cx.run_until_parked();

    let width = |cx: &mut gpui::VisualTestContext| {
        f32::from(cx.debug_bounds("pane-3").expect("the left pane").size.width)
    };
    let before = width(cx);
    let border = cx
        .debug_bounds("pane-divider-")
        .expect("the border between the left pane and the rest")
        .center();
    let none = gpui::Modifiers::none();
    cx.simulate_mouse_down(border, MouseButton::Left, none);
    let held = gpui::point(border.x + px(100.), px(10.));
    for _ in 0..3 {
        cx.simulate_mouse_move(held, MouseButton::Left, none);
    }
    cx.simulate_mouse_up(held, MouseButton::Left, none);
    cx.run_until_parked();
    let sent = client.read_with(cx, |client, _| client.sent_for_test());
    let ratio = sent
        .iter()
        .find_map(|request| match request {
            Request::Spaces(SpaceRequest::SetSplitRatio { ratio, .. }) => Some(*ratio),
            _ => None,
        })
        .expect("the server hears of it");
    let dragged = width(cx);
    assert!((dragged - before - 100.).abs() <= 3., "{before} {dragged}");

    // Something else changes on the server before it has moved the border.
    let set = |ratio: f32, name: &str, cx: &mut gpui::VisualTestContext| {
        let mut state = spaces();
        state.spaces[0].name = Some(name.to_string());
        if let Node::Split { ratio: split, .. } = &mut state.spaces[0].tabs[0].root {
            *split = ratio;
        }
        client.update(cx, |client, cx| client.set_spaces_for_test(state, cx));
        cx.run_until_parked();
    };
    set(0.25, "renamed", cx);
    assert_eq!(width(cx), dragged);
    set(ratio, "renamed", cx);
    assert_eq!(width(cx), dragged);
    // Then the server's tree is what shows.
    set(0.25, "renamed", cx);
    assert_eq!(width(cx), before);
}

/// The view under a title bar, as the shell draws it.
struct UnderATitleBar {
    view: Entity<SpacesView>,
}

impl Render for UnderATitleBar {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .size_full()
            .child(div().h(px(36.)).flex_none())
            .child(div().flex_1().min_h_0().child(self.view.clone()))
    }
}

/// In a pane narrower than its header, as on a small window, the title is cut short, and the
/// buttons aren't. Without focus the buttons are hidden, and the title keeps its place.
#[gpui::test]
fn a_narrow_panes_close_button_stays_in_it(cx: &mut TestAppContext) {
    let mut state = spaces();
    state.spaces[0].tabs[0].panes[0].program = Some("cargo-watch".to_string());
    cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), state, cx);
        crate::machines::init_for_test(vec![client], cx);
    });
    let (view, cx) = cx.add_window_view(|window, cx| SpacesView::new(window, cx));
    view.update_in(cx, |view, window, cx| view.set_visible(true, window, cx));
    cx.simulate_resize(gpui::size(px(930.), px(700.)));
    cx.run_until_parked();
    let pane = cx.debug_bounds("pane-3").expect("the left pane");
    assert!(pane.size.width < px(170.), "{pane:?}");
    let close = cx.debug_bounds("pane-close-3").expect("its ×");
    assert!(close.right() <= pane.right(), "{close:?} in {pane:?}");

    let title = |cx: &mut gpui::VisualTestContext| {
        cx.debug_bounds("pane-title-3")
            .expect("its title")
            .size
            .width
    };
    let focused = title(cx);
    let other = PaneKey {
        machine: MachineId::Local,
        pane: PaneId(4),
    };
    view.update_in(cx, |view, window, cx| view.focus_pane(other, window, cx));
    cx.run_until_parked();
    assert!(title(cx) > focused);
}
