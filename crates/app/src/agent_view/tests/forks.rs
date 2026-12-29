//! Tests of a finished reply's buttons, and forking a thread and merging it back.

use super::*;

/// Each finished reply has t3code's buttons (`design/thread-timeline` topic 8 B): Copy,
/// Fork, Reply, Subchat and Read Aloud, then the time its turn ended. Reply puts it in the
/// composer as a chip.
#[gpui::test]
fn finished_replies_have_t3codes_buttons(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let (entries, turns) = two_turns();
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(entries, cx);
        thread.update_state_for_test(|state| state.finished_turns = turns, cx);
    });
    cx.run_until_parked();

    for reply in [1, 3] {
        for button in [
            "copy-reply",
            "fork-reply",
            "reply-to-reply",
            "read-aloud-reply",
        ] {
            assert!(
                cx.debug_bounds(format!("{button}-{reply}").leak())
                    .is_some(),
                "{button} under reply {reply}"
            );
        }
    }
    assert!(cx.debug_bounds("reply-footer-0").is_none());

    click_on("copy-reply-3", cx);
    let copied = cx.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(copied.as_deref(), Some("Added one."));
    let copy = cx.debug_bounds("copy-reply-3").expect("the copy button");
    cx.simulate_mouse_move(copy.center(), None, gpui::Modifiers::none());
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    assert!(cx.debug_bounds("tooltip-Copied!").is_some());
    cx.executor().advance_clock(Duration::from_secs(2));
    cx.run_until_parked();

    click_on("reply-to-reply-3", cx);
    let mentions = view.read_with(cx, |view, _| {
        view.mentions.values().cloned().collect::<Vec<_>>()
    });
    assert!(matches!(
        mentions.as_slice(),
        [Mention::Conversation { text, .. }] if text == "Added one."
    ));
}

/// A voice that fails says why over the composer, again once the first was closed, and leaving
/// the thread stops one that reads.
#[gpui::test]
fn reading_aloud_says_why_it_failed_and_stops_as_its_thread_is_left(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let is_reading =
        |cx: &mut VisualTestContext| view.read_with(cx, |view, _| view.reading_aloud.is_some());
    for _ in 0..2 {
        view.update(cx, |view, cx| {
            let failed = async { Err(anyhow::anyhow!("spd-say isn't installed")) };
            view.read_aloud_for_test(1, failed, cx)
        });
        assert!(is_reading(cx));
        cx.run_until_parked();
        assert!(!is_reading(cx));
        assert!(cx.debug_bounds("composer-error").is_some());
        click_on("dismiss-error", cx);
        assert!(cx.debug_bounds("composer-error").is_none());
    }

    view.update(cx, |view, cx| {
        view.read_aloud_for_test(1, futures::future::pending(), cx)
    });
    cx.run_until_parked();
    assert!(is_reading(cx));
    view.update(cx, |view, cx| view.set_kept(true, cx));
    assert!(!is_reading(cx));
}

/// The demo snapshot with thread 6, a fork of thread 2 from its first reply.
fn snapshot_with_fork() -> ProjectsSnapshot {
    let mut snapshot = snapshot(Some("Fix the login"));
    if let Some(source) = snapshot.threads.iter_mut().find(|thread| thread.id.0 == 2) {
        source.title = "Fix the login redirect loop".into();
    }
    let mut fork = thread(6, None);
    fork.title = "Fix the login redirect loop fork".into();
    fork.forked_from = Some(projects::ForkPoint {
        thread: ThreadId(2),
        entries: 2,
        messages: 2,
    });
    snapshot.threads.push(fork);
    snapshot
}

fn two_turns() -> (Vec<Entry>, Vec<TurnTime>) {
    let turn = |entries: std::ops::Range<usize>| TurnTime {
        entries_start: entries.start,
        entries_end: entries.end,
        duration: Duration::from_secs(52),
        agent: None,
        model: None,
        effort: None,
        model_changes: Vec::new(),
        outcome: agentz_protocol::thread::TurnOutcome::Completed,
        ended_at: None,
        failure: None,
    };
    (
        vec![
            Entry::UserMessage("The login page redirects back to itself. Fix it.".into()),
            Entry::AgentMessage("Fixed.".into()),
            Entry::UserMessage("Add a test for it".into()),
            Entry::AgentMessage("Added one.".into()),
        ],
        vec![turn(0..2), turn(2..4)],
    )
}

/// Fork from This Response sits next to Copy, and opens the fork it makes. The source has
/// a Conversation fork divider where each fork left it, and a merge back waits in its
/// composer, then marks the message that brought it.
#[gpui::test]
fn a_reply_forks_into_a_thread_that_merges_back(cx: &mut TestAppContext) {
    use agentz_protocol::thread::{HandoffMark, PendingHandoff};
    let (view, cx) = open_in(snapshot_with_fork(), 2, false, cx);
    let opened = opened_threads(&view, cx);
    let requests: Rc<RefCell<Vec<Request>>> = Rc::default();
    let client = view.read_with(cx, |view, _| view.client.clone());
    client.update(cx, |client, _| {
        let requests = requests.clone();
        client.answer_for_test(move |request| {
            requests.borrow_mut().push(request.clone());
            match request {
                Request::ForkThread { .. } => Some(Response::ThreadCreated(ThreadId(7))),
                Request::DropHandoff { .. } => Some(Response::Ok),
                _ => None,
            }
        });
    });
    let made_at = crate::clock::now();
    let merge = HandoffSource::Merge {
        fork: ThreadId(6),
        title: "Fix the login redirect loop fork".into(),
    };
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let (entries, turns) = two_turns();
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(entries, cx);
        thread.update_state_for_test(
            |state| {
                state.finished_turns = turns;
                state.handoffs.push(HandoffMark {
                    entry: 2,
                    source: merge.clone(),
                    made_at,
                });
                state.pending_handoffs.push(PendingHandoff {
                    source: merge.clone(),
                    text: "Merged back".into(),
                    messages: 2,
                    made_at,
                });
            },
            cx,
        );
    });
    cx.run_until_parked();

    assert!(cx.debug_bounds("conversation-fork-6").is_some());
    assert!(cx.debug_bounds("forked-from").is_none());
    assert!(cx.debug_bounds("thread-header-fork-source").is_none());
    assert!(cx.debug_bounds("merged-divider-2").is_some());
    assert!(cx.debug_bounds("merge-chip-6").is_some());
    assert!(cx.debug_bounds("fork-reply-3").is_some());
    let fork = cx
        .debug_bounds("fork-reply-1")
        .expect("an earlier reply forks too");
    cx.simulate_click(fork.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(requests.borrow().iter().any(|request| matches!(
        request,
        Request::ForkThread {
            thread_id: ThreadId(2),
            entry: 1,
        }
    )));
    assert_eq!(*opened.borrow(), vec![ThreadId(7)]);

    let divider = cx
        .debug_bounds("conversation-fork-6")
        .expect("the fork's divider");
    cx.simulate_click(divider.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(*opened.borrow(), vec![ThreadId(7), ThreadId(6)]);

    let drop = cx
        .debug_bounds("drop-handoff-0")
        .expect("the merge can be dropped");
    cx.simulate_click(drop.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(requests.borrow().iter().any(|request| matches!(
        request,
        Request::DropHandoff { made_at: dropped, .. } if *dropped == made_at
    )));
}

/// A fork has Forked from conversation where it left its source, and the source in its
/// header, whose Merge Back sends what happened in the fork there and opens it.
#[gpui::test]
fn a_fork_names_its_source_and_merges_back(cx: &mut TestAppContext) {
    let (view, cx) = open_in(snapshot_with_fork(), 6, false, cx);
    let opened = opened_threads(&view, cx);
    let requests: Rc<RefCell<Vec<Request>>> = Rc::default();
    let client = view.read_with(cx, |view, _| view.client.clone());
    client.update(cx, |client, _| {
        let requests = requests.clone();
        client.answer_for_test(move |request| {
            requests.borrow_mut().push(request.clone());
            matches!(request, Request::MergeBack(_)).then_some(Response::Ok)
        });
    });
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let (entries, turns) = two_turns();
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(entries, cx);
        thread.update_state_for_test(|state| state.finished_turns = turns, cx);
    });
    cx.run_until_parked();

    assert!(cx.debug_bounds("forked-from").is_some());
    assert!(cx.debug_bounds("conversation-fork-6").is_none());
    assert!(cx.debug_bounds("thread-header-fork-source").is_some());

    let divider = cx
        .debug_bounds("forked-from")
        .expect("the source's divider");
    cx.simulate_click(divider.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(*opened.borrow(), vec![ThreadId(2)]);

    view.update(cx, |view, cx| view.merge_back(cx));
    cx.run_until_parked();
    assert!(
        requests
            .borrow()
            .iter()
            .any(|request| matches!(request, Request::MergeBack(ThreadId(6))))
    );
    assert_eq!(*opened.borrow(), vec![ThreadId(2), ThreadId(2)]);
}

/// Where the turn it left from ended in work after its reply, the divider is under the reply's
/// footer, which is the source's, not between them.
#[gpui::test]
fn a_forks_divider_is_under_its_replys_footer(cx: &mut TestAppContext) {
    let mut snapshot = snapshot_with_fork();
    for thread in &mut snapshot.threads {
        if let Some(fork_point) = &mut thread.forked_from {
            fork_point.entries = 3;
        }
    }
    let (view, cx) = open_in(snapshot, 6, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let (mut entries, mut turns) = two_turns();
    entries.insert(2, work("read-readme", acp::ToolKind::Read, None));
    turns[0].entries_end = 3;
    // A turn starts after the message it answers.
    turns[1].entries_start = 4;
    turns[1].entries_end = 5;
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(entries, cx);
        thread.update_state_for_test(|state| state.finished_turns = turns, cx);
    });
    cx.run_until_parked();
    let footer = cx
        .debug_bounds("reply-footer-1")
        .expect("the reply's footer");
    let divider = cx.debug_bounds("forked-from").expect("the divider");
    let next = cx
        .debug_bounds("conversation-row-5")
        .expect("the fork's first message");
    assert!(footer.bottom() <= divider.top(), "{footer:?} {divider:?}");
    assert!(divider.bottom() <= next.top(), "{divider:?} {next:?}");
}

/// A fork with no message of its own opens on the new thread screen, the conversation it
/// carries a chip in the composer that previews what goes to the agent and can be dropped;
/// its first message brings the long conversation back.
#[gpui::test]
fn a_fresh_fork_opens_on_the_new_thread_screen_with_its_context_chip(cx: &mut TestAppContext) {
    use agentz_protocol::thread::PendingHandoff;
    let (view, cx) = open_in(snapshot_with_fork(), 6, false, cx);
    let requests: Rc<RefCell<Vec<Request>>> = Rc::default();
    let client = view.read_with(cx, |view, _| view.client.clone());
    client.update(cx, |client, _| {
        let requests = requests.clone();
        client.answer_for_test(move |request| {
            requests.borrow_mut().push(request.clone());
            matches!(request, Request::DropHandoff { .. }).then_some(Response::Ok)
        });
    });
    let made_at = crate::clock::now();
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let (mut entries, turns) = two_turns();
    entries.truncate(2);
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(entries, cx);
        thread.update_state_for_test(
            |state| {
                state.finished_turns = turns[..1].to_vec();
                state.pending_handoffs.push(PendingHandoff {
                    source: HandoffSource::Fork {
                        source: ThreadId(2),
                    },
                    text: "Context handoff: the fork's conversation".into(),
                    messages: 2,
                    made_at,
                });
            },
            cx,
        );
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("new-thread").is_some());
    assert!(cx.debug_bounds("new-thread-project").is_none());
    assert!(cx.debug_bounds("forked-from").is_none());
    // The header still names the source.
    assert!(cx.debug_bounds("thread-header-fork-source").is_some());
    let composer = cx.debug_bounds("composer").expect("the composer");
    let chip = cx
        .debug_bounds("fork-chip-2")
        .expect("the carried conversation");
    assert!(chip.bottom() <= composer.top());
    assert!(cx.debug_bounds("handoff-preview").is_none());
    // The agent can change here as in any thread that exists, through the same cascade.
    let client = view.read_with(cx, |view, _| view.client.clone());
    cx.update(|_, cx| install_agents(&client, &[("mock", "Mock")], cx));
    cx.run_until_parked();
    click_on("who-answers", cx);
    assert!(cx.debug_bounds("picker-target-mock-1").is_some());
    dismiss_menu(cx);

    cx.simulate_click(
        gpui::point(chip.left() + px(12.), chip.center().y),
        gpui::Modifiers::none(),
    );
    cx.run_until_parked();
    assert!(cx.debug_bounds("handoff-preview").is_some());

    let drop = cx
        .debug_bounds("drop-handoff-0")
        .expect("the conversation can be left behind");
    cx.simulate_click(drop.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(requests.borrow().iter().any(|request| matches!(
        request,
        Request::DropHandoff { made_at: dropped, .. } if *dropped == made_at
    )));

    // Without the chip it's still a thread of its own to start.
    thread.update(cx, |thread, cx| {
        thread.update_state_for_test(|state| state.pending_handoffs.clear(), cx)
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("new-thread").is_some());
    assert!(cx.debug_bounds("fork-chip-2").is_none());
    assert!(cx.debug_bounds("thread-header-fork-source").is_some());

    // Its first message makes it the long conversation, ending at the source's divider.
    let (entries, turns) = two_turns();
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(entries, cx);
        thread.update_state_for_test(|state| state.finished_turns = turns, cx);
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("new-thread").is_none());
    assert!(cx.debug_bounds("forked-from").is_some());
}

/// A fresh fork whose agent forked the session itself has nothing waiting to go, but its chip
/// still says what the agent knows, with nothing to drop. A click shows the conversation,
/// fetching what isn't held of it. Once the agent has lost the conversation, or the fork has
/// a message of its own, there's no chip.
#[gpui::test]
fn a_fork_of_the_agents_session_says_what_it_carries(cx: &mut TestAppContext) {
    use agentz_protocol::thread::EntryPage;

    let mut snapshot = snapshot_with_fork();
    for thread in &mut snapshot.threads {
        if thread.id == ThreadId(6) {
            thread.session_id = Some("session-1-fork".into());
        }
    }
    let (view, cx) = open_in(snapshot, 6, false, cx);
    let (mut entries, turns) = two_turns();
    entries.truncate(2);
    let (thread, client) = view.read_with(cx, |view, _| (view.thread.clone(), view.client.clone()));
    client.update(cx, |client, _| {
        let entries = entries.clone();
        client.answer_for_test(move |request| match request {
            Request::ThreadEntries {
                before,
                from: Some(from),
                ..
            } => Some(Response::ThreadEntries(EntryPage {
                start: *from,
                entries: entries[*from..*before].to_vec(),
                elided: Vec::new(),
                turns: Vec::new(),
                revision: 0,
            })),
            _ => None,
        })
    });
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(entries, cx);
        thread.hold_from_for_test(1, Vec::new(), Vec::new());
        thread.update_state_for_test(|state| state.finished_turns = turns[..1].to_vec(), cx);
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("new-thread").is_some());
    assert!(cx.debug_bounds("drop-handoff-0").is_none());
    assert!(cx.debug_bounds("handoff-preview").is_none());

    click_on("fork-chip-2", cx);
    assert!(cx.debug_bounds("handoff-preview").is_some());
    let conversation = thread.read_with(cx, |thread, _| {
        super::super::handoffs::carried_conversation(thread)
    });
    assert!(
        conversation.starts_with("You:\nThe login page redirects back to itself."),
        "{conversation}"
    );
    assert!(conversation.ends_with(":\nFixed."), "{conversation}");
    click_on("fork-chip-2", cx);
    assert!(cx.debug_bounds("handoff-preview").is_none());

    thread.update(cx, |thread, cx| {
        thread.update_state_for_test(
            |state| {
                state.lost_history = Some(LostHistory::Unexplained);
            },
            cx,
        )
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("fork-chip-2").is_none());
    thread.update(cx, |thread, cx| {
        thread.update_state_for_test(|state| state.lost_history = None, cx)
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("fork-chip-2").is_some());

    // Its first message makes it the long conversation, which needs no chip.
    let (entries, turns) = two_turns();
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(entries, cx);
        thread.update_state_for_test(|state| state.finished_turns = turns, cx);
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("fork-chip-2").is_none());
}

/// The commands `/fo` lists.
fn fork_commands(view: &Entity<AgentView>, cx: &mut VisualTestContext) -> Vec<String> {
    view.update(cx, |view, cx| {
        view.composer
            .update(cx, |composer, cx| composer.set_text("/fo", cx));
        view.matching_commands(cx)
            .into_iter()
            .map(|command| command.name)
            .collect()
    })
}

/// `/fork` (`design/upstream-features`, topic 6 A): Enter forks from the last finished
/// reply at once and opens the fork. It isn't offered while the agent works or waits on an
/// approval, and an agent's own `/fork` wins.
#[gpui::test]
fn slash_fork_forks_from_the_last_reply(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let opened = opened_threads(&view, cx);
    let client = view.read_with(cx, |view, _| view.client.clone());
    client.update(cx, |client, _| {
        client.answer_for_test(|request| {
            matches!(request, Request::ForkThread { .. })
                .then_some(Response::ThreadCreated(ThreadId(7)))
        })
    });
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let (entries, turns) = two_turns();
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(entries, cx);
        thread.update_state_for_test(|state| state.finished_turns = turns, cx);
    });
    cx.run_until_parked();

    thread.update(cx, |thread, cx| thread.set_working_for_test(true, cx));
    assert_eq!(fork_commands(&view, cx), Vec::<String>::new());
    thread.update(cx, |thread, cx| thread.set_working_for_test(false, cx));
    assert_eq!(fork_commands(&view, cx), ["fork"]);

    let focus = view.read_with(cx, |view, cx| view.composer.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(sent(&client, cx).iter().any(|request| matches!(
        request,
        Request::ForkThread {
            thread_id: ThreadId(2),
            entry: 3,
        }
    )));
    assert_eq!(*opened.borrow(), vec![ThreadId(7)]);
    let typed = view.read_with(cx, |view, cx| view.composer.read(cx).text().to_string());
    assert_eq!(typed, "");

    // The agent's own `/fork` is the one listed, and picking it types it as any command.
    thread.update(cx, |thread, cx| {
        thread.update_state_for_test(
            |state| {
                state.available_commands =
                    vec![acp::AvailableCommand::new("fork", "The agent's fork")]
            },
            cx,
        )
    });
    assert_eq!(fork_commands(&view, cx), ["fork"]);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let typed = view.read_with(cx, |view, cx| view.composer.read(cx).text().to_string());
    assert_eq!(typed, "/fork ");
    assert_eq!(*opened.borrow(), vec![ThreadId(7)]);
}

/// Whether `/fork` is offered in thread 11, a subthread of 2, or 12, a subchat beside it,
/// once its conversation has finished replies.
fn fork_offered_in(thread_id: u64, cx: &mut TestAppContext) -> bool {
    let mut snapshot = subthreads_snapshot(&[]);
    let mut subchat = thread(12, Some("subchat-session"));
    subchat.subchat = Some(projects::Subchat {
        parent: ThreadId(2),
        entries: 0,
    });
    snapshot.threads.push(subchat);
    let (view, cx) = open_in(snapshot, thread_id, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let (entries, turns) = two_turns();
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(entries, cx);
        thread.update_state_for_test(|state| state.finished_turns = turns, cx);
    });
    cx.run_until_parked();
    fork_commands(&view, cx).contains(&"fork".to_string())
}

/// A subthread offers no `/fork`, as its replies have no Fork.
#[gpui::test]
fn a_subthread_offers_no_slash_fork(cx: &mut TestAppContext) {
    assert!(!fork_offered_in(11, cx));
}

/// A `/btw` subchat offers `/fork` (t3code's 9d4864c19).
#[gpui::test]
fn a_subchat_offers_slash_fork(cx: &mut TestAppContext) {
    assert!(fork_offered_in(12, cx));
}
