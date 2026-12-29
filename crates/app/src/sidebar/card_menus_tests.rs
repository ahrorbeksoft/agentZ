//! Tests of the menu a parent card's subthreads badge opens.

use gpui::{Modifiers, TestAppContext, VisualTestContext};
use projects::ThreadId;

use super::SidebarEvent;
use super::view_tests::{bounds, new_sidebar, show, subthread, thread};
use crate::machines::{MachineId, ThreadKey};

fn key(id: u64) -> ThreadKey {
    ThreadKey {
        machine: MachineId::Local,
        thread: ThreadId(id),
    }
}

fn click(selector: &'static str, cx: &mut VisualTestContext) {
    let target = bounds(cx, selector);
    cx.simulate_click(target.center(), Modifiers::none());
    cx.run_until_parked();
}

/// A parent card's badge lists its subthreads, and one picked opens it without the card's own
/// click opening the parent instead.
#[gpui::test]
fn a_subthreads_badge_opens_a_menu_of_its_subthreads(cx: &mut TestAppContext) {
    let (sidebar, store, cx) = new_sidebar(cx);
    show(
        &store,
        vec![
            thread(1, false, None),
            subthread(2, None),
            subthread(3, Some(projects::TaskEnd::Completed)),
        ],
        cx,
    );
    let opened = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    cx.update(|_, cx| {
        let opened = opened.clone();
        cx.subscribe(&sidebar, move |_, event, _| {
            if let SidebarEvent::OpenThread(key) = event {
                opened.borrow_mut().push(*key);
            }
        })
        .detach();
    });

    click("subagents-badge-1", cx);
    assert!(opened.borrow().is_empty(), "the card itself didn't open");
    assert!(cx.debug_bounds("MENU_ITEM-Thread 2").is_some());
    assert!(cx.debug_bounds("MENU_ITEM-Thread 3").is_some());

    click("MENU_ITEM-Thread 3", cx);
    assert_eq!(*opened.borrow(), vec![key(3)]);
}
