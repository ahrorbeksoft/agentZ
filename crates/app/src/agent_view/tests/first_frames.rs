//! Tests of the first frame drawn after a change, before anything in the background has run:
//! what it shows is what stays, not something soon replaced.

use super::*;

/// The heights the conversation's rows were last drawn with. The test platform draws at the
/// end of each update, so right after one these are its first frame's.
fn row_heights(view: &Entity<AgentView>, cx: &mut VisualTestContext) -> Vec<Pixels> {
    view.read_with(cx, |view, _| {
        (0..view.rows.len())
            .filter_map(|row| view.list_state.bounds_for_item(row))
            .map(|bounds| bounds.size.height)
            .collect()
    })
}

/// Messages came up blank and grew a frame later, once their markdown had parsed in the
/// background: as a thread opened, as a message was sent and as a reply began.
#[gpui::test]
fn messages_have_their_text_in_their_first_frame(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let long = "A paragraph of the reply.\n\n".repeat(8);
    let mut entries = vec![
        Entry::UserMessage("Go\n\nand then\n\nstop".into()),
        Entry::AgentMessage(long.as_str().into()),
    ];
    for next in [
        None,
        Some(Entry::UserMessage("One\n\nTwo\n\nThree".into())),
        Some(Entry::AgentMessage("The reply\n\nbegins".into())),
    ] {
        entries.extend(next);
        view.update(cx, |view, cx| {
            view.thread.update(cx, |thread, cx| {
                thread.set_entries_for_test(entries.clone(), cx)
            })
        });
        let first = row_heights(&view, cx);
        cx.run_until_parked();
        assert!(first.len() >= entries.len(), "{first:?}");
        assert_eq!(first, row_heights(&view, cx));
    }
}

/// Shows thread `id` in a view of its own in the window, as opening it anew does, drawn once
/// and with nothing answered yet.
fn open_anew(view: &Entity<AgentView>, id: u64, cx: &mut VisualTestContext) -> Entity<AgentView> {
    let client = view.read_with(cx, |view, _| view.client.clone());
    client.update(cx, |client, _| {
        client.answer_for_test(|_| None);
        client.hold_unanswered_for_test();
    });
    cx.update(|window, cx| {
        let thread = AgentThread::shared(&client, ThreadId(id), cx);
        window.replace_root(cx, |_, cx| {
            let agent = Some(AgentId::new("mock"));
            AgentView::new(ThreadId(id), thread, "New thread".into(), agent, cx)
        })
    })
}

/// A second new thread in a folder starts with what the first was told of its repository: its
/// picker was drawn as a plain folder's, then changed once the server answered again.
#[gpui::test]
fn a_new_thread_starts_with_its_folders_repository(cx: &mut TestAppContext) {
    let (view, cx) = open(1, false, cx);
    let client = view.read_with(cx, |view, _| view.client.clone());
    client.update(cx, |client, _| {
        client.answer_for_test(|request| match request {
            Request::FolderGit(_) => Some(Response::ProjectGit(ProjectGit {
                is_repository: true,
                ..Default::default()
            })),
            _ => None,
        })
    });
    cx.update(|window, cx| {
        let thread = AgentThread::shared(&client, ThreadId(4), cx);
        window.replace_root(cx, |_, cx| {
            let agent = Some(AgentId::new("mock"));
            AgentView::new(ThreadId(4), thread, "New thread".into(), agent, cx)
        });
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("new-thread-folder-menu").is_some());

    open_anew(&view, 4, cx);
    assert!(cx.debug_bounds("new-thread-folder-menu").is_some());
    assert!(cx.debug_bounds("new-thread-folder").is_none());
}

/// The project's folder has `main` checked out.
fn snapshot_on_main() -> ProjectsSnapshot {
    let mut snapshot = snapshot(None);
    snapshot.git_heads = vec![(
        "/tmp/demo".into(),
        projects::GitHead {
            branch: "main".into(),
            worktree: None,
        },
    )];
    snapshot
}

/// The branch menu and the mention menu say that they load only once it takes a moment: what
/// they say was drawn for a frame or two each time.
#[gpui::test]
fn menus_say_they_load_only_once_slow(cx: &mut TestAppContext) {
    let (view, cx) = open_in(snapshot_on_main(), 2, false, cx);
    cx.simulate_resize(gpui::size(px(1000.), px(700.)));
    let view = open_anew(&view, 2, cx);
    let says = |selector: &'static str, cx: &mut VisualTestContext| {
        assert!(cx.debug_bounds(selector).is_none(), "{selector} at once");
        cx.executor()
            .advance_clock(crate::quick_loading::LOADING_SHOWS_AFTER);
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        assert!(cx.debug_bounds(selector).is_some(), "{selector} once slow");
    };
    let branch = cx.debug_bounds("inspector-branch").expect("the branch");
    cx.simulate_click(branch.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("inspector-branch-menu").is_some());
    says("inspector-branches-loading", cx);

    let focus = view.read_with(cx, |view, cx| view.composer.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    cx.simulate_input("@zzz");
    cx.run_until_parked();
    says("mention-menu-loading", cx);
}

/// The panel's Changes says "vs base" and "+0 −0" only of changes that were read, and a thread
/// opened again shows those last read at once.
#[gpui::test]
fn changes_show_only_what_was_read(cx: &mut TestAppContext) {
    let (view, cx) = open_in(snapshot_on_main(), 2, false, cx);
    cx.simulate_resize(gpui::size(px(1000.), px(700.)));
    cx.run_until_parked();
    let row = cx.debug_bounds("inspector-changes").expect("Changes");
    assert!(cx.debug_bounds("inspector-changes-stat").is_none());
    assert!(cx.debug_bounds("inspector-changes-base").is_none());

    let store = view.read_with(cx, |view, _| view.store.clone());
    store.update(cx, |store, _| {
        store.keep_base_changes(
            ThreadId(2),
            crate::project_store::BaseChanges {
                base_ref: Some("origin/main".into()),
                additions: 12,
                deletions: 3,
            },
        )
    });
    open_anew(&view, 2, cx);
    assert!(cx.debug_bounds("inspector-changes-stat").is_some());
    assert!(cx.debug_bounds("inspector-changes-base").is_some());
    // The row itself is as it was.
    assert_eq!(cx.debug_bounds("inspector-changes"), Some(row));
}

/// Counting a checkout's changes reads all of it, so a turn's end asks only for a Changes row
/// that's drawn: not one in a hidden panel, nor of a thread left for another. What couldn't be
/// read claims nothing.
#[gpui::test]
fn only_a_changes_row_thats_seen_asks_for_them(cx: &mut TestAppContext) {
    let mut snapshot = snapshot_on_main();
    let (view, cx) = open_in(snapshot.clone(), 2, false, cx);
    cx.simulate_resize(gpui::size(px(1000.), px(700.)));
    let client = view.read_with(cx, |view, _| view.client.clone());
    client.update(cx, |client, _| {
        client.add_capability_for_test(CAPABILITY_THREAD_DIFF);
        client.hold_unanswered_for_test();
    });
    let mut turns = 0;
    let mut asked_after_a_turn = |cx: &mut VisualTestContext| {
        let asked = |cx: &mut VisualTestContext| {
            client.read_with(cx, |client, _| {
                client
                    .sent_for_test()
                    .iter()
                    .filter(|request| matches!(request, Request::ThreadChanges { .. }))
                    .count()
            })
        };
        let before = asked(cx);
        turns += 1;
        snapshot.threads[1].completed_at =
            Some(SystemTime::UNIX_EPOCH + Duration::from_secs(1_000 * turns));
        let store = client.read_with(cx, |client, _| client.projects().clone());
        store.update(cx, |store, cx| store.set_snapshot(snapshot.clone(), cx));
        cx.run_until_parked();
        asked(cx) - before
    };
    assert_eq!(asked_after_a_turn(cx), 1);

    view.update(cx, |view, cx| view.toggle_inspector(cx));
    cx.run_until_parked();
    assert_eq!(asked_after_a_turn(cx), 0, "hidden");
    view.update(cx, |view, cx| view.toggle_inspector(cx));
    cx.run_until_parked();
    let sent = client.read_with(cx, |client, _| client.sent_for_test().len());
    assert_eq!(asked_after_a_turn(cx), 1, "shown again");
    assert!(sent > 0);

    view.update(cx, |view, cx| view.set_kept(true, cx));
    assert_eq!(asked_after_a_turn(cx), 0, "left for another thread");
}

/// A thread whose agent works is drawn at work while its conversation loads, not as an idle
/// one with Send, nor, before it has a session, as a new thread.
#[gpui::test]
fn a_working_thread_opens_at_work(cx: &mut TestAppContext) {
    let mut snapshot = snapshot(None);
    snapshot.working_threads = vec![ThreadId(1), ThreadId(2)];
    let (view, cx) = open_in(snapshot, 1, false, cx);
    for id in [1, 2] {
        open_anew(&view, id, cx);
        assert!(cx.debug_bounds("new-thread-headline").is_none(), "{id}");
        assert!(cx.debug_bounds("stop-generation").is_some(), "{id}");
        assert!(cx.debug_bounds("send-message").is_none(), "{id}");
    }
}

/// A machine that drops and is back within five seconds changes nothing in a thread
/// (`design/connections` 6 A), a new one's screen included: it gave way to an empty
/// conversation for that long.
#[gpui::test]
fn a_new_thread_stays_as_it_is_through_a_quick_drop(cx: &mut TestAppContext) {
    let (view, cx) = open(3, false, cx);
    let headline = cx.debug_bounds("new-thread-headline").expect("a new one");
    let client = view.read_with(cx, |view, _| view.client.clone());
    client.update(cx, |client, cx| {
        client.set_transport_for_test(crate::server_client::Transport::Network);
        client.drop_for_test(cx)
    });
    cx.run_until_parked();
    assert_eq!(cx.debug_bounds("new-thread-headline"), Some(headline));

    client.update(cx, |client, cx| client.set_online_for_test(cx));
    cx.run_until_parked();
    assert_eq!(cx.debug_bounds("new-thread-headline"), Some(headline));
}
