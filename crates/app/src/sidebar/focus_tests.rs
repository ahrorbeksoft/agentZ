//! Where the sidebar's fields give the keys back: a rename as it ends, which Escape takes
//! back, and the search as Escape leaves it empty.

use std::cell::RefCell;
use std::rc::Rc;

use agentz_protocol::Request;
use gpui::{Entity, Focusable as _, VisualTestContext};
use projects::ThreadId;

use super::view_tests::{new_sidebar, show, thread};
use super::{Sidebar, SidebarEvent};
use crate::machines::{MachineId, Machines, ThreadKey};

/// Counts the sidebar's asks to give the keys back to the main area.
fn count_focus_main(sidebar: &Entity<Sidebar>, cx: &mut VisualTestContext) -> Rc<RefCell<usize>> {
    let count = Rc::new(RefCell::new(0));
    cx.update(|_, cx| {
        let count = count.clone();
        cx.subscribe(sidebar, move |_, event: &SidebarEvent, _| {
            if let SidebarEvent::FocusMain = event {
                *count.borrow_mut() += 1;
            }
        })
        .detach();
    });
    count
}

/// The titles renames sent, oldest first.
fn renames(cx: &mut VisualTestContext) -> Vec<String> {
    cx.update(|_, cx| {
        Machines::global(cx)
            .read(cx)
            .client(MachineId::Local, cx)
            .map(|client| client.read(cx).sent_for_test())
            .unwrap_or_default()
    })
    .into_iter()
    .filter_map(|request| match request {
        Request::RenameThread { title, .. } => Some(title),
        _ => None,
    })
    .collect()
}

fn start_renaming(sidebar: &Entity<Sidebar>, cx: &mut VisualTestContext) {
    sidebar.update_in(cx, |sidebar, window, cx| {
        let key = ThreadKey {
            machine: MachineId::Local,
            thread: ThreadId(1),
        };
        sidebar.start_renaming(key, "Thread 1".into(), window, cx)
    });
    cx.run_until_parked();
}

/// A rename sends the title as it's typed; Escape takes it back, to the automatic title the
/// thread had, and Enter keeps it. Either way the keys go back to the main area, rather than
/// the window being left with nothing focused.
#[gpui::test]
fn escape_takes_a_rename_back_and_both_keys_give_focus_back(cx: &mut gpui::TestAppContext) {
    let (sidebar, store, cx) = new_sidebar(cx);
    show(&store, vec![thread(1, false, None)], cx);
    let focus_main = count_focus_main(&sidebar, cx);

    start_renaming(&sidebar, cx);
    cx.simulate_input("Mine");
    cx.run_until_parked();
    assert_eq!(renames(cx).last().map(String::as_str), Some("Mine"));
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    // An empty title goes back to the automatic one.
    assert_eq!(renames(cx).last().map(String::as_str), Some(""));
    assert!(sidebar.read_with(cx, |sidebar, _| sidebar.renaming_thread.is_none()));
    assert_eq!(*focus_main.borrow(), 1);

    start_renaming(&sidebar, cx);
    cx.simulate_input("Kept");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(renames(cx).last().map(String::as_str), Some("Kept"));
    assert_eq!(*focus_main.borrow(), 2);

    // Nothing typed, Escape sends nothing.
    let sent = renames(cx).len();
    start_renaming(&sidebar, cx);
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(renames(cx).len(), sent);
}

/// A thread with its own title gets that title back.
#[gpui::test]
fn escape_gives_a_custom_title_back(cx: &mut gpui::TestAppContext) {
    let (sidebar, store, cx) = new_sidebar(cx);
    let mut renamed = thread(1, false, None);
    renamed.has_custom_title = true;
    show(&store, vec![renamed], cx);
    start_renaming(&sidebar, cx);
    cx.simulate_input("Other");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(renames(cx).last().map(String::as_str), Some("Thread 1"));
}

/// Escape clears the search, then, empty, leaves it for the main area, as the Workspaces
/// search does.
#[gpui::test]
fn escape_in_an_empty_search_gives_focus_back(cx: &mut gpui::TestAppContext) {
    let (sidebar, store, cx) = new_sidebar(cx);
    show(&store, vec![thread(1, false, None)], cx);
    let focus_main = count_focus_main(&sidebar, cx);
    let search = sidebar.read_with(cx, |sidebar, _| sidebar.search.clone());
    let focus = search.read_with(cx, |search, cx| search.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    cx.simulate_input("fix");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(
        search.read_with(cx, |search, _| search.text().to_string()),
        ""
    );
    assert_eq!(*focus_main.borrow(), 0);
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(*focus_main.borrow(), 1);
}
