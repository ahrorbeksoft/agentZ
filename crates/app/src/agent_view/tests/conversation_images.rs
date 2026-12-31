//! Tests of images in the conversation: those a turn viewed, markdown and message images,
//! hover thumbnails, and copying from messages.

use super::*;

/// A tool call with these fields, for the images a turn viewed.
fn viewed_tool_call(
    id: &str,
    kind: acp::ToolKind,
    status: acp::ToolCallStatus,
    locations: &[&str],
    images: Vec<AttachmentId>,
) -> Entry {
    Entry::ToolCall(ToolCall {
        locations: locations.iter().map(PathBuf::from).collect(),
        images,
        ..ToolCall::new(acp::ToolCallId::new(id), id.into(), kind, status)
    })
}

/// t3code's `workEntriesViewedImages`: the images given back and the image files read,
/// each once, in the order they were viewed; nothing from a failed tool, from files that
/// aren't images, or from an edit; and those only a running read opens are pending.
#[test]
fn viewed_images_are_the_distinct_images_a_turn_opened() {
    use acp::{ToolCallStatus::*, ToolKind::*};
    let entries = vec![
        viewed_tool_call("shot", Other, Completed, &[], vec![image_id()]),
        viewed_tool_call("read", Read, Completed, &["/tmp/demo/Cart.PNG"], Vec::new()),
        viewed_tool_call(
            "again",
            Read,
            Completed,
            &["/tmp/demo/Cart.PNG"],
            Vec::new(),
        ),
        viewed_tool_call("code", Read, Completed, &["/tmp/demo/total.ts"], Vec::new()),
        viewed_tool_call("failed", Read, Failed, &["/tmp/demo/gone.png"], Vec::new()),
        viewed_tool_call("edit", Edit, Completed, &["/tmp/demo/logo.svg"], Vec::new()),
        viewed_tool_call("same", Other, Completed, &[], vec![image_id()]),
        viewed_tool_call(
            "open",
            Read,
            InProgress,
            &["/tmp/demo/next.webp"],
            Vec::new(),
        ),
    ];
    let images: Vec<(WorkImageSource, String, bool)> = viewed_work_images(&entries)
        .into_iter()
        .map(|image| (image.source, image.name.to_string(), image.pending))
        .collect();
    assert_eq!(
        images,
        vec![
            (
                WorkImageSource::Attachment(image_id()),
                "Image".into(),
                false
            ),
            (
                WorkImageSource::File("/tmp/demo/Cart.PNG".into()),
                "Cart.PNG".into(),
                false
            ),
            (
                WorkImageSource::File("/tmp/demo/next.webp".into()),
                "next.webp".into(),
                true
            ),
        ]
    );
}

/// An agent writes a screenshot again under the same name: each message that shows it asks for
/// the file anew, and drawing it again asks for nothing.
#[gpui::test]
fn a_picture_shown_again_is_read_again(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let client = view.read_with(cx, |view, _| view.client.clone());
    let files: Rc<RefCell<Vec<String>>> = Rc::default();
    client.update(cx, |client, _| {
        let files = files.clone();
        client.answer_for_test(move |request| {
            let Request::ImageFile { path, .. } = request else {
                return None;
            };
            files.borrow_mut().push(path.clone());
            Some(Response::AttachmentData(
                agentz_protocol::attachments::AttachmentData {
                    mime_type: "image/png".into(),
                    data: TINY_PNG.into(),
                },
            ))
        })
    });
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Show the page".into()),
                Entry::AgentMessage("Before: ![home](shots/home.png)".into()),
                Entry::UserMessage("Fix it".into()),
                Entry::AgentMessage("After: ![home](shots/home.png)".into()),
            ],
            cx,
        )
    });
    for _ in 0..3 {
        cx.run_until_parked();
        view.update(cx, |_, cx| cx.notify());
    }
    cx.run_until_parked();
    assert_eq!(*files.borrow(), ["shots/home.png"; 2]);
}

/// The images a run viewed show at its end, each once, in the order they were viewed, and
/// none while the turn is folded; a click opens one in the viewer, with arrows to the
/// others.
#[gpui::test]
fn viewed_images_show_at_the_end_of_their_run(cx: &mut TestAppContext) {
    use acp::{ToolCallStatus::*, ToolKind::*};
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let client = view.read_with(cx, |view, _| view.client.clone());
    // Every image is there, and the files asked for are kept.
    let files: Rc<RefCell<Vec<String>>> = Rc::default();
    client.update(cx, |client, _| {
        let files = files.clone();
        client.answer_for_test(move |request| {
            match request {
                Request::ImageFile { path, .. } => files.borrow_mut().push(path.clone()),
                Request::Attachment { .. } => {}
                _ => return None,
            }
            Some(Response::AttachmentData(
                agentz_protocol::attachments::AttachmentData {
                    mime_type: "image/png".into(),
                    data: TINY_PNG.into(),
                },
            ))
        })
    });
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Check the cart page".into()),
                viewed_tool_call("shot", Other, Completed, &[], vec![image_id()]),
                viewed_tool_call("read", Read, Completed, &["shots/cart.png"], Vec::new()),
                viewed_tool_call("again", Read, Completed, &["shots/cart.png"], Vec::new()),
                viewed_tool_call("code", Read, Completed, &["src/total.ts"], Vec::new()),
                Entry::AgentMessage("The cart looks right.".into()),
            ],
            cx,
        )
    });
    cx.run_until_parked();
    assert!(
        cx.debug_bounds("viewed-image-1-0").is_none(),
        "a folded turn shows none"
    );
    click_on("turn-head-1", cx);
    let line = cx.debug_bounds("work-group-1").expect("the run's line");
    assert!(
        cx.debug_bounds("tool-call-row-1").is_none(),
        "the run is closed"
    );
    let first = cx
        .debug_bounds("viewed-image-1-0")
        .expect("the image given back");
    let second = cx
        .debug_bounds("viewed-image-1-1")
        .expect("the image file read");
    assert!(cx.debug_bounds("viewed-image-1-2").is_none(), "each once");
    assert!(first.top() >= line.bottom(), "under the line");
    assert!(second.left() > first.left(), "in the order viewed");
    assert_eq!(
        *files.borrow(),
        vec!["shots/cart.png".to_string()],
        "the file is fetched once, from the thread's machine"
    );

    cx.simulate_click(second.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("image-viewer").is_some());
    assert_eq!(
        viewer_caption(&view, cx).as_deref(),
        Some("cart.png · 2 of 2")
    );
    cx.simulate_keystrokes("left");
    assert_eq!(viewer_caption(&view, cx).as_deref(), Some("Image · 1 of 2"));
}

/// An image the agent's markdown names by its path loads from the thread's machine, as
/// t3code shows a message's media files: at its own size up to 30rem, opening whole in the
/// viewer under its alt text. One that isn't there says so.
#[gpui::test]
fn a_markdown_image_loads_from_the_threads_machine(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let client = view.read_with(cx, |view, _| view.client.clone());
    // Only the file it names, at the path it names it by, is there.
    client.update(cx, |client, _| {
        client.answer_for_test(|request| match request {
            Request::ImageFile { path, .. } if path == "shots/cart.png" => Some(
                Response::AttachmentData(agentz_protocol::attachments::AttachmentData {
                    mime_type: "image/png".into(),
                    data: TALL_PNG.into(),
                }),
            ),
            _ => None,
        })
    });
    let reply = "Here it is:\n\n![The cart](shots/cart.png)\n\n![Gone](missing.png)";
    assert_eq!(reply.find("!["), Some(13));
    assert_eq!(reply.find("![Gone"), Some(42));
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Show me".into()),
                Entry::AgentMessage(reply.into()),
            ],
            cx,
        )
    });
    cx.run_until_parked();
    let image = cx.debug_bounds("markdown-image-1-0-13").expect("the image");
    // 100 by 2000 pixels, fitted into 480, in a one-pixel border.
    assert_eq!(image.size, gpui::size(px(26.), px(482.)));

    // One that can't load says so, in a line.
    let missing = cx
        .debug_bounds("markdown-image-1-0-42")
        .expect("the missing image");
    assert!(missing.size.height < px(40.), "{missing:?}");

    cx.simulate_click(image.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(viewer_caption(&view, cx).as_deref(), Some("The cart"));
}

/// The user's images show in their message where they were written, as the chips the
/// composer draws for them and not as thumbnails above it. The mouse on one shows its
/// thumbnail, and a click opens it, with arrows to the message's other images.
#[gpui::test]
fn a_messages_images_show_in_place_as_chips(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let client = view.read_with(cx, |view, _| view.client.clone());
    serve_images(&client, cx);
    let second = AttachmentId::parse(&format!("{}.png", "cd".repeat(32))).expect("an id");
    let message = format!(
        "{} In this one the sidebar is cut off, and in this: {} it's not.",
        image_id().markdown_link(),
        second.markdown_link()
    );
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(vec![Entry::UserMessage(message.clone())], cx)
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("message-image-0-0").is_none());
    let markdown = view.read_with(cx, |view, cx| {
        view.markdowns[&(0, 0)].read(cx).source().to_string()
    });
    assert_eq!(markdown, message);

    // The first image's chip starts the message's text.
    let text = cx.debug_bounds("inner").expect("the message's text");
    let on_chip = gpui::point(text.left() + px(3.), text.top() + px(10.));
    assert!(cx.debug_bounds("image-hover-preview").is_none());
    cx.simulate_mouse_move(on_chip, None, gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("image-hover-preview").is_some());
    let past_chip = gpui::point(text.left() + px(300.), on_chip.y);
    cx.simulate_mouse_move(past_chip, None, gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("image-hover-preview").is_none());

    cx.simulate_click(on_chip, gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(viewer_caption(&view, cx).as_deref(), Some("Image · 1 of 2"));
    cx.simulate_keystrokes("right");
    assert_eq!(viewer_caption(&view, cx).as_deref(), Some("Image · 2 of 2"));
}

/// A message of only an image shows its chip, and the turn rail names it as the composer's
/// chip copies.
#[test]
fn a_turn_names_its_images_in_its_preview() {
    let entries = [
        Entry::UserMessage(format!("Why {} ?", image_id().markdown_link())),
        Entry::AgentMessage(format!("Because.\n\n{}", image_id().markdown_link())),
    ];
    let (message, reply) = turn_preview(&entries, &[], &[0], 0);
    assert_eq!(message.as_ref(), "Why @Image ?");
    assert_eq!(reply.as_deref(), Some("Because."));
}

/// An image in the agent's reply shows as a thumbnail where it is in the text.
#[gpui::test]
fn an_agents_image_shows_where_it_is(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let client = view.read_with(cx, |view, _| view.client.clone());
    serve_images(&client, cx);
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Fix it".into()),
                Entry::AgentMessage(format!(
                    "Here's the window after the fix:\n\n{}\n\nIt fits now.",
                    image_id().markdown_link()
                )),
            ],
            cx,
        )
    });
    cx.run_until_parked();
    let row = cx
        .debug_bounds("conversation-row-2")
        .expect("the agent's message");
    let thumbnail = cx
        .debug_bounds("message-image-1-0")
        .expect("the image's thumbnail");
    assert_eq!(thumbnail.size, MESSAGE_IMAGE_SIZE);
    // Text above it and below it.
    assert!(thumbnail.top() > row.top() + px(20.));
    assert!(thumbnail.bottom() < row.bottom() - px(20.));
    let texts = view.read_with(cx, |view, cx| {
        [(1, 0), (1, 2)].map(|key| view.markdowns[&key].read(cx).source().to_string())
    });
    assert_eq!(texts, ["Here's the window after the fix:", "It fits now."]);
}

/// An image taller than the room for it shrinks to fit, keeping its shape, in a tool's
/// output and in the viewer.
#[gpui::test]
fn a_tall_image_fits_whole(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let client = view.read_with(cx, |view, _| view.client.clone());
    serve_image(&client, TALL_PNG, cx);
    let Entry::ToolCall(mut screenshot) = tool_call(acp::ToolCallStatus::Completed) else {
        panic!("a tool call");
    };
    screenshot.text.clear();
    screenshot.images = vec![image_id()];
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
    let row = cx
        .debug_bounds("tool-call-row-1")
        .expect("the tool call's row");
    cx.simulate_click(row.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    settle_motion(cx);
    let image = cx.debug_bounds("tool-image-1-0").expect("the tool's image");
    // In its border.
    assert_eq!(image.size.height, TOOL_IMAGE_SIZE.height + px(2.));

    cx.simulate_click(image.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    let viewport = cx.update(|window, _| window.viewport_size());
    let whole = cx
        .debug_bounds("image-viewer-image")
        .expect("the viewer's image");
    assert!(whole.top() >= px(0.) && whole.bottom() <= viewport.height);
    assert!(whole.size.height > viewport.height / 2.);
    let shape = whole.size.width / whole.size.height;
    assert!((shape - 0.05).abs() < 0.001, "{shape}");
}

/// An image link where images don't show as thumbnails, as in a thought, shows the image's
/// thumbnail while the mouse is on it.
#[gpui::test]
fn hovering_an_image_link_shows_its_thumbnail(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    show_thinking(cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let client = view.read_with(cx, |view, _| view.client.clone());
    serve_images(&client, cx);
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Describe it".into()),
                Entry::AgentThought(format!("{} is a red dot.", image_id().markdown_link())),
            ],
            cx,
        );
        thread.set_working_for_test(true, cx);
    });
    cx.run_until_parked();
    // The running turn's last step is its live line, which opens to it.
    click_on("work-live-1", cx);
    let row = cx
        .debug_bounds("thinking-row-1")
        .expect("the thought's row");
    cx.simulate_click(row.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    settle_motion(cx);
    let thought = cx.debug_bounds("thinking-content-1").expect("the thought");
    // Its first line, past its border.
    let on_link = gpui::point(thought.left() + px(30.), thought.top() + px(12.));
    cx.simulate_mouse_move(on_link, None, gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("image-hover-preview").is_some());

    let past_text = gpui::point(thought.right() - px(30.), on_link.y);
    cx.simulate_mouse_move(past_text, None, gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("image-hover-preview").is_none());
}

/// What copying a selection with an image's chip in it gives for the chip is what copying
/// the composer's chip gives.
#[gpui::test]
fn copying_a_selected_image_chip_gives_its_mention(cx: &mut TestAppContext) {
    cx.update(crate::init_for_test);
    let source = format!("In {} it looks wrong", image_id().markdown_link());
    let (_, cx) = cx.add_window_view(|_, cx| {
        let markdown = cx.new(|cx| Markdown::new(source.into(), None, None, cx));
        MarkdownView(markdown)
    });
    cx.run_until_parked();
    let bounds = cx.debug_bounds("markdown").expect("the message");
    let start = gpui::point(bounds.left() + px(1.), bounds.top() + px(8.));
    let end = gpui::point(bounds.right() - px(1.), bounds.top() + px(8.));
    cx.simulate_mouse_down(start, gpui::MouseButton::Left, gpui::Modifiers::none());
    cx.simulate_mouse_move(end, gpui::MouseButton::Left, gpui::Modifiers::none());
    cx.simulate_mouse_up(end, gpui::MouseButton::Left, gpui::Modifiers::none());
    cx.simulate_keystrokes("secondary-c");
    let copied = cx.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(copied.as_deref(), Some("In @Image it looks wrong"));
}

struct MarkdownView(Entity<Markdown>);

impl Render for MarkdownView {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let style = MarkdownStyle {
            link_chip: Some(Rc::new(|url, _, _| image_chip(url))),
            ..MarkdownStyle::default()
        };
        div()
            .w(px(600.))
            .debug_selector(|| "markdown".into())
            .child(MarkdownElement::new(self.0.clone(), style))
    }
}

/// A screenshot tool call, opened, whose image is `size` when that's known.
fn open_screenshot(
    view: &Entity<AgentView>,
    size: Option<agentz_protocol::thread::ImageSize>,
    cx: &mut VisualTestContext,
) {
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let Entry::ToolCall(mut screenshot) = tool_call(acp::ToolCallStatus::Completed) else {
        panic!("a tool call");
    };
    screenshot.text.clear();
    screenshot.images = vec![image_id()];
    screenshot.image_sizes = vec![size];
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
    open_work(view, cx);
    let row = cx
        .debug_bounds("tool-call-row-1")
        .expect("the tool call's row");
    cx.simulate_click(row.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    settle_motion(cx);
}

/// While a tool's image loads, it holds the room it will take, so the conversation doesn't
/// open under it as it comes: its size fitted as it will draw (`a_tall_image_fits_whole`'s
/// image), or a 16:9 slot when its size isn't known.
#[gpui::test]
fn a_tool_image_holds_its_room_while_it_loads(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let client = view.read_with(cx, |view, _| view.client.clone());
    client.update(cx, |client, _| client.hold_unanswered_for_test());
    open_screenshot(
        &view,
        Some(agentz_protocol::thread::ImageSize {
            width: 100,
            height: 2000,
            bytes: 2048,
        }),
        cx,
    );
    let image = cx.debug_bounds("tool-image-1-0").expect("the tool's image");
    // As loaded, in its border.
    assert_eq!(image.size.height, TOOL_IMAGE_SIZE.height + px(2.));
    // Layout rounds it to the pixel, as it does the image.
    let width = px(100. * 384. / 2000.) + px(2.);
    assert!((image.size.width - width).abs() <= px(1.), "{image:?}");
}

#[gpui::test]
fn a_tool_image_of_unknown_size_holds_a_slot_while_it_loads(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let client = view.read_with(cx, |view, _| view.client.clone());
    client.update(cx, |client, _| client.hold_unanswered_for_test());
    open_screenshot(&view, None, cx);
    let image = cx.debug_bounds("tool-image-1-0").expect("the tool's image");
    assert_eq!(
        image.size,
        gpui::size(
            TOOL_IMAGE_SIZE.width + px(2.),
            TOOL_IMAGE_SIZE.width * (9. / 16.) + px(2.)
        )
    );
}

/// A tool's image that can't load says so, as a markdown image does, rather than drawing
/// nothing.
#[gpui::test]
fn a_tool_image_that_cant_load_says_so(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    open_screenshot(&view, None, cx);
    let image = cx.debug_bounds("tool-image-1-0").expect("the tool's image");
    assert!(image.size.height > px(16.), "{image:?}");
    assert!(image.size.width > px(64.), "{image:?}");
}

/// The images a turn viewed, with an image file read, laid out once its turn is open.
fn open_viewed_image(holds: bool, cx: &mut TestAppContext) -> gpui::Bounds<Pixels> {
    use acp::{ToolCallStatus::*, ToolKind::*};
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let client = view.read_with(cx, |view, _| view.client.clone());
    if holds {
        client.update(cx, |client, _| client.hold_unanswered_for_test());
    }
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Check the cart page".into()),
                viewed_tool_call("read", Read, Completed, &["shots/cart.png"], Vec::new()),
                viewed_tool_call("code", Read, Completed, &["src/total.ts"], Vec::new()),
                Entry::AgentMessage("The cart looks right.".into()),
            ],
            cx,
        )
    });
    cx.run_until_parked();
    click_on("turn-head-1", cx);
    cx.debug_bounds("viewed-image-1-0")
        .expect("the image file read")
}

/// An image a turn viewed holds a slot as tall as most take while it loads, rather than a
/// sliver that opens once it's there.
#[gpui::test]
fn a_viewed_image_holds_a_slot_while_it_loads(cx: &mut TestAppContext) {
    let image = open_viewed_image(true, cx);
    assert_eq!(image.size.height, px(162.));
    assert!(
        (image.size.width - px(160. * 16. / 9. + 2.)).abs() <= px(1.),
        "{image:?}"
    );
}

/// An image a turn viewed that can't load shows as a placeholder, rather than nothing.
#[gpui::test]
fn a_viewed_image_that_cant_load_is_a_placeholder(cx: &mut TestAppContext) {
    let image = open_viewed_image(false, cx);
    assert_eq!(image.size, gpui::size(px(64.), px(64.)));
}

/// Viewed images show immediately during a running turn (matching t3code's active work rows):
/// a placeholder while the read runs, then the thumbnail as soon as the read finishes, without
/// waiting for the turn to end or a steer to split the run.
#[gpui::test]
fn viewed_images_show_while_a_turn_is_running(cx: &mut TestAppContext) {
    use acp::{ToolCallStatus::*, ToolKind::*};
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let client = view.read_with(cx, |view, _| view.client.clone());
    client.update(cx, |client, _| {
        client.answer_for_test(|request| match request {
            Request::ImageFile { .. } | Request::Attachment { .. } => Some(
                Response::AttachmentData(agentz_protocol::attachments::AttachmentData {
                    mime_type: "image/png".into(),
                    data: TALL_PNG.into(),
                }),
            ),
            _ => None,
        })
    });
    // While the read is still running in a live group, a pending placeholder shows right away.
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Inspect the screenshot".into()),
                viewed_tool_call("read", Read, InProgress, &["shots/live.png"], Vec::new()),
            ],
            cx,
        );
        thread.set_working_for_test(true, cx);
    });
    cx.run_until_parked();
    let live = cx.debug_bounds("work-live-1").expect("the live work line");
    let pending = cx
        .debug_bounds("viewed-image-1-0")
        .expect("pending viewed image shows during a live turn");
    assert_eq!(pending.size, gpui::size(px(64.), px(64.)));
    assert!(pending.top() >= live.bottom(), "under the live line");

    // Once the read completes (still inside the same running turn), the thumbnail loads and
    // opens in the viewer on click.
    let mut read_by_input = ToolCall::new(
        acp::ToolCallId::new("read-2"),
        "read_file".into(),
        Read,
        Completed,
    );
    read_by_input.raw_input = Some("{\"Path\": \"shots/second.png\"}".into());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Inspect the screenshot".into()),
                viewed_tool_call("read", Read, Completed, &["shots/live.png"], Vec::new()),
                Entry::ToolCall(read_by_input),
                viewed_tool_call("code", Read, InProgress, &["src/lib.rs"], Vec::new()),
            ],
            cx,
        );
    });
    cx.run_until_parked();
    let first = cx
        .debug_bounds("viewed-image-1-0")
        .expect("completed viewed image shows while turn is still working");
    let second = cx
        .debug_bounds("viewed-image-1-1")
        .expect("read_file with capitalized Path input is recognized as viewed");
    assert_ne!(first.size, gpui::size(px(64.), px(64.)));
    assert!(second.left() > first.left());

    cx.simulate_click(first.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(
        viewer_caption(&view, cx).as_deref(),
        Some("live.png · 1 of 2")
    );
}

/// A single-step work run renders as `Row::Entry` instead of `Row::Group` and still shows its
/// viewed image strip underneath (hiding it only when the tool call's own screenshot card is
/// opened so it isn't shown twice).
#[gpui::test]
fn a_single_step_image_read_shows_its_viewed_image(cx: &mut TestAppContext) {
    use acp::{ToolCallStatus::*, ToolKind::*};
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let client = view.read_with(cx, |view, _| view.client.clone());
    client.update(cx, |client, _| {
        client.answer_for_test(|request| match request {
            Request::ImageFile { .. } | Request::Attachment { .. } => Some(
                Response::AttachmentData(agentz_protocol::attachments::AttachmentData {
                    mime_type: "image/png".into(),
                    data: TINY_PNG.into(),
                }),
            ),
            _ => None,
        })
    });
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Check the screenshot".into()),
                viewed_tool_call("shot", Other, Completed, &[], vec![image_id()]),
                Entry::AgentMessage("Looks good.".into()),
            ],
            cx,
        );
    });
    cx.run_until_parked();
    click_on("turn-head-1", cx);
    let row = cx
        .debug_bounds("tool-call-row-1")
        .expect("single-step tool call renders as Row::Entry");
    let thumb = cx
        .debug_bounds("viewed-image-1-0")
        .expect("single-step tool call still shows its viewed image");
    assert!(thumb.top() >= row.bottom());

    // Expanding the tool call shows its own screenshot card instead of duplicating the strip.
    cx.simulate_click(row.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    settle_motion(cx);
    assert!(cx.debug_bounds("tool-image-1-0").is_some());
    assert!(cx.debug_bounds("viewed-image-1-0").is_none());
}

/// A work group asks for its files' small copies, which stay cached across virtualized list
/// unmounts/remounts and cache cap pressure without reverting to dark loading slots or
/// refetching from the server.
#[gpui::test]
fn viewed_work_images_stay_cached_across_scroll_and_cap_pressure(cx: &mut TestAppContext) {
    use acp::{ToolCallStatus::*, ToolKind::*};
    use base64::Engine as _;

    // As the server scales a 1200 × 800 one: 640 × 427, 1.09 MiB in memory.
    let mut wide_png = Vec::new();
    image::RgbaImage::from_pixel(640, 427, image::Rgba([20, 90, 180, 255]))
        .write_to(
            &mut std::io::Cursor::new(&mut wide_png),
            image::ImageFormat::Png,
        )
        .expect("encoded wide png");
    let wide_png_b64: std::sync::Arc<str> = base64::engine::general_purpose::STANDARD
        .encode(&wide_png)
        .into();

    let (view, cx) = open(2, false, cx);
    // Cap is smaller than 6 full-resolution originals (~23 MiB) but comfortably fits 6
    // thumbnails (~6.5 MiB).
    cx.update(|_, cx| crate::image_assets::set_image_asset_cap_for_test(10 * 1024 * 1024, cx));

    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let client = view.read_with(cx, |view, _| view.client.clone());
    let fetches: Rc<RefCell<Vec<String>>> = Rc::default();
    client.update(cx, |client, _| {
        let fetches = fetches.clone();
        let wide_png_b64 = wide_png_b64.clone();
        client.answer_for_test(move |request| match request {
            Request::ImageFile {
                path,
                thumbnail: true,
                ..
            } => {
                fetches.borrow_mut().push(path.clone());
                Some(Response::AttachmentData(
                    agentz_protocol::attachments::AttachmentData {
                        mime_type: "image/png".into(),
                        data: wide_png_b64.to_string(),
                    },
                ))
            }
            _ => None,
        })
    });

    // One work group reading 6 distinct screenshots, followed by enough messages to scroll the
    // work group well past ListState's 2048 px overdraw so the row unmounts and remounts.
    let mut entries = vec![Entry::UserMessage("Inspect all 6 screenshots".into())];
    for index in 0..6 {
        entries.push(viewed_tool_call(
            &format!("read-{index}"),
            Read,
            Completed,
            &[&format!("shots/shot-{index}.png")],
            Vec::new(),
        ));
    }
    entries.push(Entry::AgentMessage("All 6 screenshots inspected.".into()));
    let filler = "Filler paragraph line.\n\n".repeat(12);
    for turn in 0..30 {
        entries.push(Entry::UserMessage(format!("Follow-up {turn}")));
        entries.push(Entry::AgentMessage(filler.clone()));
    }
    thread.update(cx, |thread, cx| thread.set_entries_for_test(entries, cx));
    cx.run_until_parked();

    // Scroll to the top and open the first turn's work group.
    view.update(cx, |view, cx| {
        view.list_state.scroll_to(gpui::ListOffset {
            item_ix: 0,
            offset_in_item: px(0.),
        });
        cx.notify();
    });
    cx.run_until_parked();
    click_on("turn-head-1", cx);

    const SELECTORS: [&str; 6] = [
        "viewed-image-1-0",
        "viewed-image-1-1",
        "viewed-image-1-2",
        "viewed-image-1-3",
        "viewed-image-1-4",
        "viewed-image-1-5",
    ];

    // Every thumbnail loads once at its 3:2 fitted width (240 px + 2 px border), not the
    // 16:9 loading slot (284 px + 2 px border).
    let expected_width = px(160. * 1.5) + px(2.);
    for selector in SELECTORS {
        let bounds = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} rendered"));
        assert!(
            (bounds.size.width - expected_width).abs() <= px(2.),
            "expected fitted 3:2 thumbnail (~{expected_width:?}), got {bounds:?}"
        );
    }
    assert_eq!(fetches.borrow().len(), 6, "each file fetched exactly once");

    // Scroll all the way to the bottom so the work group unmounts from ListState.
    view.update(cx, |view, cx| {
        let last = view.rows.len().saturating_sub(1);
        view.list_state.scroll_to(gpui::ListOffset {
            item_ix: last,
            offset_in_item: px(0.),
        });
        cx.notify();
    });
    cx.run_until_parked();
    assert!(
        cx.debug_bounds("viewed-image-1-0").is_none(),
        "work group unmounted while scrolled to the bottom"
    );

    // Scroll back to the work group: all 6 thumbnails remain cached with zero refetches.
    view.update(cx, |view, cx| {
        view.list_state.scroll_to(gpui::ListOffset {
            item_ix: 0,
            offset_in_item: px(0.),
        });
        cx.notify();
    });
    cx.run_until_parked();
    for selector in SELECTORS {
        let bounds = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} remounted"));
        assert!(
            (bounds.size.width - expected_width).abs() <= px(2.),
            "remounted thumbnail should not revert to loading slot: {bounds:?}"
        );
    }
    assert_eq!(
        fetches.borrow().len(),
        6,
        "scrolling back did not refetch any thumbnail"
    );

    // Even when the cache cap is tighter than the 6 active thumbnails combined, re-rendering
    // the visible work group never evicts its own thumbnails or starts reloading.
    cx.update(|_, cx| crate::image_assets::set_image_asset_cap_for_test(2 * 1024 * 1024, cx));
    for _ in 0..3 {
        view.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
    }
    for selector in SELECTORS {
        let bounds = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} stayed visible"));
        assert!(
            (bounds.size.width - expected_width).abs() <= px(2.),
            "active thumbnails must not thrash back into loading slots: {bounds:?}"
        );
    }
    assert_eq!(
        fetches.borrow().len(),
        6,
        "tight cap did not thrash active visible thumbnails"
    );
}

/// A picture the agent made shows large while its turn works, then under the reply, where it
/// stays as the work folds away; a turn with no reply keeps it under its work.
#[gpui::test]
fn a_generated_picture_stays_in_view_once_its_turn_ends(cx: &mut TestAppContext) {
    use acp::{ToolCallStatus::*, ToolKind::*};
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let client = view.read_with(cx, |view, _| view.client.clone());
    client.update(cx, |client, _| {
        client.answer_for_test(|request| match request {
            Request::Attachment { .. } => Some(Response::AttachmentData(
                agentz_protocol::attachments::AttachmentData {
                    mime_type: "image/png".into(),
                    data: TALL_PNG.into(),
                },
            )),
            _ => None,
        })
    });
    let made = viewed_tool_call("Image generation", Other, Completed, &[], vec![image_id()]);
    let show = |reply: Option<&str>, ended: bool, cx: &mut VisualTestContext| {
        let mut entries = vec![Entry::UserMessage("Draw a cat".into()), made.clone()];
        entries.extend(reply.map(|reply| Entry::AgentMessage(reply.into())));
        let turn = agentz_protocol::thread::TurnTime {
            entries_start: 1,
            entries_end: entries.len(),
            duration: Duration::from_secs(20),
            agent: None,
            model: None,
            effort: None,
            model_changes: Vec::new(),
            outcome: agentz_protocol::thread::TurnOutcome::Completed,
            ended_at: None,
            failure: None,
        };
        thread.update(cx, |thread, cx| {
            thread.set_entries_for_test(entries, cx);
            thread.update_state_for_test(
                |state| state.finished_turns = ended.then_some(turn).into_iter().collect(),
                cx,
            );
        });
        cx.run_until_parked();
    };

    show(Some("Here's your cat."), true, cx);
    assert!(cx.debug_bounds("tool-call-row-1").is_none(), "folded");
    let picture = cx.debug_bounds("generated-image-2-0").expect("the picture");
    assert!(picture.size.height > px(400.), "{picture:?}");
    click_on("turn-head-1", cx);
    settle_motion(cx);
    assert!(cx.debug_bounds("viewed-image-1-0").is_none(), "only once");
    assert!(cx.debug_bounds("generated-image-2-0").is_some());

    show(None, true, cx);
    let picture = cx.debug_bounds("viewed-image-1-0").expect("the picture");
    assert!(picture.size.height > px(400.), "{picture:?}");
}
