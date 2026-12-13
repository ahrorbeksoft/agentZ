//! A thread dragged from the sidebar onto a composer: the composer shows where it would land
//! while it's held there, and letting go mentions it, as picking it from the @ menu does,
//! without pinning, archiving or moving it in the list.

use std::cell::RefCell;
use std::rc::Rc;

use agentz_protocol::spaces::SpacesSnapshot;
use agentz_protocol::{PromptPart, Request};
use gpui::{Modifiers, MouseButton, TestAppContext, point, px};
use projects::ThreadId;

use super::draft_tests::{active_thread, demo_snapshot, install_mock_agent};
use super::*;
use crate::server_client::ServerClient;

#[gpui::test]
fn a_thread_dropped_on_the_composer_is_mentioned(cx: &mut TestAppContext) {
    let requests: Rc<RefCell<Vec<Request>>> = Rc::default();
    let store = cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(
            MachineId::Local,
            "This Mac".into(),
            SpacesSnapshot::default(),
            cx,
        );
        let requests = requests.clone();
        client.update(cx, |client, cx| {
            client.set_online_for_test(cx);
            client.answer_for_test(move |request| {
                requests.borrow_mut().push(request.clone());
                match request {
                    Request::CreateThread { project_id, .. } => Some(
                        agentz_protocol::Response::ThreadCreated(ThreadId(7 + project_id.0)),
                    ),
                    _ => None,
                }
            });
        });
        let store = client.read(cx).projects().clone();
        crate::machines::init_for_test(vec![client], cx);
        crate::sidebar::init(cx);
        install_mock_agent(cx);
        store
    });
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    cx.simulate_resize(gpui::size(px(1400.), px(1000.)));
    store.update(cx, |store, cx| {
        store.set_snapshot(demo_snapshot(&[], &[]), cx)
    });
    cx.run_until_parked();
    // The draft in api, beside the sidebar's cards.
    assert_eq!(active_thread(&shell, cx), Some(9));
    let card = cx
        .debug_bounds("thread-card-5")
        .expect("demo's thread is in the sidebar");
    let composer = cx.debug_bounds("composer").expect("the draft's composer");
    assert!(cx.debug_bounds("composer-drop-highlight").is_none());
    requests.borrow_mut().clear();

    cx.simulate_mouse_down(card.center(), MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(
        card.center() + point(px(0.), px(4.)),
        MouseButton::Left,
        Modifiers::none(),
    );
    for _ in 0..2 {
        cx.simulate_mouse_move(composer.center(), MouseButton::Left, Modifiers::none());
    }
    assert!(
        cx.debug_bounds("composer-drop-highlight").is_some(),
        "the composer shows where it lands"
    );
    cx.simulate_mouse_up(composer.center(), MouseButton::Left, Modifiers::none());
    cx.run_until_parked();

    assert!(cx.debug_bounds("composer-drop-highlight").is_none());
    let prompt = shell.read_with(cx, |shell, cx| {
        let key = ThreadKey {
            machine: MachineId::Local,
            thread: ThreadId(9),
        };
        match shell.open_threads.get(&key).map(|open| &open.view) {
            Some(ThreadView::Agent(view)) => view.read(cx).composer_prompt_for_test(cx),
            _ => panic!("the draft's view"),
        }
    });
    assert!(
        prompt.contains(&PromptPart::Thread(ThreadId(5))),
        "{prompt:?}"
    );
    // Letting go there doesn't also move the thread in the sidebar.
    let organizing: Vec<_> = requests
        .borrow()
        .iter()
        .filter(|request| {
            matches!(
                request,
                Request::PinThread { .. }
                    | Request::UnpinThread(_)
                    | Request::ArchiveThread(_)
                    | Request::ReorderThreads { .. }
            )
        })
        .cloned()
        .collect();
    assert!(organizing.is_empty(), "{organizing:?}");
}
