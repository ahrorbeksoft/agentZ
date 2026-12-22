//! Where something opened goes (`design/small-and-wide`, topic 22 C): the pane that has it,
//! wherever it is, the empty pane in focus, or a tab of its own.

use super::*;
use crate::machines::Machines;
use crate::server_client::MachineStatus;

/// The demo tab of thread 5, an empty pane and a shell, and a second tab of thread 7.
fn two_tabs() -> SpacesSnapshot {
    let mut state = spaces_of([
        PaneContent::Thread(projects::ThreadId(5)),
        PaneContent::Empty,
        new_shell(),
    ]);
    let mut other = pane(12, None);
    other.content = PaneContent::Thread(projects::ThreadId(7));
    state.spaces[0].tabs.push(Tab {
        id: TabId(10),
        name: None,
        root: Node::Pane(PaneId(12)),
        panes: vec![other],
    });
    state
}

fn open(view: &Entity<SpacesView>, thread: u64, cx: &mut gpui::VisualTestContext) {
    view.update_in(cx, |view, window, cx| {
        view.open_item(PaneItem::Thread(thread_key(thread)), window, cx)
    });
    cx.run_until_parked();
}

#[gpui::test]
fn a_thread_with_a_pane_gets_the_focus_there(cx: &mut TestAppContext) {
    let (view, client, cx) = workspace_with(two_tabs(), cx);
    add_threads(&client, cx);
    open(&view, 7, cx);
    assert_eq!(
        view.read_with(cx, |view, cx| view.focused_pane(cx)),
        Some(pane_key(12))
    );
    assert_eq!(
        view.read_with(cx, |view, cx| view.focused_thread(cx)),
        Some(thread_key(7))
    );
    assert!(sent_space_requests(&client, cx).is_empty());
}

/// The app starts before its workspaces are known: the first to come has the focus, or no key
/// or button that acts on the shell would do anything.
#[gpui::test]
fn the_first_workspace_to_come_gets_the_focus(cx: &mut TestAppContext) {
    let (view, client, cx) = workspace_with(SpacesSnapshot::default(), cx);
    view.update_in(cx, |view, window, cx| view.focus_active(window, cx));
    client.update(cx, |client, cx| client.set_spaces_for_test(two_tabs(), cx));
    cx.run_until_parked();
    // Its thread comes after it.
    add_threads(&client, cx);
    cx.run_until_parked();
    view.update_in(cx, |view, window, cx| {
        let pane = &view.panes[&pane_key(3)];
        assert!(pane.view.focus_handle(cx).contains_focused(window, cx));
    });
}

#[gpui::test]
fn without_a_pane_a_thread_gets_a_tab_after_the_one_shown(cx: &mut TestAppContext) {
    let (view, client, cx) = workspace_with(two_tabs(), cx);
    add_threads(&client, cx);
    let content = PaneContent::Thread(projects::ThreadId(6));
    open(&view, 6, cx);
    let in_a_tab = Request::Spaces(SpaceRequest::OpenPane {
        content: content.clone(),
        at: PanePlace::Tab {
            space: SpaceId(1),
            index: Some(1),
        },
    });
    assert_eq!(
        sent_space_requests(&client, cx),
        std::slice::from_ref(&in_a_tab)
    );

    // The empty pane takes it while it has the focus.
    view.update_in(cx, |view, window, cx| {
        view.focus_pane(pane_key(4), window, cx)
    });
    cx.run_until_parked();
    open(&view, 6, cx);
    assert_eq!(
        sent_space_requests(&client, cx),
        [
            in_a_tab,
            Request::Spaces(SpaceRequest::SetPaneContent {
                pane: PaneId(4),
                content,
            })
        ]
    );
}

/// A thread of another machine opens in the workspace on screen, by that machine's own id.
#[gpui::test]
fn a_thread_of_another_machine_opens_in_the_workspace_shown(cx: &mut TestAppContext) {
    let client = cx.update(|cx| {
        crate::init_for_test(cx);
        let client =
            ServerClient::new_for_test(MachineId::Local, "This Mac".into(), two_tabs(), cx);
        let remote = ServerClient::new_for_test(
            MachineId::Remote(1),
            "Devbox 1".into(),
            SpacesSnapshot::default(),
            cx,
        );
        for client in [&client, &remote] {
            client.update(cx, |client, cx| {
                client.set_status_for_test(MachineStatus::Online, cx)
            });
        }
        remote.update(cx, |remote, _| remote.set_machine_id(Some("devbox".into())));
        crate::machines::init_for_test(vec![client.clone(), remote], cx);
        client
    });
    let (view, cx) = cx.add_window_view(|window, cx| SpacesView::new(window, cx));
    view.update_in(cx, |view, window, cx| view.set_visible(true, window, cx));
    cx.run_until_parked();
    let thread = ThreadKey {
        machine: MachineId::Remote(1),
        thread: projects::ThreadId(6),
    };
    let item = PaneItem::Thread(thread);
    let content = cx.update(|_, cx| {
        Machines::global(cx)
            .read(cx)
            .pane_content(MachineId::Local, &item, cx)
    });
    assert!(matches!(content, Some(PaneContent::RemoteThread(_))));
    view.update_in(cx, |view, window, cx| view.open_item(item, window, cx));
    cx.run_until_parked();
    assert_eq!(
        sent_space_requests(&client, cx),
        [Request::Spaces(SpaceRequest::OpenPane {
            content: content.expect("it has a content"),
            at: PanePlace::Tab {
                space: SpaceId(1),
                index: Some(1),
            },
        })]
    );
}
