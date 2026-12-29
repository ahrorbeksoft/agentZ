//! Go To's Messages: what the listed threads said, searched on their machines' servers, under
//! the title matches, opening the thread with Find at the message.

use std::cell::RefCell;
use std::rc::Rc;

use agentz_protocol::message_search::{MessageMatch, MessageSearch};
use agentz_protocol::{Request, Response};
use gpui::TestAppContext;

use super::modal_tests::init_places;
use super::*;

/// Answers message searches with a match in thread 5, noting what was searched.
fn answer_searches(cx: &mut TestAppContext) -> Rc<RefCell<Vec<MessageSearch>>> {
    let searched = Rc::new(RefCell::new(Vec::new()));
    cx.update(|cx| {
        let client = Machines::local(cx);
        let searched = searched.clone();
        client.update(cx, |client, cx| {
            client.set_online_for_test(cx);
            client.answer_for_test(move |request| {
                let Request::SearchMessages(search) = request else {
                    return None;
                };
                searched.borrow_mut().push(search.clone());
                let found = search
                    .threads
                    .contains(&projects::ThreadId(5))
                    .then(|| MessageMatch {
                        thread_id: projects::ThreadId(5),
                        entry: 3,
                        from_user: true,
                        snippet: "Rotate the **session token** daily".into(),
                        written_at: Some(crate::clock::now()),
                    });
                Some(Response::MessageMatches(found.into_iter().collect()))
            });
        });
    });
    searched
}

#[gpui::test]
fn go_to_finds_what_threads_said_and_opens_find_at_it(cx: &mut TestAppContext) {
    init_places(cx);
    let searched = answer_searches(cx);
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    shell.update_in(cx, |shell, window, cx| {
        window.focus(&shell.focus_handle, cx)
    });
    cx.run_until_parked();

    cx.simulate_keystrokes("secondary-p");
    cx.simulate_input("session token");
    // The machines are asked after a pause in typing, and the foot says so meanwhile.
    assert!(cx.debug_bounds("go-to-searching").is_some());
    assert!(searched.borrow().is_empty());
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(200));
    cx.run_until_parked();
    assert_eq!(searched.borrow().len(), 1);
    assert_eq!(searched.borrow()[0].query, "session token");
    assert!(cx.debug_bounds("go-to-searching").is_none());
    assert!(cx.debug_bounds("go-to-message-0").is_some());

    // A thread its title matches isn't searched: it's listed above.
    cx.simulate_keystrokes("secondary-a backspace");
    cx.simulate_input("fix the");
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(200));
    cx.run_until_parked();
    assert!(cx.debug_bounds("go-to-Fix the login").is_some());
    assert!(cx.debug_bounds("go-to-message-0").is_none());
    assert!(searched.borrow().len() == 1);

    // Choosing the message opens its thread with Find on the query.
    cx.simulate_keystrokes("secondary-a backspace");
    cx.simulate_input("session token");
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(200));
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    shell.read_with(cx, |shell, cx| {
        assert!(shell.overlay.is_none());
        let thread = shell.active_thread.expect("a thread is open");
        assert_eq!(thread.thread.0, 5);
        let Some(OpenThread {
            view: ThreadView::Agent(view),
            ..
        }) = shell.open_threads.get(&thread)
        else {
            panic!("the thread's view is open");
        };
        let find = view.read(cx).find_query_for_test(cx);
        assert_eq!(find.as_deref(), Some("session token"));
    });
}

/// A thread listed for its project, not its title, may have said what's typed too.
#[gpui::test]
fn go_to_searches_threads_only_their_project_matches(cx: &mut TestAppContext) {
    init_places(cx);
    answer_searches(cx);
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    shell.update_in(cx, |shell, window, cx| {
        window.focus(&shell.focus_handle, cx)
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("secondary-p");
    cx.simulate_input("demo");
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(200));
    cx.run_until_parked();
    assert!(cx.debug_bounds("go-to-Fix the login").is_some());
    assert!(cx.debug_bounds("go-to-message-0").is_some());
}

/// Enter opens the thread named as typed, not one listed around it that only has the letters.
#[gpui::test]
fn go_to_puts_the_closest_title_first(cx: &mut TestAppContext) {
    init_places(cx);
    cx.update(|cx| {
        let store = Machines::local(cx).read(cx).projects().clone();
        store.update(cx, |store, cx| {
            let mut threads = store.threads().to_vec();
            for (id, title) in [(4, "Find an index"), (6, "File the taxes")] {
                let mut thread = threads[0].clone();
                thread.id = projects::ThreadId(id);
                thread.title = title.into();
                threads.push(thread);
            }
            threads.sort_by_key(|thread| thread.id.0);
            let snapshot = projects::ProjectsSnapshot {
                projects: store.projects().to_vec(),
                threads,
                ..Default::default()
            };
            store.set_snapshot(snapshot, cx);
        });
    });
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    shell.update_in(cx, |shell, window, cx| {
        window.focus(&shell.focus_handle, cx)
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("secondary-p");
    cx.simulate_input("fix");
    cx.run_until_parked();
    assert!(cx.debug_bounds("go-to-Find an index").is_some());
    assert!(cx.debug_bounds("go-to-File the taxes").is_some());
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let opened = shell.read_with(cx, |shell, _| shell.active_thread);
    assert_eq!(opened.expect("a thread is open").thread.0, 5);
}
