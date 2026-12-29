//! Tests of the title menu's Copy as Markdown, Open as Markdown, Reload Agent and Rename.

use super::*;

/// The title menu copies the thread as the server writes it in Zed's format, and opens it in a
/// file named after the thread.
#[gpui::test]
fn the_title_menu_copies_and_opens_the_thread_as_markdown(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let client = view.read_with(cx, |view, _| view.client.clone());
    let markdown = "## User\n\nFix the login\n\n## Assistant\n\nDone.\n\n";
    client.update(cx, |client, _| {
        client.answer_for_test(move |request| match request {
            Request::ThreadMarkdown(ThreadId(2)) => {
                Some(Response::ThreadMarkdown(markdown.to_string()))
            }
            _ => None,
        });
    });
    let open_menu = |cx: &mut VisualTestContext| {
        click_on("thread-header-title", cx);
        assert!(cx.debug_bounds("MENU_ITEM-Open as Markdown").is_some());
    };

    open_menu(cx);
    click_on("MENU_ITEM-Copy as Markdown", cx);
    let copied = cx.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(copied.as_deref(), Some(markdown));

    let title = view.read_with(cx, |view, cx| view.header_title(cx));
    let path = crate::thread_markdown::exports_dir()
        .join(crate::thread_markdown::markdown_name(&title, ThreadId(2)));
    std::fs::remove_file(&path).ok();
    open_menu(cx);
    click_on("MENU_ITEM-Open as Markdown", cx);
    let written = std::fs::read_to_string(&path).expect("the thread's file");
    std::fs::remove_file(&path).ok();
    assert_eq!(written, markdown);

    // Out of reach, it says so.
    client.update(cx, |client, _| client.answer_for_test(|_| None));
    open_menu(cx);
    click_on("MENU_ITEM-Copy as Markdown", cx);
    assert!(cx.has_pending_prompt());
}

/// Rename picked with the keys closes the menu and gives the title's field the keys.
#[gpui::test]
fn rename_is_picked_from_the_title_menu_with_the_keys(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let draw = |cx: &mut VisualTestContext| {
        // A menu takes the focus two frames after it's drawn.
        for _ in 0..4 {
            cx.update(|window, _| window.refresh());
            cx.run_until_parked();
        }
    };
    click_on("thread-header-title", cx);
    draw(cx);
    assert!(cx.debug_bounds("MENU_ITEM-Rename").is_some());
    // Pin is first, then Rename.
    cx.dispatch_action(menu::SelectFirst);
    cx.simulate_keystrokes("down enter");
    draw(cx);
    assert!(cx.debug_bounds("MENU_ITEM-Rename").is_none());
    assert!(cx.debug_bounds("header-rename").is_some());
    assert!(view.read_with(cx, |view, _| view.renaming));
}

/// Reload Agent, as Settings names it, starts the open thread's agent again.
#[gpui::test]
fn the_title_menu_reloads_the_agent(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let (client, thread) = view.read_with(cx, |view, _| (view.client.clone(), view.thread.clone()));
    // One still starting has nothing to reload.
    click_on("thread-header-title", cx);
    assert!(cx.debug_bounds("MENU_ITEM-Rename").is_some());
    assert!(cx.debug_bounds("MENU_ITEM-Reload Agent").is_none());
    cx.simulate_keystrokes("escape");
    thread.update(cx, |thread, cx| {
        thread.set_status_for_test(ConnectionStatus::Ready, cx)
    });
    cx.run_until_parked();
    click_on("thread-header-title", cx);
    click_on("MENU_ITEM-Reload Agent", cx);
    let sent = client.read_with(cx, |client, _| client.sent_for_test());
    assert!(
        sent.iter()
            .any(|request| matches!(request, Request::Reload(_))),
        "{sent:?}"
    );
}
