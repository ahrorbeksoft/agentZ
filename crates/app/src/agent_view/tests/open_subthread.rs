//! Tests of an open subthread: its breadcrumb over a conversation like any other, from its task
//! to its result, and stopping it.

use super::*;

fn work(steps: usize) -> Vec<Entry> {
    [Entry::UserMessage(
        "## Write **tests** for the checkout\n\nUse the fixtures we have.\n\nDon't change the page."
            .into(),
    )]
    .into_iter()
    .chain((0..steps).map(|step| Entry::AgentMessage(format!("Step {step}"))))
    .collect()
}

fn set_work(view: &Entity<AgentView>, steps: usize, cx: &mut VisualTestContext) {
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(work(steps), cx);
        thread.set_status_for_test(ConnectionStatus::Ready, cx);
    });
    cx.run_until_parked();
}

fn bounds(selector: &'static str, cx: &mut VisualTestContext) -> gpui::Bounds<gpui::Pixels> {
    cx.debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is shown"))
}

/// The task is the conversation's first message, folded to a line like any other from another
/// thread's agent, and an ended subthread opens at its end, where its result is, with nothing
/// over its work.
#[gpui::test]
fn an_ended_subthread_opens_at_its_last_message(cx: &mut TestAppContext) {
    let (view, cx) = open_in(subthreads_snapshot(&[]), 10, false, cx);
    set_work(&view, 2, cx);
    assert!(bounds("folded-message-0", cx).top() >= bounds("agent-conversation", cx).top());
    set_work(&view, 60, cx);
    let last_row = view.read_with(cx, |view, _| view.entry_row(60));
    let last = bounds(format!("conversation-row-{last_row}").leak(), cx);
    let conversation = bounds("agent-conversation", cx);
    assert!(last.top() >= conversation.top() && last.bottom() <= conversation.bottom());
}

/// In a tab, which has no header, the breadcrumb is a line over the conversation, at the
/// panel's width too: the parent, which a click goes to, and its own title.
#[gpui::test]
fn a_tab_has_the_breadcrumb_as_a_line(cx: &mut TestAppContext) {
    let (view, cx) = open_in(subthreads_snapshot(&[10]), 10, false, cx);
    set_work(&view, 2, cx);
    view.update(cx, |view, cx| view.show_in_panel_tab(cx));
    for width in [375., 460., 900.] {
        let view = view.clone();
        cx.update(|window, cx| window.replace_root(cx, |_, _| Column { view, width }));
        cx.run_until_parked();
        let line = bounds("thread-crumb-line", cx);
        assert_eq!(line.size.width, px(width));
        assert_eq!(line.size.height, crate::agent_view::TOOLBAR_HEIGHT);
        assert!(line.bottom() <= bounds("agent-conversation", cx).top());
        let (parent, title) = (
            bounds("thread-header-parent", cx),
            bounds("thread-header-child-title", cx),
        );
        assert!(parent.right() <= title.left(), "at {width}");
        assert!(title.right() <= line.right(), "at {width}");
    }
    let opened = opened_threads(&view, cx);
    click_on("thread-header-parent", cx);
    assert_eq!(*opened.borrow(), vec![ThreadId(2)]);
}

/// The line is every thread's in a tab: another thread's starts with its project, down to only
/// its icon in a narrow group, and its name opens its menu.
#[gpui::test]
fn another_thread_in_a_tab_has_its_project_and_menu(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    view.update(cx, |view, cx| view.show_in_panel_tab(cx));
    for (width, shows_name) in [(370., false), (390., true)] {
        let view = view.clone();
        cx.update(|window, cx| window.replace_root(cx, |_, _| Column { view, width }));
        cx.run_until_parked();
        let line = bounds("thread-crumb-line", cx);
        let (project, title) = (
            bounds("thread-header-project", cx),
            bounds("thread-header-title", cx),
        );
        assert!(line.left() < project.left() && project.right() <= title.left());
        assert!(title.right() <= line.right(), "at {width}");
        assert_eq!(
            cx.debug_bounds("thread-header-project-name").is_some(),
            shows_name,
            "at {width}"
        );
    }
    click_on("thread-header-title", cx);
    assert!(cx.debug_bounds("MENU_ITEM-Rename").is_some());
    assert!(cx.debug_bounds("MENU_ITEM-Archive").is_some());
}

/// A subthread's name opens its own menu, not its parent's: it isn't pinned, archived or
/// deleted apart from its parent, and Rename renames it.
#[gpui::test]
fn a_subthreads_menu_is_its_own(cx: &mut TestAppContext) {
    assert_own_menu(subthreads_snapshot(&[]), 10, false, cx);
}

/// A subchat's is the same, and deletes it.
#[gpui::test]
fn a_subchats_menu_is_its_own(cx: &mut TestAppContext) {
    let mut snapshot = subthreads_snapshot(&[]);
    let mut subchat = thread(12, Some("side"));
    subchat.subchat = Some(projects::Subchat {
        parent: ThreadId(2),
        entries: 1,
    });
    snapshot.threads.push(subchat);
    assert_own_menu(snapshot, 12, true, cx);
}

fn assert_own_menu(snapshot: ProjectsSnapshot, id: u64, can_delete: bool, cx: &mut TestAppContext) {
    let (view, cx) = open_in(snapshot, id, false, cx);
    set_work(&view, 2, cx);
    click_on("thread-header-title", cx);
    assert!(cx.debug_bounds("MENU_ITEM-Rename").is_some());
    assert!(cx.debug_bounds("MENU_ITEM-Copy as Markdown").is_some());
    assert!(cx.debug_bounds("MENU_ITEM-Pin").is_none());
    assert!(cx.debug_bounds("MENU_ITEM-Archive").is_none());
    assert_eq!(cx.debug_bounds("MENU_ITEM-Delete…").is_some(), can_delete);
    cx.simulate_keystrokes("escape");

    view.update_in(cx, |view, window, cx| view.start_rename(window, cx));
    cx.run_until_parked();
    view.update(cx, |view, cx| {
        view.rename_input
            .update(cx, |input, cx| input.set_text("Its new name", cx))
    });
    cx.run_until_parked();
    let sent = view.read_with(cx, |view, cx| view.client.read(cx).sent_for_test());
    assert!(
        sent.iter().any(|request| matches!(
            request,
            Request::RenameThread { thread_id, .. } if *thread_id == ThreadId(id)
        )),
        "{sent:?}"
    );
}

/// A subthread whose turn ended but not its task waits for what its agent left running (a
/// command in the background): the composer has Stop then, and Send once something's typed.
/// One that waits for a subthread of its own has Send, as its parent does.
#[gpui::test]
fn a_subthread_waiting_in_the_background_can_be_stopped(cx: &mut TestAppContext) {
    let (view, cx) = open_in(subthreads_snapshot(&[10]), 10, false, cx);
    set_work(&view, 2, cx);
    let requests = record_requests(&view, cx);
    assert!(!view.read_with(cx, |view, cx| view.thread.read(cx).is_working()));
    click("stop-generation", cx);
    assert!(
        requests
            .borrow()
            .contains(&Request::Cancel(agentz_protocol::ConnectionId::Thread(
                ThreadId(10)
            )))
    );
    view.update(cx, |view, cx| {
        view.composer
            .update(cx, |composer, cx| composer.set_text("Also this", cx))
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("stop-generation").is_none());
    view.update(cx, |view, cx| {
        view.composer
            .update(cx, |composer, cx| composer.set_text("", cx))
    });

    let mut nested = subthreads_snapshot(&[10, 11]);
    for thread in &mut nested.threads {
        if thread.id == ThreadId(11)
            && let Some(task) = thread.task.as_mut()
        {
            task.parent = ThreadId(10);
        }
    }
    let store = view.read_with(cx, |view, _| view.store.clone());
    store.update(cx, |store, cx| store.set_snapshot(nested, cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("stop-generation").is_none());
}

/// A `/btw` question whose subchat couldn't be made comes back with its mentions, before what
/// was typed meanwhile.
#[gpui::test]
fn a_failed_question_comes_back_before_what_is_typed(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    set_work(&view, 2, cx);
    let asked = [
        PromptPart::Text("/btw why is ".into()),
        PromptPart::Path("/tmp/demo/src/login.rs".into()),
        PromptPart::Text(" so slow?".into()),
    ];
    view.update(cx, |view, cx| {
        view.restore_prompt(&asked, cx);
        view.send_message(cx);
        assert_eq!(view.composer.read(cx).text(), "");
        view.type_for_test("and the footer", cx);
    });
    cx.run_until_parked();
    view.read_with(cx, |view, cx| {
        assert_eq!(
            view.composer.read(cx).plain_text(),
            "/btw why is @login.rs so slow?\n\nand the footer"
        );
        assert!(view.composer_prompt(cx).contains(&asked[1]));
        assert!(view.continue_error.is_some());
    });
}

/// A thread in a tab beside another has its `/btw` too: the question goes to a subchat, never
/// to the thread's agent, and stays in the composer when the subchat couldn't be made.
#[gpui::test]
fn a_thread_in_a_tab_starts_subchats(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    set_work(&view, 2, cx);
    view.update(cx, |view, cx| view.show_in_panel_tab(cx));
    cx.run_until_parked();
    let client = view.read_with(cx, |view, _| view.client.clone());
    let ask = |cx: &mut VisualTestContext| {
        view.update(cx, |view, cx| {
            view.composer.update(cx, |composer, cx| {
                composer.set_text("/btw why so slow?", cx)
            });
            view.send_message(cx);
        });
        cx.run_until_parked();
    };
    let typed = |cx: &mut VisualTestContext| {
        view.read_with(cx, |view, cx| view.composer.read(cx).text().to_string())
    };
    let in_panel = opened_in_panel(&view, cx);

    // The test's server isn't connected.
    ask(cx);
    assert_eq!(typed(cx), "/btw why so slow?");
    assert!(view.read_with(cx, |view, _| view.continue_error.is_some()));

    client.update(cx, |client, _| {
        client.answer_for_test(|request| {
            matches!(request, Request::ForkSubchat { .. })
                .then_some(Response::ThreadCreated(ThreadId(13)))
        })
    });
    ask(cx);
    assert_eq!(typed(cx), "");
    assert!(view.read_with(cx, |view, _| view.continue_error.is_none()));
    assert_eq!(*in_panel.borrow(), vec![ThreadId(13)]);
    let requests = sent(&client, cx);
    assert!(requests.iter().any(|request| matches!(
        request,
        Request::ForkSubchat { prompt: Some(prompt), .. } if prompt == "why so slow?"
    )));
    assert!(
        !requests
            .iter()
            .any(|request| matches!(request, Request::Prompt { .. }))
    );
}
