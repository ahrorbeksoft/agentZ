//! Tests of the title menu's Copy as Markdown and Open as Markdown.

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
    let path = crate::thread_markdown::markdown_path(&std::env::temp_dir(), &title, ThreadId(2));
    std::fs::remove_file(&path).ok();
    open_menu(cx);
    click_on("MENU_ITEM-Open as Markdown", cx);
    let written = std::fs::read_to_string(&path).expect("the thread's file");
    std::fs::remove_file(&path).ok();
    assert_eq!(written, markdown);
}
