//! Tests of files in the tabbed panel (`design/panels`, topics 6 E and 12 to 15): the thread
//! panel's Files row gives the panel to the explorer, a file picked there opens as a tab, and
//! lines sent from it land in the thread's composer.

use agentz_protocol::browser_files::{BrowserFilesRequest, BrowserFilesResponse};
use agentz_protocol::{FileEntry, FileListing, Request, Response};
use base64::Engine as _;
use gpui::{Modifiers, TestAppContext, VisualTestContext};
use projects::ThreadId;

use super::panel_tests::{open, open_beside, open_shell};
use super::*;
use crate::tabbed_panel::PanelTab;

fn click(selector: &'static str, cx: &mut VisualTestContext) {
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is shown"));
    cx.simulate_click(bounds.center(), Modifiers::none());
    cx.run_until_parked();
}

fn answer_files(shell: &Entity<Shell>, cx: &mut VisualTestContext) {
    shell.update(cx, |shell, cx| {
        let client = shell
            .machines
            .read(cx)
            .client(MachineId::Local, cx)
            .expect("This Mac");
        client.update(cx, |client, cx| {
            client.set_online_for_test(cx);
            client.answer_for_test(|request| match request {
                Request::ListFiles(_) => Some(Response::Files(FileListing {
                    root: "/tmp/demo".into(),
                    entries: vec![FileEntry {
                        path: "pay.ts".into(),
                        is_dir: false,
                    }],
                })),
                Request::FileStatuses(_) => Some(Response::FileStatuses(Vec::new())),
                Request::BrowserFiles(BrowserFilesRequest::ReadFile { .. }) => {
                    Some(Response::BrowserFiles(BrowserFilesResponse::File {
                        name: "pay.ts".into(),
                        data: base64::engine::general_purpose::STANDARD
                            .encode("let a = 1;\nlet b = 2;\nlet c = 3;\n"),
                    }))
                }
                _ => None,
            })
        });
    });
}

/// ⌘⇧E shows the thread's files in its panel, hidden or not, ready to find one.
#[gpui::test]
fn cmd_shift_e_shows_the_threads_files(cx: &mut TestAppContext) {
    let (shell, cx) = open_shell(cx);
    answer_files(&shell, cx);
    open(&shell, 5, cx);
    click("thread-header-details", cx);
    assert!(cx.debug_bounds("thread-inspector").is_none());

    cx.simulate_keystrokes(crate::platform_keys("cmd-shift-e", "ctrl-shift-e"));
    cx.run_until_parked();
    assert!(cx.debug_bounds("thread-inspector").is_some());
    assert!(cx.debug_bounds("file-row-pay.ts").is_some());
    cx.simulate_input("nothing like it");
    cx.run_until_parked();
    assert!(cx.debug_bounds("file-row-pay.ts").is_none());
}

/// Floating over a narrow thread, the files start with an empty search each time they open;
/// Escape clears what's typed before it closes them, and a click outside or a file picked there
/// closes them too, after which the panel opens on the details.
#[gpui::test]
fn the_floating_files_start_empty_and_close(cx: &mut TestAppContext) {
    let (shell, cx) = open_shell(cx);
    answer_files(&shell, cx);
    cx.simulate_resize(gpui::size(px(900.), px(800.)));
    open(&shell, 5, cx);
    assert!(cx.debug_bounds("thread-inspector").is_none());
    let browse = |cx: &mut VisualTestContext| {
        cx.simulate_keystrokes(crate::platform_keys("cmd-shift-e", "ctrl-shift-e"));
        cx.run_until_parked();
        assert!(cx.debug_bounds("file-explorer").is_some());
    };
    let search = |text: &str, cx: &mut VisualTestContext| {
        cx.simulate_input(text);
        cx.run_until_parked();
        cx.debug_bounds("file-row-pay.ts").is_some()
    };

    browse(cx);
    assert!(!search("nothing", cx));
    // Again while they show: what's typed next takes its place.
    browse(cx);
    assert!(search("pay", cx));
    assert!(!search("nothing", cx));
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("file-row-pay.ts").is_some(), "cleared");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("thread-inspector").is_none(), "closed");

    browse(cx);
    assert!(!search("nothing", cx));
    let composer = cx.debug_bounds("composer-card").expect("the composer");
    cx.simulate_click(
        gpui::point(composer.left() + px(20.), composer.top() + px(20.)),
        Modifiers::none(),
    );
    cx.run_until_parked();
    assert!(cx.debug_bounds("thread-inspector").is_none());
    browse(cx);
    assert!(cx.debug_bounds("file-row-pay.ts").is_some(), "a new search");

    click("file-row-pay.ts", cx);
    assert!(cx.debug_bounds("full-place").is_some());
    click("full-place-back", cx);
    assert!(cx.debug_bounds("full-place").is_none());
    assert!(cx.debug_bounds("thread-inspector").is_none());
    click("thread-header-details", cx);
    assert!(cx.debug_bounds("thread-inspector").is_some());
    assert!(cx.debug_bounds("file-explorer").is_none());
}

/// Files opens the explorer in the thread panel, and Details goes back; a file picked there
/// opens as a tab, whose lines ⌘L mentions in the thread's composer.
#[gpui::test]
fn a_file_from_the_explorer_opens_as_a_tab_and_sends_lines(cx: &mut TestAppContext) {
    let (shell, cx) = open_shell(cx);
    crate::agent_view::show_every_block(cx);
    answer_files(&shell, cx);
    open_beside(&shell, 5, cx);
    click("inspector-files", cx);
    assert!(cx.debug_bounds("file-explorer").is_some());
    click("file-explorer-back", cx);
    assert!(cx.debug_bounds("file-explorer").is_none());
    click("inspector-files", cx);
    click("file-row-pay.ts", cx);

    assert!(cx.debug_bounds("panel-tab-file-/tmp/demo/pay.ts").is_some());
    let tabs = shell.read_with(cx, |shell, cx| shell.panel_tabs(cx).map(|(_, tabs)| tabs));
    assert!(tabs.is_some_and(|tabs| tabs.shows(&PanelTab::File {
        machine: MachineId::Local.slug(),
        path: "/tmp/demo/pay.ts".into(),
    })));
    click("file-line-2", cx);
    let line = cx.debug_bounds("file-line-3").expect("line 3");
    cx.simulate_click(line.center(), Modifiers::shift());
    cx.run_until_parked();
    cx.simulate_keystrokes(text_input::secondary!("l"));
    cx.run_until_parked();

    let prompt = shell.read_with(cx, |shell, cx| {
        let key = ThreadKey {
            machine: MachineId::Local,
            thread: ThreadId(5),
        };
        match &shell.open_threads.get(&key).map(|open| &open.view) {
            Some(ThreadView::Agent(view)) => view.read(cx).composer_prompt_for_test(cx),
            _ => Vec::new(),
        }
    });
    assert!(
        prompt.contains(&agentz_protocol::PromptPart::Text(
            "\npay.ts:2–3\n```\nlet b = 2;\nlet c = 3;\n```\n".into()
        )),
        "{prompt:?}"
    );
}

/// A link to a file in the conversation opens it as a tab, at its line.
#[gpui::test]
fn a_link_opens_its_file_as_a_tab_at_its_line(cx: &mut TestAppContext) {
    let (shell, cx) = open_shell(cx);
    answer_files(&shell, cx);
    open_beside(&shell, 5, cx);
    shell.update_in(cx, |shell, window, cx| {
        shell.open_file_in_panel(
            MachineId::Local,
            std::path::Path::new("/tmp/demo/pay.ts"),
            Some(3),
            window,
            cx,
        )
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("panel-tab-file-/tmp/demo/pay.ts").is_some());
    assert!(cx.debug_bounds("file-line-3").is_some());
}

/// A one-color picture as a file has it.
fn png(width: u32, height: u32) -> String {
    let mut bytes = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(width, height, image::Rgba([200, 90, 60, 255]))
        .write_to(&mut bytes, image::ImageFormat::Png)
        .expect("a picture");
    base64::engine::general_purpose::STANDARD.encode(bytes.into_inner())
}

/// Opens a picture of a thread that has two and a video, in a panel `panel` wide.
fn open_picture(
    window: gpui::Size<Pixels>,
    panel: Pixels,
    cx: &mut TestAppContext,
) -> (Entity<Shell>, &mut VisualTestContext) {
    let reply = "[cart.png](out/cart.png), [pay.png](out/pay.png) and [demo.mp4](demo.mp4)";
    open_picture_of(reply.into(), window, panel, cx)
}

/// Opens cart.png of a thread whose agent replied with `reply`.
fn open_picture_of(
    reply: String,
    window: gpui::Size<Pixels>,
    panel: Pixels,
    cx: &mut TestAppContext,
) -> (Entity<Shell>, &mut VisualTestContext) {
    let (shell, cx) = open_shell(cx);
    let wide = png(1280, 800);
    shell.update(cx, |shell, cx| {
        let client = shell
            .machines
            .read(cx)
            .client(MachineId::Local, cx)
            .expect("This Mac");
        client.update(cx, |client, cx| {
            client.set_online_for_test(cx);
            client.answer_for_test(move |request| match request {
                Request::BrowserFiles(BrowserFilesRequest::ReadFile { .. }) => {
                    Some(Response::BrowserFiles(BrowserFilesResponse::File {
                        name: "cart.png".into(),
                        data: wide.clone(),
                    }))
                }
                Request::ImageFile { .. } => Some(Response::AttachmentData(
                    agentz_protocol::attachments::AttachmentData {
                        mime_type: "image/png".into(),
                        data: wide.clone(),
                    },
                )),
                _ => None,
            })
        });
    });
    open_beside(&shell, 5, cx);
    let view = shell
        .read_with(cx, |shell, _| shell.active_agent_view())
        .expect("the thread's view");
    view.update(cx, |view, cx| {
        view.set_entries_for_test(
            vec![agentz_protocol::thread::Entry::AgentMessage(reply)],
            cx,
        )
    });
    cx.simulate_resize(window);
    shell.update(cx, |shell, cx| shell.set_panel_width(Some(panel), cx));
    shell.update_in(cx, |shell, window, cx| {
        shell.open_file_in_panel(
            MachineId::Local,
            std::path::Path::new("/tmp/demo/out/cart.png"),
            None,
            window,
            cx,
        )
    });
    cx.run_until_parked();
    (shell, cx)
}

fn shown_bounds(selector: &'static str, cx: &mut VisualTestContext) -> gpui::Bounds<Pixels> {
    cx.debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is shown"))
}

/// A picture opens as itself, whole and in the middle of the space over the strip, on a laptop
/// and an ultrawide.
#[gpui::test]
fn a_picture_opens_fitted_over_the_strip(cx: &mut TestAppContext) {
    let (shell, cx) = open_picture(gpui::size(px(1440.), px(900.)), px(480.), cx);
    let check = |cx: &mut VisualTestContext| {
        let stage = shown_bounds("file-viewer-stage", cx);
        let picture = shown_bounds("file-viewer-picture", cx);
        assert!(stage.left() < picture.left() && picture.right() < stage.right());
        assert!((picture.center().x - stage.center().x).abs() <= px(1.));
        assert!((picture.center().y - stage.center().y).abs() <= px(1.));
        // Its shape, 16 by 10.
        let shape = picture.size.width / picture.size.height;
        assert!((shape - 1.6).abs() < 0.02, "{shape}");
        let strip = shown_bounds("file-viewer-strip", cx);
        assert_eq!(strip.size.height, px(84.));
        assert_eq!(strip.top(), stage.bottom());
        // The three are in the middle.
        let first = shown_bounds("file-viewer-thumbnail-0", cx);
        let last = shown_bounds("file-viewer-thumbnail-2", cx);
        let middle = (first.left() + last.right()) * 0.5;
        assert!((middle - strip.center().x).abs() <= px(1.));
        picture.size.width
    };
    let laptop = check(cx);
    cx.simulate_resize(gpui::size(px(3440.), px(1400.)));
    shell.update(cx, |shell, cx| shell.set_panel_width(Some(px(1300.)), cx));
    cx.run_until_parked();
    assert!(check(cx) > laptop);
}

/// ⌘C (Ctrl+C elsewhere) copies the picture shown as an image, and it says so for a moment.
#[gpui::test]
fn a_picture_is_copied_from_its_tab(cx: &mut TestAppContext) {
    let (_, cx) = open_picture(gpui::size(px(1440.), px(900.)), px(480.), cx);
    let stage = shown_bounds("file-viewer-stage", cx);
    let beside = stage.origin + gpui::point(px(2.), px(2.));
    cx.simulate_click(beside, gpui::Modifiers::none());
    cx.simulate_keystrokes(crate::platform_keys("cmd-c", "ctrl-c"));
    cx.run_until_parked();
    let copied = cx.update(|_, cx| cx.read_from_clipboard());
    assert!(
        copied.is_some_and(|copied| matches!(
            copied.entries().first(),
            Some(gpui::ClipboardEntry::Image(_))
        )),
        "the picture was copied"
    );
    shown_bounds("file-viewer-copy-note", cx);
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(3));
    cx.run_until_parked();
    assert!(cx.debug_bounds("file-viewer-copy-note").is_none());
}

/// A thread can have hundreds of pictures: the strip reads those in view, and the others as
/// it's scrolled to them.
#[gpui::test]
fn the_strip_reads_only_the_pictures_in_view(cx: &mut TestAppContext) {
    let others = (0..200).map(|index| format!(", [{index}.png](out/{index}.png)"));
    let reply = format!("[cart.png](out/cart.png){}", others.collect::<String>());
    let window = gpui::size(px(1440.), px(900.));
    let (_, cx) = open_picture_of(reply, window, px(480.), cx);
    let read = |cx: &mut VisualTestContext| {
        let sent = cx.update(|_, cx| Machines::local(cx).read(cx).sent_for_test());
        sent.into_iter()
            .filter_map(|request| match request {
                Request::ImageFile { path, .. } => Some(path),
                _ => None,
            })
            .collect::<std::collections::HashSet<_>>()
    };
    let at_first = read(cx);
    assert!((2..30).contains(&at_first.len()), "{} read", at_first.len());
    assert!(!at_first.contains("/tmp/demo/out/195.png"));

    let strip = shown_bounds("file-viewer-strip", cx);
    cx.simulate_event(gpui::ScrollEvent {
        position: strip.center(),
        delta: gpui::ScrollDelta::Pixels(gpui::point(px(-50_000.), px(0.))),
        ..Default::default()
    });
    cx.run_until_parked();
    let scrolled = read(cx);
    assert!(scrolled.contains("/tmp/demo/out/195.png"));
    assert!(scrolled.len() < 60, "{} read", scrolled.len());
}

/// → and ← go through the thread's pictures and videos and around its ends, the tab named after
/// the one shown; a video has a button that opens it elsewhere. Opening the file again shows it.
#[gpui::test]
fn the_arrows_go_through_the_threads_pictures(cx: &mut TestAppContext) {
    let (shell, cx) = open_picture(gpui::size(px(1440.), px(900.)), px(480.), cx);
    let tab = PanelTab::file(
        MachineId::Local,
        std::path::Path::new("/tmp/demo/out/cart.png"),
    );
    let name = |cx: &mut VisualTestContext| {
        shell.read_with(cx, |shell, cx| {
            shell
                .panel_file(&tab)
                .map(|viewer| viewer.read(cx).shown_name().to_string())
        })
    };
    assert_eq!(name(cx).as_deref(), Some("cart.png"));
    click("file-viewer-thumbnail-1", cx);
    assert_eq!(name(cx).as_deref(), Some("pay.png"));
    cx.simulate_keystrokes("right");
    cx.run_until_parked();
    assert_eq!(name(cx).as_deref(), Some("demo.mp4"));
    assert!(cx.debug_bounds("file-viewer-picture").is_none());
    assert!(cx.debug_bounds("file-viewer-open-default").is_some());
    cx.simulate_keystrokes("right");
    assert_eq!(name(cx).as_deref(), Some("cart.png"));
    cx.simulate_keystrokes("left left");
    cx.run_until_parked();
    assert_eq!(name(cx).as_deref(), Some("pay.png"));

    shell.update_in(cx, |shell, window, cx| {
        shell.open_file_in_panel(
            MachineId::Local,
            std::path::Path::new("/tmp/demo/out/cart.png"),
            None,
            window,
            cx,
        )
    });
    cx.run_until_parked();
    assert_eq!(name(cx).as_deref(), Some("cart.png"));
}

/// Scrolling zooms where the mouse is and never past the space it has; a click goes back to the
/// whole picture.
#[gpui::test]
fn scrolling_zooms_a_picture(cx: &mut TestAppContext) {
    let (_, cx) = open_picture(gpui::size(px(1440.), px(900.)), px(480.), cx);
    let whole = shown_bounds("file-viewer-picture", cx);
    cx.simulate_event(gpui::ScrollEvent {
        position: whole.center(),
        delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(700.))),
        ..Default::default()
    });
    cx.run_until_parked();
    let zoomed = shown_bounds("file-viewer-picture", cx);
    let stage = shown_bounds("file-viewer-stage", cx);
    assert!(zoomed.size.height > whole.size.height);
    assert!(zoomed.right() <= stage.right() && zoomed.bottom() <= stage.bottom());
    cx.simulate_click(zoomed.center(), Modifiers::none());
    cx.run_until_parked();
    assert_eq!(shown_bounds("file-viewer-picture", cx), whole);
}
