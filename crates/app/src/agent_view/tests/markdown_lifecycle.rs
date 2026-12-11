//! When markdown parses, and how its entities go away with the entries they belong to.

use super::*;

/// Collapsed tool output keeps its markdown source but doesn't pay to parse it. Opening its
/// card lays the markdown out, which starts parsing it.
#[gpui::test]
fn collapsed_tool_output_parses_only_once_it_is_laid_out(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    view.update(cx, |view, cx| {
        view.thread.update(cx, |thread, cx| {
            thread.set_entries_for_test(
                vec![
                    Entry::UserMessage("Run the tests".into()),
                    tool_call(acp::ToolCallStatus::Completed),
                ],
                cx,
            )
        });
    });
    cx.run_until_parked();
    open_work(&view, cx);

    let markdown = view.read_with(cx, |view, _| {
        view.markdowns
            .get(&(1, 1))
            .expect("the output's markdown")
            .clone()
    });
    markdown.read_with(cx, |markdown, _| {
        assert!(markdown.options().defer_parsing);
        assert!(markdown.parsed_markdown_snapshot().source.is_empty());
    });

    click("tool-call-row-1", cx);
    markdown.read_with(cx, |markdown, _| {
        assert!(!markdown.options().defer_parsing);
        assert!(!markdown.is_parsing());
        assert_eq!(
            markdown.parsed_markdown_snapshot().source.as_ref(),
            as_code_block("PASS src/cart/total.test.ts").as_ref()
        );
    });
}

/// Markdowns and their observers don't outlive the entries they were synced for, so folding a
/// conversation back to a compaction can't keep long tool output alive.
#[gpui::test]
fn markdowns_are_pruned_with_their_entries(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    view.update(cx, |view, cx| {
        view.thread.update(cx, |thread, cx| {
            thread.set_entries_for_test(
                vec![
                    Entry::UserMessage("First".into()),
                    Entry::AgentMessage("One".into()),
                    Entry::UserMessage("Second".into()),
                ],
                cx,
            )
        });
    });
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert_eq!(view.markdowns.len(), 3);
        assert_eq!(view.markdown_subscriptions.len(), 3);
    });

    view.update(cx, |view, cx| {
        view.thread.update(cx, |thread, cx| {
            thread.set_entries_for_test(vec![Entry::UserMessage("First".into())], cx)
        });
    });
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert_eq!(view.markdowns.len(), 1);
        assert!(view.markdowns.contains_key(&(0, 0)));
        assert_eq!(view.markdown_subscriptions.len(), 1);
        assert!(view.markdown_subscriptions.contains_key(&(0, 0)));
    });
}

/// Chunks that arrive together become one markdown append after a short delay, so a long
/// reply isn't copied and reparsed for every token. A replacement still applies at once.
#[gpui::test]
fn streamed_markdown_appends_are_coalesced(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let set_entries = |view: &Entity<AgentView>, entries, cx: &mut VisualTestContext| {
        view.update(cx, |view, cx| {
            view.thread
                .update(cx, |thread, cx| thread.set_entries_for_test(entries, cx));
        });
        cx.run_until_parked();
    };
    set_entries(
        &view,
        vec![
            Entry::UserMessage("Go".into()),
            Entry::AgentMessage("Hello".into()),
        ],
        cx,
    );
    let markdown = view.read_with(cx, |view, _| view.markdowns[&(1, 0)].clone());
    markdown.read_with(cx, |markdown, _| assert_eq!(markdown.source(), "Hello"));

    for text in ["Hello world", "Hello world again"] {
        view.update(cx, |view, cx| {
            view.thread.update(cx, |thread, cx| {
                thread.replace_entry_for_test(1, Entry::AgentMessage(text.into()), cx)
            });
        });
        cx.run_until_parked();
        markdown.read_with(cx, |markdown, _| assert_eq!(markdown.source(), "Hello"));
    }
    view.read_with(cx, |view, _| {
        assert_eq!(view.pending_markdown_appends.len(), 1);
        assert_eq!(view.pending_markdown_appends[&(1, 0)].text, " world again");
    });

    cx.executor()
        .advance_clock(super::super::entries::MARKDOWN_APPEND_DELAY);
    cx.run_until_parked();
    markdown.read_with(cx, |markdown, _| {
        assert_eq!(markdown.source(), "Hello world again")
    });
    view.read_with(cx, |view, _| {
        assert!(view.pending_markdown_appends.is_empty())
    });

    view.update(cx, |view, cx| {
        view.thread.update(cx, |thread, cx| {
            thread.replace_entry_for_test(1, Entry::AgentMessage("Hello world again!".into()), cx)
        });
    });
    cx.run_until_parked();
    markdown.read_with(cx, |markdown, _| {
        assert_eq!(markdown.source(), "Hello world again")
    });
    view.update(cx, |view, cx| {
        view.thread.update(cx, |thread, cx| {
            thread.replace_entry_for_test(1, Entry::AgentMessage("Edited".into()), cx)
        });
    });
    cx.run_until_parked();
    markdown.read_with(cx, |markdown, _| assert_eq!(markdown.source(), "Edited"));
    view.read_with(cx, |view, _| {
        assert!(view.pending_markdown_appends.is_empty())
    });
}
