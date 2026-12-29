//! Tests of images in the composer: waiting for them, marking them up, the viewer, and
//! keeping them through pasting, copying and changing the agent.

use super::*;

/// A pasted image goes to the server first; a message sent meanwhile goes once it's there,
/// naming the server's copy.
#[gpui::test]
fn a_message_waits_for_its_images(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let client = view.read_with(cx, |view, _| view.client.clone());
    serve_images(&client, cx);
    let png = {
        use base64::Engine as _;
        base64::engine::general_purpose::STANDARD
            .decode(TINY_PNG)
            .expect("a PNG")
    };
    view.update(cx, |view, cx| {
        view.insert_image(gpui::ImageFormat::Png, png, cx);
        view.send_message(cx);
    });
    assert!(
        !sent(&client, cx)
            .iter()
            .any(|request| matches!(request, Request::Prompt { .. }))
    );
    cx.run_until_parked();
    assert!(sent(&client, cx).iter().any(|request| matches!(request,
        Request::Prompt { prompt, .. }
            if *prompt == [PromptPart::Image(image_id()), PromptPart::Text(" ".into())])));
}

/// A composer's image opens with Markup, as the conversation's don't. Done keeps the
/// marks and gives the chip a pencil; they're drawn into a copy of the image only as the
/// message is sent, which sends the copy and the notes. Put back in the composer, it opens
/// as the original under its marks, and Revert to Original sends the original again.
#[gpui::test]
fn a_composer_image_is_marked_up_and_sent_with_its_notes(cx: &mut TestAppContext) {
    use crate::image_markup::{MarkupColor, Shape};
    let (view, cx) = open(2, false, cx);
    let client = view.read_with(cx, |view, _| view.client.clone());
    accept_images(&view, cx);
    let copy = AttachmentId::parse(&format!("{}.png", "ef".repeat(32))).expect("an id");
    let added = std::rc::Rc::new(std::cell::Cell::new(0));
    client.update(cx, |client, _| {
        let added = added.clone();
        let copy = copy.clone();
        client.answer_for_test(move |request| match request {
            Request::Attachment { .. } => Some(Response::AttachmentData(
                agentz_protocol::attachments::AttachmentData {
                    mime_type: "image/png".into(),
                    data: TINY_PNG.into(),
                },
            )),
            Request::AddAttachment { .. } => {
                added.set(added.get() + 1);
                Some(Response::Attachment(if added.get() == 1 {
                    image_id()
                } else {
                    copy.clone()
                }))
            }
            _ => None,
        })
    });
    let png = {
        use base64::Engine as _;
        base64::engine::general_purpose::STANDARD
            .decode(TINY_PNG)
            .expect("a PNG")
    };
    view.update(cx, |view, cx| {
        view.insert_image(gpui::ImageFormat::Png, png, cx)
    });
    cx.run_until_parked();
    let chip = |cx: &mut VisualTestContext| {
        view.read_with(cx, |view, cx| view.composer.read(cx).chips()[0].clone())
    };
    let open_chip = |cx: &mut VisualTestContext| {
        let chip = chip(cx);
        let Some(Mention::Image(id)) =
            view.read_with(cx, |view, _| view.mentions.get(&chip.id).cloned())
        else {
            panic!("an image chip");
        };
        view.update(cx, |view, cx| view.view_composer_image(chip.id, id, cx));
        cx.run_until_parked();
        view.read_with(cx, |view, _| {
            view.image_viewer.as_ref().map(|(viewer, _)| viewer.clone())
        })
        .expect("the viewer")
    };
    let marks = |viewer: &Entity<ImageViewer>, cx: &mut VisualTestContext| {
        viewer.read_with(cx, |viewer, _| viewer.marks().map(<[Mark]>::to_vec))
    };

    let viewer = open_chip(cx);
    assert_eq!(marks(&viewer, cx), Some(Vec::new()));
    let note = Mark::new(
        Shape::Note {
            at: gpui::point(0.5, 0.5),
            text: "Make this full width".into(),
        },
        MarkupColor::Red,
        1.,
    );
    viewer.update(cx, |_, cx| cx.emit(MarkupEvent::Done(vec![note.clone()])));
    viewer.update(cx, |_, cx| cx.emit(DismissEvent));
    cx.run_until_parked();
    assert_eq!(chip(cx).icon.as_ref(), IconName::Pencil.path().as_ref());
    assert_eq!(added.get(), 1, "nothing is drawn before it's sent");
    let viewer = open_chip(cx);
    assert_eq!(marks(&viewer, cx), Some(vec![note.clone()]));
    viewer.update(cx, |_, cx| cx.emit(DismissEvent));
    cx.run_until_parked();

    view.update(cx, |view, cx| view.send_message(cx));
    cx.run_until_parked();
    assert_eq!(added.get(), 2);
    let notes = PromptPart::Text("\n\n1: Make this full width".into());
    let sent_prompt = sent(&client, cx)
        .into_iter()
        .find_map(|request| match request {
            Request::Prompt { prompt, .. } => Some(prompt),
            _ => None,
        })
        .expect("the message");
    assert_eq!(
        sent_prompt,
        [
            PromptPart::Image(copy.clone()),
            PromptPart::Text(" ".into()),
            notes.clone()
        ]
    );

    view.update(cx, |view, cx| view.restore_prompt(&sent_prompt, cx));
    let prompt =
        |cx: &mut VisualTestContext| view.read_with(cx, |view, cx| view.composer_prompt(cx));
    let restored = prompt(cx);
    assert_eq!(restored.first(), Some(&PromptPart::Image(copy)));
    assert!(
        !matches!(restored.last(), Some(part) if *part == notes),
        "the notes once: {restored:?}"
    );
    assert_eq!(chip(cx).icon.as_ref(), IconName::Pencil.path().as_ref());
    let viewer = open_chip(cx);
    assert_eq!(marks(&viewer, cx), Some(vec![note]));
    viewer.update(cx, |_, cx| cx.emit(MarkupEvent::Revert));
    cx.run_until_parked();
    assert_eq!(chip(cx).icon.as_ref(), IconName::Image.path().as_ref());
    assert_eq!(prompt(cx).first(), Some(&PromptPart::Image(image_id())));
}

/// A tool call with an image starts closed as any row, and opens to it; a click shows it
/// whole until Escape, and a click on the row closes it again.
#[gpui::test]
fn an_image_opens_whole_in_the_viewer(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let client = view.read_with(cx, |view, _| view.client.clone());
    serve_images(&client, cx);
    let Entry::ToolCall(mut screenshot) = tool_call(acp::ToolCallStatus::Completed) else {
        panic!("a tool call");
    };
    screenshot.text.clear();
    screenshot.images = vec![image_id()];
    screenshot.image_sizes = vec![Some(agentz_protocol::thread::ImageSize {
        width: 1280,
        height: 800,
        bytes: 212 * 1024,
    })];
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Take a screenshot".into()),
                Entry::ToolCall(screenshot),
            ],
            cx,
        )
    });
    cx.run_until_parked();
    open_work(&view, cx);
    assert!(cx.debug_bounds("tool-image-1-0").is_none());
    let row = cx
        .debug_bounds("tool-call-row-1")
        .expect("the tool call's row");
    cx.simulate_click(row.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    settle_motion(cx);
    // What it is shows dim under it.
    assert!(cx.debug_bounds("tool-image-caption-1-0").is_some());
    let image = cx.debug_bounds("tool-image-1-0").expect("the tool's image");
    cx.simulate_click(image.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("image-viewer").is_some());
    assert!(cx.debug_bounds("image-viewer-image").is_some());
    assert_eq!(viewer_caption(&view, cx).as_deref(), Some("Image"));

    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("image-viewer").is_none());

    let row = cx
        .debug_bounds("tool-call-row-1")
        .expect("the tool call's row");
    cx.simulate_click(row.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    settle_motion(cx);
    assert!(cx.debug_bounds("tool-image-1-0").is_none());
}

/// Copying a sent message gives its images as `@Image`, and takes along what a composer
/// needs to bring each back as a chip: from this thread's store at once, and from another
/// thread's once it's fetched and kept here.
#[gpui::test]
fn pasting_a_copied_message_brings_its_images_along(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let client = view.read_with(cx, |view, _| view.client.clone());
    let requested = std::rc::Rc::new(std::cell::RefCell::new(Vec::<Request>::new()));
    client.update(cx, |client, _| {
        let requested = requested.clone();
        client.answer_for_test(move |request| {
            requested.borrow_mut().push(request.clone());
            match request {
                Request::Attachment { .. } => Some(Response::AttachmentData(
                    agentz_protocol::attachments::AttachmentData {
                        mime_type: "image/png".into(),
                        data: TINY_PNG.into(),
                    },
                )),
                Request::CopyAttachment { .. } => Some(Response::Attachment(image_id())),
                _ => None,
            }
        })
    });
    let message = format!("In this {} it looks like that", image_id().markdown_link());
    let copied = view.read_with(cx, |view, cx| view.copied_message(&message, cx));
    assert_eq!(
        copied.text().as_deref(),
        Some("In this @Image it looks like that")
    );

    let chips = |cx: &mut VisualTestContext| {
        view.read_with(cx, |view, cx| view.composer.read(cx).chips().len())
    };
    let prompt =
        |cx: &mut VisualTestContext| view.read_with(cx, |view, cx| view.composer_prompt(cx));
    let expected = vec![
        PromptPart::Text("In this ".into()),
        PromptPart::Image(image_id()),
        PromptPart::Text(" it looks like that".into()),
    ];

    // An agent that takes no images gets the text.
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_status_for_test(ConnectionStatus::Ready, cx)
    });
    view.update(cx, |view, cx| view.paste_into_composer(&copied, false, cx));
    assert_eq!(chips(cx), 0);
    assert_eq!(
        prompt(cx),
        PromptPart::text("In this @Image it looks like that")
    );
    accept_images(&view, cx);

    // Here: the chip is there at once, with nothing to fetch.
    view.update(cx, |view, cx| {
        view.composer
            .update(cx, |composer, cx| composer.set_text("", cx));
        view.paste_into_composer(&copied, false, cx)
    });
    assert_eq!(chips(cx), 1);
    assert_eq!(prompt(cx), expected);
    cx.run_until_parked();
    assert!(!requested.borrow().iter().any(|request| matches!(
        request,
        Request::Attachment {
            thumbnail: false,
            ..
        } | Request::AddAttachment { .. }
    )));

    // As text, where the user asked for no more than that.
    view.update(cx, |view, cx| {
        view.composer
            .update(cx, |composer, cx| composer.set_text("", cx));
        view.paste_into_composer(&copied, true, cx)
    });
    assert_eq!(chips(cx), 0);
    assert_eq!(
        prompt(cx),
        PromptPart::text("In this @Image it looks like that")
    );

    // From another thread: its copy is kept for this one too.
    let elsewhere = {
        let (text, mut chips) = text_input::CopiedChip::from_clipboard(&copied).expect("chips");
        let mut mention: CopiedMention =
            serde_json::from_str(&chips[0].payload).expect("a mention");
        mention.thread = ThreadId(9);
        chips[0].payload = serde_json::to_string(&mention).expect("json");
        text_input::CopiedChip::clipboard_item(text, chips)
    };
    view.update(cx, |view, cx| {
        view.composer
            .update(cx, |composer, cx| composer.set_text("", cx));
        view.paste_into_composer(&elsewhere, false, cx)
    });
    assert_eq!(chips(cx), 1);
    assert_eq!(view.read_with(cx, |view, _| view.uploads.len()), 1);
    cx.run_until_parked();
    assert!(requested.borrow().contains(&Request::CopyAttachment {
        thread_id: ThreadId(2),
        from: ThreadId(9),
        id: image_id(),
    }));
    assert_eq!(view.read_with(cx, |view, _| view.uploads.len()), 0);
    assert_eq!(prompt(cx), expected);
}

/// An image goes to a thread on another machine through the app, which reaches both.
#[gpui::test]
async fn an_image_is_brought_to_another_machine(cx: &mut TestAppContext) {
    let client = |machine, label: &str, cx: &mut TestAppContext| {
        let label = label.to_string();
        cx.update(|cx| ServerClient::new_for_test(machine, label.into(), cx))
    };
    cx.update(crate::init_for_test);
    let here = client(MachineId::Local, "This Mac", cx);
    let there = client(MachineId::Remote(1), "devbox1", cx);
    here.update(cx, |client, _| {
        client.answer_for_test(|request| match request {
            Request::Attachment {
                thread_id: ThreadId(2),
                thumbnail: false,
                ..
            } => Some(Response::AttachmentData(
                agentz_protocol::attachments::AttachmentData {
                    mime_type: "image/png".into(),
                    data: TINY_PNG.into(),
                },
            )),
            _ => None,
        })
    });
    there.update(cx, |client, _| {
        client.answer_for_test(|request| match request {
            Request::AddAttachment {
                thread_id: ThreadId(9),
                data,
                ..
            } if data == TINY_PNG => Some(Response::Attachment(image_id())),
            _ => None,
        })
    });
    let mut cx = cx.to_async();
    let copy = crate::agent_view::drafts::copy_image(
        &here,
        ThreadId(2),
        &there,
        ThreadId(9),
        image_id(),
        &mut cx,
    );
    assert_eq!(copy.await.expect("copied"), image_id());
}

/// Changing a new thread's agent makes it again: what's in its composer goes to the new
/// one, its images copied there first, since they're deleted with this thread, and their
/// marks still to be drawn.
#[gpui::test]
fn changing_the_agent_keeps_the_composers_images_and_mentions(cx: &mut TestAppContext) {
    use crate::image_markup::{MarkupColor, Shape};

    let (view, cx) = open(1, false, cx);
    let client = view.read_with(cx, |view, _| view.client.clone());
    let requests: Rc<RefCell<Vec<Request>>> = Rc::default();
    client.update(cx, |client, _| {
        let requests = requests.clone();
        client.answer_for_test(move |request| {
            requests.borrow_mut().push(request.clone());
            match request {
                Request::CreateThread { .. } => Some(Response::ThreadCreated(ThreadId(9))),
                Request::Attachment { .. } => Some(Response::AttachmentData(
                    agentz_protocol::attachments::AttachmentData {
                        mime_type: "image/png".into(),
                        data: TINY_PNG.into(),
                    },
                )),
                Request::CopyAttachment { .. } => Some(Response::Attachment(image_id())),
                _ => None,
            }
        })
    });
    accept_images(&view, cx);
    let marks = vec![Mark::new(
        Shape::Rectangle {
            from: point(1., 1.),
            to: point(2., 2.),
        },
        MarkupColor::Red,
        1.,
    )];
    let written = view.update(cx, |view, cx| {
        view.restore_prompt(
            &[
                PromptPart::Text("Fix ".into()),
                PromptPart::Image(image_id()),
                PromptPart::Text(" in ".into()),
                PromptPart::Path("/tmp/demo/src/login.rs".into()),
            ],
            cx,
        );
        let chip = view.composer.read(cx).chips()[0].id;
        view.apply_marks(chip, image_id(), marks.clone(), cx);
        view.composer_prompt(cx)
    });
    let replaced: Rc<RefCell<Option<ComposerDraft>>> = Rc::default();
    cx.update(|_, cx| {
        let replaced = replaced.clone();
        cx.subscribe(&view, move |_, event: &AgentViewEvent, _| {
            if let AgentViewEvent::Replaced { draft, .. } = event {
                *replaced.borrow_mut() = Some(draft.clone());
            }
        })
        .detach();
    });
    requests.borrow_mut().clear();
    view.update(cx, |view, cx| {
        let project = view.current_project(cx).expect("the draft has a project");
        let workspace = view.current_workspace_choice(cx);
        view.replace_new_thread_with_options(
            project,
            AgentId::new("other"),
            workspace,
            AccountChoice::Default,
            Vec::new(),
            cx,
        )
    });
    cx.run_until_parked();
    assert!(requests.borrow().contains(&Request::CopyAttachment {
        thread_id: ThreadId(9),
        from: ThreadId(1),
        id: image_id(),
    }));
    // The image itself, megabytes of it, doesn't come here and go back.
    assert!(!requests.borrow().iter().any(|request| matches!(
        request,
        Request::Attachment {
            thumbnail: false,
            ..
        } | Request::AddAttachment { .. }
    )));
    let draft = replaced
        .borrow_mut()
        .take()
        .expect("the thread was replaced");
    assert_eq!(draft.prompt, written);
    assert_eq!(draft.marks, [(image_id(), marks.clone())]);

    // The new thread's composer gets it all back, the image's marks with it.
    view.update(cx, |view, cx| {
        view.composer
            .update(cx, |composer, cx| composer.set_text("", cx));
        view.set_composer_draft(draft, cx);
    });
    view.read_with(cx, |view, cx| {
        assert_eq!(view.composer_prompt(cx), written);
        let marked: Vec<&MarkedImage> = view.marked_chips.values().collect();
        assert_eq!(
            marked,
            [&MarkedImage {
                original: image_id(),
                marks
            }]
        );
    });
}
/// The agent takes images.
fn accept_images(view: &Entity<AgentView>, cx: &mut VisualTestContext) {
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.update_state_for_test(
            |state| state.capabilities.prompt_capabilities.image = true,
            cx,
        )
    });
}

/// What the composer copies takes its images along: pasting it in a composer makes them
/// chips again, and pasting it anywhere else is its text.
#[gpui::test]
fn copying_from_the_composer_keeps_its_images(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let client = view.read_with(cx, |view, _| view.client.clone());
    serve_images(&client, cx);
    accept_images(&view, cx);
    let png = {
        use base64::Engine as _;
        base64::engine::general_purpose::STANDARD
            .decode(TINY_PNG)
            .expect("a PNG")
    };
    let focus = view.read_with(cx, |view, cx| view.composer.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    cx.simulate_input("In this ");
    view.update(cx, |view, cx| {
        view.insert_image(gpui::ImageFormat::Png, png, cx)
    });
    cx.run_until_parked();
    cx.simulate_input("it looks like that");
    let prompt =
        |cx: &mut VisualTestContext| view.read_with(cx, |view, cx| view.composer_prompt(cx));
    let written = prompt(cx);
    assert_eq!(
        written,
        [
            PromptPart::Text("In this ".into()),
            PromptPart::Image(image_id()),
            PromptPart::Text(" it looks like that".into()),
        ]
    );

    cx.simulate_keystrokes("secondary-a secondary-x");
    let item = cx.read_from_clipboard().expect("what was cut");
    assert_eq!(
        item.text().as_deref(),
        Some("In this @Image it looks like that")
    );
    assert_eq!(prompt(cx), Vec::<PromptPart>::new());

    cx.simulate_keystrokes("secondary-v");
    cx.run_until_parked();
    assert_eq!(prompt(cx), written);
}

/// A screenshot pasted while the agent starts, which hasn't said whether it takes images, is
/// an image; for one that then takes none, it goes to its machine as a file.
#[gpui::test]
fn a_pasted_screenshot_is_never_dropped(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let client = view.read_with(cx, |view, _| view.client.clone());
    client.update(cx, |client, _| {
        client.answer_for_test(|request| match request {
            Request::AddAttachment { .. } => Some(Response::Attachment(image_id())),
            Request::UploadFile { name, .. } => {
                Some(Response::UploadedFile(format!("/tmp/{name}").into()))
            }
            _ => None,
        })
    });
    let screenshot = gpui::ClipboardItem::new_image(&gpui::Image::from_bytes(
        gpui::ImageFormat::Png,
        b"not really a png".to_vec(),
    ));
    let paste = |cx: &mut VisualTestContext| {
        view.update(cx, |view, cx| {
            view.composer
                .update(cx, |composer, cx| composer.set_text("", cx));
            view.paste_into_composer(&screenshot, false, cx)
        });
        cx.run_until_parked();
        view.read_with(cx, |view, cx| view.composer_prompt(cx))
    };
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let set_status = |status: ConnectionStatus, cx: &mut VisualTestContext| {
        thread.update(cx, |thread, cx| thread.set_status_for_test(status, cx))
    };

    set_status(ConnectionStatus::Connecting, cx);
    assert_eq!(
        paste(cx),
        [PromptPart::Image(image_id()), PromptPart::Text(" ".into())]
    );
    set_status(ConnectionStatus::Ready, cx);
    assert_eq!(
        paste(cx),
        [
            PromptPart::Path("/tmp/pasted-image.png".into()),
            PromptPart::Text(" ".into())
        ]
    );
}

/// An image file is read off the main thread, its chip there at once, in the order dropped;
/// one too large is refused by its size, before any of it is read.
#[gpui::test]
fn dropped_images_are_read_in_the_background(cx: &mut TestAppContext) {
    let folder = tempfile::tempdir().expect("a temporary folder");
    let png = {
        use base64::Engine as _;
        base64::engine::general_purpose::STANDARD
            .decode(TINY_PNG)
            .expect("a PNG")
    };
    let shot = folder.path().join("shot.png");
    std::fs::write(&shot, png).expect("written");
    let huge = folder.path().join("huge.png");
    // Takes no room on disk.
    std::fs::File::create(&huge)
        .and_then(|file| file.set_len(5 * 1024 * 1024 * 1024))
        .expect("a sparse file");

    let (view, cx) = open(2, false, cx);
    let client = view.read_with(cx, |view, _| view.client.clone());
    serve_images(&client, cx);
    accept_images(&view, cx);
    view.update(cx, |view, cx| {
        view.mention_path(shot, cx);
        view.mention_path("/tmp/demo/README.md".into(), cx);
        assert_eq!(view.composer.read(cx).plain_text(), "@Image @README.md ");
        assert_eq!(view.uploads.len(), 1);
    });
    cx.run_until_parked();
    view.read_with(cx, |view, cx| {
        assert_eq!(
            view.composer_prompt(cx),
            [
                PromptPart::Image(image_id()),
                PromptPart::Text(" ".into()),
                PromptPart::Path("/tmp/demo/README.md".into()),
                PromptPart::Text(" ".into()),
            ]
        );
        let chip = &view.composer.read(cx).chips()[0];
        assert!(matches!(chip.preview, text_input::ChipPreview::Image(_)));
    });

    view.update(cx, |view, cx| view.mention_path(huge, cx));
    view.read_with(cx, |view, cx| {
        assert_eq!(view.composer.read(cx).chips().len(), 2);
        assert_eq!(
            view.attachment_error.as_deref(),
            Some("The image is larger than 32 MB.")
        );
    });
}

/// Add Image takes a picture agents don't as a file, as Files does, rather than nothing. A
/// picker that's closed attaches nothing and shows no error.
#[gpui::test]
fn a_picked_picture_of_another_kind_is_attached_as_a_file(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    accept_images(&view, cx);
    view.update_in(cx, |view, window, cx| view.pick_images(window, cx));
    cx.simulate_path_prompt_response(|_| None);
    cx.run_until_parked();
    view.read_with(cx, |view, cx| {
        assert!(view.composer.read(cx).chips().is_empty());
        assert!(view.attachment_error.is_none());
    });

    view.update_in(cx, |view, window, cx| view.pick_images(window, cx));
    cx.simulate_path_prompt_response(|_| Some(vec!["/tmp/photo.heic".into()]));
    cx.run_until_parked();
    let prompt = view.read_with(cx, |view, cx| view.composer_prompt(cx));
    assert!(prompt.contains(&PromptPart::Path("/tmp/photo.heic".into())));
}
