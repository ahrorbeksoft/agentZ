//! Tabs in panes (`design/small-and-wide`, topic 23 B): the setting moves every tab into the
//! panes and back, and a pane's own bar takes the place of the one at the top.

use super::*;

/// One place with thread 5, a shell and an empty tab in it.
fn sharing() -> SpacesSnapshot {
    let mut state = spaces_of([
        PaneContent::Thread(projects::ThreadId(5)),
        new_shell(),
        PaneContent::Empty,
    ]);
    let tab = &mut state.spaces[0].tabs[0];
    tab.root = Node::Pane(PaneId(3));
    for pane in &mut tab.panes[1..] {
        pane.shares = Some(PaneId(3));
    }
    state
}

#[gpui::test]
fn the_setting_moves_tabs_into_the_panes_and_back(cx: &mut TestAppContext) {
    let mut state = spaces();
    state.spaces[0].tabs.push(Tab {
        id: TabId(10),
        name: None,
        root: Node::Pane(PaneId(12)),
        panes: vec![pane(12, None)],
    });
    let (_, client, cx) = workspace_with(state, cx);
    add_threads(&client, cx);
    assert!(cx.debug_bounds("workspace-tab-local-2").is_some());
    set_tabs_in_panes(true, cx);
    let gathered = Request::Spaces(SpaceRequest::GatherTabs {
        space: SpaceId(1),
        into: PaneId(3),
    });
    assert_eq!(
        sent_space_requests(&client, cx),
        std::slice::from_ref(&gathered)
    );

    // The server has gathered them: each pane has its bar, and there's none at the top.
    client.update(cx, |client, cx| client.set_spaces_for_test(sharing(), cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("pane-tabs-3").is_some());
    for tab in ["pane-tab-3", "pane-tab-4", "pane-tab-5", "workspace-menu"] {
        assert!(cx.debug_bounds(tab).is_some(), "{tab}");
    }
    assert!(cx.debug_bounds("new-workspace-tab").is_none());

    set_tabs_in_panes(false, cx);
    assert_eq!(
        sent_space_requests(&client, cx),
        [
            gathered,
            Request::Spaces(SpaceRequest::SpreadTabs {
                space: SpaceId(1),
                shown: vec![PaneId(3)],
            })
        ]
    );
}

/// A tab in a pane shows with a click and closes alone, and what's opened goes in after it.
#[gpui::test]
fn a_panes_tabs_show_close_and_open(cx: &mut TestAppContext) {
    let (view, client, cx) = workspace_with(sharing(), cx);
    add_threads(&client, cx);
    set_tabs_in_panes(true, cx);
    let tab = bounds(cx, "pane-tab-4");
    cx.simulate_click(tab.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(
        view.read_with(cx, |view, cx| view.focused_pane(cx)),
        Some(pane_key(4))
    );
    view.update_in(cx, |view, window, cx| {
        view.open_item(PaneItem::Thread(thread_key(6)), window, cx)
    });
    cx.run_until_parked();
    cx.dispatch_action(CloseTab);
    cx.run_until_parked();
    assert_eq!(
        sent_space_requests(&client, cx),
        [
            Request::Spaces(SpaceRequest::OpenPane {
                content: PaneContent::Thread(projects::ThreadId(6)),
                at: PanePlace::With {
                    target: PaneId(4),
                    index: Some(2),
                },
            }),
            Request::Spaces(SpaceRequest::ClosePane(PaneId(4))),
        ]
    );
}
