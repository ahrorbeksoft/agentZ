//! Dragging tabs along their bar, saved layouts, and tab names.

use agentz_protocol::spaces::LayoutNode;

use super::*;

#[gpui::test]
fn a_dragged_tab_slides_along_its_bar_and_stays_where_it_is_let_go(cx: &mut TestAppContext) {
    let mut state = spaces();
    let tabs = &mut state.spaces[0].tabs;
    tabs[0].name = Some("agents".to_string());
    for (tab, pane_id, name) in [(10, 12, "server"), (11, 13, "logs")] {
        tabs.push(Tab {
            id: TabId(tab),
            name: Some(name.to_string()),
            root: Node::Pane(PaneId(pane_id)),
            panes: vec![pane(pane_id, None)],
        });
    }
    let client = cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), state, cx);
        crate::machines::init_for_test(vec![client.clone()], cx);
        client
    });
    let (view, cx) = cx.add_window_view(|window, cx| SpacesView::new(window, cx));
    view.update_in(cx, |view, window, cx| view.set_visible(true, window, cx));
    cx.run_until_parked();
    let none = gpui::Modifiers::none();
    let server = cx
        .debug_bounds("workspace-tab-local-10")
        .expect("server's tab is drawn");
    let logs = cx
        .debug_bounds("workspace-tab-local-11")
        .expect("logs' tab is drawn");

    // logs, grabbed past its middle, goes left until its edge passes server's middle,
    // the pointer a little below the bar.
    cx.simulate_mouse_down(logs.center(), MouseButton::Left, none);
    let start = logs.center() - gpui::point(px(4.), px(0.));
    cx.simulate_mouse_move(start, MouseButton::Left, none);
    let grab = start.x - logs.left();
    let left = server.left() + server.size.width / 2. - px(2.);
    let pointer = gpui::point(left + grab, logs.bottom() + px(10.));
    cx.simulate_mouse_move(pointer, MouseButton::Left, none);
    cx.simulate_mouse_move(pointer, MouseButton::Left, none);
    let raised = cx.debug_bounds("raised-tab").expect("the tab is raised");
    assert_eq!(raised.top(), logs.top());
    assert!(f32::from(raised.left() - left).abs() <= 1.);
    assert_eq!(raised.size.width, logs.size.width);
    // Its place is where server was.
    let place = cx
        .debug_bounds("workspace-tab-local-11")
        .expect("its place is kept");
    assert_eq!(place.left(), server.left());

    cx.simulate_mouse_up(pointer, MouseButton::Left, none);
    cx.run_until_parked();
    assert!(cx.debug_bounds("raised-tab").is_none());
    let sent: Vec<Request> = client.read_with(cx, |client, _| {
        client
            .sent_for_test()
            .into_iter()
            .filter(|request| matches!(request, Request::Spaces(_)))
            .collect()
    });
    assert_eq!(
        sent,
        [Request::Spaces(SpaceRequest::MoveTab {
            tab: TabId(11),
            index: 1,
        })]
    );
    // It stays there while the server moves it.
    let logs = cx
        .debug_bounds("workspace-tab-local-11")
        .expect("logs' tab is drawn");
    assert_eq!(logs.left(), server.left());
}

#[gpui::test]
fn a_tab_held_at_the_end_of_a_full_bar_scrolls_it(cx: &mut TestAppContext) {
    let mut state = spaces();
    let tabs = &mut state.spaces[0].tabs;
    tabs[0].name = Some("agents".to_string());
    for id in 10..60 {
        tabs.push(Tab {
            id: TabId(id),
            name: Some(format!("tab {id}")),
            root: Node::Pane(PaneId(id + 100)),
            panes: vec![pane(id + 100, None)],
        });
    }
    let client = cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), state, cx);
        crate::machines::init_for_test(vec![client.clone()], cx);
        client
    });
    let (view, cx) = cx.add_window_view(|window, cx| SpacesView::new(window, cx));
    view.update_in(cx, |view, window, cx| view.set_visible(true, window, cx));
    cx.run_until_parked();
    let none = gpui::Modifiers::none();
    let first = cx
        .debug_bounds("workspace-tab-local-2")
        .expect("the first tab is drawn");
    let (bar, visible) = view.read_with(cx, |view, _| {
        let bar = view.tab_scroll.bounds();
        let visible = (0..view.tab_scroll.children_count())
            .filter(|index| {
                view.tab_scroll
                    .bounds_for_item(*index)
                    .is_some_and(|tab| tab.right() <= bar.right())
            })
            .count();
        (bar, visible)
    });
    assert!(
        visible < 51,
        "the tabs overflow the bar, which shows {visible}"
    );

    cx.simulate_mouse_down(first.center(), MouseButton::Left, none);
    let start = first.center() + gpui::point(px(4.), px(0.));
    cx.simulate_mouse_move(start, MouseButton::Left, none);
    let held = gpui::point(bar.right() + px(40.), first.center().y);
    cx.simulate_mouse_move(held, MouseButton::Left, none);
    let place_before = cx
        .debug_bounds("workspace-tab-local-2")
        .expect("its place is kept");
    cx.executor().advance_clock(Duration::from_millis(500));
    cx.run_until_parked();
    assert!(view.read_with(cx, |view, _| view.tab_scroll.offset().x) < px(0.));
    // The raised tab stays at the end while the tabs pass under it.
    let raised = cx.debug_bounds("raised-tab").expect("the tab is raised");
    assert!(f32::from(raised.right() - bar.right()).abs() <= 1.);
    // Its place follows it, out past the tabs shown at first.
    let place_after = cx
        .debug_bounds("workspace-tab-local-2")
        .expect("its place is kept");
    assert!(place_before.left() < bar.right());
    assert!(place_after.left() < bar.right() && place_after.right() > raised.left());

    // Let go past the window's edge, it stays there.
    cx.simulate_mouse_up(held, MouseButton::Left, none);
    cx.run_until_parked();
    let sent: Vec<Request> = client.read_with(cx, |client, _| {
        client
            .sent_for_test()
            .into_iter()
            .filter(|request| matches!(request, Request::Spaces(_)))
            .collect()
    });
    let [Request::Spaces(SpaceRequest::MoveTab { tab, index })] = sent.as_slice() else {
        panic!("one tab moves: {sent:?}");
    };
    assert_eq!(*tab, TabId(2));
    assert!(
        *index >= visible,
        "moved to {index} of the {visible} shown at first"
    );
}

#[gpui::test]
fn a_tab_saves_as_a_layout_that_the_workspaces_menu_opens(cx: &mut TestAppContext) {
    // The middle pane's shell runs npm; the bottom one was opened with claude.
    let mut state = spaces();
    let panes = &mut state.spaces[0].tabs[0].panes;
    panes[1].content = new_shell();
    panes[1].program = Some("npm".to_string());
    panes[1].command_line = Some("npm run dev".to_string());
    let requests = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), state, cx);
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
    view.update_in(cx, |view, window, cx| {
        view.set_visible(true, window, cx);
        view.focus_active(window, cx);
    });
    cx.run_until_parked();
    let saved = std::rc::Rc::new(std::cell::RefCell::new(None));
    cx.update(|_, cx| {
        let saved = saved.clone();
        cx.subscribe(&view, move |_, event: &SpacesViewEvent, _| {
            if let SpacesViewEvent::SaveLayout { root, panes, name } = event {
                let panes: Vec<(PaneId, Option<String>)> = panes
                    .iter()
                    .map(|pane| (pane.id, pane.command.clone()))
                    .collect();
                *saved.borrow_mut() = Some((root.clone(), panes, name.clone()));
            }
        })
        .detach();
    });

    cx.dispatch_action(SaveLayout);
    cx.run_until_parked();
    let (root, panes, name) = saved.borrow_mut().take().expect("Save Layout asks");
    assert_eq!(root, spaces().spaces[0].tabs[0].root);
    assert_eq!(
        panes,
        [
            (PaneId(3), None),
            (PaneId(4), Some("npm run dev".to_string())),
            (PaneId(5), Some("claude".to_string())),
        ]
    );
    assert_eq!(name, None);

    let layout = LayoutNode::of(&root, &|pane| {
        (pane == PaneId(5)).then(|| "claude".to_string())
    });
    cx.update(|_, cx| {
        AppSettingsStore::global(cx).update(cx, |store, cx| {
            store.update(
                |settings| {
                    settings.save_layout(crate::app_settings::SavedLayout {
                        name: "dev".to_string(),
                        layout: layout.clone(),
                    })
                },
                cx,
            )
        })
    });
    cx.run_until_parked();
    let menu = bounds(cx, "workspace-menu");
    cx.simulate_click(menu.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    for _ in 0..2 {
        cx.update(|window, cx| window.simulate_next_frame(cx));
        cx.run_until_parked();
    }
    // New Tab, then the layout.
    cx.dispatch_action(menu::SelectLast);
    cx.dispatch_action(menu::Confirm);
    cx.run_until_parked();
    let spaces_requests: Vec<Request> = requests
        .borrow_mut()
        .drain(..)
        .filter(|request| matches!(request, Request::Spaces(_)))
        .collect();
    assert_eq!(
        spaces_requests,
        [Request::Spaces(SpaceRequest::CreateTabFromLayout {
            space: SpaceId(1),
            layout,
        })]
    );
}

/// A tab says what's in it: its first pane's, how many others it has, and the name the user
/// gave it over that.
#[gpui::test]
fn a_tab_is_named_after_what_it_holds(cx: &mut TestAppContext) {
    let mut state = spaces();
    let named = Tab {
        name: Some("server".to_string()),
        ..state.spaces[0].tabs[0].clone()
    };
    for pane in &mut state.spaces[0].tabs[0].panes[..2] {
        pane.content = PaneContent::Empty;
    }
    let (view, _, cx) = workspace_with(state.clone(), cx);
    let title = |tab: &Tab, cx: &mut gpui::VisualTestContext| {
        view.read_with(cx, |view, cx| view.tab_title(MachineId::Local, tab, cx))
    };
    // Not after the empty ones before it.
    assert_eq!(title(&state.spaces[0].tabs[0], cx), "Claude Code");
    assert_eq!(title(&named, cx), "server");
    assert!(cx.debug_bounds("workspace-tab-local-2-others").is_some());
}

/// A tab shown by its keys, by opening it or from a search scrolls into view in a bar with more tabs than fit.
#[gpui::test]
fn the_shown_tab_scrolls_into_view(cx: &mut TestAppContext) {
    let mut state = spaces();
    for id in 10..60 {
        state.spaces[0].tabs.push(Tab {
            id: TabId(id),
            name: Some(format!("tab {id}")),
            root: Node::Pane(PaneId(id + 100)),
            panes: vec![pane(id + 100, None)],
        });
    }
    cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), state, cx);
        crate::machines::init_for_test(vec![client], cx);
    });
    let (view, cx) = cx.add_window_view(|window, cx| SpacesView::new(window, cx));
    view.update_in(cx, |view, window, cx| view.set_visible(true, window, cx));
    cx.run_until_parked();
    let bar = view.read_with(cx, |view, _| view.tab_scroll.bounds());
    let tab = TabKey {
        machine: MachineId::Local,
        tab: TabId(59),
    };
    view.update_in(cx, |view, window, cx| view.activate_tab(tab, window, cx));
    cx.run_until_parked();
    let last = cx
        .debug_bounds("workspace-tab-local-59")
        .expect("the last tab");
    assert!(last.right() <= bar.right() + px(1.), "{last:?} in {bar:?}");
    assert!(last.left() >= bar.left());
}
