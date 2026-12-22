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
