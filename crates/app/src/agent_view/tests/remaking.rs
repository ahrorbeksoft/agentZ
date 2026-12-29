//! Tests of a new thread made again in its place: what its composer holds goes along, waits
//! for what's still on its way, and stays where it is when something fails.

use text_input::ChipPreview;

use super::*;

type Recorded<T> = Rc<RefCell<Vec<T>>>;

/// Opens draft 1, whose server makes thread 9 in its place and answers `answer`'s requests,
/// with every request and every draft handed over.
fn open_draft(
    answer: impl Fn(&Request) -> Option<Response> + 'static,
    cx: &mut TestAppContext,
) -> (
    Entity<AgentView>,
    Recorded<Request>,
    Recorded<ComposerDraft>,
    &mut VisualTestContext,
) {
    let (view, cx) = open(1, false, cx);
    let requests: Recorded<Request> = Rc::default();
    let replaced: Recorded<ComposerDraft> = Rc::default();
    let client = view.read_with(cx, |view, _| view.client.clone());
    client.update(cx, |client, _| {
        let requests = requests.clone();
        client.answer_for_test(move |request| {
            requests.borrow_mut().push(request.clone());
            match request {
                Request::CreateThread { .. } | Request::CreateTerminalThread { .. } => {
                    Some(Response::ThreadCreated(ThreadId(9)))
                }
                request => answer(request),
            }
        })
    });
    cx.update(|_, cx| {
        let replaced = replaced.clone();
        cx.subscribe(&view, move |_, event: &AgentViewEvent, _| {
            if let AgentViewEvent::Replaced { draft, .. } = event {
                replaced.borrow_mut().push(draft.clone());
            }
        })
        .detach();
    });
    (view, requests, replaced, cx)
}

fn pick_another_agent(view: &Entity<AgentView>, cx: &mut VisualTestContext) {
    view.update(cx, |view, cx| {
        view.change_new_thread_agent_for_test(AgentId::new("other"), cx)
    });
    cx.run_until_parked();
}

/// An image still on its way to the draft's server.
fn attach_slowly(view: &Entity<AgentView>, cx: &mut VisualTestContext) -> ChipId {
    let chip = view.update(cx, |view, cx| {
        let preview = ChipPreview::Text("shot.png".into());
        let chip = view.insert_pending_chip(None, "Image", IconName::Image, preview, cx);
        view.uploads.insert(chip, Task::ready(()));
        chip
    });
    cx.run_until_parked();
    chip
}

fn prompt(view: &Entity<AgentView>, cx: &mut VisualTestContext) -> Vec<PromptPart> {
    view.read_with(cx, |view, cx| view.composer_prompt(cx))
}

const PASTED: &str = "/data/attachments/1/files/0123456789abcdef/pasted-text.txt";
const PASTED_THERE: &str = "/data/attachments/9/files/0123456789abcdef/pasted-text.txt";

fn message_with_a_paste() -> Vec<PromptPart> {
    vec![
        PromptPart::Text("Read ".into()),
        PromptPart::Path(PASTED.into()),
        PromptPart::Text(" and ".into()),
        PromptPart::Path("/tmp/demo/src/login.rs".into()),
        PromptPart::Text(" ".into()),
    ]
}

/// A large paste is a file of the draft's, deleted with it, so it's copied to the new thread
/// first and mentioned there. The user's own files stay where they are.
#[gpui::test]
fn a_pasted_text_goes_along(cx: &mut TestAppContext) {
    let (view, requests, replaced, cx) = open_draft(
        |request| match request {
            Request::ReadUploadedFile { .. } => {
                Some(Response::UploadedFileData(Some("bG9n".into())))
            }
            Request::UploadFile { .. } => Some(Response::UploadedFile(PASTED_THERE.into())),
            _ => None,
        },
        cx,
    );
    view.update(cx, |view, cx| {
        view.restore_prompt(&message_with_a_paste(), cx)
    });
    pick_another_agent(&view, cx);

    let drafts = replaced.borrow();
    let [draft] = drafts.as_slice() else {
        panic!("replaced once");
    };
    assert_eq!(
        draft.prompt,
        [
            PromptPart::Text("Read ".into()),
            PromptPart::Path(PASTED_THERE.into()),
            PromptPart::Text(" and ".into()),
            PromptPart::Path("/tmp/demo/src/login.rs".into()),
            PromptPart::Text(" ".into()),
        ]
    );
    let requests = requests.borrow();
    let read: Vec<&Request> = requests
        .iter()
        .filter(|request| matches!(request, Request::ReadUploadedFile { .. }))
        .collect();
    assert_eq!(
        read,
        [&Request::ReadUploadedFile {
            thread_id: ThreadId(1),
            path: PASTED.into(),
        }]
    );
    let place = |wanted: &Request| requests.iter().position(|request| request == wanted);
    let kept = place(&Request::UploadFile {
        thread_id: ThreadId(9),
        name: "pasted-text.txt".into(),
        data: "bG9n".into(),
    })
    .expect("kept for the new thread");
    let deleted = place(&Request::DeleteThread(ThreadId(1))).expect("the old one is deleted");
    assert!(kept < deleted);
}

/// A file that can't be copied leaves the draft as it was, saying why, and the thread made in
/// its place goes.
#[gpui::test]
fn a_failed_copy_keeps_the_draft(cx: &mut TestAppContext) {
    let (view, requests, replaced, cx) = open_draft(|_| None, cx);
    view.update(cx, |view, cx| {
        view.restore_prompt(&message_with_a_paste(), cx)
    });
    pick_another_agent(&view, cx);

    assert!(replaced.borrow().is_empty());
    assert_eq!(prompt(&view, cx), message_with_a_paste());
    view.read_with(cx, |view, _| {
        assert!(view.replacing.is_none());
        let error = view.replace_error.as_ref().expect("why");
        assert!(error.contains("pasted-text.txt"), "{error}");
    });
    let requests = requests.borrow();
    assert!(requests.contains(&Request::DeleteThread(ThreadId(9))));
    assert!(!requests.contains(&Request::DeleteThread(ThreadId(1))));
}

/// An image still on its way is waited for, and Send pressed meanwhile sends from the new
/// thread, never from the one about to go.
#[gpui::test]
fn an_attachment_on_its_way_is_waited_for(cx: &mut TestAppContext) {
    let (view, requests, replaced, cx) = open_draft(
        |request| match request {
            Request::Attachment { .. } => Some(Response::AttachmentData(
                agentz_protocol::attachments::AttachmentData {
                    mime_type: "image/png".into(),
                    data: TINY_PNG.into(),
                },
            )),
            Request::AddAttachment { .. } => Some(Response::Attachment(image_id())),
            _ => None,
        },
        cx,
    );
    let chip = attach_slowly(&view, cx);
    pick_another_agent(&view, cx);
    view.update(cx, |view, cx| view.send_message(cx));
    cx.run_until_parked();
    assert!(replaced.borrow().is_empty());
    assert!(view.read_with(cx, |view, _| view.replacing.is_some()));

    view.update(cx, |view, cx| {
        view.upload_finished(chip, Ok(Mention::Image(image_id())), "", cx)
    });
    cx.run_until_parked();
    let drafts = replaced.borrow();
    let [draft] = drafts.as_slice() else {
        panic!("replaced once");
    };
    assert_eq!(
        draft.prompt,
        [PromptPart::Image(image_id()), PromptPart::Text(" ".into())]
    );
    assert!(draft.send);
    assert!(
        !requests
            .borrow()
            .iter()
            .any(|request| matches!(request, Request::Prompt { .. }))
    );
}

/// An image that doesn't arrive stops the thread being made again, rather than going without.
#[gpui::test]
fn an_attachment_that_fails_stops_it(cx: &mut TestAppContext) {
    let (view, requests, replaced, cx) = open_draft(|_| None, cx);
    let chip = attach_slowly(&view, cx);
    pick_another_agent(&view, cx);
    view.update(cx, |view, cx| {
        view.upload_finished(
            chip,
            Err(anyhow::anyhow!("timed out")),
            "Couldn't attach the image",
            cx,
        )
    });
    cx.run_until_parked();
    assert!(replaced.borrow().is_empty());
    view.read_with(cx, |view, _| {
        assert!(view.replacing.is_none());
        assert!(view.attachment_error.is_some());
    });
    assert!(
        !requests
            .borrow()
            .contains(&Request::DeleteThread(ThreadId(1)))
    );
}

/// A terminal has no composer, so a draft with something typed stays one; an empty one goes.
#[gpui::test]
fn a_terminal_takes_an_empty_drafts_place_only(cx: &mut TestAppContext) {
    let (view, requests, replaced, cx) = open_draft(|_| None, cx);
    let type_text = |text: &'static str, cx: &mut VisualTestContext| {
        view.update(cx, |view, cx| {
            view.composer
                .update(cx, |composer, cx| composer.set_text(text, cx));
        });
        view.update(cx, |view, cx| view.replace_new_thread_terminal(cx));
        cx.run_until_parked();
    };
    let is_deleted = || {
        requests
            .borrow()
            .contains(&Request::DeleteThread(ThreadId(1)))
    };
    type_text("half a thought", cx);
    assert_eq!(replaced.borrow().len(), 1);
    assert!(!is_deleted());

    type_text("", cx);
    assert_eq!(replaced.borrow().len(), 2);
    assert!(is_deleted());
}

/// Send pressed meanwhile sends what was there then: nothing from an empty composer, nor what's
/// been changed since.
#[gpui::test]
fn only_what_was_sent_goes_from_the_new_thread(cx: &mut TestAppContext) {
    for (before, after, sends) in [
        ("", "half a", false),
        ("fix the header", "fix the header and", false),
        ("fix the header", "fix the header", true),
    ] {
        let (view, _, replaced, cx) = open_draft(|_| None, cx);
        view.update(cx, |view, cx| {
            view.type_for_test(before, cx);
            view.change_new_thread_agent_for_test(AgentId::new("other"), cx);
            view.send_message(cx);
            view.type_for_test(after, cx);
        });
        cx.run_until_parked();
        let drafts = replaced.borrow();
        assert_eq!(drafts.len(), 1);
        assert_eq!(drafts[0].send, sends, "{before:?}, then {after:?}");
    }
}

/// Send pressed while a terminal is made sends the draft, which stays.
#[gpui::test]
fn a_message_sent_as_a_terminal_starts_goes(cx: &mut TestAppContext) {
    let (view, requests, _, cx) = open_draft(|_| None, cx);
    view.update(cx, |view, cx| {
        view.type_for_test("fix the header", cx);
        view.replace_new_thread_terminal(cx);
        view.send_message(cx);
    });
    cx.run_until_parked();
    let requests = requests.borrow();
    assert!(requests.iter().any(|request| matches!(
        request,
        Request::Prompt { prompt, .. } | Request::QueueMessage { prompt, .. }
            if *prompt == PromptPart::text("fix the header")
    )));
    assert!(!requests.contains(&Request::DeleteThread(ThreadId(1))));
}

/// On another machine the old draft goes only once the new one's text is saved there.
#[gpui::test]
fn the_draft_stays_until_its_text_is_saved_elsewhere(cx: &mut TestAppContext) {
    for is_saved in [false, true] {
        let (view, requests, _, cx) = open_draft(|_| None, cx);
        // As the shell does.
        cx.update(|_, cx| {
            cx.subscribe(&view, move |view, event: &AgentViewEvent, cx| {
                if let AgentViewEvent::Replaced { .. } = event {
                    view.update(cx, |view, cx| {
                        view.delete_once_saved(Task::ready(is_saved), MachineId::Remote(1), cx)
                    });
                }
            })
            .detach();
        });
        view.update(cx, |view, cx| view.type_for_test("fix the header", cx));
        pick_another_agent(&view, cx);
        assert_eq!(
            requests
                .borrow()
                .contains(&Request::DeleteThread(ThreadId(1))),
            is_saved
        );
        assert_eq!(prompt(&view, cx), PromptPart::text("fix the header"));
    }
}

/// A draft taken over while its machine is gone says its text isn't there.
#[gpui::test]
fn a_draft_taken_over_offline_is_not_saved(cx: &mut TestAppContext) {
    use futures::FutureExt as _;

    let (view, _, _, cx) = open_draft(
        |request| matches!(request, Request::SetUnsentText { .. }).then_some(Response::Ok),
        cx,
    );
    let client = view.read_with(cx, |view, _| view.client.clone());
    let take_over = |text: &str, cx: &mut VisualTestContext| {
        let saved = view.update(cx, |view, cx| {
            view.take_over_draft(ComposerDraft::text(text), cx)
        });
        cx.run_until_parked();
        saved.now_or_never()
    };
    assert_eq!(take_over("fix the header", cx), Some(true));
    client.update(cx, |client, cx| {
        client.set_status_for_test(
            crate::server_client::MachineStatus::Reconnecting("timed out".into()),
            cx,
        )
    });
    assert_eq!(take_over("fix the footer", cx), Some(false));
}
