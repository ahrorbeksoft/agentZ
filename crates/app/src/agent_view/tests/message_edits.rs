//! Tests of Edit from Here: the pencil under a sent message, editing it in the composer with
//! what it replaces dimmed, putting files back, and the divider of what an edit replaced.

use std::cell::RefCell;

use agentz_protocol::thread::EditMark;

use super::*;
use crate::agent_view::message_edits::message_prompt;

fn conversation() -> (Vec<Entry>, Vec<TurnTime>) {
    let turn = |entries: Range<usize>| TurnTime {
        entries_start: entries.start,
        entries_end: entries.end,
        duration: Duration::from_secs(41),
        agent: None,
        model: None,
        effort: None,
        model_changes: Vec::new(),
        outcome: TurnOutcome::Completed,
        ended_at: None,
        failure: None,
    };
    (
        vec![
            Entry::UserMessage("Fix the flaky login test".into()),
            Entry::AgentMessage("It waits for the form now.".into()),
            Entry::UserMessage("Also check the signup test".into()),
            Entry::AgentMessage("It has the same race.".into()),
        ],
        vec![turn(0..2), turn(2..4)],
    )
}

/// Opens thread 2 with [`conversation`], its server answering edits' requests: the files
/// changed since a message are `changed`, and what was replaced is one message and its reply.
fn open_conversation<'a>(
    changed: &'static [&'static str],
    cx: &'a mut TestAppContext,
) -> (
    Entity<AgentView>,
    Rc<RefCell<Vec<Request>>>,
    &'a mut VisualTestContext,
) {
    let (view, cx) = open(2, false, cx);
    let requests: Rc<RefCell<Vec<Request>>> = Rc::default();
    let client = view.read_with(cx, |view, _| view.client.clone());
    client.update(cx, |client, _| {
        let requests = requests.clone();
        client.answer_for_test(move |request| {
            requests.borrow_mut().push(request.clone());
            match request {
                Request::ChangesSinceMessage { .. } => Some(Response::ChangedFiles(
                    changed.iter().map(|file| file.to_string()).collect(),
                )),
                Request::EditMessage { .. } => Some(Response::Ok),
                Request::ReplacedEntries { .. } => Some(Response::Entries(vec![
                    Entry::UserMessage("Check the signup test".into()),
                    Entry::AgentMessage("Done.".into()),
                ])),
                _ => None,
            }
        });
    });
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let (entries, turns) = conversation();
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(entries, cx);
        thread.update_state_for_test(
            |state| {
                state.finished_turns = turns;
                state.sent_times = vec![(0, crate::clock::now()), (2, crate::clock::now())];
            },
            cx,
        );
    });
    cx.run_until_parked();
    (view, requests, cx)
}

fn composer_text(view: &Entity<AgentView>, cx: &mut VisualTestContext) -> String {
    view.read_with(cx, |view, cx| view.composer.read(cx).text().to_string())
}

/// Hovering one of the user's messages shows its time, Edit from Here and Copy under it, but
/// not while the thread works (topic 7 A).
#[gpui::test]
fn sent_messages_offer_edit_from_here_between_turns(cx: &mut TestAppContext) {
    let (view, _, cx) = open_conversation(&[], cx);
    let message = cx
        .debug_bounds("conversation-row-3")
        .expect("the second message's row");
    cx.simulate_mouse_move(message.center(), None, gpui::Modifiers::none());
    cx.run_until_parked();
    let pencil = cx.debug_bounds("edit-message-2").expect("the pencil");
    assert!(message.contains(&pencil.center()));
    // Only under the hovered message.
    assert!(cx.debug_bounds("edit-message-0").is_none());

    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.update_state_for_test(
            |state| state.turn_started_at = Some(crate::clock::now()),
            cx,
        )
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("edit-message-2").is_none());
}

/// Edit puts the message in the composer under its chip, dims everything from it on, and
/// Esc gives the composer back what was typed before (topic 8 C).
#[gpui::test]
fn editing_dims_what_sending_replaces_until_cancelled(cx: &mut TestAppContext) {
    let (view, requests, cx) = open_conversation(&[], cx);
    view.update(cx, |view, cx| {
        view.composer
            .update(cx, |composer, cx| composer.set_text("half a thought", cx))
    });
    view.update_in(cx, |view, window, cx| view.edit_message(2, window, cx));
    cx.run_until_parked();
    assert_eq!(composer_text(&view, cx), "Also check the signup test");
    assert!(cx.debug_bounds("edit-chip").is_some());
    assert!(cx.debug_bounds("cancel-edit").is_some());
    // Nothing changed since, so there's no box.
    assert!(cx.debug_bounds("put-files-back").is_none());
    assert!(requests.borrow().contains(&Request::ChangesSinceMessage {
        thread_id: ThreadId(2),
        entry: 2,
    }));
    // The rows of the edited message and its reply are covered; the earlier ones aren't.
    let rows = view.read_with(cx, |view, _| view.entry_rows.clone());
    for (entry, covered) in [(0, false), (1, false), (2, true), (3, true)] {
        let row = rows[entry];
        assert_eq!(
            cx.debug_bounds(format!("edit-backdrop-{row}").leak())
                .is_some(),
            covered,
            "entry {entry}"
        );
    }

    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(composer_text(&view, cx), "half a thought");
    assert!(cx.debug_bounds("edit-chip").is_none());
    assert!(
        cx.debug_bounds(format!("edit-backdrop-{}", rows[2]).leak())
            .is_none()
    );

    // A click on the dimmed part cancels too.
    view.update_in(cx, |view, window, cx| view.edit_message(2, window, cx));
    cx.run_until_parked();
    click(format!("edit-backdrop-{}", rows[3]).leak(), cx);
    assert!(view.read_with(cx, |view, _| view.editing.is_none()));
    assert_eq!(composer_text(&view, cx), "half a thought");
}

/// With files changed since the message, an unticked box offers to put them back, its count
/// lists them, and sending ticked asks for it (topic 9 B); the composer empties once sent.
#[gpui::test]
fn an_edit_can_put_back_the_files_changed_since(cx: &mut TestAppContext) {
    let (view, requests, cx) =
        open_conversation(&["src/login.rs", "src/signup.rs", "NOTES.md"], cx);
    view.update_in(cx, |view, window, cx| view.edit_message(2, window, cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("put-files-back").is_some());
    assert!(cx.debug_bounds("changed-files").is_none());
    click("changed-files-count", cx);
    assert!(cx.debug_bounds("changed-files").is_some());
    click("put-files-back-box", cx);
    assert!(view.read_with(cx, |view, _| {
        view.editing
            .as_ref()
            .is_some_and(|editing| editing.entry == 2)
    }));

    view.update(cx, |view, cx| {
        view.composer.update(cx, |composer, cx| {
            composer.set_text("Check signup and reset", cx)
        })
    });
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(requests.borrow().contains(&Request::EditMessage {
        thread_id: ThreadId(2),
        entry: 2,
        prompt: PromptPart::text("Check signup and reset"),
        put_files_back: true,
    }));
    assert!(view.read_with(cx, |view, _| view.editing.is_none()));
    assert_eq!(composer_text(&view, cx), "");
    assert!(cx.debug_bounds("edit-chip").is_none());
}

/// What was being written before an edit is there again once the edit is sent, and is what the
/// thread keeps as its unsent text meanwhile. Nothing is typed over an edit on its way.
#[gpui::test]
fn a_sent_edit_gives_back_the_draft(cx: &mut TestAppContext) {
    let (view, requests, cx) = open_conversation(&[], cx);
    view.update(cx, |view, cx| view.type_for_test("half a thought", cx));
    view.update_in(cx, |view, window, cx| view.edit_message(2, window, cx));
    cx.run_until_parked();
    cx.simulate_input(" and reset");
    cx.executor().advance_clock(UNSENT_TEXT_SAVE_DELAY * 2);
    cx.run_until_parked();
    let edited = "Also check the signup test and reset";
    assert_eq!(composer_text(&view, cx), edited);

    view.update_in(cx, |view, window, cx| {
        view.send(&menu::Confirm, window, cx);
        assert!(view.is_sending_edit());
        view.composer.update(cx, |composer, cx| {
            gpui::EntityInputHandler::replace_text_in_range(composer, None, "!", window, cx)
        });
        assert_eq!(view.composer.read(cx).text(), edited);
    });
    cx.run_until_parked();
    assert!(view.read_with(cx, |view, _| view.editing.is_none()));
    assert_eq!(composer_text(&view, cx), "half a thought");
    cx.simulate_input(" more");
    assert_eq!(composer_text(&view, cx), "half a thought more");

    let kept: Vec<String> = requests
        .borrow()
        .iter()
        .filter_map(|request| match request {
            Request::SetUnsentText { text, .. } => text.clone(),
            _ => None,
        })
        .collect();
    assert!(
        !kept.is_empty() && kept.iter().all(|text| text == "half a thought"),
        "{kept:?}"
    );
}

/// An edit isn't begun while an attachment is on its way, which setting the message aside would
/// lose, and marks not drawn yet come back with the message.
#[gpui::test]
fn an_edit_keeps_the_drafts_attachments_and_marks(cx: &mut TestAppContext) {
    use crate::image_markup::{MarkupColor, Shape};

    let (view, _, cx) = open_conversation(&[], cx);
    let chip = view.update(cx, |view, cx| {
        let preview = text_input::ChipPreview::Text("shot.png".into());
        let chip = view.insert_pending_chip(None, "Image", IconName::Image, preview, cx);
        view.uploads.insert(chip, Task::ready(()));
        chip
    });
    view.update_in(cx, |view, window, cx| {
        view.edit_message(2, window, cx);
        assert!(view.editing.is_none());
        assert!(view.continue_error.is_some());
        assert_eq!(view.uploads.len(), 1);
    });

    let marks = vec![Mark::new(
        Shape::Rectangle {
            from: point(1., 1.),
            to: point(2., 2.),
        },
        MarkupColor::Red,
        1.,
    )];
    view.update_in(cx, |view, window, cx| {
        view.upload_finished(chip, Ok(Mention::Image(image_id())), "", cx);
        view.apply_marks(chip, image_id(), marks.clone(), cx);
        view.edit_message(2, window, cx);
        assert!(view.editing.is_some());
        assert!(view.marked_chips.is_empty());
        view.cancel_edit(cx);
        let marked: Vec<&MarkedImage> = view.marked_chips.values().collect();
        assert_eq!(
            marked,
            [&MarkedImage {
                original: image_id(),
                marks: marks.clone()
            }]
        );
    });
}

/// When the edited message goes from the thread, cut from another device, a rewrite stays in
/// the composer unless something was being written before, which then comes back, and it's said.
#[gpui::test]
fn a_rewrite_whose_message_is_gone_is_not_lost_silently(cx: &mut TestAppContext) {
    for (draft, left) in [
        ("", "Check all of it"),
        ("half a thought", "half a thought"),
    ] {
        let (view, _, cx) = open_conversation(&[], cx);
        view.update(cx, |view, cx| view.type_for_test(draft, cx));
        view.update_in(cx, |view, window, cx| view.edit_message(2, window, cx));
        view.update(cx, |view, cx| view.type_for_test("Check all of it", cx));
        let thread = view.read_with(cx, |view, _| view.thread.clone());
        thread.update(cx, |thread, cx| {
            let (mut entries, mut turns) = conversation();
            entries.truncate(2);
            turns.truncate(1);
            thread.update_state_for_test(
                |state| {
                    state.finished_turns = turns;
                    state.sent_times.truncate(1);
                },
                cx,
            );
            thread.set_entries_for_test(entries, cx);
        });
        cx.run_until_parked();
        assert_eq!(composer_text(&view, cx), left);
        view.read_with(cx, |view, _| {
            assert!(view.editing.is_none());
            assert_eq!(view.continue_error.is_some(), !draft.is_empty());
        });
    }
}

/// On ACP v2 the agent goes back in its session before the server answers, and the message being
/// edited goes with that: the composer still empties once the edit is sent.
#[gpui::test]
fn an_edit_ends_once_its_sent_though_its_message_goes_first(cx: &mut TestAppContext) {
    let (view, _, cx) = open_conversation(&[], cx);
    view.update_in(cx, |view, window, cx| view.edit_message(2, window, cx));
    cx.run_until_parked();
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    view.update(cx, |view, cx| {
        view.send_edit(PromptPart::text("Check signup and reset"), cx)
    });
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(conversation().0[..2].to_vec(), cx)
    });
    cx.run_until_parked();
    assert!(view.read_with(cx, |view, _| view.editing.is_none()));
    assert_eq!(composer_text(&view, cx), "");
}

/// Where an edit replaced messages, a divider says how many, and opens to them, dimmed,
/// above the edited message (topic 10 B).
#[gpui::test]
fn an_edit_leaves_a_divider_that_opens_to_what_it_replaced(cx: &mut TestAppContext) {
    let (view, requests, cx) = open_conversation(&[], cx);
    let made_at = crate::clock::now();
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.update_state_for_test(
            |state| {
                state.edits = vec![
                    // As a fork keeps an agent's edit: with nothing to open.
                    EditMark {
                        entry: 0,
                        messages: 0,
                        made_at,
                        by_agent: true,
                    },
                    EditMark {
                        entry: 2,
                        messages: 2,
                        made_at,
                        by_agent: false,
                    },
                ]
            },
            cx,
        )
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("edit-divider-0").is_none());
    let divider = cx.debug_bounds("edit-divider-2").expect("the divider");
    let message = cx
        .debug_bounds("conversation-row-3")
        .expect("the edited message's row");
    assert!(message.contains(&divider.center()));
    assert!(cx.debug_bounds("replaced-messages-2").is_none());

    click("edit-divider-2", cx);
    assert!(requests.borrow().contains(&Request::ReplacedEntries {
        thread_id: ThreadId(2),
        made_at,
    }));
    let replaced = cx
        .debug_bounds("replaced-messages-2")
        .expect("what it replaced");
    let divider = cx.debug_bounds("edit-divider-2").expect("the divider");
    assert!(replaced.top() >= divider.bottom());
    let edited = view.read_with(cx, |view, _| view.entry_rows[2]);
    assert_eq!(edited, 3);

    click("edit-divider-2", cx);
    assert!(cx.debug_bounds("replaced-messages-2").is_none());
}

/// A sent message goes back to the composer with its mentions as chips.
#[test]
fn sent_messages_go_back_with_their_mentions() {
    let image = image_id();
    let markdown = format!(
        "Look at [@main.rs](file:///tmp/demo/src/main.rs) and {} from [@Fix it](agentz://thread/4), \
         as [@Your response I'm replying to](agentz://reply/3) says",
        image.markdown_link()
    );
    assert_eq!(
        message_prompt(&markdown),
        vec![
            PromptPart::Text("Look at ".into()),
            PromptPart::Path("/tmp/demo/src/main.rs".into()),
            PromptPart::Text(" and ".into()),
            PromptPart::Image(image),
            PromptPart::Text(" from ".into()),
            PromptPart::Thread(ThreadId(4)),
            PromptPart::Text(", as @Your response I'm replying to says".into()),
        ]
    );
    assert_eq!(
        message_prompt("Plain [link](https://example.com)"),
        PromptPart::text("Plain [link](https://example.com)")
    );
}
